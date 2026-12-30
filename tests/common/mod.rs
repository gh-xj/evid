//! What a test of the exam is written with. docs/testing.md says how a question becomes a test.
//!
//! A test meets evid as its user does: it makes a world, runs evid in it, and looks at what was
//! said and at the disk. Nothing in here knows a command of evid or what evid does inside:
//! whatever evid becomes, this stays as it is.
//!
//! - the world: `World::empty`, `path`, `listing`, `folder`, `write`, `set_modified` (with
//!   `moment`), `set_mode`, `flip_bit`, `take_away`, `bring_back`
//! - a command in it: `World::evid`, `World::sh`
//! - running one: `run`, `run_with_stdin`, `kill_after`, `kill_at_line`, `at_once`, which give
//!   what it `Said`: `stdout`, `stderr`, and its `End`; and `Said::json`
//! - a number that the charter gives as the most that may be: `ceiling`
//!
//! Plain functions over the standard library, for macOS and Linux. tests/harness.rs proves each.
#![cfg(test)]
// Every file of tests has a copy of this module and uses a part of it.
#![allow(dead_code)]

use std::cell::Cell;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File, FileTimes, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The evid that this build made.
const EVID: &str = env!("CARGO_BIN_EXE_evid");

/// The number in bold that stands before these words on the page of the charter, in the line under
/// "Staying small": a ceiling, which only the owner raises.
pub fn ceiling(what: &str) -> usize {
    let page = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/TASTE.md"));
    let page = page.unwrap();
    let (_, page) = page.split_once("\n## Staying small\n").unwrap();
    let ceilings = page.lines().next().unwrap();
    let mut before = ceilings.split(what);
    let (Some(before), Some(_)) = (before.next(), before.next()) else {
        panic!("docs/TASTE.md gives no ceiling for {what:?} in the line under \"Staying small\"");
    };
    let number = before.trim_end().strip_suffix("**").and_then(|before| before.rsplit("**").next());
    number.and_then(|number| number.parse().ok()).unwrap_or_else(|| {
        panic!("docs/TASTE.md has no number in bold right before {what:?}");
    })
}

/// Set to a command or a flag, it makes every world one in which evid does not know that word.
/// So tests/gate.rs finds out which tests go red without it.
pub const WITHOUT: &str = "EVID_WITHOUT";

/// One computer as a test sees it: a folder with a home (`home`), a place for temporary files
/// (`tmp`) and a folder to work in (`work`). A command that runs in a world gets the world's
/// home and nothing of the real one: its whole environment is HOME, TMPDIR, PATH (the built
/// evid, /usr/bin, /bin), TZ=UTC, LANG=C and LC_ALL=C. Where settings, data and caches go
/// follows from HOME, as on a machine where nobody has set XDG_CONFIG_HOME and its kin. A test
/// that is about one of those, or about another time zone, sets it on the command.
///
/// A world is no jail. No variable leads out of it, but a path that is written out in full
/// still reaches the whole machine.
///
/// Everything in a world is named from the world's root: `work/letter.txt`, `home`.
pub struct World {
    root: PathBuf,
    /// The program that a test calls.
    evid: PathBuf,
    /// Where what was taken away waits. It lies beside the world, not in it.
    away: PathBuf,
}

thread_local! {
    /// How many worlds the test on this thread has made.
    static WORLDS: Cell<u32> = const { Cell::new(0) };
}

/// The folder in which all worlds lie: the build's temporary folder, or one of the system's. Above
/// it lies no store: a test that stood below a real one, as below that of whoever builds evid in
/// the own home, would write into it.
pub fn ground() -> &'static Path {
    static GROUND: OnceLock<PathBuf> = OnceLock::new();
    GROUND.get_or_init(|| {
        let build = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let name = build.to_string_lossy().replace('/', "-");
        let system = std::env::temp_dir().join(format!("evid-tests{name}"));
        let is_free = |ground: &Path| ground.ancestors().all(|up| !up.join(".evid").exists());
        let ground = [build, &system].into_iter().find(|ground| is_free(ground));
        ground.expect("a store lies above both temporary folders: set TMPDIR").to_owned()
    })
}

impl World {
    /// A new world: its three folders, and nothing in them. A test that needs two computers
    /// makes two.
    ///
    /// It lies under the `ground` and is called after the test. When the test
    /// ends well, the world is removed. When the test fails, the world stays to be looked at,
    /// until the same test runs again.
    pub fn empty() -> World {
        let thread = thread::current();
        let test = thread.name().expect("a world is made on the thread that its test runs on");
        let number = WORLDS.with(|made| made.replace(made.get() + 1)) + 1;
        let without = std::env::var(WITHOUT).unwrap_or_default();
        let tests = ground().join(env!("CARGO_CRATE_NAME").to_owned() + &without);
        one_run_at_a_time(&tests);
        let made = tests.join(format!("{test}-{number}"));
        remove(&made);
        for folder in ["world/home", "world/tmp", "world/work", "away"] {
            fs::create_dir_all(made.join(folder)).unwrap();
        }
        // The path as the system itself says it, for a test that compares paths.
        let made = made.canonicalize().unwrap();
        let (root, away) = (made.join("world"), made.join("away"));
        World { evid: program(&made, &without), root, away }
    }

    /// The full path of something in this world. A name that leads out of the world is refused:
    /// a slip in a test is not to write or delete on the real machine.
    pub fn path(&self, inside: &str) -> PathBuf {
        let inside = Path::new(inside);
        let stays = inside.components().all(|part| matches!(part, Component::Normal(_)));
        assert!(stays, "{inside:?} is no name inside a world: no `..`, and no `/` in front");
        self.root.join(inside)
    }

    /// evid with these words, called from a folder of this world, as somebody at this computer
    /// would call it. Hand the command to `run` or to one of its kin.
    pub fn evid<I, S>(&self, folder: &str, words: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut evid = self.command(folder, &self.evid);
        evid.args(words);
        evid
    }

    /// A line for the shell, called from a folder of this world: a pipe, another program, a
    /// line that evid printed to be copied. `evid` in the line is the evid that was built.
    pub fn sh(&self, folder: &str, line: &str) -> Command {
        let mut sh = self.command(folder, Path::new("/bin/sh"));
        sh.args(["-c", line]);
        sh
    }

    fn command(&self, folder: &str, program: &Path) -> Command {
        let built = self.evid.parent().unwrap();
        let path = std::env::join_paths([built, Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let mut command = Command::new(program);
        command.current_dir(self.path(folder)).env_clear();
        command.env("HOME", self.path("home")).env("TMPDIR", self.path("tmp")).env("PATH", path);
        command.env("TZ", "UTC").env("LANG", "C").env("LC_ALL", "C");
        command
    }

    /// All that lies below a folder of this world, as `find` goes through it: sorted, one line
    /// each, the path from that folder. A folder ends with `/`, a link shows where it points
    /// and is not followed. `listing("")` is the whole world: home, temporary files and work.
    pub fn listing(&self, folder: &str) -> String {
        let mut lines = Vec::new();
        list(&self.path(folder), "", &mut lines);
        lines.sort();
        lines.concat()
    }

    /// Makes a folder, and those above it when they are not there.
    pub fn folder(&self, folder: &str) {
        fs::create_dir_all(self.path(folder)).unwrap_or_else(|error| panic!("{folder}: {error}"));
    }

    /// Writes a file with these bytes, and the folders above it when they are not there.
    pub fn write(&self, file: &str, bytes: &[u8]) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap_or_else(|error| panic!("{file}: {error}"));
    }

    /// Gives a file or a folder the time at which it is to have been changed last. `moment`
    /// makes a time from `2026-01-31T23:59:59Z`.
    pub fn set_modified(&self, path: &str, time: SystemTime) {
        let times = FileTimes::new().set_accessed(time).set_modified(time);
        let set = File::open(self.path(path)).and_then(|file| file.set_times(times));
        set.unwrap_or_else(|error| panic!("{path}: {error}"));
    }

    /// Gives a file or a folder its permissions, as `chmod` takes them: `0o444`, `0o000`.
    pub fn set_mode(&self, path: &str, mode: u32) {
        let set = fs::set_permissions(self.path(path), Permissions::from_mode(mode));
        set.unwrap_or_else(|error| panic!("{path}: {error}"));
    }

    /// Flips one bit of a file, as a disk does that goes bad: size, time and permissions stay
    /// as they were, so only reading the bytes can tell. Bit 0 is the lowest of the first byte.
    pub fn flip_bit(&self, file: &str, bit: u64) {
        let path = self.path(file);
        let before = fs::metadata(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        let handle = OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let mut byte = [0];
        let read = handle.read_exact_at(&mut byte, bit / 8);
        read.unwrap_or_else(|error| panic!("{file} has no bit {bit}: {error}"));
        handle.write_all_at(&byte.map(|byte| byte ^ (1 << (bit % 8))), bit / 8).unwrap();
        let (accessed, modified) = (before.accessed().unwrap(), before.modified().unwrap());
        handle.set_times(FileTimes::new().set_accessed(accessed).set_modified(modified)).unwrap();
        fs::set_permissions(&path, before.permissions()).unwrap();
    }

    /// Takes a file or a folder out of the world, as if it were lost or its disk not plugged
    /// in. It waits untouched for `bring_back`.
    pub fn take_away(&self, path: &str) {
        move_to(&self.path(path), &self.away.join(path));
    }

    /// Puts back what `take_away` took.
    pub fn bring_back(&self, path: &str) {
        move_to(&self.away.join(path), &self.path(path));
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if thread::panicking() {
            eprintln!("the world of this test is left at {}", self.root.display());
        } else {
            // The folder that holds the world and what was taken away from it.
            remove(self.away.parent().unwrap());
        }
    }
}

/// The moment that `2026-01-31T23:59:59Z` names. No other way of writing a time is read.
pub fn moment(time: &str) -> SystemTime {
    let parts = time.split(['-', 'T', ':', 'Z']);
    let numbers: Vec<u64> = parts.filter_map(|part| part.parse().ok()).collect();
    let form = "is not a time like 2026-01-31T23:59:59Z";
    let [year, month, day, hour, minute, second] = numbers[..] else { panic!("{time:?} {form}") };
    let written = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z");
    let day_is_real = year >= 1970 && (1..=12).contains(&month) && (1..=31).contains(&day);
    let real = day_is_real && hour < 24 && minute < 60 && second < 60;
    assert!(written == time && real, "{time:?} {form}");
    // The days from 1970-01-01, as Howard Hinnant's `days_from_civil` counts them: a year
    // begins in March, so that the day a leap year adds is its last.
    let year = if month < 3 { year - 1 } else { year };
    let before_the_year = year * 365 + year / 4 - year / 100 + year / 400;
    let before_the_month = (153 * ((month + 9) % 12) + 2) / 5;
    let days = before_the_year + before_the_month + day - 1 - 719_468;
    UNIX_EPOCH + Duration::from_secs(((days * 24 + hour) * 60 + minute) * 60 + second)
}

/// What a command said, and how it ended.
#[derive(PartialEq, Eq)]
pub struct Said {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub end: End,
}

impl Said {
    /// Standard output as text. Bytes that are no text are read from the field `stdout`.
    pub fn out(&self) -> &str {
        str::from_utf8(&self.stdout).expect("standard output is not UTF-8: read the field stdout")
    }

    /// Standard output, when it is one JSON value and nothing else.
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.stdout).unwrap_or_else(|error| panic!("{error}: {self:?}"))
    }

    /// Standard error as text.
    pub fn err(&self) -> &str {
        str::from_utf8(&self.stderr).expect("standard error is not UTF-8: read the field stderr")
    }
}

/// As an assertion that fails shows it: `assert_eq!(said.end, End::Exit(0), "{said:?}")`.
impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (out, err) =
            (String::from_utf8_lossy(&self.stdout), String::from_utf8_lossy(&self.stderr));
        write!(f, "{:?}\n--- standard output\n{out}\n--- standard error\n{err}\n---", self.end)
    }
}

/// How a command ended: by itself, with an exit code, or by a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Exit(i32),
    Signal(i32),
}

impl End {
    /// The end that `kill_after` and `kill_at_line` bring, when they come in time.
    pub const KILLED: End = End::Signal(9);
}

/// No command of a test runs longer. One that hangs fails its test with what it had said,
/// and does not hold up the others.
pub const LIMIT: Duration = Duration::from_secs(20);

/// Runs a command to its end. Its standard input is empty.
pub fn run(command: Command) -> Said {
    drive(command, b"", &Stop::Never, LIMIT)
}

/// Runs a command to its end, and hands it these bytes on standard input.
pub fn run_with_stdin(command: Command, stdin: &[u8]) -> Said {
    drive(command, stdin, &Stop::Never, LIMIT)
}

/// Runs a command and kills it after so many milliseconds; after 0, as soon as it has been
/// started. A command that was quicker has ended by itself, and `end` says so: a test of a
/// kill proves nothing until it has seen `End::KILLED`.
pub fn kill_after(command: Command, milliseconds: u64) -> Said {
    drive(command, b"", &Stop::After(Duration::from_millis(milliseconds)), LIMIT)
}

/// Runs a command and kills it as soon as it has printed this text, on either stream. A
/// command that never prints it ends by itself, and `end` says so.
pub fn kill_at_line(command: Command, text: &str) -> Said {
    assert!(!text.is_empty(), "the text of the line to kill at is empty");
    drive(command, b"", &Stop::AtLine(text.to_owned()), LIMIT)
}

/// Runs all the commands at the same time. What each said comes back in their order.
pub fn at_once(commands: impl IntoIterator<Item = Command>) -> Vec<Said> {
    let commands: Vec<Command> = commands.into_iter().collect();
    let together = &Barrier::new(commands.len());
    thread::scope(|scope| {
        let start = |command| {
            scope.spawn(move || {
                together.wait();
                run(command)
            })
        };
        let runs: Vec<_> = commands.into_iter().map(start).collect();
        runs.into_iter().map(|run| run.join().expect("a run failed, in its own words")).collect()
    })
}

/// When `drive` kills the command.
pub enum Stop {
    Never,
    After(Duration),
    AtLine(String),
}

/// The one function that runs a command; those above are made of it, and a test that needs
/// another mixture (a kill while standard input is read) calls it. It hands over standard
/// input, gathers both streams as they come, kills when `stop` says so, and gives up at the
/// limit with a panic.
///
/// The kill is the one that nothing can catch (`kill -9`), and it goes to the command alone.
/// What the command has started itself lives on, and `drive` waits until that too has closed
/// the output: a line for the shell that is to be killed ends in `exec`.
pub fn drive(mut command: Command, stdin: &[u8], stop: &Stop, limit: Duration) -> Said {
    let shown = format!("{:?} {:?}", command.get_program(), command.get_args().collect::<Vec<_>>());
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child =
        command.spawn().unwrap_or_else(|error| panic!("{shown} did not start: {error}"));
    let started = Instant::now();
    // A kill that is due at once comes before all else, and finds the command as it starts.
    let mut killed = stop.is_due(started, b"", b"");
    if killed {
        child.kill().unwrap();
    }
    let (mut pipe, bytes) = (child.stdin.take().unwrap(), stdin.to_vec());
    // A command may end without having read all of it: that is no fault of the test.
    thread::spawn(move || drop(pipe.write_all(&bytes)));
    let (speaker, heard) = mpsc::channel();
    listen(child.stdout.take().unwrap(), Heard::Out, speaker.clone());
    listen(child.stderr.take().unwrap(), Heard::Err, speaker);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    loop {
        if !killed && stop.is_due(started, &stdout, &stderr) {
            child.kill().unwrap();
            killed = true;
        }
        if started.elapsed() > limit {
            child.kill().unwrap();
            let said = Said { stdout, stderr, end: End::KILLED };
            panic!("{shown} had not ended and closed its output after {limit:?}: {said:?}");
        }
        match heard.recv_timeout(TICK) {
            Ok(Heard::Out(bytes)) => stdout.extend(bytes),
            Ok(Heard::Err(bytes)) => stderr.extend(bytes),
            Ok(Heard::Lost(error)) => panic!("{shown}: what it said could not be read: {error}"),
            Err(RecvTimeoutError::Timeout) => {}
            // Both streams are closed: all that it said is here.
            Err(RecvTimeoutError::Disconnected) => match child.try_wait().unwrap() {
                Some(status) => return Said { stdout, stderr, end: end(status) },
                None => thread::sleep(TICK),
            },
        }
    }
}

/// How often `drive` looks at the clock while nothing is said.
const TICK: Duration = Duration::from_millis(1);

impl Stop {
    fn is_due(&self, started: Instant, stdout: &[u8], stderr: &[u8]) -> bool {
        let holds =
            |said: &[u8], text: &str| said.windows(text.len()).any(|part| part == text.as_bytes());
        match self {
            Stop::Never => false,
            Stop::After(time) => started.elapsed() >= *time,
            Stop::AtLine(text) => holds(stdout, text) || holds(stderr, text),
        }
    }
}

/// What the threads that read the two streams pass on.
enum Heard {
    Out(Vec<u8>),
    Err(Vec<u8>),
    Lost(io::Error),
}

/// Reads one stream of the command on a thread of its own and passes on what comes. When
/// both streams have closed, nobody is left to speak: by that `drive` knows that all is said.
fn listen(
    mut stream: impl Read + Send + 'static,
    part: fn(Vec<u8>) -> Heard,
    speaker: Sender<Heard>,
) {
    thread::spawn(move || {
        let mut bytes = [0; 4096];
        loop {
            let heard = match stream.read(&mut bytes) {
                Ok(0) => return,
                Ok(count) => part(bytes[..count].to_vec()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => Heard::Lost(error),
            };
            // Nobody listens any more when `drive` has given up at the limit.
            if speaker.send(heard).is_err() {
                return;
            }
        }
    });
}

/// Two runs of the same tests at the same time in one work tree would take each other's
/// worlds away, since a world is called after its test. The second run waits here until the
/// first has ended: the lock is held as long as the run lives.
fn one_run_at_a_time(tests: &Path) {
    static RUN: OnceLock<File> = OnceLock::new();
    RUN.get_or_init(|| {
        fs::create_dir_all(tests).unwrap();
        let lock = File::create(tests.join("lock")).unwrap();
        if lock.try_lock().is_err() {
            let waiting = "another run of these tests is at work in this work tree: waiting";
            drop(writeln!(io::stderr(), "{waiting}"));
            lock.lock().unwrap();
        }
        lock
    });
}

fn end(status: ExitStatus) -> End {
    match (status.code(), status.signal()) {
        (Some(code), _) => End::Exit(code),
        (None, Some(signal)) => End::Signal(signal),
        (None, None) => panic!("{status}: neither an exit code nor a signal"),
    }
}

fn list(folder: &Path, shown: &str, lines: &mut Vec<String>) {
    let entries =
        fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    for entry in entries {
        let entry = entry.unwrap();
        // A name that is no text is shown in quotes, with its odd bytes spelled out.
        let name = entry.file_name().into_string().unwrap_or_else(|odd| format!("{odd:?}"));
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            lines.push(format!("{shown}{name}/\n"));
            list(&entry.path(), &format!("{shown}{name}/"), lines);
        } else if kind.is_symlink() {
            let points_to = fs::read_link(entry.path()).unwrap();
            lines.push(format!("{shown}{name} -> {}\n", points_to.display()));
        } else {
            lines.push(format!("{shown}{name}\n"));
        }
    }
}

/// Moves a file or a folder, and never onto something that is there.
fn move_to(from: &Path, to: &Path) {
    assert!(to.symlink_metadata().is_err(), "{}: something is there already", to.display());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(from, to).unwrap_or_else(|error| panic!("{}: {error}", from.display()));
}

/// The evid that this build made; or one that does not understand a word, and else is the same.
fn program(made: &Path, without: &str) -> PathBuf {
    if without.is_empty() {
        return PathBuf::from(EVID);
    }
    let program = made.join("bin/evid");
    let refuse = "echo \"$word is not understood\" >&2; exit 2";
    let look = format!("case \"$word\" in --) break;; {without}|{without}=*) {refuse};; esac");
    let script = format!("#!/bin/sh\nfor word; do {look}; done\nexec '{EVID}' \"$@\"\n");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, Permissions::from_mode(0o700)).unwrap();
    program
}

/// Removes the folder of a world with all that is in it, also what a test has locked with
/// permissions.
pub fn remove(made: &Path) {
    if made.symlink_metadata().is_ok() {
        unlock(made);
        fs::remove_dir_all(made).unwrap_or_else(|error| panic!("{}: {error}", made.display()));
    }
}

/// Lets the owner into every folder below this one. Links are not followed.
fn unlock(folder: &Path) {
    fs::set_permissions(folder, Permissions::from_mode(0o700)).unwrap();
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            unlock(&entry.path());
        }
    }
}
