//! Runs a command once, here and without a shell, and keeps what it prints.

use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::thread;

use crate::bytes::{NotStaged, Staged};

/// A stream that was staged, and why not where it should have been, if it was not.
pub type Kept = (Staged, Option<NotStaged>);

/// What came of a command: what it printed, and what it printed as errors.
pub struct Ran {
    pub out: Result<Kept, String>,
    pub err: Result<Kept, String>,
    /// How it ended: a signal is 128 more, as shells have it.
    pub exit: i32,
    /// The same for the name of what it printed: `EXIT1`, `SIGNAL9`; nothing, if it ended well.
    pub mark: String,
}

/// Runs it, and keeps both streams by the function that is given for it.
pub fn run(
    words: &[String],
    keep: impl Fn(&mut dyn Read) -> Result<Kept, String> + Sync,
) -> Result<Ran, String> {
    let mut command = Command::new(words.first().ok_or("no command stands behind --")?);
    command.args(words.iter().skip(1)).stdout(Stdio::piped()).stderr(Stdio::piped());
    let not_run = |why| format!("the command could not be run: {why}");
    let mut child = command.spawn().map_err(not_run)?;
    let pipes = child.stdout.take().zip(child.stderr.take());
    let (mut out, mut err) = pipes.ok_or("the output of the command cannot be read")?;
    // Each pipe is closed when nobody reads it any longer: a command that goes on printing
    // what no disk takes would wait for ever.
    let (out, err) = thread::scope(|scope| {
        let err = scope.spawn(|| {
            let kept = keep(&mut err);
            drop(err);
            kept
        });
        let kept = keep(&mut out);
        drop(out);
        (kept, err.join())
    });
    let ended = child.wait().map_err(not_run)?;
    let (exit, mark) = match (ended.code(), ended.signal().unwrap_or_default()) {
        (Some(0), _) => (0, String::new()),
        (Some(code), _) => (code, format!("EXIT{code}")),
        (None, signal) => (128 + signal, format!("SIGNAL{signal}")),
    };
    let err = err.unwrap_or_else(|_| Err("what it wrote as errors could not be read".to_owned()));
    Ok(Ran { out, err, exit, mark })
}
