//! Two dozen writers, each a process of its own, that try for one name in the same instant.
//! One is given it. All the others learn that it is taken, and still have their own bytes.
//! And as many that add lines to one file at once: every line lands whole.

use std::fs::{self, File};
use std::path::Path;
use std::thread;
use std::time::Duration;

use evid::bytes::is_temporary;

use super::writer::{self, Task, Writer};
use super::{Scratch, alone, is_whole, lines_in, names_in};

pub const WRITERS: u64 = 24;

/// Starts the writers, lets them all go at once, and returns what each of them said.
fn race(task: Task, folder: &Path, barrier: &Path) -> Vec<(u64, String)> {
    let _alone = alone();
    let held = File::create(barrier).unwrap();
    held.lock().unwrap();
    let start = |number| writer::start(task, folder, number, Some(barrier));
    let mut writers: Vec<Writer> = (0..WRITERS).map(start).collect();
    for writer in &mut writers {
        assert_eq!(writer.next_word(), "ready", "writer {}", writer.number);
    }
    // A writer says that it is ready a moment before it asks for the lock: give it that.
    thread::sleep(Duration::from_millis(20));
    held.unlock().unwrap();
    writers.into_iter().map(|writer| (writer.number, writer.end())).collect()
}

/// The one writer that was given the name. Fails unless it is one, and all others were told
/// that the name is taken.
fn winner(said: &[(u64, String)]) -> u64 {
    let told = |word: &str| {
        let told = said.iter().filter(|(_, said)| said == word).map(|(number, _)| *number);
        told.collect::<Vec<u64>>()
    };
    let (new, taken) = (told("new\n"), told("taken\n"));
    let [winner] = new.as_slice() else { panic!("the name was given to {new:?}: {said:?}") };
    assert_eq!(taken.len() as u64, WRITERS - 1, "{said:?}");
    *winner
}

/// The writer whose bytes a file begins with.
fn writer_of(path: &Path) -> u64 {
    let bytes = fs::read(path).unwrap();
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}

/// One race for the name `final` in a folder that is empty.
pub fn race_for_a_file(folder: &Path, barrier: &Path) {
    let winner = winner(&race(Task::RaceForFile, folder, barrier));
    is_whole(&folder.join("final"), winner);
    // Of those that lost, the odd ones discarded their bytes. The even ones kept them, and
    // they are whole under their temporary names.
    let mut kept = Vec::new();
    for name in names_in(folder).iter().filter(|name| is_temporary(name)) {
        let number = writer_of(&folder.join(name));
        is_whole(&folder.join(name), number);
        kept.push(number);
    }
    kept.sort();
    let expected: Vec<u64> = (0..WRITERS).filter(|lost| lost % 2 == 0 && *lost != winner).collect();
    assert_eq!(kept, expected);
    assert_eq!(names_in(folder).len(), expected.len() + 1, "{:?}", names_in(folder));
}

/// One race for the end of the file `notes` in a folder that is empty: every writer adds its
/// lines, and all of them are there, whole, each writer's in its order, and nothing else.
pub fn race_for_the_end(folder: &Path, barrier: &Path) {
    race_of_lines(Task::RaceForTheEnd, folder, barrier);
}

fn race_of_lines(task: Task, folder: &Path, barrier: &Path) {
    let said = race(task, folder, barrier);
    assert!(said.iter().all(|(_, said)| said == "done\n"), "{said:?}");
    let lines = lines_in(&folder.join("notes"), writer::SHORT_LINE);
    assert_eq!((lines.torn, lines.empty), (0, 0), "torn and empty lines");
    for number in 0..WRITERS {
        let own = lines.whole.iter().filter(|(whose, _)| *whose == number);
        let own: Vec<u64> = own.map(|(_, at)| *at).collect();
        assert_eq!(own, (0..writer::LINES).collect::<Vec<_>>(), "writer {number}");
    }
    assert_eq!(lines.whole.len() as u64, WRITERS * writer::LINES);
    assert_eq!(names_in(folder), ["notes"]);
}

/// So many races, each in a folder of its own.
fn races(name: &str, rounds: usize, one: fn(&Path, &Path)) {
    let scratch = Scratch::new(name);
    for round in 0..rounds {
        let folder = scratch.path().join(format!("round-{round}"));
        fs::create_dir(&folder).unwrap();
        one(&folder, &scratch.path().join("barrier"));
    }
}

/// The test itself: it has to catch writers that replace one another, or it guards nothing.
/// Costs a quarter of a second.
#[test]
#[should_panic(expected = "the name was given to [0, 1, 2, 3,")]
fn writers_that_move_over_whatever_is_there_are_caught_by_the_race() {
    let scratch = Scratch::new("race-careless");
    winner(&race(Task::RaceCareless, scratch.path(), &scratch.path().join("barrier")));
}

/// Costs about half a second.
#[test]
fn of_24_writers_that_race_for_one_name_one_is_given_it_and_23_find_it_taken() {
    races("race-files", 3, race_for_a_file);
}

/// The test of the lines has to catch writers that mix them. Costs about a second.
#[test]
#[should_panic(expected = "has a")]
fn writers_that_add_a_line_in_two_writes_are_caught_by_the_race() {
    let scratch = Scratch::new("race-careless-lines");
    race_of_lines(Task::CarelessLines, scratch.path(), &scratch.path().join("barrier"));
}

#[test]
#[ignore = "long: 960 lines, each flushed on its own, about 13 seconds"]
fn of_24_writers_that_add_40_lines_each_at_once_every_line_lands_whole() {
    races("race-lines", 1, race_for_the_end);
}

#[test]
#[ignore = "long: 40 races of 24 writers, about 6 seconds"]
fn of_24_writers_that_race_for_one_name_one_is_given_it_40_times_over() {
    races("race-files-long", 40, race_for_a_file);
}
