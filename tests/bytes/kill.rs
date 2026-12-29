//! Writers that are killed (SIGKILL) at moments counted out over the whole of a write. After
//! that, every final name holds the whole of what its writer wrote, and every other name is
//! a temporary one that `leftovers` lists.
//!
//! A kill is not a power cut: what a killed process wrote, the system still has. What a
//! power cut leaves is tried on the disk in memory, in src/bytes/write.rs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, thread};

use evid::bytes::{is_temporary, leftovers};

use super::writer::{self, SECOND, Task};
use super::{SIZE, Scratch, alone, content, is_whole, names_in};

/// How many writers are at work in one folder at a time.
const AT_A_TIME: u64 = 4;

/// What stands in a folder after writers were killed in it.
#[derive(Debug, Default)]
pub struct Found {
    /// The writers whose file or folder stands under its final name, whole.
    pub named: BTreeSet<u64>,
    /// Temporary files that are the beginning of what their writer wrote.
    pub half: usize,
    /// Temporary files that are all of it, and only lack their name.
    pub unnamed: usize,
    /// Temporary folders.
    pub folders: usize,
}

/// The number that a name ends in, if it begins as said.
fn numbered(name: &OsString, begins: &str) -> Option<u64> {
    name.to_str()?.strip_prefix(begins)?.parse().ok()
}

/// The number of the writer whose bytes these begin with.
fn writer_of(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(..8)?.try_into().unwrap()))
}

/// Looks at a temporary file: it has to be the beginning of what its writer wrote.
fn look_at_half(path: &Path, found: &mut Found) {
    let bytes = fs::read(path).unwrap();
    if let Some(number) = writer_of(&bytes) {
        let whole = content(number);
        assert!(whole.starts_with(&bytes), "{path:?} is not the beginning of what was written");
    }
    if bytes.len() == SIZE {
        found.unnamed += 1;
    } else {
        found.half += 1;
    }
}

/// Looks at a temporary folder. A file in it that has its name already is whole.
fn look_into_half(folder: &Path, found: &mut Found) {
    found.folders += 1;
    for name in names_in(folder) {
        let path = folder.join(&name);
        if is_temporary(&name) {
            look_at_half(&path, found);
        } else {
            assert!(name == "a" || name == "b", "{path:?} is no name that a writer gives");
            let number = writer_of(&fs::read(&path).unwrap()).unwrap();
            is_whole(&path, number);
        }
    }
}

/// Looks at everything in a folder where writers were at work. It fails unless every final
/// name holds the whole of what its writer wrote, and every other name is a temporary one
/// that `leftovers` lists.
pub fn found_in(folder: &Path) -> Found {
    let mut found = Found::default();
    let listed: Vec<OsString> =
        leftovers(folder).unwrap().into_iter().map(|left| left.name).collect();
    for name in names_in(folder) {
        let path = folder.join(&name);
        if is_temporary(&name) {
            assert!(listed.contains(&name), "{path:?} is not among the leftovers");
            if path.is_dir() {
                look_into_half(&path, &mut found);
            } else {
                look_at_half(&path, &mut found);
            }
        } else if let Some(number) = numbered(&name, "final-") {
            is_whole(&path, number);
            found.named.insert(number);
        } else if let Some(number) = numbered(&name, "arrival-") {
            assert_eq!(names_in(&path), ["a", "b"], "{path:?}");
            is_whole(&path.join("a"), number);
            is_whole(&path.join("b"), number + SECOND);
            found.named.insert(number);
        } else {
            panic!("{path:?} is neither a final name nor a temporary one");
        }
    }
    assert!(listed.iter().all(|name| is_temporary(name)), "{listed:?}");
    found
}

/// How long a writer takes that nobody kills: the middle one of eight, four at a time.
fn undisturbed(task: Task, folder: &Path) -> Duration {
    let mut took = thread::scope(|scope| {
        let pairs: Vec<_> = (0..AT_A_TIME)
            .map(|pair| {
                scope.spawn(move || {
                    [pair * 2, pair * 2 + 1].map(|number| {
                        let mut writer = writer::start(task, folder, number, None);
                        assert_eq!(writer.next_word(), "go");
                        let started = Instant::now();
                        assert!(writer.end().ends_with("done\n"), "writer {number}");
                        started.elapsed()
                    })
                })
            })
            .collect();
        pairs.into_iter().flat_map(|pair| pair.join().unwrap()).collect::<Vec<Duration>>()
    });
    for number in 0..AT_A_TIME * 2 {
        assert!(found_in(folder).named.contains(&number), "writer {number} was not killed");
    }
    took.sort();
    took[took.len() / 2]
}

/// When a writer is killed.
#[derive(Clone, Copy)]
enum Moment {
    /// So long after it said that it starts.
    Started(Duration),
    /// So long after it began to write its file with this number, of which 0 is the first.
    Writing(u64, Duration),
}

/// Starts a writer and kills it at a moment. `true`: it had said that it was done.
fn killed_at(task: Task, folder: &Path, number: u64, moment: Moment) -> bool {
    let mut writer = writer::start(task, folder, number, None);
    assert_eq!(writer.next_word(), "go", "writer {number}");
    let delay = match moment {
        Moment::Started(delay) => delay,
        Moment::Writing(file, delay) => {
            for _ in 0..=file {
                assert_eq!(writer.next_word(), "writing", "writer {number}");
            }
            delay
        }
    };
    thread::sleep(delay);
    let said = writer.kill();
    let known = said.lines().all(|word| word == "writing" || word == "done");
    assert!(known, "writer {number} said: {said}");
    said.ends_with("done\n")
}

/// Kills so many writers in one folder, four of them at work at a time. The moments are
/// counted out, and nobody draws lots. Every other writer is killed a counted time after it
/// said that it began to write a file: so the kill falls into the writing, however slow the
/// disk is. The others are killed at moments spread evenly from their start to twice as
/// long as an undisturbed writer takes, which is past the end.
pub fn kill_writers(task: Task, folder: &Path, kills: u64) -> Found {
    let _alone = alone();
    let span = undisturbed(task, folder).mul_f64(2.0);
    let files = if task == Task::Folder { 2 } else { 1 };
    let first = AT_A_TIME * 2;
    let done = thread::scope(|scope| {
        let workers: Vec<_> = (0..AT_A_TIME)
            .map(|worker| {
                scope.spawn(move || {
                    let mine = (worker..kills).step_by(AT_A_TIME as usize);
                    let done = mine.filter(|kill| {
                        let part = (*kill as f64 + 0.5) / kills as f64;
                        let moment = if kill % 2 == 0 {
                            Moment::Writing(kill / 2 % files, writer::WRITING.mul_f64(1.25 * part))
                        } else {
                            Moment::Started(span.mul_f64(part))
                        };
                        killed_at(task, folder, first + kill, moment)
                    });
                    done.map(|kill| first + kill).collect::<Vec<u64>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect::<BTreeSet<u64>>()
    });
    let found = found_in(folder);
    let lost: Vec<&u64> = done.difference(&found.named).collect();
    assert!(lost.is_empty(), "writers {lost:?} said done, and their names are not there");
    // The test proves nothing unless kills fell into the middle of a write, and some so
    // late that the name was given, and not all of them after the end.
    let named = found.named.len() - first as usize;
    let report = format!(
        "{kills} kills over {span:?}: {} done, {named} named in all, {} half files, {} whole \
         without a name, {} temporary folders",
        done.len(),
        found.half,
        found.unnamed,
        found.folders
    );
    assert!(found.half > 0 && named > 0 && (done.len() as u64) < kills, "{report}");
    println!("{task:?}: {report}");
    found
}

/// The test itself: it has to catch a writer that does it wrong, or it guards nothing.
/// Costs a quarter of a second.
#[test]
#[should_panic(expected = "has changed: it holds")]
fn a_writer_that_writes_under_the_final_name_is_caught_by_the_kills() {
    let scratch = Scratch::new("kill-careless");
    kill_writers(Task::Careless, scratch.path(), 40);
}

/// Costs about a second.
#[test]
fn a_writer_of_files_killed_at_any_of_100_moments_leaves_whole_files_and_temporary_names() {
    let scratch = Scratch::new("kill-files");
    kill_writers(Task::File, scratch.path(), 100);
}

/// Costs about 2.5 seconds.
#[test]
fn a_writer_of_folders_killed_at_any_of_100_moments_leaves_whole_folders_and_temporary_names() {
    let scratch = Scratch::new("kill-folders");
    let found = kill_writers(Task::Folder, scratch.path(), 100);
    assert!(found.folders > 0, "no kill fell before a folder had its name: {found:?}");
}

#[test]
#[ignore = "long: 1000 kills, about 10 seconds"]
fn a_writer_of_files_killed_at_any_of_1000_moments_leaves_whole_files_and_temporary_names() {
    let scratch = Scratch::new("kill-files-long");
    kill_writers(Task::File, scratch.path(), 1000);
}

#[test]
#[ignore = "long: 600 kills, about 15 seconds"]
fn a_writer_of_folders_killed_at_any_of_600_moments_leaves_whole_folders_and_temporary_names() {
    let scratch = Scratch::new("kill-folders-long");
    let found = kill_writers(Task::Folder, scratch.path(), 600);
    assert!(found.folders > 0, "no kill fell before a folder had its name: {found:?}");
}
