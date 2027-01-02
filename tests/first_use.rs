//! Questions about first use: what a reader of the instructions types, and what the program
//! answers to a slip, a doubt or its own advice.
#![cfg(test)]

mod common;

use common::{End, Said, World, run, run_with_stdin};
use serde_json::Value;
use std::fs;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/memo.txt", b"the fee is 40 USD\n");
    world
}

fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

fn all(said: &Said) -> String {
    format!("{}{}", said.out(), said.err())
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

/// The command that a message ends with, from the word it starts with to the end of its line.
fn advised(said: &Said, starts: &str) -> String {
    let text = all(said);
    let line = text.lines().find_map(|line| line.find(starts).and_then(|at| line.get(at..)));
    line.unwrap_or_else(|| panic!("no {starts:?} in {said:?}")).to_owned()
}

// A request the installed program does not know is answered with the program's own version and a
// statement that the instructions read may be newer than the program.
#[test]
fn e198_an_unknown_request_of_any_kind_is_answered_with_the_version_and_does_nothing() {
    let world = world();
    let version = evid(&world, &["--version"]);
    let build = version.out().split_whitespace().last().unwrap().to_owned();
    let before = world.listing("");
    let unknown: [&[&str]; 5] = [
        &["gather", "memo.txt"],
        &["add", "memo.txt", "--tag", "x"],
        &["add", "--sync", "memo.txt"],
        &["search", "fee", "--limit=5"],
        &["ls", "--sort"],
    ];

    for words in unknown {
        let said = evid(&world, words);

        assert_eq!(said.end, End::Exit(2), "{words:?}: {said:?}");
        assert!(all(&said).contains(&build), "{words:?}: {said:?}");
    }
    assert_eq!(world.listing(""), before);
}

// a look that ended in an error can never be cited as an answer of 'nothing'.
#[test]
fn e199_the_citation_of_a_failed_command_carries_the_failure_and_is_no_look() {
    let world = world();
    let said = evid(&world, &["add", "--in", "bank", "--", "grep", "fee", "no-such-file"]);
    assert_eq!(said.end, End::Exit(3), "{said:?}");
    let cite = said.out().lines().next().unwrap().to_owned();

    let told = things(&evid(&world, &["ls", &cite, "--json"]));
    let watched = evid(&world, &["check", "--in", "bank", "--every", "31d"]);

    assert!(cite.contains("EXIT2"), "{cite}");
    assert!(told.iter().any(|t| t["exit"] == 2), "{told:?}");
    assert_eq!(watched.end, End::Exit(1), "{watched:?}");
}

// a look that ended in an error can never be cited as an answer of 'nothing'.
#[test]
fn e199_a_search_that_failed_is_not_stored_as_nothing_by_the_line_in_the_help() {
    let world = world();
    let help = evid(&world, &["--help"]);
    let recipe = "evid search WORDS | evid add - --name none.txt";
    assert!(help.out().contains(recipe), "{help:?}");

    let line = recipe.replace("WORDS", "fee --sinse 2031-05-03");
    let said = run(world.sh("work", &line));

    assert_ne!(said.end, End::Exit(0), "{said:?}");
}

// Every message the program can print states the outcome and the one thing to do in its first
// line
#[test]
fn e202_the_first_line_of_a_search_and_of_a_check_is_the_answer() {
    let world = world();
    assert_eq!(evid(&world, &["add", "memo.txt"]).end, End::Exit(0));
    let asked: [(&[&str], &str); 4] = [
        (&["search", "fee"], "yes"),
        (&["search", "zebrafinch"], "no"),
        (&["search", "fee", "--in", "nowhere"], "could not look"),
        (&["check"], "yes"),
    ];

    for (words, outcome) in asked {
        let said = evid(&world, words);

        let first = said.out().lines().next().unwrap_or_default();
        assert!(first.starts_with(outcome), "{words:?}: {said:?}");
    }
}

// and a remark that applies to several places in one run is printed once.
#[test]
fn e202_a_doubt_that_holds_of_five_files_is_said_once() {
    let world = world();
    for n in 0..5 {
        world.write(&format!("work/five/{n}.txt"), b"");
    }

    let said = evid(&world, &["add", "five", "--in", "T-1"]);

    let listed = things(&evid(&world, &["ls", "T-1", "--json"]));
    assert_eq!(listed.len(), 5);
    let doubt = listed[0]["doubts"][0].as_str().unwrap();
    assert_eq!(said.err().matches(doubt).count(), 1, "{said:?}");
}

// and a remark that applies to several places in one run is printed once.
#[test]
fn e202_the_other_looks_at_one_address_are_remarked_on_once_for_five_files() {
    let world = world();
    let before = ["add", "-", "--in", "T-1", "--from", "https://example.org/list"];
    run_with_stdin(world.evid("work", before), b"the page before\n");
    for n in 0..5 {
        world.write(&format!("work/five/{n}.html"), format!("page {n}\n").as_bytes());
    }
    let from = "https://example.org/list";

    let said = evid(&world, &["add", "five", "--in", "T-1", "--from", from]);

    let remarks = said.err().lines().filter(|line| line.contains(from)).count();
    assert_eq!(remarks, 1, "{said:?}");
}

/// The lines of the help that answer a question with a command: what stands behind the `?`.
fn examples(help: &str) -> Vec<String> {
    help.lines()
        .filter_map(|line| line.split_once("? "))
        .map(|(_, rest)| rest.trim_start().split("    ").next().unwrap_or_default().trim_end())
        .filter(|command| command.contains("evid "))
        .map(str::to_owned)
        .collect()
}

// There is one instruction text, every example in it runs as written against the version it
// ships with
#[test]
fn e203_every_example_of_the_help_runs_with_only_its_capitals_filled_in() {
    let help = evid(&world(), &["--help"]).out().to_owned();
    let examples = examples(&help);
    assert!(examples.len() >= 5, "{examples:?}");

    for example in examples {
        let world = world();
        assert_eq!(evid(&world, &["add", "memo.txt"]).end, End::Exit(0));
        let line = example
            .replace("WHAT", "memo.txt")
            .replace("WHY", "a typo")
            .replace("WORDS", "zebrafinch")
            .replace("FILE", "memo.txt");

        let said = run_with_stdin(world.sh("work", &line), b"");

        let stores = line.contains("evid add");
        let fine = if stores { [0, 0, 0] } else { [0, 1, 3] };
        assert!(fine.map(End::Exit).contains(&said.end), "{line}: {said:?}");
    }
}

// and a reader with only that text stores, cites and checks one thing correctly at the first try.
#[test]
fn e203_one_thing_is_stored_cited_and_checked_as_the_help_shows_it() {
    let world = world();
    let help = evid(&world, &["--help"]);
    for part in ["evid add THING", "--in PLACE", "--quote \"WORDS\"", "evid check TEXT"] {
        assert!(help.out().contains(part), "{part}: {help:?}");
    }

    let stored = evid(&world, &["add", "memo.txt", "--in", "T-12", "--quote", "fee is 40"]);
    world.write("work/note.md", stored.out().as_bytes());
    let checked = evid(&world, &["check", "note.md", "--json"]);

    assert_eq!((stored.end, checked.end), (End::Exit(0), End::Exit(0)), "{checked:?}");
    assert_eq!(things(&checked)[0]["words"], "there", "{checked:?}");
}

/// The commands of the two minutes at the top of README.md, one after the other in one project.
#[test]
fn the_two_minutes_of_the_readme_run_as_they_stand() {
    let world = World::empty();
    world.write("work/fee-table.html", b"<p>The annual fee is waived in year one</p>\n");
    world.write("work/bin/sqlite3", b"#!/bin/sh\necho 7\n");
    assert_eq!(run(world.sh("work", "chmod +x bin/sqlite3")).end, End::Exit(0));
    let readme = include_str!("../README.md");
    let two_minutes = readme.split("## ").find(|part| part.starts_with("Two minutes")).unwrap();
    let blocks = two_minutes.split("```sh\n").skip(1).filter_map(|block| block.split("```").next());
    let lines = blocks.flat_map(str::lines).map(|line| line.split("  #").next().unwrap().trim());

    let mut ends = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        let said = run(world.sh("work", &format!("PATH=$PWD/bin:$PATH; {line}")));
        if line.contains("--quote") {
            let shown = said.out().replace(said.out().split('.').nth(2).unwrap(), &"0".repeat(16));
            assert!(two_minutes.contains(shown.trim()), "{shown}");
            world.write("work/report.md", said.out().as_bytes());
        }
        ends.push((line.to_owned(), said.end));
    }

    assert_eq!(ends.len(), 7, "{ends:?}");
    let (last, others) = ends.split_last().unwrap();
    assert!(others.iter().all(|(_, end)| *end == End::Exit(0)), "{ends:?}");
    // Nobody ever looked into `bank`.
    assert_eq!(last.1, End::Exit(1), "{last:?}");
}

/// A project whose folder has blanks, quotes and wildcard characters in its name.
const ODD: &str = "work/my [files] * 'q\"";

fn odd_project() -> World {
    let world = World::empty();
    world.folder(&format!("{ODD}/.git"));
    world.folder("work/other");
    world.write(&format!("{ODD}/memo.txt"), b"memo\n");
    world
}

// Every line the tool prints for copying, carried out literally in the state it was printed for,
// from any folder and in folders whose names hold spaces, quotes or wildcard characters, does
// what it says, changes nothing outside the thing it speaks of
#[test]
fn e205_the_line_for_a_store_of_its_own_and_the_line_that_takes_a_mistake_back_both_work() {
    let world = odd_project();
    let homeless = run(world.evid(ODD, ["add", "memo.txt"]));
    let make = advised(&homeless, "mkdir ");

    assert_eq!(run(world.sh("work/other", &make)).end, End::Exit(0), "{make}");
    let stored = run(world.evid(ODD, ["add", "memo.txt", "--in", "T-1"]));
    let cite = stored.out().trim().to_owned();
    assert!(world.path(&format!("{ODD}/{cite}")).is_file(), "{stored:?}");

    let wrong = run(world.evid(ODD, ["add", &cite, "--wrong", "a slip"]));
    let back = advised(&wrong, "evid add ");
    let taken = run(world.sh("work/other", &back));

    assert_eq!(taken.end, End::Exit(0), "{back}: {taken:?}");
    let told = things(&run(world.evid(ODD, ["ls", "T-1", "--json"])));
    assert_eq!((told.len(), told[0]["wrong"].is_null()), (1, true), "{told:?}");
    assert_eq!(world.listing("work/other"), "");
}

// never moves or deletes a stored original or the only copy of anything
#[test]
fn e205_the_line_that_stores_a_cut_piece_keeps_its_bytes_and_every_original() {
    let world = odd_project();
    world.folder(&format!("{ODD}/.evid"));
    let cite = run(world.evid(ODD, ["add", "memo.txt", "--in", "T-1"]));
    let original = format!("{ODD}/{}", cite.out().trim());
    world.write(&format!("{ODD}/.evid/T-1/.~evid-0123456789abcdef"), b"half of it\n");
    let checked = run(world.evid(ODD, ["check", "--in", "T-1"]));
    let store = advised(&checked, "evid add ");

    let said = run(world.sh("work/other", &store));

    assert_eq!(said.end, End::Exit(0), "{store}: {said:?}");
    assert_eq!(fs::read(world.path(&original)).unwrap(), b"memo\n");
    let kept = run(world.evid(ODD, ["search", "half"]));
    assert_eq!(kept.end, End::Exit(0), "{kept:?}");
    assert_eq!(world.listing("work/other"), "");
}

/// Outside a store evid cuts nothing short: a file that is called like a piece of its own is
/// somebody's, and stays, also if the way to it leads through a store.
#[test]
fn a_file_of_ones_own_that_is_called_like_a_cut_piece_stays() {
    let world = world();
    world.write("work/.~evid-mine", b"mine\n");
    world.write("work/box/.~evid-0123456789abcdef", b"also mine\n");
    world.folder("work/.evid/T-0");
    run(world.sh("work", "ln -s ../box .evid/box"));
    let named = ".~evid-0123456789abcdef";
    let (up, link) = (format!(".evid/T-0/../../box/{named}"), format!(".evid/box/{named}"));
    for given in [".~evid-mine", "box", &up, &link] {
        let said = run(world.evid("work", ["add", given, "--in", "T-1"]));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    assert_eq!(fs::read(world.path("work/.~evid-mine")).unwrap(), b"mine\n");
    assert_eq!(fs::read(world.path("work/box/.~evid-0123456789abcdef")).unwrap(), b"also mine\n");
}

// A value given twice, an unknown or empty option, or bytes that are not valid text on the
// command line make the run refuse or say so
#[test]
fn e206_each_slip_is_refused_and_leaves_the_store_as_it_was() {
    let world = world();
    let before = world.listing("work");
    let slips: [&str; 8] = [
        "add memo.txt --when 2031-05-01 --when 2031-05-02",
        "add memo.txt --in a --in=b",
        "add memo.txt --from ''",
        "add memo.txt --in=",
        "add memo.txt --from --dry-run",
        "add memo.txt --in a --every 1d",
        "add memo.txt --from \"$(printf '\\377')\"",
        "add memo.txt \"$(printf '\\377')\"",
    ];

    for slip in slips {
        let said = run(world.sh("work", &format!("evid {slip}")));

        assert_eq!(said.end, End::Exit(2), "{slip}: {said:?}");
        assert!(!said.err().is_empty() || !said.out().is_empty(), "{slip}");
    }
    assert_eq!(world.listing("work"), before);
    assert_eq!(evid(&world, &["add", "memo.txt"]).end, End::Exit(0));
}

// and nothing given is dropped while success is reported.
#[test]
fn e206_nothing_given_beside_a_mistake_or_a_second_stream_is_dropped_with_success() {
    let given: [&[&str]; 5] = [
        &["add", "memo.txt", "--wrong", "why", "--from", "ana"],
        &["add", "memo.txt", "--wrong", "why", "--when", "2031-05-01"],
        &["add", "memo.txt", "--wrong", "why", "--quote", "fee"],
        &["add", "memo.txt", "--wrong", "why", "--name", "other.txt"],
        &["add", "-", "-", "--in", "T-1"],
    ];
    for words in given {
        let world = world();
        assert_eq!(evid(&world, &["add", "memo.txt"]).end, End::Exit(0));

        let said = run_with_stdin(world.evid("work", words), b"q\n");

        assert_ne!(said.end, End::Exit(0), "{words:?}: {said:?}");
    }
}

// an unknown or empty option, or bytes that are not valid text on the command line make the run
// refuse or say so, and nothing given is dropped while success is reported.
#[test]
fn e206_an_empty_word_is_not_taken_as_if_nothing_had_been_given() {
    let world = world();
    assert_eq!(evid(&world, &["add", "memo.txt"]).end, End::Exit(0));

    for words in [["ls", ""].as_slice(), &["search", "", "fee"]] {
        let said = evid(&world, words);

        assert_eq!(said.end, End::Exit(2), "{words:?}: {said:?}");
    }
}

// Whenever the program asks a person to write something by hand, the same message shows the exact
// text to write, complete and ready to copy.
#[test]
fn e207_the_place_and_the_names_that_it_says_to_write_work_as_written() {
    let world = world();
    let refused = evid(&world, &["add", "memo.txt", "--in", "tax 2031"]);
    assert_eq!(refused.end, End::Exit(2), "{refused:?}");
    let option = advised(&refused, "--in ");

    let stored = run(world.sh("work", &format!("evid add memo.txt {option}")));
    let second = evid(&world, &["add", "memo.txt", "--in", "T-2"]);
    let which = evid(&world, &["cat", "memo.txt"]);

    assert_eq!((stored.end, which.end), (End::Exit(0), End::Exit(2)), "{which:?}");
    for cite in [stored.out().trim(), second.out().trim()] {
        assert!(all(&which).contains(cite), "{which:?}");
        assert_eq!(evid(&world, &["cat", cite]).stdout, b"the fee is 40 USD\n");
    }
}

// the same message shows the exact text to write, complete and ready to copy.
#[test]
fn e207_the_option_that_names_the_main_store_holds_the_place_that_was_asked_for() {
    let world = World::empty();
    world.folder("work/main/.git/worktrees/side");
    world.folder("work/main/.evid");
    let gitdir = world.path("work/main/.git/worktrees/side");
    world.write("work/side/.git", format!("gitdir: {}\n", gitdir.display()).as_bytes());
    world.write("work/side/memo.txt", b"memo\n");

    let said = run(world.evid("work/side", ["add", "memo.txt", "--in", "T-12"]));

    let option = advised(&said, "--in ");
    assert!(option.contains("main/.evid"), "{option}");
    assert!(option.trim_end_matches('\'').ends_with("/T-12"), "{option}");
}
