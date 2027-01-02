//! evid keeps what reaches an agent from outside exactly as it came, so that it can be found
//! again, cited in one line and checked later. docs/design.md says how it answers, and
//! docs/format.md what lies on the disk.
//!
//! This library is the inside of the program `evid`. It is no interface for other programs
//! and promises them nothing.

mod add;
pub mod answer;
pub mod args;
pub mod bytes;
mod cat;
mod check;
pub mod cite;
mod cited;
mod command;
pub mod day;
pub mod inner;
mod intake;
mod listed;
mod ls;
pub mod name;
pub mod note;
pub mod notes;
mod print;
mod room;
pub mod scope;
mod search;
pub mod shelf;
pub mod store;
pub mod story;
pub mod surface;
mod tell;
pub mod text;
pub mod view;
pub mod what;
pub mod words;
mod wrong;

use std::ffi::OsString;
use std::fs::File;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::{iter, thread};

use answer::Answer;
use print::Form;
use surface::Surface;

/// The exact build: the version, and the commit it was made from. A build that was not told its
/// commit says the hash of the program itself: so no two that differ call themselves the same.
pub fn build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        let own = || {
            let program = std::env::current_exe().and_then(File::open);
            let hash = program.and_then(|mut file| bytes::hash_stream(&mut file));
            let hash = hash.map_or("unknown".to_owned(), |(hash, _)| hash.short().to_string());
            concat!(env!("CARGO_PKG_VERSION"), "+own.").to_owned() + &hash
        };
        option_env!("EVID_BUILD").map_or_else(own, str::to_owned)
    })
}

/// What a user reads. Compiled in, so that it needs no file at run time.
const HELP: &str = include_str!("../docs/help.txt");

/// How the program ends. Scripts read these numbers: a number never changes its meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Exit {
    Yes = 0,
    /// Nothing was found, or something does not hold.
    No = 1,
    /// The command line was not understood, and nothing was done.
    NotUnderstood = 2,
    /// Some of it could not be looked at, or could not be stored; or the command that was run
    /// failed, and what it printed may be no answer.
    CouldNot = 3,
}

impl Exit {
    /// The word that an answer begins with.
    pub fn word(self) -> &'static str {
        match self {
            Exit::Yes => "yes",
            Exit::No => "no",
            Exit::NotUnderstood => "not understood",
            Exit::CouldNot => "could not look",
        }
    }
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> ExitCode {
        ExitCode::from(exit as u8)
    }
}

/// Runs a command line as the system hands it over: the first word is the program's own name.
pub fn run(words: impl IntoIterator<Item = OsString>) -> ExitCode {
    run_on(&surface::SURFACE, words.into_iter().skip(1).collect()).into()
}

fn run_on(surface: &Surface, words: Vec<OsString>) -> Exit {
    let is_json = words.iter().take_while(|word| *word != "--").any(|word| *word == "--json");
    let form = if is_json { Form::Json } else { Form::Text };
    let asked = match args::parse(surface, words) {
        Ok(asked) => asked,
        Err(line) => return print::answer(Answer::refused(line), form),
    };
    if asked.has(&surface::HELP) {
        print::words(HELP)
    } else if asked.has(&surface::VERSION) {
        print::words(&format!("evid {}\n", build()))
    } else if let Some(command) = asked.command {
        print::answer((command.run)(&asked), form)
    } else {
        print::answer(Answer::refused("nothing was asked: write evid --help"), form)
    }
}

/// Does the same work for each of many things, on all processors at once, and gives what came
/// of it in their order. A few begin at the end: the system opens one file after another, however
/// many ask, so where the biggest come first, it opens the small ones while these are read.
fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let [taken, front, back] = [(); 3].map(|()| AtomicUsize::new(0));
    let done = Mutex::new(Vec::new());
    let workers = thread::available_parallelism().map_or(1, usize::from).min(all.len());
    let next = |count: &AtomicUsize| count.fetch_add(1, Ordering::Relaxed);
    let one = |is_back: bool| {
        if next(&taken) >= all.len() {
            return None;
        }
        let number = if is_back { all.len() - 1 - next(&back) } else { next(&front) };
        all.get(number).map(|one| (number, work(one)))
    };
    let run = |is_back: bool| {
        let some: Vec<(usize, R)> = iter::from_fn(|| one(is_back)).collect();
        done.lock().unwrap_or_else(|stopped| stopped.into_inner()).extend(some);
    };
    let run = &run;
    thread::scope(|scope| {
        (0..workers).for_each(|worker| drop(scope.spawn(move || run(worker % 4 == 0))));
    });
    let mut done = done.into_inner().unwrap_or_else(|stopped| stopped.into_inner());
    done.sort_by_key(|(number, _)| *number);
    done.into_iter().map(|(_, result)| result).collect()
}
