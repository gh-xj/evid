//! Writers that are killed (SIGKILL) at moments counted out over the whole of a write. After
//! that, every final name holds the whole of what its writer wrote, and every other name is
//! a temporary one. And writers that add lines at the end of a file, killed the same way:
//! only whole lines are left, but for at most one torn piece for each kill.
//!
//! A kill is not a power cut: what a killed process wrote, the system still has. What a
//! power cut leaves is tried on the disk in memory, in src/bytes/write.rs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, thread};

use evid::bytes::{append_all, is_temporary};

use super::writer::{self, Task};
use super::{SIZE, Scratch, alone, content, is_whole, line, lines_in, names_in};

/// How many writers are at work in one folder at a time.
const AT_A_TIME: u64 = 4;

/// What stands in a folder after writers were killed in it.
#[derive(Debug, Default)]
pub struct Found {
    /// The writers whose file stands under its final name, whole.
    pub named: BTreeSet<u64>,
    /// Temporary files that are the beginning of what their writer wrote.
    pub half: usize,
    /// Temporary files that are all of it, and only lack their name.
    pub unnamed: usize,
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

/// Looks at everything in a folder where writers were at work. It fails unless every final
/// name holds the whole of what its writer wrote, and every other name is a temporary one.
pub fn found_in(folder: &Path) -> Found {
    let mut found = Found::default();
    for name in names_in(folder) {
        let path = folder.join(&name);
        if is_temporary(&name) {
            look_at_half(&path, &mut found);
        } else if let Some(number) = numbered(&name, "final-") {
            is_whole(&path, number);
            found.named.insert(number);
        } else {
            panic!("{path:?} is neither a final name nor a temporary one");
        }
    }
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
    /// So long after it began to write its file.
    Writing(Duration),
}

/// Starts a writer that takes so many times as long, and kills it at a moment. `true`: it had
/// said that it was done.
fn killed_at(task: Task, folder: &Path, number: u64, moment: Moment, pace: u32) -> bool {
    let mut writer = writer::start_slower(task, folder, number, None, pace);
    assert_eq!(writer.next_word(), "go", "writer {number}");
    let delay = match moment {
        Moment::Started(delay) => delay,
        Moment::Writing(delay) => {
            assert_eq!(writer.next_word(), "writing", "writer {number}");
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
    let first = AT_A_TIME * 2;
    let done = thread::scope(|scope| {
        let workers: Vec<_> = (0..AT_A_TIME)
            .map(|worker| {
                scope.spawn(move || {
                    let mine = (worker..kills).step_by(AT_A_TIME as usize);
                    let done = mine.filter(|kill| {
                        let part = (*kill as f64 + 0.5) / kills as f64;
                        let moment = if kill % 2 == 0 {
                            Moment::Writing(writer::WRITING.mul_f64(1.25 * part))
                        } else {
                            Moment::Started(span.mul_f64(part))
                        };
                        killed_at(task, folder, first + kill, moment, 1)
                    });
                    done.map(|kill| first + kill).collect::<Vec<u64>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect::<BTreeSet<u64>>()
    });
    // On a busy computer all of them may have been too slow: then some are given more time.
    let (mut done, mut span, mut number) = (done, span, first + kills);
    while done.is_empty() && number < first + kills + 10 {
        span *= 2;
        if killed_at(task, folder, number, Moment::Started(span), 1) {
            done.insert(number);
        }
        number += 1;
    }
    // Or each had written all of its file before the kill came: then some write more slowly.
    let mut pace = 1;
    while found_in(folder).half == 0 && pace < 1000 {
        pace *= 3;
        let middle = Moment::Writing(writer::WRITING * pace / 2);
        if killed_at(task, folder, number, middle, pace) {
            done.insert(number);
        }
        number += 1;
    }
    let found = found_in(folder);
    let lost: Vec<&u64> = done.difference(&found.named).collect();
    assert!(lost.is_empty(), "writers {lost:?} said done, and their names are not there");
    // The test proves nothing unless kills fell into the middle of a write, and some so
    // late that the name was given, and not all of them after the end.
    let named = found.named.len() - first as usize;
    let report = format!(
        "{kills} kills over {span:?}: {} done, {named} named in all, {} half files, {} whole \
         without a name",
        done.len(),
        found.half,
        found.unnamed
    );
    assert!(found.half > 0 && named > 0 && (done.len() as u64) < number - first, "{report}");
    println!("{task:?}: {report}");
    found
}

/// The test itself: it has to catch a writer that does it wrong, or it guards nothing.
/// Costs a quarter of a second.
#[test]
#[should_panic(expected = "it holds something else now")]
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

/// Within so long after it began a writer of lines is killed: some lines are added by then.
const LINES_FOR: Duration = Duration::from_millis(40);

/// Kills so many writers that add lines, four at a time, each four at a file of their own, one
/// writer after the other. After all that, the file holds whole lines, at most one torn
/// piece for each kill, every line that a writer said it had added, and a line added now
/// stands on a line of its own.
pub fn kill_writers_of_lines(folder: &Path, kills: u64) {
    let _alone = alone();
    thread::scope(|scope| {
        for worker in 0..AT_A_TIME {
            scope.spawn(move || {
                let folder = folder.join(format!("lines-{worker}"));
                fs::create_dir(&folder).unwrap();
                let notes = folder.join("notes");
                // A torn line from before, so that there is one whatever the kills do.
                fs::write(&notes, "writer 0 li\0\0\0").unwrap();
                let mut said = Vec::new();
                for kill in (worker..kills).step_by(AT_A_TIME as usize) {
                    let mut writer = writer::start(Task::Append, &folder, kill, None);
                    assert_eq!(writer.next_word(), "go", "writer {kill}");
                    thread::sleep(LINES_FOR.mul_f64((kill as f64 + 0.5) / kills as f64));
                    // A slow disk may leave none of them the time for a line: the last one has it.
                    let is_last = kill + AT_A_TIME >= kills;
                    let first = if is_last { writer.next_word() } else { "did".to_owned() };
                    let words = writer.kill();
                    let is_did = |word: &str| word == "did";
                    assert!(is_did(&first) && words.lines().all(is_did), "writer {kill}: {words}");
                    said.push((kill, words.lines().count() as u64 + u64::from(is_last)));
                }
                let last = line(kills + worker, 0, writer::LONG_LINE);
                append_all(&folder, &[(notes.clone(), last.clone())]).unwrap();
                assert!(fs::read_to_string(&notes).unwrap().ends_with(&format!("\n{last}")));
                let lines = lines_in(&notes, writer::LONG_LINE);
                assert!(lines.torn <= said.len() + 1, "{} torn after {said:?}", lines.torn);
                assert_eq!(lines.empty, 0, "empty lines");
                for (kill, did) in &said {
                    let own = lines.whole.iter().filter(|(whose, _)| whose == kill);
                    let own: Vec<u64> = own.map(|(_, at)| *at).collect();
                    // All that it said it did, and perhaps one that it had no time to say.
                    let there = own.len() as u64;
                    assert!(there == *did || there == did + 1, "writer {kill}: {there} of {did}");
                    assert_eq!(own, (0..there).collect::<Vec<_>>(), "writer {kill}");
                }
                assert!(said.iter().any(|(_, did)| *did > 0), "no writer added a line: {said:?}");
                println!("lines-{worker}: {said:?}, {} torn", lines.torn);
            });
        }
    });
}

/// Costs about a second.
#[test]
fn writers_of_lines_killed_at_any_of_100_moments_leave_whole_lines() {
    let scratch = Scratch::new("kill-lines");
    kill_writers_of_lines(scratch.path(), 100);
}

#[test]
#[ignore = "long: 1000 kills, about 10 seconds"]
fn a_writer_of_files_killed_at_any_of_1000_moments_leaves_whole_files_and_temporary_names() {
    let scratch = Scratch::new("kill-files-long");
    kill_writers(Task::File, scratch.path(), 1000);
}

#[test]
#[ignore = "long: 600 kills, about 5 seconds"]
fn writers_of_lines_killed_at_any_of_600_moments_leave_whole_lines() {
    let scratch = Scratch::new("kill-lines-long");
    kill_writers_of_lines(scratch.path(), 600);
}
