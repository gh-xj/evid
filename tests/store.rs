//! Questions about storing: `evid add`.
#![cfg(test)]

mod common;

use common::{End, World, run};
use std::io::Read;
use std::process::Stdio;
use std::thread;

// The answer to a storing contains, apart from all other messages, for every thing stored (also
// several at once) exactly one line to cite it by, which a program can pick out without reading
// prose
#[test]
fn e002_each_of_two_files_gets_one_line_and_standard_output_holds_nothing_else() {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/receipt-a.txt", b"40 USD\n");
    world.write("work/receipt-b.txt", b"50 USD\n");

    let said = run(world.evid("work", ["add", "receipt-a.txt", "receipt-b.txt", "--in", "T-1"]));

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let lines: Vec<&str> = said.out().lines().collect();
    assert_eq!(lines.len(), 2, "{said:?}");
    for (line, bytes) in lines.iter().zip(["40 USD\n", "50 USD\n"]) {
        assert_eq!(run(world.evid("work", ["cat", line])).out(), bytes, "{line}");
    }
}

// a trial run returns nothing that would be accepted as a line to a stored thing.
#[test]
fn e002_a_trial_run_prints_no_line_to_cite_by_and_stores_nothing() {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/receipt-a.txt", b"40 USD\n");
    let before = world.listing("");

    let said = run(world.evid("work", ["add", "receipt-a.txt", "--in", "T-1", "--dry-run"]));

    assert_eq!((said.end, said.out()), (End::Exit(0), ""), "{said:?}");
    assert_eq!(world.listing(""), before);
}

use common::{Said, at_once, moment, run_with_stdin};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::{Duration, Instant};

/// A world whose folder `work` has a store of its own.
fn project() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

fn ok(world: &World, words: &[&str]) -> Said {
    let said = evid(world, words);
    assert_eq!(said.end, End::Exit(0), "{words:?} {said:?}");
    said
}

/// The one citation that a storing printed.
fn cite(said: &Said) -> String {
    let lines: Vec<&str> = said.out().lines().collect();
    assert_eq!(lines.len(), 1, "{said:?}");
    lines[0].to_owned()
}

fn add(world: &World, words: &[&str]) -> String {
    cite(&ok(world, &[&["add"], words].concat()))
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

/// All that a `--json` answer says in sentences.
fn say(said: &Said) -> String {
    said.json()["say"].to_string()
}

/// The hand-overs that `ls` of a thing lists.
fn looks(world: &World, what: &str) -> Vec<Value> {
    things(&ok(world, &["ls", what, "--json"]))
        .into_iter()
        .filter(|t| t["kind"] == "came")
        .collect()
}

fn read(world: &World, file: &str) -> Vec<u8> {
    fs::read(world.path(file)).unwrap()
}

fn piped(command: Command, bytes: &[u8]) -> String {
    let said = run_with_stdin(command, bytes);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    cite(&said)
}

/// The 16 digits of these bytes, by the tool that the system ships with.
fn digits(world: &World, bytes: &[u8]) -> String {
    let line = "if command -v shasum >/dev/null; then shasum -a 256; else sha256sum; fi";
    run_with_stdin(world.sh("work", line), bytes).out().get(..16).unwrap().to_owned()
}

/// A made-up value of the shape of a secret, put together at run time.
fn secret() -> String {
    ["api_key", "=", "EXAMPLE-", "not-real-", "0000"].concat()
}

fn export_with_secret() -> Vec<u8> {
    let mut lines: Vec<String> = (1..=200).map(|n| format!("note number {n}")).collect();
    lines[56] = secret();
    (lines.join("\n") + "\n").into_bytes()
}

// A thing holding a secret-shaped string is stored byte for byte, in the same place and form as any
// other thing; no storing is refused, delayed or altered because of what the content or its name
// looks like
#[test]
fn e001_a_secret_shaped_line_changes_nothing_in_how_it_is_stored() {
    let world = project();
    let bytes = export_with_secret();
    world.write("work/password-export.txt", &bytes);
    let cite = add(&world, &["password-export.txt", "--in", "T-1"]);
    let wanted = format!(".evid/T-1/password-export.{}.txt", digits(&world, &bytes));
    assert_eq!(cite, wanted);
    assert_eq!(read(&world, &format!("work/{cite}")), bytes);
}

// and any warning given is one line that names the file and the place in it.
#[test]
fn e001_no_more_than_one_line_speaks_of_the_secret_and_none_shows_it() {
    let world = project();
    world.write("work/notes-export.txt", &export_with_secret());
    let said = ok(&world, &["add", "notes-export.txt"]);
    let all = [said.out(), said.err()].concat();
    assert!(!all.contains(&secret()), "{said:?}");
    let warned = all.lines().filter(|l| l.to_lowercase().contains("secret")).count();
    assert!(warned <= 1, "{said:?}");
}

// nothing of it remains outside the store after an aborted run
#[test]
fn e001_a_killed_storing_leaves_nothing_outside_the_store() {
    let world = project();
    let mut bytes = export_with_secret();
    bytes.resize(32 << 20, b'x');
    world.write("work/notes-export.txt", &bytes);
    let mut killed = false;
    for wait in [40, 20, 10, 5, 0] {
        let command = world.evid("work", ["add", "notes-export.txt"]);
        killed |= common::kill_after(command, wait).end == End::KILLED;
    }
    assert!(killed, "no run was killed");
    assert_eq!(world.listing("tmp") + &world.listing("home"), "");
}

/// What another run is still writing is not cut short: whoever stored that would take it from
/// under the hands of its writer.
#[test]
fn what_is_still_being_written_is_not_called_cut_short_and_not_taken() {
    let world = project();
    let line = "(echo first; until [ -e go ]; do sleep 0.05; done; echo second) | \
                evid add - --in T-1 --name log.txt";
    let mut writer = world.sh("work", line).stdout(Stdio::piped()).spawn().unwrap();
    let half = loop {
        // An empty one comes and goes before: evid tries first whether it can write there.
        let listing = world.listing("work/.evid");
        let mut found = listing.lines().filter(|path| path.contains(".~evid-"));
        let has_half = |path: &&str| {
            fs::read(world.path("work/.evid").join(path)).is_ok_and(|bytes| bytes == b"first\n")
        };
        if let Some(path) = found.find(has_half) {
            break format!(".evid/{path}");
        }
        thread::sleep(Duration::from_millis(20));
    };
    // `git clean -fdx` takes away what lies beside the places.
    world.take_away("work/.evid/.gitignore");
    let seen = evid(&world, &["check"]);
    let taken = evid(&world, &["add", &half, "--in", "T-1"]);
    world.write("work/go", b"");
    let mut cite = String::new();
    writer.stdout.take().unwrap().read_to_string(&mut cite).unwrap();
    assert!(writer.wait().unwrap().success(), "{cite} {taken:?}");
    assert!(seen.err().contains("an evid is at work"), "{seen:?}");
    assert_eq!((taken.end, taken.out()), (End::Exit(3), ""), "{taken:?}");
    assert!(taken.err().contains("still"), "{taken:?}");
    let read = evid(&world, &["cat", cite.trim()]);
    assert_eq!((read.end, read.out()), (End::Exit(0), "first\nsecond\n"), "{read:?}");
}

/// A run that was killed left a piece. Stored as the check says it is no whole thing, no look
/// and no version, whatever name it gets.
#[test]
fn a_piece_that_was_left_is_stored_as_one_and_is_no_look() {
    let world = project();
    let line = "echo id,amount; echo 1,10; touch begun; sleep 20; echo TOTAL,30";
    let words = ["add", "--in", "T", "--name", "export.csv", "--", "sh", "-c", line];
    let mut writer = world.evid("work", words).spawn().unwrap();
    while !world.path("work/begun").exists() {
        thread::sleep(Duration::from_millis(10));
    }
    let seen = evid(&world, &["check"]);
    assert!(seen.err().contains("an evid is at work"), "{seen:?}");
    assert!(!seen.err().contains("cut short, last"), "{seen:?}");
    writer.kill().unwrap();
    writer.wait().unwrap();
    let seen = evid(&world, &["check"]);
    let advice =
        seen.err().lines().find_map(|line| Some(line.split_once("to store what came: ")?.1));
    let said = run(world.sh("work", advice.unwrap()));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let cite = said.out().trim();
    assert!(cite.starts_with(".evid/T/CUT."), "{said:?}");
    assert!(said.err().contains("evid was cut short"), "{said:?}");
    let late = evid(&world, &["check", "--in", "T", "--every", "1d"]);
    assert_eq!(late.end, End::Exit(1), "{late:?}");
    let named = evid(&world, &["add", cite, "--in", "T", "--name", "export.csv", "--dry-run"]);
    assert_eq!(named.end, End::Exit(0), "{named:?}");
    assert_eq!(evid(&world, &["cat", "T/export.csv"]).end, End::Exit(1));
}

/// Whoever stores many files has them all under names of no use for a while.
#[test]
fn a_check_while_a_folder_is_stored_calls_nothing_cut_short_and_takes_nothing_away() {
    let world = project();
    for number in 0..600 {
        world.write(&format!("work/src/f{number}.txt"), format!("row {number}\n").as_bytes());
    }
    let mut writer = world.evid("work", ["add", "src", "--in", "T"]);
    let mut writer = writer.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let mut seen = 0;
    while writer.try_wait().unwrap().is_none() {
        let listing = world.listing("work/.evid");
        let piece = listing.lines().find(|path| path.starts_with("T/.~evid-")).map(str::to_owned);
        let said = evid(&world, &["check"]);
        assert!(!said.err().contains("cut short, last"), "{said:?}");
        if let Some(piece) = piece {
            let taken = evid(&world, &["add", &format!(".evid/{piece}"), "--in", "T"]);
            assert_eq!(taken.out(), "", "{taken:?}");
            seen += 1;
        }
    }
    assert!(writer.wait().unwrap().success());
    assert!(seen > 0, "nobody looked while it was at work");
    let all = world.listing("work/.evid/T");
    assert_eq!(all.lines().filter(|path| path.ends_with(".txt")).count(), 600);
}

/// Many store and many look at the same time, as the agents of one project do: nothing is called
/// lost, cut short or lacking that is only on its way.
#[test]
fn checks_while_others_store_raise_no_alarm() {
    let world = project();
    let store = "for n in 1 2 3 4 5 6 7 8 9 10 11 12; do echo $0 $n | evid add - --in T/$0 --name \
                 a$n.txt; done";
    let check = "for n in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16; do evid check; echo \"exit $?\"; \
                 done";
    evid(&world, &["add", "--in", "T", "--", "echo", "first"]);
    let writers = (0..6).map(|number| {
        let mut writer = world.sh("work", store);
        writer.arg(number.to_string());
        writer
    });
    let all = at_once(writers.chain((0..4).map(|_| world.sh("work", check))));
    for said in all {
        let (out, err) = (said.out(), said.err());
        for word in ["lost", "exit 1", "exit 3", "cut short, last", "that it lacks"] {
            assert!(!out.contains(word) && !err.contains(word), "{word}: {said:?}");
        }
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
}

/// Each line stands once in the notes of its place, and once in the second copy. Whoever saw one
/// that was on its way in the first of them would else mend what is not broken: a real store had
/// more lines twice than once.
#[test]
fn what_two_dozen_store_at_once_is_noted_once_in_each_of_the_two_files() {
    let world = project();
    let store = "for n in 1 2 3 4; do echo $0 $n > $0-$n.txt; evid add $0-$n.txt --in T; done";
    let writers = (0..24).map(|number| {
        let mut writer = world.sh("work", store);
        writer.arg(number.to_string());
        writer
    });
    for said in at_once(writers) {
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let listing = world.listing("work/.evid");
    let files = listing.lines().filter(|path| path.contains("/notes.") && path.ends_with(".jsonl"));
    let files: Vec<&str> = files.collect();
    assert_eq!(files.len(), 2, "{files:?}");
    for file in files {
        let notes = String::from_utf8(read(&world, &format!("work/.evid/{file}"))).unwrap();
        let mut lines: Vec<&str> = notes.lines().collect();
        assert_eq!(lines.len(), 96, "{file}");
        lines.sort_unstable();
        lines.dedup();
        assert_eq!(lines.len(), 96, "{file}");
    }
}

// Handing over one file or the output of one command already in hand, together with the name of a
// matter, where it came from and when, and the words relied on, returns in one step, without
// waiting for any other thing to be collected, one line that can be pasted, leads to the stored
// bytes and says whether those words were found in them
#[test]
fn e003_one_step_gives_one_line_with_the_words_that_leads_to_the_bytes() {
    let world = project();
    let page = b"<p>The annual fee is waived in year one</p>\n";
    world.write("work/fee-table.html", page);
    let words = "The annual fee is waived in year one";
    let line = add(
        &world,
        &[
            "fee-table.html",
            "--in",
            "T-12",
            "--from",
            "https://example.org/fees",
            "--when",
            "2020-05-03",
            "--quote",
            words,
        ],
    );
    assert!(line.contains(".evid/T-12/fee-table.") && line.contains(words), "{line}");
    assert_eq!(ok(&world, &["cat", &line]).stdout, page);
    ok(&world, &["check", &line]);

    let absent = evid(&world, &["add", "fee-table.html", "--in", "T-12", "--quote", "no fee ever"]);
    assert_eq!(absent.end, End::Exit(1), "{absent:?}");
    assert!(!cite(&absent).contains("no fee ever"), "{absent:?}");
}

// for a thing already stored one step yields the same complete line, with no part to be composed by
// hand.
#[test]
fn e003_the_output_of_a_command_and_a_second_storing_give_the_same_whole_line() {
    let world = project();
    let words =
        ["add", "--in", "T-12", "--quote", "3 open", "--name", "q.txt", "--", "echo", "3 open"];
    let first = cite(&ok(&world, &words));
    assert!(first.contains(".evid/T-12/q.") && first.contains("\"3 open\""), "{first}");
    assert_eq!(cite(&ok(&world, &words)), first);
}

// Something already present in the session can be stored afterwards without anything being run
// again, and the stored thing states the time it was really seen as taken from the session, and
// what it is (the output as shown, not the raw file)
#[test]
fn e004_output_stored_later_keeps_the_time_it_was_seen_and_the_name_that_says_what_it_is() {
    let world = project();
    let command = world
        .evid("work", ["add", "-", "--name", "orders-ASSHOWN.txt", "--when", "2020-05-03 14:22"]);
    let cite = piped(command, b"3 open orders\n");
    assert!(cite.contains("orders-ASSHOWN."), "{cite}");
    let look = &looks(&world, &cite)[0];
    assert_eq!(look["when"], "2020-05-03 14:22", "{look}");
    assert!(!look["at"].as_str().unwrap().starts_with("2020"), "{look}");
    assert!(look["ran"].is_null(), "{look}");
}

// bytes that arrive on a stream, with no file and no name given, are stored exactly as they came in
// one step, with what is known of their origin written down and the rest marked unknown.
#[test]
fn e004_bytes_on_a_stream_are_stored_as_they_came_with_only_what_is_known() {
    let world = project();
    let bytes = b"a\r\n\x00\xff\xfe no line end";
    let cite = piped(world.evid("work", ["add", "-", "--from", "session"]), bytes);
    assert_eq!(ok(&world, &["cat", &cite]).stdout, bytes);
    let look = &looks(&world, &cite)[0];
    assert_eq!(look["from"], "session", "{look}");
    for unknown in ["name", "when", "dated", "by"] {
        assert!(look[unknown].is_null(), "{unknown}: {look}");
    }
}

// A picture, pasted text or typed note of something seen or heard once can be stored in one step,
// and the stored thing states what it is (picture, transcript, retelling), that it is not the
// original, whether it is incomplete, and who saw or heard it and when.
#[test]
fn e005_a_screenshot_and_a_note_go_in_one_step_with_who_and_when() {
    let world = project();
    world.write("work/confirm-SCREENSHOT.png", b"\x89PNG\r\n\x1a\n\x00example");
    world.write("work/confirm-RETOLD-CUT.txt", b"Request 7741 received\n");
    let mut command = world.evid(
        "work",
        ["add", "confirm-SCREENSHOT.png", "confirm-RETOLD-CUT.txt", "--when", "2020-05-03 16:00"],
    );
    command.env("EVID_BY", "ana");
    let said = run(command);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let cites: Vec<&str> = said.out().lines().collect();
    assert_eq!(cites.len(), 2, "{said:?}");
    for (cite, mark) in cites.iter().zip(["SCREENSHOT.", "RETOLD-CUT."]) {
        assert!(cite.contains(mark), "{cite}");
        let look = &looks(&world, cite)[0];
        assert_eq!((&look["by"], &look["when"]), (&"ana".into(), &"2020-05-03 16:00".into()));
    }
}

// A retelling or search summary can be stored like any other thing and is marked second-hand in the
// store and in every citation of it, so that a reader of the citation alone sees it is not the
// original.
#[test]
fn e008_a_retelling_carries_its_mark_in_the_store_and_in_the_citation() {
    let world = project();
    let words = ["add", "-", "--name", "page-RETOLD.txt", "--quote", "five lines"];
    let cite = piped(world.evid("work", words), b"five lines about a page\n");
    assert!(cite.contains("page-RETOLD."), "{cite}");
    let file =
        things(&ok(&world, &["ls", &cite, "--json"]))[0]["file"].as_str().unwrap().to_owned();
    assert!(file.contains("-RETOLD."), "{file}");
    let found = ok(&world, &["search", "five", "lines"]);
    assert!(found.out().contains("page-RETOLD."), "{found:?}");
}

// Given nothing but a file, in a store where nothing has been set up or described, one step from
// any folder stores it and returns a line to cite it by, and every detail that was not given is
// recorded as not given, not invented.
#[test]
fn e009_a_bare_file_is_stored_from_anywhere_and_nothing_is_invented() {
    let world = World::empty();
    world.write("work/shot-01.png", b"\x89PNG example");
    world.folder("work/elsewhere/deep");
    let said = run(world.evid("work/elsewhere/deep", ["add", "../../shot-01.png"]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let cite = cite(&said);
    assert!(cite.starts_with("~/.evid/inbox/shot-01."), "{cite}");
    let look = &looks(&world, &cite)[0];
    for invented in ["from", "when", "by", "quote"] {
        assert!(look[invented].is_null(), "{invented}: {look}");
    }
}

// From a stored result of a run one can, after the working folder has been wiped, read the full
// text of the script that produced it and tell where it ran, which bytes of each input it read,
// and which stored original it was derived from.
#[test]
fn e010_the_script_the_folder_and_the_inputs_of_a_result_outlive_the_working_folder() {
    let world = World::empty();
    let script: &[u8] = b"echo $(wc -l < export.csv) entries\n";
    let input: &[u8] = b"a\nb\n";
    world.write("work/job/count.sh", script);
    world.write("work/job/export.csv", input);
    let words = ["add", "count.sh", "export.csv", "--", "/bin/sh", "count.sh"];
    let said = run(world.evid("work/job", words));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let result = said.out().lines().find(|l| !l.contains("count.") && !l.contains("export."));
    let result = result.unwrap().to_owned();
    fs::remove_dir_all(world.path("work/job")).unwrap();

    let look = &looks(&world, &result)[0];
    assert!(look["path"].as_str().unwrap().ends_with("work/job"), "{look}");
    let with = look["with"].as_array().unwrap();
    assert_eq!(with.len(), 2, "{look}");
    for (file, bytes) in with.iter().zip([script, input]) {
        let file = file.as_str().unwrap();
        assert!(file.contains(&digits(&world, bytes)), "{file}");
        assert_eq!(read(&world, &format!("home/.evid/{file}")), bytes);
    }
}

// Every doubt the tool has when storing or answering is recorded with the stored thing, can be
// listed later, and is distinguishable from a clean success by the calling program without reading
// prose.
#[test]
fn e011_a_doubt_is_a_value_at_storing_and_in_later_listings() {
    let world = project();
    world.write("work/empty.txt", b"");
    world.write("work/page.txt", b"some words\n");
    for (words, doubted) in [
        (&["add", "empty.txt", "--in", "A", "--json"][..], true),
        (&["add", "page.txt", "--in", "B", "--json"][..], false),
    ] {
        let said = ok(&world, words);
        let doubts = things(&said)[0]["doubts"].as_array().unwrap().len();
        assert_eq!(doubts > 0, doubted, "{said:?}");
    }
    let places = things(&ok(&world, &["ls", "--json"]));
    let counted: Vec<u64> = places.iter().map(|p| p["doubts"].as_u64().unwrap()).collect();
    assert_eq!(counted, [1, 0], "{places:?}");
    let listed = things(&ok(&world, &["ls", "A", "--json"]));
    assert!(!listed[0]["doubts"].as_array().unwrap().is_empty(), "{listed:?}");
}

// Every doubt the tool has when storing or answering is recorded with the stored thing
#[test]
fn e011_words_that_are_not_there_stay_a_doubt_of_the_thing() {
    let world = project();
    world.write("work/page.txt", b"some words\n");
    let said = evid(&world, &["add", "page.txt", "--quote", "other text", "--json"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    let listed = things(&ok(&world, &["ls", "inbox", "--json"]));
    assert!(!listed[0]["doubts"].as_array().unwrap().is_empty(), "{listed:?}");
}

/// A store with one memo in place A, and A then closed to reading.
fn with_an_unreadable_place() -> World {
    let world = project();
    world.write("work/memo.txt", b"memo\n");
    add(&world, &["memo.txt", "--in", "A"]);
    world.set_mode("work/.evid/A", 0o000);
    world
}

// With any other collection unreadable, damaged, misconfigured or away, handing a file over stores
// it, the answer says plainly that it is stored
#[test]
fn e012_storing_beside_an_unreadable_place_answers_that_it_is_stored() {
    let world = with_an_unreadable_place();
    let said = evid(&world, &["add", "memo.txt", "--in", "B", "--json"]);
    world.set_mode("work/.evid/A", 0o700);
    assert_eq!(things(&said).len(), 1, "{said:?}");
    assert_eq!((said.end, said.json()["answer"].as_str()), (End::Exit(0), Some("yes")), "{said:?}");
}

// and names what could not be compared, and that unmade comparison stays written down and visible
// until it has been made or answered; when the comparison can be made no doubt is raised.
#[test]
fn e012_what_could_not_be_compared_is_named_until_it_can_be() {
    let world = with_an_unreadable_place();
    let said = evid(&world, &["add", "memo.txt", "--in", "B", "--json"]);
    let cite = things(&said)[0]["cite"].as_str().unwrap().to_owned();
    let missed = said.json()["missed"].to_string();
    let later = evid(&world, &["check", "--in", "B", "--json"]);
    world.set_mode("work/.evid/A", 0o700);

    assert_eq!(read(&world, &format!("work/{cite}")), b"memo\n");
    assert!(missed.contains(".evid/A"), "{said:?}");
    assert!(later.json()["missed"].to_string().contains(".evid/A"), "{later:?}");
    let after = ok(&world, &["ls", "B", "--json"]);
    assert_eq!(things(&after)[0]["doubts"], serde_json::json!([]), "{after:?}");
    assert_eq!(after.json()["missed"], serde_json::json!([]), "{after:?}");
}

// With any other collection unreadable, damaged, misconfigured or away, handing a file over stores
// it
#[test]
fn e012_a_damaged_place_and_a_store_that_is_away_do_not_stop_a_storing() {
    let world = project();
    world.folder("disk/.evid");
    world.write("work/memo.txt", b"memo\n");
    let other = world.path("disk/.evid/B").display().to_string();
    add(&world, &["memo.txt", "--in", &other]);
    world.write("work/.evid/C/notes.zed@other-aaaa.jsonl", b"{broken\n\xff\n");
    world.take_away("disk");
    let cite = add(&world, &["memo.txt", "--in", "A"]);
    assert_eq!(read(&world, &format!("work/{cite}")), b"memo\n");
}

// Every time kept with a stored thing says which it is: the moment of storing as the tool saw it,
// a time read out of the file, or a time a person states the thing was seen; a missing time zone
// is given as unknown; changing a file's date before storing does not change the time recorded as
// stored; and a version seen later never sorts before one seen earlier.
#[test]
fn e013_the_stored_time_the_file_date_and_the_told_time_are_kept_apart() {
    let world = project();
    world.write("work/page.html", b"<p>page</p>\n");
    world.set_modified("work/page.html", moment("2020-01-02T03:04:05Z"));
    let cite = add(&world, &["page.html", "--when", "2021-06-07"]);
    let look = &looks(&world, &cite)[0];
    assert!(look["dated"].as_str().unwrap().starts_with("2020-01-02"), "{look}");
    assert_eq!(look["when"], "2021-06-07", "{look}");
    let at = look["at"].as_str().unwrap();
    assert!(at > "2026" && at.ends_with("+00:00"), "{look}");
}

// a missing time zone is given as unknown
#[test]
fn e013_a_time_told_without_a_zone_gets_none() {
    let world = project();
    world.write("work/a.txt", b"a\n");
    let cite = add(&world, &["a.txt", "--when", "2020-05-03 10:00"]);
    assert_eq!(looks(&world, &cite)[0]["when"], "2020-05-03 10:00");
}

// and a version seen later never sorts before one seen earlier.
#[test]
fn e013_versions_sort_by_when_they_were_seen_not_by_when_they_came() {
    let world = project();
    world.write("work/page.html", b"seen in June\n");
    let june = add(&world, &["page.html", "--when", "2020-06-01"]);
    world.write("work/page.html", b"seen in May\n");
    let may = add(&world, &["page.html", "--when", "2020-05-01"]);
    let listed = things(&ok(&world, &["ls", "inbox", "--json"]));
    let order: Vec<&str> = listed.iter().map(|t| t["cite"].as_str().unwrap()).collect();
    assert_eq!(order, [june.as_str(), may.as_str()]);
    assert_eq!(ok(&world, &["cat", "inbox/page.html"]).stdout, b"seen in June\n");
}

// Every stored thing carries a storer that the tool itself observed or the plain word unknown,
// never a name taken from the project's owner or contact, without the storer typing anything for it
#[test]
fn e014_the_owner_of_the_project_is_never_taken_for_the_storer() {
    let world = project();
    world.write("home/.gitconfig", b"[user]\n\tname = Olga Owner\n");
    world.write("work/.git/config", b"[user]\n\tname = Olga Owner\n");
    world.write("work/a.txt", b"a\n");
    let mut command = world.evid("work", ["add", "a.txt"]);
    command.env("USER", "olga").env("LOGNAME", "olga").env("GIT_AUTHOR_NAME", "Olga Owner");
    let cite = cite(&run(command));
    let look = &looks(&world, &cite)[0];
    assert!(look["by"].is_null() || look["by"] == "unknown", "{look}");
}

// a summary counts the unknown ones; and a missing origin is said once in the answer and not at
// every later use.
#[test]
fn e014_the_summary_counts_the_unknown_and_a_missing_origin_is_not_repeated() {
    let world = project();
    world.write("work/a.txt", b"a\n");
    world.write("work/b.txt", b"b\n");
    let bare = add(&world, &["a.txt", "--in", "P"]);
    let mut command = world.evid("work", ["add", "b.txt", "--in", "P", "--from", "desk"]);
    command.env("EVID_BY", "window W-7");
    let told = cite(&run(command));
    assert_eq!(looks(&world, &told)[0]["by"], "window W-7");
    assert_eq!(things(&ok(&world, &["ls", "--json"]))[0]["by_nobody"], 1);
    let lines = |cite: &str| ok(&world, &["cat", cite]).err().lines().count();
    assert!(lines(&bare) <= lines(&told), "cat says more of a thing without an origin");
}

// The answer to a storing shows the size and the first readable text of what was stored, enough
// that a page consisting of a loading notice or a 'not found' message is visible as such to the
// storer, and a thing stored without a check of expected words is never shown as checked.
#[test]
fn e016_a_shell_of_a_page_shows_its_size_and_its_first_readable_text() {
    let world = project();
    for (name, words) in [("shell.html", "Loading..."), ("gone.html", "404 not found")] {
        let mut page =
            format!("<html><head><script>var boot = 1;</script></head><body>{words}<!--");
        page += &"x".repeat(777 - page.len() - 17);
        page += "--></body></html>\n";
        world.write(&format!("work/{name}"), page.as_bytes());
        let said = ok(&world, &["add", name, "--json"]);
        assert_eq!(things(&said)[0]["size"], page.len(), "{said:?}");
        let said_to_the_storer = say(&said);
        assert!(said_to_the_storer.contains(&page.len().to_string()), "{said:?}");
        assert!(said_to_the_storer.contains(words), "{said:?}");
        assert!(!said_to_the_storer.contains("var boot"), "{said:?}");
        assert!(things(&said)[0]["quote"].is_null(), "{said:?}");
        assert!(!said.json()["say"].to_string().contains("stands in"), "{said:?}");
    }
}

#[test]
fn a_trial_run_says_of_the_words_what_the_run_would_say() {
    let world = project();
    world.write("work/fees.txt", b"The annual fee is 45.\n");
    for (words, exit) in [("The annual fee is 45", 0), ("The annual fee is 75", 1)] {
        let line = ["add", "fees.txt", "--in", "T-1", "--quote", words];
        let trial = evid(&world, &[&line[..], &["--dry-run"]].concat());
        assert_eq!((trial.end, trial.out()), (End::Exit(exit), ""), "{trial:?}");
        assert_eq!(trial.err().contains("absent"), exit == 1, "{trial:?}");
        assert_eq!(evid(&world, &line).end, End::Exit(exit));
    }
}

/// `private/id-scan.pdf` stays where it is; what the store gets is what `shasum` prints of it.
fn cited_in_place(world: &World, name: &[&str]) -> String {
    world.write("work/private/id-scan.pdf", b"%PDF example scan\n");
    let hasher = "if command -v shasum >/dev/null; then shasum -a 256 \"$PWD/private/id-scan.pdf\"; \
                  else sha256sum \"$PWD/private/id-scan.pdf\"; fi";
    let list = run(world.sh("work", hasher));
    piped(world.evid("work", [&["add", "-"], name].concat()), &list.stdout)
}

// A thing deliberately left where it lies can be cited by that place and the hash of its bytes
// with no second copy made; every such line carries in itself a mark that the bytes are not held,
// so that it can be told at a glance from a line to a held original; and a later check says
// exactly one of: same bytes at the same place, same bytes at another place, bytes changed, gone,
// or could not look.
#[test]
fn e017_a_thing_left_in_place_is_checked_as_same_changed_gone_or_not_looked_at() {
    let world = project();
    let cite = cited_in_place(&world, &["--name", "id-scan.pdf.sha256"]);
    assert!(cite.contains(".sha256"), "{cite}");
    let kept = world.listing("work/.evid");
    assert!(!kept.contains("id-scan.pdf.") || !kept.contains(".pdf\n"), "{kept}");
    let checked = |end: i32| {
        let said = evid(&world, &["check", &cite]);
        assert_eq!(said.end, End::Exit(end), "{said:?}");
        said.out().split_once('\n').map_or("", |parts| parts.1).to_owned() + said.err()
    };
    let same = checked(0);
    world.write("work/private/id-scan.pdf", b"%PDF edited\n");
    let changed = checked(1);
    fs::remove_file(world.path("work/private/id-scan.pdf")).unwrap();
    let gone = checked(1);
    world.take_away("work/private");
    let unseen = checked(3);
    assert!(same != changed && changed != gone && gone != unseen, "{same}{changed}{gone}{unseen}");
}

// every such line carries in itself a mark that the bytes are not held
#[test]
fn e017_who_forgets_the_mark_is_told_at_once_that_the_file_is_not_held() {
    let world = project();
    world.write("work/private/id-scan.pdf", b"%PDF\n");
    let line = "shasum -a 256 \"$PWD/private/id-scan.pdf\" | evid add -";
    let said = run(world.sh("work", line));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.err().contains("--name FILE.sha256"), "{said:?}");
    let held = run(world.sh("work", "echo bytes that are held | evid add -"));
    assert!(!held.err().contains("--name FILE.sha256"), "{held:?}");
}

// `shasum` writes the name of such a file with a sign before its line, and each backslash twice.
#[test]
fn a_name_with_a_backslash_is_looked_at_like_any_other() {
    let world = project();
    world.write("work/a\\b.txt", b"one\n");
    let line = "(shasum -a 256 \"$PWD\"/a*b.txt || sha256sum \"$PWD\"/a*b.txt) 2>/dev/null | \
                evid add - --name h.sha256";
    let cite = cite(&run(world.sh("work", line)));
    assert_eq!(evid(&world, &["check", &cite]).end, End::Exit(0));
    world.write("work/a\\b.txt", b"two\n");
    assert_eq!(evid(&world, &["check", &cite]).end, End::Exit(1));
}

/// A store in which the name that the stream is to get is taken by a damaged file.
fn name_taken(once: &[u8]) -> (World, String, Said) {
    let world = project();
    name_taken_in(world, once)
}

fn name_taken_in(world: World, once: &[u8]) -> (World, String, Said) {
    let file = format!("export.{}.txt", digits(&world, once));
    world.write(&format!("work/.evid/T/{file}"), b"something else");
    let words = ["add", "-", "--name", "export.txt", "--in", "T"];
    let said = run_with_stdin(world.evid("work", words), once);
    (world, file, said)
}

// After any refusal or failure that comes once bytes from a stream have been received or a command
// has run, those bytes are whole on disk, together with the time they were really taken, at a
// place that the answer names and that only the one who ran it can read, and they can be stored
// later with that time.
#[test]
fn e018_a_refused_stream_lies_whole_where_the_answer_says_and_can_be_stored_later() {
    let once: &[u8] = b"one-time export\n";
    let world = project();
    // The store at home takes nothing either.
    world.write("home/.evid", b"no folder\n");
    let (world, _, said) = name_taken_in(world, once);
    assert_eq!(said.end, End::Exit(3), "{said:?}");
    let all = [said.out(), said.err()].concat();
    let piece = all.split('"').find(|p| fs::read(p).is_ok_and(|b| b == once));
    let piece = piece.unwrap_or_else(|| panic!("no place with the bytes is named: {said:?}"));
    assert_eq!(fs::metadata(piece).unwrap().permissions().mode() & 0o077, 0);
    let time = fs::File::open(piece).unwrap();
    time.set_modified(moment("2020-05-03T16:00:00Z")).unwrap();
    let later = add(&world, &[piece, "--in", "later", "--name", "export.txt"]);
    assert_eq!(read(&world, &format!("work/{later}")), once);
    assert!(looks(&world, &later)[0]["dated"].as_str().unwrap().starts_with("2020-05-03T16:00"));
}

// those bytes are whole on disk, together with the time they were really taken, at a place that
// the answer names
#[test]
fn e018_a_name_taken_by_a_damaged_file_sends_the_stream_home() {
    let once: &[u8] = b"one-time export\n";
    let (world, file, said) = name_taken(once);
    assert_eq!(said.end, End::Exit(3), "{said:?}");
    assert_eq!(said.out(), format!("~/.evid/T/{file}\n"), "{said:?}");
    assert_eq!(read(&world, &format!("home/.evid/T/{file}")), once);
}

// After any refusal or failure that comes once bytes from a stream have been received or a command
// has run, those bytes are whole on disk, together with the time they were really taken, at a
// place that the answer names
#[test]
fn e018_output_of_a_command_whose_place_closed_under_it_is_named() {
    let world = project();
    let words = ["add", "--in", "C", "--", "sh", "-c", "echo only once; chmod 500 .evid/C"];
    let said = evid(&world, &words);
    world.set_mode("work/.evid/C", 0o700);
    assert_ne!(said.end, End::Exit(0), "{said:?}");
    let all = [said.out(), said.err()].concat();
    let mut held = Vec::new();
    for store in ["work/.evid/C", "home/.evid/C"] {
        let entries = fs::read_dir(world.path(store)).into_iter().flatten().flatten();
        let whole = entries.filter(|e| fs::read(e.path()).is_ok_and(|b| b == b"only once\n"));
        held.extend(whole.map(|e| e.file_name().into_string().unwrap()));
    }
    assert!(!held.is_empty(), "the bytes are nowhere: {said:?}");
    assert!(held.iter().any(|name| all.contains(name.as_str())), "{held:?} not named: {said:?}");
}

/// Adds a note and opens it again, best of three, in another place than all the rest.
fn quickest(world: &World) -> Duration {
    let timed = |n: u32| {
        world.write("work/note.txt", format!("note {n} {}\n", "x".repeat(3000)).as_bytes());
        let start = Instant::now();
        let cite = add(world, &["note.txt", "--in", "other"]);
        ok(world, &["cat", &cite]);
        start.elapsed()
    };
    (0..3).map(timed).min().unwrap()
}

/// The first bytes of the hash of a text, as digits.
fn hash(text: &str, bytes: usize) -> String {
    Sha256::digest(text).iter().take(bytes).map(|byte| format!("{byte:02x}")).collect()
}

/// So many notes of another computer in a place, as it would have written them, each of a file
/// of its own that is not there any more.
fn earlier(world: &World, place: &str, count: usize) {
    let line = |n: usize| {
        let (own, minute) = (format!("file {n}"), n / 60 % 60);
        let (short, sha) = (hash(&own, 8), hash(&own, 32));
        let at =
            format!("2025-05-{:02}T{:02}:{minute:02}:{:02}", 1 + n / 86_400, n / 3600 % 24, n % 60);
        let rest = format!(
            "\"kind\":\"came\",\"at\":\"{at}.000+00:00\",\"evid\":\"0.1.0+0\",\"by\":\"ben\",\
             \"file\":\"{place}/letter-{n}.{short}.txt\",\"sha256\":\"{sha}\",\"size\":99,\
             \"name\":\"letter {n}.txt\",\"path\":\"/home/ben/Documents/letters/2025/letter {n}.txt\",\
             \"dated\":\"{at}.000+00:00\",\"from\":\"https://example.org/letters/{n}\",\
             \"when\":\"{at}.000+00:00\"}}"
        );
        format!("{{\"id\":\"{}\",{rest}\n", hash(&rest, 8))
    };
    let lines: String = (0..count).map(line).collect();
    world.write(&format!("work/.evid/{place}/notes.ben@desk-1234.jsonl"), lines.as_bytes());
}

/// The same bytes were in thousands of places, each time under another name, and lie in one of them
/// still. That is no more work than as many things of which each has bytes of its own.
#[test]
fn the_same_bytes_under_thousands_of_names_do_not_slow_a_question_about_one() {
    let (same, own) = (project(), project());
    for world in [&same, &own] {
        world.write("work/small.txt", b"the same small thing\n");
        ok(world, &["add", "small.txt", "--in", "other"]);
        earlier(world, "bulk", 10_000);
    }
    let sha = "9999999999999999999999999999999999999999999999999999999999999999";
    let notes = same.path("work/.evid/bulk/notes.ben@desk-1234.jsonl");
    let lines = fs::read_to_string(&notes).unwrap();
    let digits = digits(&same, b"the same small thing\n");
    let one = |(n, line): (usize, &str)| {
        let (_, rest) = line.split_once("\"kind\"").unwrap();
        let (begin, end) = rest.split_once("\"file\":\"").unwrap();
        let (_, end) = end.split_once("\",\"size\"").unwrap();
        let file = format!("\"file\":\"bulk/{n}/small.{digits}.txt\",\"sha256\":\"{digits}");
        let rest = format!("\"kind\"{begin}{file}{}\",\"size\"{end}", sha.get(16..).unwrap());
        format!("{{\"id\":\"{}\",{rest}\n", hash(&rest, 8))
    };
    let lines: String = lines.lines().enumerate().map(one).collect();
    fs::write(&notes, lines).unwrap();
    let time = |world: &World| {
        let start = Instant::now();
        let said = ok(world, &["ls", "other/small.txt"]);
        assert!(said.out().contains(&format!("small.{digits}.txt")), "{said:?}");
        start.elapsed()
    };
    let time = |world: &World| (0..3).map(|_| time(world)).min().unwrap();
    let (same, own) = (time(&same), time(&own));
    assert!(same < own * 4 + Duration::from_secs(1), "{same:?} the same, {own:?} each its own");
}

/// How much memory evid held at most with these words, in MB, as the system counts it.
fn memory(world: &World, words: &str) -> u64 {
    let code = "import resource as r, subprocess as s, sys\n\
                s.run(['evid', *sys.argv[1:]], check=True, stdout=s.DEVNULL, stderr=s.DEVNULL)\n\
                most = r.getrusage(r.RUSAGE_CHILDREN).ru_maxrss\n\
                print(most // (1000 if sys.platform == 'linux' else 1_000_000))";
    let said = run(world.sh("work", &format!("python3 -I -c \"{code}\" {words}")));
    said.out().trim().parse().unwrap_or_else(|_| panic!("{said:?}"))
}

// With thousands of earlier hand-overs and a collection of more than a gigabyte present, storing or
// opening one small thing elsewhere stays within a fixed bound of time and memory that does not
// grow with what is stored elsewhere, also with two dozen running at once.
#[test]
fn e019_thousands_of_hand_overs_and_a_gigabyte_elsewhere_do_not_slow_one_small_thing() {
    let empty = project();
    let full = project();
    for n in 0..3000 {
        full.write(&format!("work/many/f{n}.txt"), format!("file {n}\n").as_bytes());
    }
    ok(&full, &["add", "many", "--in", "bulk"]);
    let big = fs::File::create(full.path("work/.evid/bulk/film.0000000000000001.bin")).unwrap();
    big.set_len(2 << 30).unwrap();
    let (small, large) = (quickest(&empty), quickest(&full));
    assert!(large < small * 4 + Duration::from_millis(250), "{small:?} empty, {large:?} full");

    let start = Instant::now();
    let notes = (0..24).map(|n| {
        full.write(&format!("work/n{n}.txt"), format!("agent {n}\n").as_bytes());
        full.evid("work", ["add".to_owned(), format!("n{n}.txt"), "--in=crowd".to_owned()])
    });
    for said in common::at_once(notes.collect::<Vec<_>>()) {
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    assert!(start.elapsed() < small * 48 + Duration::from_secs(1), "{:?}", start.elapsed());

    // Beside a hundred thousand notes all of them are looked at, and few are held.
    earlier(&full, "bulk", 100_000);
    let large = quickest(&full);
    assert!(large < small * 4 + Duration::from_millis(1500), "{small:?} empty, {large:?} full");
    for world in [&empty, &full] {
        world.write("work/one.txt", b"one small thing\n");
    }
    let ceiling = common::ceiling("MB of memory") as u64;
    for words in [
        "add one.txt --in other",
        "cat other/one.txt",
        "cat one.txt",
        "ls other",
        "check --in other",
    ] {
        let (small, large) = (memory(&empty, words), memory(&full, words));
        assert!(large <= ceiling, "evid {words}: {small} MB empty, {large} MB full");
    }
}

/// One broken sign in a big log: nobody can say that words are not in it, and so it is read another
/// way than others, but part by part as they are.
#[test]
fn a_big_log_with_a_broken_sign_is_not_held_whole() {
    let world = project();
    let line = b"{\"at\": \"09:00\", \"text\": \"the worker took a request of the heron\"}\n";
    let lines = line.repeat((90 << 20) / line.len());
    for name in ["a.log", "b.jsonl"] {
        world.write(
            &format!("work/{name}"),
            &[&lines, b"{\"text\": \"Z\xfcrich\"}\n".as_slice()].concat(),
        );
        for words in [format!("add {name} --in {name}"), format!("search Zürich --in {name}")] {
            let held = memory(&world, &words);
            assert!(held < 90, "evid {words}: {held} MB");
        }
    }
}

// After a large existing collection is taken in, the place it came from is unchanged, every item
// there compares byte for byte equal to a stored one with matched and total counts reported, and
// taking it in again stores nothing new.
#[test]
fn e020_a_folder_taken_in_twice_is_complete_unchanged_and_not_stored_again() {
    let world = project();
    let body = |n: u32| format!("letter {}\n", n % 290).into_bytes();
    for n in 0..300 {
        world.write(&format!("work/old-mail/{}/m{n}.eml", n % 3), &body(n));
    }
    let source = world.listing("work/old-mail");
    let first = ok(&world, &["add", "old-mail", "--in", "mail", "--json"]);
    assert_eq!(things(&first).len(), 300, "{}", say(&first));
    for thing in things(&first) {
        let stored = read(&world, &format!("work/.evid/{}", thing["file"].as_str().unwrap()));
        assert_eq!(stored, fs::read(thing["path"].as_str().unwrap()).unwrap());
    }
    let originals = |listing: String| listing.lines().filter(|l| l.ends_with(".eml")).count();
    let held = originals(world.listing("work/.evid/mail"));
    let second = ok(&world, &["add", "old-mail", "--in", "mail", "--json"]);
    assert_eq!(originals(world.listing("work/.evid/mail")), held);
    assert!(say(&second).contains("300 already here"), "{}", say(&second));
    assert!(say(&second).contains("0 new"), "{}", say(&second));
    assert_eq!(world.listing("work/old-mail"), source);
    assert_eq!(read(&world, "work/old-mail/1/m1.eml"), body(1));
}

// every item there compares byte for byte equal to a stored one with matched and total counts
// reported
#[test]
fn e020_what_of_a_collection_was_not_taken_in_is_named() {
    let world = project();
    world.write("work/old-mail/a.eml", b"a\n");
    world.write("work/aside/b.eml", b"b\n");
    std::os::unix::fs::symlink(world.path("work/aside"), world.path("work/old-mail/link")).unwrap();
    let said = evid(&world, &["add", "old-mail", "--json"]);
    assert!(say(&said).contains("old-mail/link"), "{said:?}");
    assert_eq!(things(&said).len(), 1, "{said:?}");
}

/// A store as an older build left it, written by hand after format.md.
fn old_store(world: &World) -> (String, String) {
    let bytes = "memo of an older day\nsecond line\n";
    let hex = digits(world, bytes.as_bytes());
    let line = "if command -v shasum >/dev/null; then shasum -a 256; else sha256sum; fi";
    let sha = run_with_stdin(world.sh("work", line), bytes.as_bytes())
        .out()
        .get(..64)
        .unwrap()
        .to_owned();
    let file = format!("T/memo.{hex}.txt");
    let body = format!(
        "\"kind\":\"came\",\"at\":\"2020-05-03T18:20:05.113+02:00\",\"evid\":\"0.0.1+old\",\
         \"file\":\"{file}\",\"sha256\":\"{sha}\",\"size\":{},\"name\":\"memo.txt\"}}",
        bytes.len()
    );
    let note = format!("\n{{\"id\":\"{}\",{body}\n", digits(world, body.as_bytes()));
    world.write(&format!("work/.evid/{file}"), bytes.as_bytes());
    world.set_mode(&format!("work/.evid/{file}"), 0o400);
    for notes in ["T", ".notes"] {
        world.write(&format!("work/.evid/{notes}/notes.ana@old-1a2b.jsonl"), note.as_bytes());
    }
    (file, hex)
}

// After the tool is replaced by a newer version, every original is still there with the same bytes
// and every line to cite written under an older version still opens the same bytes.
#[test]
fn e022_a_store_and_citations_of_an_older_build_still_open() {
    let world = project();
    let (file, hex) = old_store(&world);
    let bytes = b"memo of an older day\nsecond line\n";
    let long = format!(".evid/{file}");
    for line in [long.clone(), format!(".evid/{hex}"), hex.clone(), "T/memo.txt".to_owned()] {
        assert_eq!(ok(&world, &["cat", &line]).stdout, bytes, "{line}");
    }
    assert_eq!(ok(&world, &["cat", &format!("{long}#2")]).stdout, b"second line\n");
    ok(&world, &["check", &format!("{long}#2 \"second line\"")]);
    ok(&world, &["check"]);
    world.write("work/new.txt", b"new\n");
    add(&world, &["new.txt", "--in", "T"]);
    assert_eq!(read(&world, &format!("work/{long}")), bytes);
}

// An empty file or empty output is stored and reported as empty, two empty things from different
// origins stay two separately recorded sightings that are not reported as the same document
#[test]
fn e023_two_empty_outputs_are_two_sightings_and_not_one_document() {
    let world = project();
    let first = ok(&world, &["add", "--in", "a", "--json", "--", "true"]);
    let second = ok(&world, &["add", "--in", "b", "--json", "--", "printf", ""]);
    for said in [&first, &second] {
        assert_eq!(things(said)[0]["size"], 0, "{said:?}");
        assert!(!things(said)[0]["doubts"].as_array().unwrap().is_empty(), "{said:?}");
    }
    assert!(!say(&second).contains(".evid/a/"), "{second:?}");
    let ran = |place: &str| things(&ok(&world, &["ls", place, "--json"]))[0]["ran"].clone();
    assert_eq!((ran("a")[0].clone(), ran("b")[0].clone()), ("true".into(), "printf".into()));
}

// and a collection with nothing in it raises no alarm.
#[test]
fn e023_a_store_with_nothing_in_it_raises_no_alarm() {
    let world = project();
    for words in [["ls", "--json"], ["check", "--json"]] {
        let said = evid(&world, &words);
        assert_ne!(said.end, End::Exit(1), "{said:?}");
        assert_eq!(said.json()["missed"], serde_json::json!([]), "{said:?}");
    }
}

// A citation made when a page is stored leads, with the net unreachable and the page since changed,
// to the same bytes that were read, found as a plain file on the disk.
#[test]
fn e025_the_citation_of_a_page_still_names_the_plain_file_with_mondays_bytes() {
    let world = project();
    let from = ["--from", "https://unreachable.invalid/terms"];
    world.write("work/terms.html", b"<p>Monday</p>\n");
    let monday = add(&world, &[&["terms.html"][..], &from].concat());
    world.write("work/terms.html", b"<p>Friday</p>\n");
    let friday = add(&world, &[&["terms.html"][..], &from].concat());
    assert_ne!(monday, friday);
    assert_eq!(read(&world, &format!("work/{monday}")), b"<p>Monday</p>\n");
    ok(&world, &["check", &monday]);
}

// A correction attached to a stored thing changes neither its bytes nor the first note, which stays
// readable beside it; it is shown to anyone who fetches the thing or checks a citation of it by any
// line written before or after the correction
#[test]
fn e026_a_correction_is_shown_beside_the_unchanged_first_note() {
    let world = project();
    world.write("work/statement.pdf", b"%PDF statement example\n");
    let before = add(&world, &["statement.pdf", "--in", "W", "--from", "query page"]);
    let id = looks(&world, &before)[0]["id"].as_str().unwrap().to_owned();
    ok(&world, &["add", &id, "--wrong", "really the export interface"]);
    let after = add(&world, &["statement.pdf", "--in", "W", "--from", "export interface"]);
    for line in [&before, &after] {
        let fetched = ok(&world, &["cat", line]);
        assert_eq!(fetched.stdout, b"%PDF statement example\n");
        assert!(fetched.err().contains("really the export interface"), "{fetched:?}");
        let checked = evid(&world, &["check", line, "--json"]);
        assert!(say(&checked).contains("really the export interface"), "{checked:?}");
    }
    let all = looks(&world, &before);
    assert!(all.iter().any(|l| l["from"] == "query page" && l["id"] == id.as_str()), "{all:?}");
}

// and a withdrawn thing opened by its old line says that it was withdrawn, with which hand-over and
// why.
#[test]
fn e026_a_withdrawn_thing_says_so_when_its_old_line_is_opened() {
    let world = project();
    world.write("work/a.txt", b"a\n");
    let line = add(&world, &["a.txt"]);
    ok(&world, &["add", &line, "--wrong", "the wrong account"]);
    let fetched = evid(&world, &["cat", &line]);
    assert!(fetched.err().contains("the wrong account"), "{fetched:?}");
    let at = things(&ok(&world, &["ls", &line, "--json"]))[0]["at"].as_str().unwrap().to_owned();
    assert!(fetched.err().contains(at.get(..10).unwrap()), "{fetched:?}");
}

// A file is stored without anyone having to state whether it is an original from outside; where its
// origin is unknown or it was made by the storer the record says exactly that
#[test]
fn e027_nothing_asks_whether_it_is_an_original_and_no_origin_is_made_up() {
    let world = project();
    world.write("work/voice.txt", b"what was said\n");
    let unknown = add(&world, &["voice.txt", "--in", "a"]);
    let made = add(&world, &["voice.txt", "--in", "b", "--from", "typed by me"]);
    assert!(looks(&world, &unknown)[0]["from"].is_null());
    assert_eq!(looks(&world, &made)[0]["from"], "typed by me");
}

// one written sentence says which data is the tool's own worked-out data
#[test]
fn e027_what_evid_worked_out_lies_in_the_dot_number_folders_and_can_be_made_again() {
    let world = project();
    world.write("work/page.html", b"<p>caf&eacute; table</p>\n");
    let cite = add(&world, &["page.html"]);
    assert!(world.listing("work/.evid").contains(".text-4/inbox/page."));
    fs::remove_dir_all(world.path("work/.evid/.text-4")).unwrap();
    ok(&world, &["search", "table"]);
    assert!(world.listing("work/.evid").contains(".text-4/inbox/page."));
    ok(&world, &["check", &cite]);
}

fn chat(edited: &str, more: u32) -> Vec<u8> {
    let line = |n: u32| match n {
        88 => format!("{{\"n\":88,\"text\":\"{edited}\"}}\n"),
        _ => format!("{{\"n\":{n},\"text\":\"line {n}\"}}\n"),
    };
    (1..=90 + more).map(line).collect::<String>().into_bytes()
}

// In a record that grows by lines, each line can be cited by itself, a line that changed stands as
// a second version beside the first, withdrawing and handing the record in again loses no line and
// leaves it in the answer to what is newest, a line cited under the wrong record does not open and
// is reported bad, and a citation that matches only an earlier version of a line is reported as
// older, exactly as for a citation of a whole file.
#[test]
fn e028_a_citation_of_an_edited_line_is_reported_as_older_and_both_stay() {
    let world = project();
    world.write("work/chat.jsonl", &chat("meet at nine", 0));
    let day1 = add(&world, &["chat.jsonl", "--in", "c", "--when", "2020-05-01"]);
    let line = format!("{day1}#88");
    let alone = ok(&world, &["cat", &line]).stdout;
    assert_eq!(alone, b"{\"n\":88,\"text\":\"meet at nine\"}\n");
    world.write("work/chat.jsonl", &chat("meet at ten", 5));
    let day2 = add(&world, &["chat.jsonl", "--in", "c", "--when", "2020-05-02"]);
    let said = ok(&world, &["check", &format!("{line} \"meet at nine\""), "--json"]);
    let newer = day2.get(day2.len() - 22..day2.len() - 6).unwrap();
    assert!(say(&said).contains(newer), "{said:?}");
    assert_eq!(things(&ok(&world, &["ls", "c", "--json"])).len(), 2);
    let latest = ok(&world, &["check", &format!("{day2}#88 \"meet at ten\""), "--json"]);
    assert!(
        !say(&latest).contains(day1.get(day1.len() - 22..day1.len() - 6).unwrap()),
        "{latest:?}"
    );
}

// withdrawing and handing the record in again loses no line and leaves it in the answer to what is
// newest, a line cited under the wrong record does not open and is reported bad
#[test]
fn e028_a_record_withdrawn_and_handed_in_again_is_whole_and_newest() {
    let world = project();
    world.write("work/chat.jsonl", &chat("meet at nine", 0));
    add(&world, &["chat.jsonl", "--in", "c"]);
    ok(&world, &["add", "c/chat.jsonl", "--wrong", "cut off"]);
    add(&world, &["chat.jsonl", "--in", "c"]);
    assert_eq!(ok(&world, &["cat", "c/chat.jsonl"]).stdout, chat("meet at nine", 0));
    world.write("work/other.jsonl", b"{\"n\":1,\"text\":\"elsewhere\"}\n");
    let other = add(&world, &["other.jsonl", "--in", "c"]);
    let said = evid(&world, &["check", &format!("{other}#88 \"meet at nine\""), "--json"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert_ne!(things(&said)[0]["words"], "there", "{said:?}");
}

// When the same message, mail or article comes again in different bytes, each delivery is stored as
// it came, and any statement that two stored things are the same item names the rule
#[test]
fn e029_the_same_mail_with_one_more_header_is_kept_twice_and_not_called_the_same() {
    let world = project();
    let mail = "Message-ID: <1@example.org>\nSubject: hi\n\nhello\n";
    let again = format!("X-Seen: relay\n{mail}");
    world.write("work/a/m.eml", mail.as_bytes());
    world.write("work/b/m.eml", again.as_bytes());
    let first = add(&world, &["a/m.eml", "--in", "one"]);
    let said = ok(&world, &["add", "b/m.eml", "--in", "two", "--json"]);
    let second = things(&said)[0]["cite"].as_str().unwrap().to_owned();
    assert_eq!(read(&world, &format!("work/{first}")), mail.as_bytes());
    assert_eq!(read(&world, &format!("work/{second}")), again.as_bytes());
    assert!(!say(&said).contains(".evid/one/"), "{said:?}");
}

// After the same bytes have been handed over several times and some looks brought nothing new, the
// bytes are on disk once, every look can still be found with its time, and the answer to what is
// newest shows the thing once.
#[test]
fn e031_thirty_looks_are_one_file_one_newest_and_thirty_times() {
    let world = project();
    world.write("work/page.txt", b"unchanged\n");
    let days: Vec<String> = (1..=30).map(|d| format!("2020-04-{d:02}")).collect();
    for day in &days {
        add(&world, &["page.txt", "--in", "p", "--when", day]);
    }
    let files = world.listing("work/.evid/p");
    assert_eq!(files.lines().filter(|l| l.starts_with("page.")).count(), 1, "{files}");
    assert_eq!(things(&ok(&world, &["ls", "p", "--json"])).len(), 1);
    let mut seen: Vec<String> =
        looks(&world, "p/page.txt").iter().map(|l| l["when"].as_str().unwrap().into()).collect();
    seen.sort();
    assert_eq!(seen, days);
}

// After good bytes are handed over for a thing whose stored copy no longer matches its hash, the
// stored bytes match the hash again or the answer is a refusal that names the damage; it is never a
// plain 'already stored'.
#[test]
fn e032_good_bytes_for_a_damaged_copy_are_answered_with_the_damage() {
    let world = project();
    world.write("work/scan.pdf", b"%PDF good example\n");
    let cite = add(&world, &["scan.pdf", "--in", "s"]);
    let stored = format!("work/{cite}");
    world.flip_bit(&stored, 40);
    let said = evid(&world, &["add", "scan.pdf", "--in", "s", "--json"]);
    if read(&world, &stored) != b"%PDF good example\n" {
        assert_eq!(said.end, End::Exit(3), "{said:?}");
        let named = [say(&said), said.json()["missed"].to_string()].concat();
        assert!(named.contains(cite.get(cite.len() - 20..).unwrap()), "{said:?}");
        assert!(things(&said).is_empty(), "{said:?}");
    }
}

// When a later version of a name is stored without an origin, the answer says that it has none, the
// earlier version still shows its own origin, and that origin is not shown as the origin of the new
// version.
#[test]
fn e033_the_origin_of_the_old_version_is_not_lent_to_the_new_one() {
    let world = project();
    let address = "https://example.org/rates";
    world.write("work/rates.html", b"rates 1\n");
    let old = add(&world, &["rates.html", "--from", address]);
    world.write("work/rates.html", b"rates 2\n");
    let said = ok(&world, &["add", "rates.html", "--json"]);
    assert!(things(&said)[0]["from"].is_null(), "{said:?}");
    assert!(say(&said).contains("--from") && !say(&said).contains(address), "{said:?}");
    let new = things(&said)[0]["cite"].as_str().unwrap().to_owned();
    assert!(!ok(&world, &["cat", &new]).err().contains(address));
    assert!(ok(&world, &["cat", &old]).err().contains(address));
    let file = new.strip_prefix(".evid/").unwrap();
    assert!(looks(&world, &new).iter().filter(|l| l["file"] == file).all(|l| l["from"].is_null()));
}

// A record of a look handed over after the fact is stored with the time the look was made, marked
// as reported by whoever handed it over, and the looks at one origin can be read in order of that
// time from the plain folder.
#[test]
fn e034_a_look_reported_later_keeps_its_time_and_who_reported_it() {
    let world = project();
    world.write("work/look.txt", b"nothing new\n");
    for day in ["2020-05-03 16:00", "2020-05-02 16:00"] {
        let mut command =
            world.evid("work", ["add", "look.txt", "--in", "o", "--when", day, "--from", "portal"]);
        command.env("EVID_BY", "agent-1");
        assert_eq!(run(command).end, End::Exit(0));
    }
    let notes = run(world.sh("work", "cat .evid/o/notes.*.jsonl"));
    let lines: Vec<Value> = notes
        .out()
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut told: Vec<(&str, &str)> =
        lines.iter().map(|l| (l["when"].as_str().unwrap(), l["by"].as_str().unwrap())).collect();
    told.sort();
    assert_eq!(told, [("2020-05-02 16:00", "agent-1"), ("2020-05-03 16:00", "agent-1")]);
    assert!(lines.iter().all(|l| l["at"].as_str().unwrap() > "2025"), "{notes:?}");
}

// When one stored thing or one collection cannot be read, a check still reports every other one,
// and reports the unreadable one as 'could not look' and not as good or bad.
#[test]
fn e035_one_unreadable_of_fifty_gets_its_own_verdict_and_the_others_theirs() {
    let world = project();
    for n in 0..50 {
        world.write(&format!("work/many/f{n}.txt"), format!("file {n}\n").as_bytes());
    }
    let said = ok(&world, &["add", "many", "--in", "m"]);
    world.write("work/report.md", said.out().as_bytes());
    let shut = format!("work/{}", said.out().lines().next().unwrap());
    world.set_mode(&shut, 0o000);
    let checked = evid(&world, &["check", "report.md", "--json"]);
    let count = |word: &str| things(&checked).iter().filter(|t| t["bytes"] == word).count();
    assert_eq!((count("good"), count("could not look")), (49, 1), "{checked:?}");
    assert_eq!(checked.end, End::Exit(3), "{checked:?}");
    let damaged = format!("work/{}", said.out().lines().nth(1).unwrap());
    world.flip_bit(&damaged, 0);
    let store = evid(&world, &["check", "--json"]);
    assert_eq!(store.end, End::Exit(1), "{store:?}");
    assert!(things(&store).iter().any(|t| t["cite"] == damaged.get(5..).unwrap()), "{store:?}");
    assert!(store.json()["missed"].to_string().contains(shut.get(5..).unwrap()), "{store:?}");
}

/// Who hands an original over once more, to add a quote or to put it with another task, does not
/// make an answer of what a failed command printed, nor a whole thing of a piece.
#[test]
fn what_a_failed_command_printed_stays_that_when_it_is_handed_over_again() {
    let world = project();
    let line = "evid add --in T-1 --name orders.txt -- sh -c 'echo total 0; exit 4'";
    let first = run(world.sh("work", line));
    let cite = first.out().trim().to_owned();
    let again = |words: &[&str]| {
        let said = evid(&world, &[&["add", &cite], words].concat());
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        said.out().split(" \"").next().unwrap().trim().to_owned()
    };
    let same = again(&["--in", "T-1", "--quote", "total 0", "--from", "the desk"]);
    let other = again(&["--in", "T-2"]);
    let named = again(&["--in", "T-3", "--name", "orders.txt"]);
    for cite in [&same, &other, &named] {
        world.write("work/report.md", format!("None: {cite} \"total 0\"\n").as_bytes());
        let said = evid(&world, &["check", "report.md"]);
        assert!(said.err().contains("ended with 4"), "{cite}: {said:?}");
    }
    for what in ["T-1/orders.txt", "T-3/orders.txt"] {
        let said = evid(&world, &["cat", what]);
        assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{what}: {said:?}");
    }
    // The same answer of a command that ended well is one.
    let well = run(world.sh("work", &line.replace("exit 4", "exit 0")));
    assert_eq!(well.end, End::Exit(0), "{well:?}");
    assert_eq!(evid(&world, &["cat", "T-1/orders.txt"]).out(), "total 0\n");
    let well = evid(&world, &["add", well.out().trim(), "--in", "T-4"]);
    assert_eq!(evid(&world, &["cat", "T-4/orders.txt"]).out(), "total 0\n", "{well:?}");
}

/// What was passed over in a folder was not stored; and that a command failed does not make one
/// of its outputs less.
#[test]
fn the_sum_counts_what_was_not_stored_and_nothing_else() {
    let world = project();
    world.write("work/f/a.txt", b"one\n");
    world.write("work/f/b.txt", b"two\n");
    let trial = run(world.sh("work", "mkfifo f/p; ln -s . f/back; evid add f --in F --dry-run"));
    assert!(trial.err().contains("f/p") && trial.err().contains("f/back"), "{trial:?}");
    let said = run(world.sh("work", "evid add f --in F"));
    assert!(said.err().contains("2 new, 0 already here, 2 not stored"), "{said:?}");
    let said = run(world.sh("work", "evid add --in G -- sh -c 'echo out; echo err >&2; exit 2'"));
    assert!(said.err().contains("2 new, 0 already here, 0 not stored"), "{said:?}");
    let line = "evid add - none.txt --in H -- sh -c 'echo out; echo err >&2' </dev/null";
    let said = run(world.sh("work", line));
    assert!(said.err().contains("3 new, 0 already here, 1 not stored"), "{said:?}");
}

// Words that are named while several things are stored in one go are confirmed if one of the things
// has them, are kept with each thing that has them and with no other, and leave no doubt on the
// others
#[test]
fn e914_words_relied_on_stay_with_those_things_that_have_them() {
    let world = project();
    world.write("work/ask.sh", b"printf 'available %s\n' 1,204.50; echo 'late today' >&2\n");
    for (name, text) in [("a", "one\n"), ("b", "two\n"), ("c", "one and two\n")] {
        world.write(&format!("work/f/{name}.txt"), text.as_bytes());
    }
    let words = "available 1,204.50";
    let asked = ["ask.sh", "--in", "T-1", "--name", "balance.txt", "--quote", words];
    let asked = [&["add"][..], &asked, &["--", "sh", "ask.sh"]].concat();
    let folder = ["add", "f", "--in", "T-2", "--quote", "one", "--quote", "two"];
    for (line, place, expected) in [
        (
            &asked[..],
            "T-1",
            vec![("ask", vec![]), ("balance", vec![words]), ("balance-STDERR", vec![])],
        ),
        (&folder, "T-2", vec![("a", vec!["one"]), ("b", vec!["two"]), ("c", vec!["one", "two"])]),
    ] {
        let said = evid(&world, line);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        for (line, (_, words)) in said.out().lines().zip(&expected) {
            assert_eq!(line.contains('"'), !words.is_empty(), "{said:?}");
        }
        let mut kept = things(&evid(&world, &["ls", place, "--json"]));
        kept.sort_by_key(|thing| thing["file"].as_str().unwrap().to_owned());
        let kept: Vec<(String, Value)> = kept
            .iter()
            .map(|thing| (thing["name"].as_str().unwrap().to_owned(), thing["quote"].clone()))
            .collect();
        for (name, words) in expected {
            let of_it = kept
                .iter()
                .find(|(own, _)| own.trim_end_matches(".txt").trim_end_matches(".sh") == name);
            let quoted = &of_it.unwrap_or_else(|| panic!("{name}: {kept:?}")).1;
            let quoted = quoted.as_array().cloned().unwrap_or_default();
            assert_eq!(quoted, words, "{name}: {kept:?}");
        }
        let later = evid(&world, &["check", "--in", place, "--json"]);
        assert_eq!((later.end, &later.json()["doubtful"]), (End::Exit(0), &Value::from(0)));
    }
}

// of a command, its output or its errors have to have them, whatever the files stored along with
// it say; and if nothing has them, the answer is no and a doubt stays.
#[test]
fn e914_words_that_only_the_script_has_or_nothing_has_are_a_no_and_leave_a_doubt() {
    let world = project();
    world.write("work/ask.sh", b"echo closed # not: available 12\n");
    world.write("work/a.txt", b"one\n");
    world.write("work/b.txt", b"two\n");
    for (line, place, doubtful) in [
        (&["ask.sh", "--quote", "available 12", "--", "sh", "ask.sh"][..], "T-1", 1),
        (&["a.txt", "b.txt", "--quote", "three"], "T-2", 2),
        (&["a.txt", "b.txt", "--quote", "one", "--quote", "three"], "T-3", 2),
    ] {
        let said = evid(&world, &[&["add", "--in", place], line].concat());
        assert_eq!(said.end, End::Exit(1), "{said:?}");
        let later = evid(&world, &["check", "--in", place, "--json"]);
        assert_eq!(later.json()["doubtful"], doubtful, "{place}: {later:?}");
        let all = things(&later);
        let is_script = |thing: &Value| thing["cite"].as_str().unwrap().contains("/ask.");
        assert!(!all.iter().any(is_script), "{later:?}");
    }
    // Before anything is stored, and run, a trial says the same of files; of a command nobody knows.
    let trial =
        |line: &[&str]| evid(&world, &[&["add", "--in", "T-4", "--dry-run"], line].concat());
    assert_eq!(trial(&["a.txt", "b.txt", "--quote", "one"]).end, End::Exit(0));
    assert_eq!(trial(&["a.txt", "b.txt", "--quote", "three"]).end, End::Exit(1));
    assert_eq!(trial(&["a.txt", "--quote", "closed", "--", "sh", "ask.sh"]).end, End::Exit(0));
}
