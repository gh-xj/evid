//! Three tests for E-9001 and E-9002 of docs/exam.jsonl, written as every test of the exam is
//! written: docs/testing.md says how. The three questions E-9001 to E-9003 are invented, to show
//! the form while evid understands only --help and --version. They and this file go when the
//! questions of real use take their place.
#![cfg(test)]

mod common;

use common::{End, World, at_once, kill_after, run};

// Asked for help where nothing was ever set up, evid answers on standard output with exit
// code 0, says nothing on standard error and writes no file
#[test]
fn e9001_help_is_answered_where_nothing_was_set_up_and_no_file_is_written() {
    let world = World::empty();
    world.write("work/letter.txt", b"dear reader\n");
    let before = world.listing("");

    let said = run(world.evid("work", ["--help"]));

    assert_eq!((said.end, said.err()), (End::Exit(0), ""), "{said:?}");
    assert!(!said.out().is_empty(), "{said:?}");
    assert_eq!(world.listing(""), before);
}

// two dozen callers at once each get the same answer.
#[test]
fn e9001_two_dozen_callers_at_once_each_get_the_same_answer() {
    let world = World::empty();
    let alone = run(world.evid("work", ["--help"]));

    let all = at_once((0..24).map(|_| world.evid("work", ["--help"])));

    assert_eq!(all.len(), 24);
    for said in all {
        assert_eq!(said, alone);
    }
}

// Killed while it starts or answers, evid leaves no file behind, and what it had printed until
// then is the beginning of the answer it would have given.
#[test]
fn e9002_killed_while_it_starts_or_answers_it_leaves_no_file_and_no_wrong_word() {
    let world = World::empty();
    world.write("work/letter.txt", b"dear reader\n");
    let before = world.listing("");
    let alone = run(world.evid("work", ["--help"]));

    let mut landed = 0;
    for milliseconds in [0, 0, 0, 0, 1, 1, 1, 1, 2, 4] {
        let said = kill_after(world.evid("work", ["--help"]), milliseconds);

        if said.end == End::KILLED {
            landed += 1;
        } else {
            assert_eq!(said, alone, "after {milliseconds} ms");
        }
        assert!(alone.out().starts_with(said.out()), "after {milliseconds} ms: {said:?}");
        assert_eq!(
            (said.err(), world.listing("")),
            ("", before.clone()),
            "after {milliseconds} ms"
        );
    }
    // A kill that never came in time would have proved nothing.
    assert!(landed > 0, "evid had ended by itself each time: no kill landed");
}
