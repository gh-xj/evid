//! The small writer that the other tests start, many at a time: this test binary itself, asked
//! for the one test below. What it is to do stands in its environment, and what it has to
//! say goes to its standard error, a word to a line.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, hint, thread};

use evid::bytes::{Placed, append_all, stage};

use super::{SIZE, content, line, place};

const TASK: &str = "EVID_TEST_WRITER";
const FOLDER: &str = "EVID_TEST_FOLDER";
const NUMBER: &str = "EVID_TEST_NUMBER";
const BARRIER: &str = "EVID_TEST_BARRIER";
const PACE: &str = "EVID_TEST_PACE";

/// How many lines each writer of a race for the end of a file adds, and how long each is.
pub const LINES: u64 = 40;
pub const SHORT_LINE: usize = 2048;

/// The lines of a writer that is to be killed are long, so that a kill may tear one.
pub const LONG_LINE: usize = 32 * 1024;

/// What a writer is started to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    /// Store one file as `final-<number>`, slowly. It says `go` before, `writing` when it
    /// begins to write, and `done` after.
    File,
    /// Stage a file, say `ready`, wait at the barrier, and then try for the name `final`.
    /// It says `new` or `taken`. A writer with an odd number that lost discards its bytes.
    RaceForFile,
    /// Say `ready`, wait at the barrier, then add `LINES` lines to `notes`, one at a time, and
    /// say `done`.
    RaceForTheEnd,
    /// Say `go`, then add line after line to `notes` until killed, and after each one say
    /// `did`. It gives up after a few hundred, so that none is left running for ever.
    Append,
    /// What evid never does: write straight to `final-<number>`, slowly. `go`, then `done`.
    /// It is here to show that the test which kills writers catches one that does it wrong.
    Careless,
    /// What evid never does: move a file to `final` whatever stands there, and call it new.
    /// It is here to show that the test of the race catches one that does it wrong.
    RaceCareless,
    /// What evid never does: add a line to `notes` in two writes. It is here to show that the
    /// test of the race for the end of a file catches one that does it wrong.
    CarelessLines,
}

const TASKS: [(Task, &str); 7] = [
    (Task::File, "file"),
    (Task::RaceForFile, "race for a file"),
    (Task::RaceForTheEnd, "race for the end"),
    (Task::Append, "append"),
    (Task::Careless, "careless"),
    (Task::RaceCareless, "careless race"),
    (Task::CarelessLines, "careless lines"),
];

/// A writer that was started, and what it says.
pub struct Writer {
    pub number: u64,
    child: Child,
    says: BufReader<ChildStderr>,
}

/// Starts a writer in a folder. Those that race wait at the barrier: a file that the test
/// holds locked until all of them are ready.
pub fn start(task: Task, folder: &Path, number: u64, barrier: Option<&Path>) -> Writer {
    start_slower(task, folder, number, barrier, 1)
}

/// Starts one that takes so many times as long over what it writes slowly.
pub fn start_slower(
    task: Task,
    folder: &Path,
    number: u64,
    barrier: Option<&Path>,
    pace: u32,
) -> Writer {
    let name = TASKS.iter().find(|(known, _)| *known == task).unwrap().1;
    let mut command = Command::new(env::current_exe().unwrap());
    let this_test = "writer::a_writer_does_what_the_test_that_started_it_asked";
    command.args(["--exact", this_test, "--nocapture", "--test-threads=1"]);
    command.env(TASK, name).env(FOLDER, folder).env(NUMBER, number.to_string());
    command.env(PACE, pace.to_string());
    if let Some(barrier) = barrier {
        command.env(BARRIER, barrier);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let says = BufReader::new(child.stderr.take().unwrap());
    Writer { number, child, says }
}

impl Writer {
    /// Waits for the next word of the writer. Nothing, if it has no more to say.
    pub fn next_word(&mut self) -> String {
        let mut line = String::new();
        self.says.read_line(&mut line).unwrap();
        line.trim_end().to_owned()
    }

    /// Kills the writer on the spot (SIGKILL), and returns all that it had still said.
    pub fn kill(mut self) -> String {
        self.child.kill().unwrap();
        self.end()
    }

    /// Waits for the end of the writer, and returns all that it still said.
    pub fn end(mut self) -> String {
        let mut said = String::new();
        self.says.read_to_string(&mut said).unwrap();
        self.child.wait().unwrap();
        said
    }
}

/// How many bytes a slow writer is given at a time, and how long it takes over each.
const PIECE: usize = 4096;
const PAUSE: Duration = Duration::from_micros(100);

/// How long a slow writer is busy with writing one file, at the least.
pub const WRITING: Duration = PAUSE.saturating_mul((SIZE / PIECE) as u32);

/// Gives its bytes in small pieces and takes its time over each, so that a write is long
/// enough to be killed in the middle of it. When it is asked for the first piece it says
/// `writing`: from then on, for as long as `WRITING` at the least, a file is half written.
struct Drips<'a> {
    left: &'a [u8],
    begun: bool,
    pause: Duration,
}

impl Drips<'_> {
    fn new(bytes: &[u8]) -> Drips<'_> {
        let pace: u32 = env::var(PACE).unwrap().parse().unwrap();
        Drips { left: bytes, begun: false, pause: PAUSE * pace }
    }
}

impl Read for Drips<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        if !self.begun {
            self.begun = true;
            say("writing");
        }
        let (now, later) = self.left.split_at(self.left.len().min(PIECE).min(room.len()));
        room[..now.len()].copy_from_slice(now);
        self.left = later;
        // Not `sleep`: the system makes a millisecond and more of so short a rest.
        let until = Instant::now() + self.pause;
        while Instant::now() < until {
            hint::spin_loop();
        }
        Ok(now.len())
    }
}

fn say(word: &str) {
    io::stderr().write_all(format!("{word}\n").as_bytes()).unwrap();
}

fn wait_at_the_barrier() {
    let barrier = PathBuf::from(env::var_os(BARRIER).unwrap());
    // The test holds this lock for itself alone until every writer is ready. When it lets
    // go, all who wait here get theirs in the same instant.
    File::open(barrier).unwrap().lock_shared().unwrap();
}

/// In the list of tests this one does nothing. Started by `start`, it is the writer.
#[test]
fn a_writer_does_what_the_test_that_started_it_asked() {
    let Some(asked) = env::var_os(TASK) else { return };
    let folder = PathBuf::from(env::var_os(FOLDER).unwrap());
    let number: u64 = env::var_os(NUMBER).unwrap().to_str().unwrap().parse().unwrap();
    let task = TASKS.iter().find(|(_, name)| asked == *name).unwrap().0;
    let notes = folder.join("notes");
    let add = |at, length| {
        append_all(&folder, &[(notes.clone(), line(number, at, length))]).unwrap();
    };
    match task {
        Task::File => {
            let bytes = content(number);
            say("go");
            let staged = stage(&folder, &mut Drips::new(&bytes)).unwrap();
            let Placed::New(_) = place(staged, &folder.join(format!("final-{number}"))) else {
                panic!("the name was not given")
            };
            say("done");
        }
        Task::RaceForFile => {
            let staged = stage(&folder, &mut content(number).as_slice()).unwrap();
            say("ready");
            wait_at_the_barrier();
            match place(staged, &folder.join("final")) {
                Placed::New(_) => say("new"),
                Placed::Taken(lost) => {
                    say("taken");
                    if number % 2 == 1 {
                        lost.discard().unwrap();
                    }
                }
                other @ (Placed::Not(..) | Placed::Unconfirmed(_)) => {
                    say(&format!("failed: {other:?}"))
                }
            }
        }
        Task::RaceForTheEnd => {
            say("ready");
            wait_at_the_barrier();
            (0..LINES).for_each(|at| add(at, SHORT_LINE));
            say("done");
        }
        Task::Append => {
            say("go");
            for at in 0..300 {
                add(at, LONG_LINE);
                say("did");
            }
        }
        Task::Careless | Task::RaceCareless | Task::CarelessLines => {
            careless(task, &folder, number)
        }
    }
}

/// The writers that do it wrong, with the calls of std that src/bytes never makes.
fn careless(task: Task, folder: &Path, number: u64) {
    let bytes = content(number);
    if task == Task::Careless {
        say("go");
        let mut file = File::create_new(folder.join(format!("final-{number}"))).unwrap();
        io::copy(&mut Drips::new(&bytes), &mut file).unwrap();
        say("done");
    } else if task == Task::CarelessLines {
        let mut notes = File::options();
        let mut notes = notes.append(true).create(true).open(folder.join("notes")).unwrap();
        say("ready");
        wait_at_the_barrier();
        for at in 0..LINES {
            let line = line(number, at, SHORT_LINE);
            let (first, second) = line.as_bytes().split_at(SHORT_LINE / 2);
            notes.write_all(first).unwrap();
            thread::sleep(PAUSE);
            notes.write_all(second).unwrap();
        }
        say("done");
    } else {
        let own = folder.join(format!("own-{number}"));
        fs::write(&own, bytes).unwrap();
        say("ready");
        wait_at_the_barrier();
        fs::rename(own, folder.join("final")).unwrap();
        say("new");
    }
}
