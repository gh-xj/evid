//! The one place that writes to the terminal, and that decides which stream gets what.
//!
//! `println!` and its kin are forbidden everywhere, because they panic when the reader has
//! gone. tests/ceilings.rs sees to it that this is the only file that names the two streams.

use std::io::{self, BufWriter, ErrorKind, IsTerminal, Write};

use crate::Exit;
use crate::answer::Answer;
use crate::bytes;

/// For whom an answer is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Text,
    Json,
}

/// Whether a person reads it right away.
pub(crate) fn is_screen() -> bool {
    io::stdout().is_terminal()
}

/// Writes words that are the whole answer.
pub(crate) fn words(text: &str) -> Exit {
    written(io::stdout().lock().write_all(text.as_bytes()), Exit::Yes)
}

pub(crate) fn answer(mut answer: Answer, form: Form) -> Exit {
    let exit = answer.exit;
    if form == Form::Json {
        let mut out = BufWriter::new(io::stdout().lock());
        return written(answer.json(&mut out).and_then(|()| out.flush()), exit);
    }
    let (out, err) = answer.text();
    let mut stdout = io::stdout().lock();
    let body = answer.body.as_mut().map_or(Ok(0), |body| io::copy(body, &mut stdout));
    let said = body.and_then(|size| {
        stdout.write_all(out.as_bytes())?;
        stdout.flush()?;
        // That it cannot be dated is no reason to call the bytes bad.
        if let Some(dated) = answer.dated.and_then(|dated| dated.system()) {
            drop(bytes::date_output(&stdout, size, dated));
        }
        Ok(())
    });
    // If even this cannot be written, nobody is left to tell. The exit code still says it.
    drop(io::stderr().lock().write_all(err.as_bytes()));
    written(said, exit)
}

fn written(said: io::Result<()>, exit: Exit) -> Exit {
    match said {
        // The reader took what it wanted and left (`evid ... | head`): that is no failure.
        Err(gone) if gone.kind() == ErrorKind::BrokenPipe => exit,
        Err(other) => {
            drop(writeln!(io::stderr().lock(), "the answer could not be written: {other}"));
            Exit::CouldNot
        }
        Ok(()) => exit,
    }
}
