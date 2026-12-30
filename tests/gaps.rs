//! Questions about what is missing: texts without proof, silent feeds, parts that were not read.
#![cfg(test)]

mod common;

use common::{End, Said, World, run, run_with_stdin};
use serde_json::Value;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`, with the words separated by blanks.
fn evid(world: &World, line: &str) -> Said {
    run(world.evid("work", line.split(' ')))
}

/// Stores what comes on standard input; `line` is the rest of the command.
fn hand(world: &World, line: &str, bytes: &str) {
    let said =
        run_with_stdin(world.evid("work", format!("add - {line}").split(' ')), bytes.as_bytes());
    assert_eq!(said.end, End::Exit(0), "{said:?}");
}

/// A look that was tried and failed.
fn fail(world: &World, place: &str, name: &str) {
    let said = evid(world, &format!("add --in {place} --name {name} -- false"));
    assert_eq!(said.end, End::Exit(3), "{said:?}");
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

/// Thirty notes; the first eight cite a stored original.
fn thirty_notes(world: &World) -> Vec<String> {
    world.write("work/a.txt", b"a\n");
    let cite = evid(world, "add a.txt --in T-1").out().to_owned();
    for n in 0..30 {
        let text = if n < 8 { cite.as_str() } else { "claimed, not shown\n" };
        world.write(&format!("work/notes/n{n:02}.md"), text.as_bytes());
    }
    (8..30).map(|n| format!("notes/n{n:02}.md")).collect()
}

// A check over a folder of writings gives the name of every file that holds no citation of a stored
// original, not only their number.
#[test]
fn e116_json_names_each_of_the_22_files_without_a_citation() {
    let world = world();
    let bare = thirty_notes(&world);

    let said = evid(&world, "check notes --json");

    let named: Vec<String> = things(&said)
        .iter()
        .filter(|t| t["cite"].is_null())
        .filter_map(|t| t["at"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(named, bare, "{said:?}");
}

// gives the name of every file that holds no citation of a stored original
#[test]
fn e116_the_text_answer_names_all_22() {
    let world = world();
    let bare = thirty_notes(&world);

    let said = evid(&world, "check notes");

    let shown = format!("{}{}", said.out(), said.err());
    let silent: Vec<&String> = bare.iter().filter(|name| !shown.contains(name.as_str())).collect();
    assert!(silent.is_empty(), "{silent:?} {said:?}");
}

// A look that found nothing new can be stored as a look, is reported differently from no look and
// from a look that failed, its confirmation says what was recorded
#[test]
fn e118_a_look_with_nothing_new_no_look_and_a_failed_look_differ() {
    let world = world();
    hand(&world, "--in old --name look.txt --when 2020-01-01", "none\n");
    hand(&world, "--in quiet --name look.txt --when 2020-01-01", "none\n");
    fail(&world, "broken", "look.txt");
    let again = run_with_stdin(
        world.evid("work", ["add", "-", "--in", "quiet", "--name", "look.txt"]),
        b"none\n",
    );

    let end = |place: &str| evid(&world, &format!("check --in {place} --every 1d")).end;

    assert!(again.out().starts_with(".evid/quiet/look."), "{again:?}");
    assert!(again.err().contains("none") && again.err().contains("2020-01-01"), "{again:?}");
    assert_eq!(
        (end("quiet"), end("old"), end("broken")),
        (End::Exit(0), End::Exit(1), End::Exit(1))
    );
    let looks = things(&evid(&world, "ls quiet/look.txt --json"));
    assert_eq!(looks.iter().filter(|t| t["kind"] == "came").count(), 2, "{looks:?}");
    let broken = things(&evid(&world, "ls broken --json"));
    assert_eq!(broken[0]["exit"], 1, "{broken:?}");
}

// silence longer than the limit stated for that feed is reported as a gap even when every look said
// "nothing".
#[test]
fn e118_silence_past_its_limit_is_a_gap_although_each_day_had_a_look() {
    let world = world();
    hand(&world, "--in feed --name look.txt --when 2020-01-01", "item\n");
    hand(&world, "--in feed --name look.txt --when 2020-01-02", "none\n");
    for _ in 0..3 {
        hand(&world, "--in feed --name look.txt", "none\n");
    }

    let looked = evid(&world, "check --in feed --every 1d");
    let within = evid(&world, "check --in feed --every 1d/36500d");
    let silent = evid(&world, "check --in feed --every 1d/7d --json");

    assert_eq!((looked.end, within.end), (End::Exit(0), End::Exit(0)), "{looked:?} {within:?}");
    assert_eq!(silent.end, End::Exit(1), "{silent:?}");
    assert!(silent.json()["say"].to_string().contains("2020-01-02"), "{silent:?}");
}

// The time an origin was really read is recorded apart from the time of storing, handing over an
// unchanged old thing again or bringing in old history never moves the time of the last real
// reading
#[test]
fn e125_an_old_thing_handed_over_again_or_history_brought_in_moves_no_reading() {
    let world = world();
    world.write("work/s.txt", b"statement\n");
    world.set_modified("work/s.txt", common::moment("2020-01-05T10:00:00Z"));
    assert_eq!(evid(&world, "add s.txt --in bank --when 2020-01-05").end, End::Exit(0));

    assert_eq!(evid(&world, "add s.txt --in bank").end, End::Exit(0));
    hand(&world, "--in bank --name h.txt --when 2019-03-01", "history\n");

    let place = things(&evid(&world, "ls --json"))[0].clone();
    assert!(place["look"].as_str().unwrap().starts_with("2020-01-05"), "{place}");
    assert_eq!(evid(&world, "check --in bank --every 31d").end, End::Exit(1));
    let looks = things(&evid(&world, "ls bank/s.txt --json"));
    let again = looks.iter().filter(|t| t["kind"] == "came").nth(1).unwrap();
    assert!(!again["at"].as_str().unwrap().starts_with("2020"), "{again}");
}

/// Part B was read long ago and could not be read on Monday; Tuesday's delivery brings A and C.
fn three_parts(world: &World) {
    hand(world, "--in coll/B --name B.txt --when 2020-01-01", "b of old\n");
    fail(world, "coll/B", "B.txt");
    hand(world, "--in coll/A --name A.txt", "a\n");
    hand(world, "--in coll/C --name C.txt", "c\n");
}

// A part of a collection reported as unreadable is listed by name as unread in every later report
// until a real reading of that part is stored
#[test]
fn e126_the_unread_part_is_named_until_it_is_read_and_its_old_copy_is_given() {
    let world = world();
    hand(&world, "--in coll/B --name B.txt --when 2020-01-01", "b of old\n");
    let old = things(&evid(&world, "ls coll/B --json"))[0]["cite"].as_str().unwrap().to_owned();
    fail(&world, "coll/B", "B.txt");
    // A sentence of the health answer that begins with the last good copy of B speaks of it.
    let named = || {
        let said = evid(&world, "check --json").json()["say"].clone();
        said.as_array().unwrap().iter().any(|s| s.as_str().unwrap().starts_with(&old))
    };

    assert!(named());
    hand(&world, "--in coll/D --name D.txt", "d\n");
    assert!(named());
    assert_eq!(evid(&world, "cat coll/B/B.txt").out(), "b of old\n");
    hand(&world, "--in coll/B --name B.txt", "b anew\n");
    assert!(!named());
}

// an incomplete delivery never counts as a full look for its period
#[test]
fn e126_a_delivery_without_one_part_is_no_full_look() {
    let world = world();
    three_parts(&world);

    let said = evid(&world, "check --in coll --every 1d");

    assert_eq!(said.end, End::Exit(1), "{said:?}");
}

/// Collected up to 10 June 2026 from two origins.
fn two_origins(world: &World) {
    hand(world, "--in c --name a.txt --from mailbox-a --when 2026-06-10", "alpha\n");
    hand(world, "--in c --name b.txt --from portal-b --when 2026-06-09", "beta\n");
}

// For every collection the report says up to what moment and from which origins it was last
// collected
#[test]
fn e131_the_report_tells_the_moment_and_the_origins() {
    let world = world();
    two_origins(&world);

    let places = things(&evid(&world, "ls --json"));
    let in_it = things(&evid(&world, "ls c --json"));

    assert!(places[0]["look"].as_str().unwrap().starts_with("2026-06-10"), "{places:?}");
    let mut from: Vec<&str> = in_it.iter().map(|t| t["from"].as_str().unwrap()).collect();
    from.sort_unstable();
    assert_eq!(from, ["mailbox-a", "portal-b"]);
}

// a question about something later, or from an origin not collected, is answered "not collected"
// and never "none".
#[test]
fn e131_later_or_from_an_unknown_origin_is_never_none() {
    let world = world();
    two_origins(&world);

    for question in ["--when 2026-06-12", "--from chat-c"] {
        let said = evid(&world, &format!("search gamma --in c {question} --json"));

        assert_eq!(said.end, End::Exit(3), "{question}: {said:?}");
        assert_eq!(said.json()["answer"], "could not look", "{said:?}");
        assert!(said.json()["say"].to_string().contains("2026-06-10"), "{said:?}");
    }
    let within = evid(&world, "search gamma --in c --from portal-b");
    assert_eq!(within.end, End::Exit(1), "{within:?}");
}

/// What a job does each day: it reads a database, and copies a folder that seldom changes.
#[test]
fn a_job_that_works_again_is_in_time_again_and_an_unchanged_copy_says_what_it_counts_as() {
    let world = world();
    let read = |what: &str| {
        let ran = evid(&world, &format!("add --in rows --name rows.txt -- {what}"));
        (ran.end, evid(&world, "check --in rows --every 1d").end)
    };
    assert_eq!(read("echo 1"), (End::Exit(0), End::Exit(0)));
    assert_eq!(read("ls /no/such/base"), (End::Exit(3), End::Exit(1)));
    assert_eq!(read("echo 2"), (End::Exit(0), End::Exit(0)));

    for n in 0..30 {
        world.write(&format!("work/screen/{n}.bin"), format!("used {n}\n").as_bytes());
    }
    let copy = |more: &str| run(world.sh("work", &format!("evid add screen --in screen {more}")));
    assert_eq!(copy("--when 2020-01-02").end, End::Exit(0));
    let again = copy("");
    let seen = evid(&world, "check --in screen --every 1d");
    assert_eq!((again.end, seen.end), (End::Exit(0), End::Exit(1)), "{seen:?}");
    let told = "30 things came again unchanged: counted as of 2020-01-02 ";
    assert!(again.err().contains(told), "{again:?}");
    let today = again.err().split("; read there now? --when ").nth(1).unwrap().to_owned();
    let today = today.lines().next().unwrap();
    assert_eq!(copy(&format!("--when {today}")).end, End::Exit(0));
    assert_eq!(evid(&world, "check --in screen --every 1d").end, End::Exit(0));
}

/// `job | evid add -` hears nothing of a job that fails, only that nothing came.
#[test]
fn an_input_in_which_nothing_came_is_no_look() {
    let world = world();
    hand(&world, "--in bank --name x.csv --when 2020-01-02", "a,1\n");
    let nothing = run(world.sh("work", "false | evid add - --in bank --name x.csv"));
    assert_eq!(nothing.end, End::Exit(3), "{nothing:?}");
    let seen = evid(&world, "check --in bank --every 1d/7d");
    assert_eq!(seen.end, End::Exit(1), "{seen:?}");
    assert!(seen.out().contains("last look 2020-01-02"), "{seen:?}");
    assert!(seen.out().contains("tried since, and not got: .evid/bank/x."), "{seen:?}");
    // A command that ended well and printed nothing did look.
    assert_eq!(evid(&world, "add --in bank --name x.csv -- true").end, End::Exit(0));
    assert_eq!(evid(&world, "check --in bank --every 1d").end, End::Exit(0));
}

/// An export gives the same old data day by day, and talks beside it; or it gives nothing at all.
#[test]
fn what_a_command_says_beside_its_output_is_nothing_new_nor_is_nothing_at_all() {
    let world = world();
    world.write("work/job.sh", b"echo id,amount; echo 1,20; echo $$ $0 $(date) >&2\n");
    for when in ["2020-01-01", "now"] {
        let said = evid(&world, &format!("add --in bank --name s.csv --when {when} -- sh job.sh"));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    assert_eq!(
        evid(&world, "add --in shop --name s.csv --when 2020-01-01 -- echo 1").end,
        End::Exit(0)
    );
    assert_eq!(evid(&world, "add --in shop --name s.csv --when now -- true").end, End::Exit(0));
    for place in ["bank", "shop"] {
        let looked = evid(&world, &format!("check --in {place} --every 1d"));
        assert_eq!(looked.end, End::Exit(0), "{looked:?}");
        let new = evid(&world, &format!("check --in {place} --every 1d/7d"));
        assert_eq!(new.end, End::Exit(1), "{new:?}");
        assert!(new.out().contains("last new thing 2020-01-01"), "{new:?}");
    }
}
