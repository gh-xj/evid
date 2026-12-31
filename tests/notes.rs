#![cfg(test)]
//! What befalls the notes files: one is lost, one is written twice into itself, a sync service
//! makes a second one. Nothing that evid answered before may change by that.

mod common;

use std::fs;

use common::{End, Said, World, run};
use serde_json::Value;

/// A line for the shell in `work`, in which `evid` is the program that is tested.
fn sh(world: &World, line: &str) -> Said {
    let said = run(world.sh("work", line));
    assert!(matches!(said.end, End::Exit(0 | 1)), "{line}: {said:?}");
    said
}

/// A store with three versions of a name, each a few milliseconds later than the one before.
fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    for words in ["one", "two", "three"] {
        sh(&world, &format!("echo {words} | evid add - --in T --name fee.txt"));
    }
    world
}

fn newest(world: &World) -> String {
    sh(world, "evid cat T/fee.txt").out().trim().to_owned()
}

/// The words of all versions, the newest first.
fn versions(world: &World) -> Vec<String> {
    let said = sh(world, "evid ls T/fee.txt --json").json();
    let rows = said["things"].as_array().unwrap().iter();
    let rows = rows.filter(|row| row.get("version").is_some());
    let words = |row: &Value| {
        let file = format!("work/.evid/{}", row["file"].as_str().unwrap());
        fs::read_to_string(world.path(&file)).unwrap().trim().to_owned()
    };
    rows.map(words).collect()
}

/// Each notes file of this computer that this pattern of the shell means.
const EACH: &str = "for f in .evid/T/notes.*.jsonl .evid/.notes/notes.*.jsonl; do";

#[test]
fn a_notes_file_that_is_lost_comes_back_and_the_versions_keep_their_order() {
    for lost in [".evid/T", ".evid/.notes"] {
        let world = world();
        sh(&world, &format!("rm {lost}/notes.*.jsonl"));
        assert_eq!(newest(&world), "three", "{lost} is lost");

        sh(&world, "echo four | evid add - --in T --name fee.txt");
        assert_eq!(versions(&world), ["four", "three", "two", "one"], "{lost} came back");

        // The lines that came back stand above the new one: what is left when the other file
        // gets lost too says the same.
        let other = if lost == ".evid/T" { ".evid/.notes" } else { ".evid/T" };
        sh(&world, &format!("rm {other}/notes.*.jsonl"));
        assert_eq!(versions(&world), ["four", "three", "two", "one"], "then {other}");
    }
}

#[test]
fn a_notes_file_that_comes_back_by_an_add_elsewhere_changes_no_answer() {
    let world = world();
    sh(&world, "rm .evid/T/notes.*.jsonl; echo x | evid add - --in U --name other.txt");
    assert_eq!(versions(&world), ["three", "two", "one"]);
    sh(&world, "rm .evid/.notes/notes.*.jsonl; echo y | evid add - --in U --name other.txt");
    assert_eq!(versions(&world), ["three", "two", "one"]);
    assert!(sh(&world, "evid check").out().starts_with("yes: .evid: 5 originals"));
}

/// The second copy has the notes of all places. It gets them back above the first line of a new
/// one: a line is never later than those below it, and else this one would seem as old as they.
#[test]
fn the_second_copy_comes_back_above_the_first_line_of_a_new_place() {
    for harm in ["rm", "cp /dev/null"] {
        let world = world();
        sh(&world, "sleep 1.1");
        sh(&world, &format!("{harm} .evid/.notes/notes.*.jsonl"));
        sh(&world, "echo 30 | evid add - --in U --name fee.txt");
        sh(&world, "echo 20 | evid add - --in U --name fee.txt --when 2020-05-03");
        let told = |world: &World| {
            let rows = sh(world, "evid ls U/fee.txt --json").json()["things"].clone();
            let rows = rows.as_array().unwrap().iter().filter(|row| row.get("version").is_some());
            rows.map(|row| (row["file"].clone(), row["time"].clone())).collect::<Vec<_>>()
        };
        let before = told(&world);
        assert_eq!(before.len(), 2);

        sh(&world, "rm .evid/U/notes.*.jsonl");
        assert_eq!(told(&world), before, "after {harm}");
    }
}

/// Where a killed write had not come to its bytes yet, macOS may leave zeros. They are a damaged
/// line, which is named; what stands before them stays, and what comes next has its own line.
#[test]
fn zeros_that_a_killed_write_left_in_the_notes_harm_no_other_line() {
    let world = world();
    for begun in ["", "{\\\"id\\\":\\\"bb3bbdc7732c96c6\\\",\\\"kind\\\":\\\"came\\\""] {
        let zeros = format!("printf \"%s\" \"{begun}\" >> $f; head -c 5000 /dev/zero >> $f");
        sh(&world, &format!("{EACH} {zeros}; done"));
        sh(&world, "echo four | evid add - --in T --name fee.txt");
        assert_eq!(newest(&world), "four", "behind {begun:?}");
        sh(&world, "echo three | evid add - --in T --name fee.txt");
        assert_eq!(newest(&world), "three", "behind {begun:?}");
    }
    assert_eq!(versions(&world).last().unwrap(), "one");
    let said = sh(&world, "evid check");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.err().contains("a line of the notes is damaged"), "{said:?}");
    assert_eq!(said.err().matches("jsonl:").count(), 4, "two lines, each in two files: {said:?}");
}

/// A line goes to two files. If one of them takes none, what it says is in force all the same, and
/// the answer says so.
#[test]
fn a_note_that_only_one_of_the_two_files_takes_is_not_called_unwritten() {
    let world = world();
    sh(&world, "chmod 400 .evid/T/notes.*.jsonl");
    let three = sh(&world, "evid ls T/fee.txt").out().split_whitespace().next().unwrap().to_owned();
    let three = three.trim_start_matches(".evid/").trim_end_matches(',');
    let said = sh(&world, &format!("evid add .evid/{three} --wrong typo 2>&1")).out().to_owned();
    assert!(said.contains(&format!("noted as a mistake: {three}")), "{said}");
    assert!(said.contains("only once"), "{said}");
    assert_eq!(newest(&world), "two");
    let said = sh(&world, "echo four | evid add - --in T --name fee.txt 2>&1").out().to_owned();
    assert!(said.starts_with(".evid/T/fee.") && said.contains("only once"), "{said}");
    assert_eq!(newest(&world), "four");

    sh(&world, "chmod 600 .evid/T/notes.*.jsonl; echo five | evid add - --in T --name fee.txt");
    let count = "cat .evid/T/notes.*.jsonl | grep -c -e typo -e '\"size\":5'";
    assert_eq!(sh(&world, count).out().trim(), "3", "the mistake, four and five");
}

#[test]
fn a_notes_file_that_is_written_twice_into_itself_changes_no_answer() {
    let world = world();
    // A second look at the last one, at a time that is told to the second.
    sh(&world, "sleep 1.1; date '+%F %H:%M:%S' > now");
    sh(&world, "echo three | evid add - --in T --name fee.txt --when \"$(cat now)\"");
    let looks = "evid search --when \"$(cat now)\" | head -1 | cut -d';' -f1";
    let before = sh(&world, looks).out().to_owned();
    assert!(before.starts_with("yes: 1 line"), "{before}");

    sh(&world, &format!("{EACH} cat \"$f\" > twice; cat twice >> \"$f\"; done"));
    assert_eq!(sh(&world, looks).out(), before);
    assert_eq!(versions(&world), ["three", "two", "one"]);
}

#[test]
fn what_is_lost_is_lost_also_where_a_sync_service_made_a_second_notes_file() {
    let world = world();
    sh(&world, "rm -f .evid/T/fee.*.txt");
    let said = |world: &World| sh(world, "evid check").out().to_owned();
    assert_eq!(said(&world).matches("  lost: ").count(), 3, "{}", said(&world));
    // Only the second one is left: it has the digits of this computer in its name.
    let copy = "mv \"$f\" \"${f%.jsonl} (ana's conflicted copy 2031-05-03).jsonl\"";
    sh(&world, &format!("{EACH} {copy}; done"));
    assert_eq!(said(&world).matches("  lost: ").count(), 3, "{}", said(&world));
}
