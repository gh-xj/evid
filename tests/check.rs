//! Questions about checking: what stands behind a citation, and what a finding of nothing is.
#![cfg(test)]

mod common;

use common::{End, Said, World, run};
use serde_json::{Value, json};
use std::fs;
use std::time::{Duration, Instant};

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`, with the words separated by blanks.
fn evid(world: &World, line: &str) -> Said {
    run(world.evid("work", line.split(' ')))
}

/// Stores these bytes under this name in this place and gives the citation.
fn keep(world: &World, place: &str, name: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/in/{name}"), bytes);
    let said = evid(world, &format!("add in/{name} --in {place}"));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

/// Writes a text into `work` and checks it, as a program would.
fn checked(world: &World, text: &str) -> Said {
    world.write("work/doc.md", text.as_bytes());
    evid(world, "check doc.md --json")
}

fn digits(cite: &str) -> &str {
    cite.split(['.', '/'])
        .find(|p| p.len() == 16 && p.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap()
}

fn other_digit(cite: &str) -> String {
    let digits = digits(cite);
    let last = if digits.ends_with('0') { "1" } else { "0" };
    cite.replace(digits, &format!("{}{last}", digits.get(..15).unwrap()))
}

fn say(said: &Said) -> String {
    said.json()["say"].to_string()
}

// A citation whose hash differs in one character, or whose original has changed or is gone, is
// reported as failing, an untouched citation is confirmed, a stored thing read back equals the
// bytes that went in, and a work folder with some hundred citations is answered within a few
// seconds.
#[test]
fn e083_one_changed_character_among_120_citations_is_found_with_its_place_and_quickly() {
    let world = world();
    let cites: Vec<String> = (0..3)
        .map(|n| keep(&world, "T-1", &format!("{n}.txt"), format!("{n}\n").as_bytes()))
        .collect();
    let mut lines: Vec<String> = (0..120).map(|n| cites[n % 3].clone()).collect();
    lines[56] = other_digit(&lines[56]);
    world.write("work/notes/a.md", lines.join("\n").as_bytes());

    let started = Instant::now();
    let said = evid(&world, "check notes --json");

    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    let all = things(&said);
    let good: Vec<&Value> = all.iter().filter(|t| t["bytes"] == "good").collect();
    let bad: Vec<&Value> = all.iter().filter(|t| t["bytes"] != "good").collect();
    assert_eq!((good.len(), bad.len()), (119, 1), "{said:?}");
    assert_eq!(bad[0]["at"], "notes/a.md:57");
}

// or whose original has changed or is gone, is reported as failing, an untouched citation is
// confirmed, a stored thing read back equals the bytes that went in
#[test]
fn e083_a_changed_or_missing_original_fails_and_a_good_one_reads_back_as_it_went_in() {
    let world = world();
    let bytes = b"a\r\nb\0\xff no end";
    let good = keep(&world, "T-1", "good.bin", bytes);
    let changed = keep(&world, "T-1", "changed.txt", b"changed\n");
    let gone = keep(&world, "T-1", "gone.txt", b"gone\n");
    assert_eq!(run(world.evid("work", ["cat", &good])).stdout, bytes);
    world.flip_bit(&format!("work/{changed}"), 3);
    world.take_away(&format!("work/{gone}"));

    let said = checked(&world, &format!("{good}\n{changed}\n{gone}\n"));

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    let states: Vec<Value> = things(&said).iter().map(|t| t["bytes"].clone()).collect();
    assert_eq!(states, ["good", "damaged", "lost"], "{said:?}");
}

// For every citation the answer states separately whether the bytes were confirmed and whether the
// words relied on were confirmed, names with its place each citation that has no such words, and
// never sums these into one unqualified pass.
#[test]
fn e084_bytes_and_words_are_counted_apart_and_the_four_without_words_are_placed() {
    let world = world();
    let cite = keep(&world, "T-1", "fees.txt", b"the fee is 40 USD\n");
    let text: String = (0..10)
        .map(|n| if n < 6 { format!("{cite} \"fee is 40\"\n") } else { format!("{cite}\n") })
        .collect();

    let said = checked(&world, &text);

    let all = things(&said);
    assert_eq!(all.iter().filter(|t| t["bytes"] == "good").count(), 10, "{said:?}");
    assert_eq!(all.iter().filter(|t| t["words"] == "there").count(), 6, "{said:?}");
    assert_eq!(all.iter().filter(|t| t["words"] == "none given").count(), 4, "{said:?}");
    let plain = evid(&world, "check doc.md");
    let first = plain.out().lines().next().unwrap();
    assert!(["10", "6", "4"].iter().all(|n| first.contains(n)), "{plain:?}");
    let all = format!("{}{}", plain.out(), plain.err());
    for line in 7..=10 {
        assert!(all.contains(&format!("doc.md:{line}")), "{plain:?}");
    }
}

// Where a result is required to state a number, only that whole number satisfies it: a longer
// number, a decimal, a negative, a grouped thousand, a percentage or a fraction containing the
// same digits does not.
#[test]
fn e085_only_a_whole_zero_is_a_zero() {
    let world = world();
    let outputs = ["total 0.", "10", "0.5", "-0", "1,000", "0%", "1/0", "100"];
    let mut text = String::new();
    for (n, output) in outputs.iter().enumerate() {
        let cite = keep(&world, "T-1", &format!("{n}.txt"), format!("{output}\n").as_bytes());
        text += &format!("{cite} \"0\"\n");
    }

    let said = checked(&world, &text);

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    let words: Vec<Value> = things(&said).iter().map(|t| t["words"].clone()).collect();
    assert_eq!(words[0], "there", "{said:?}");
    assert!(words[1..].iter().all(|w| w == "absent"), "{outputs:?} {words:?}");
}

#[test]
// Where a result is required to state a number, only that whole number satisfies it
fn e085_ten_entries_do_not_satisfy_zero_entries() {
    let world = world();
    let ten = keep(&world, "T-1", "ten.txt", b"10 entries found\n");
    let none = keep(&world, "T-1", "none.txt", b"0 entries found\n");

    let said = checked(&world, &format!("{ten} \"0 entries\"\n{none} \"0 entries\"\n"));

    let words: Vec<Value> = things(&said).iter().map(|t| t["words"].clone()).collect();
    assert_eq!(words, ["absent", "there"], "{said:?}");
}

/// Forty exports, each with the word `invoice`, in the place `exports`.
fn forty_exports(world: &World) {
    for n in 0..40 {
        world.write(&format!("work/ex/{n}.txt"), format!("invoice number {n}\n").as_bytes());
    }
    let said = evid(world, "add ex --in exports --when 2026-05-12");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
}

// An empty or zero result yields a citable 'none' only when it states how many things were
// searched, in which places and up to what time
#[test]
fn e086_a_none_says_how_much_was_read_where_until_when_and_names_a_control() {
    let world = world();
    forty_exports(&world);

    let said = evid(&world, "search refund --in exports --json");

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    let say = say(&said);
    for fact in ["40", ".evid/exports", "2026-05-12", "refund", ".evid/exports/"] {
        assert!(say.contains(fact), "no {fact}: {said:?}");
    }
}

// the same search over the same material is shown to find something known to be there
#[test]
fn e086_a_table_whose_lines_begin_with_long_ids_yields_a_none_with_a_control() {
    let world = world();
    let line = |n: u32| {
        let id =
            format!("{n:02}a{n:02}b{n:02}-{n:02}cd-4e{n:02}-8f{n:02}-{n:02}ab{n:02}cd{n:02}ef");
        format!("{{\"id\":\"{id}\",\"at\":\"2031-05-03T18:{n:02}:00Z\",\"shop\":\"bakery\"}}\n")
    };
    keep(&world, "payments", "rows.jsonl", (0..40).map(line).collect::<String>().as_bytes());

    let said = evid(&world, "search refund --in payments --json");

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert!(say(&said).contains(".evid/payments/rows."), "{said:?}");
}

// a control found elsewhere does not count, and a refusal states its reason.
#[test]
fn e086_a_place_where_nothing_can_be_read_gets_no_none_from_a_control_elsewhere() {
    let world = world();
    forty_exports(&world);
    keep(&world, "photos", "x.png", b"\x89PNG\r\n\x1a\n\0\0\0");

    let said = evid(&world, "search refund --in photos --json");

    assert_eq!(said.end, End::Exit(3), "{said:?}");
    assert_eq!(said.json()["answer"], "could not look");
    assert!(!said.json()["say"].as_array().unwrap().is_empty());
}

// counts apart those it could not read as text
#[test]
fn e086_one_unreadable_file_is_named_with_why_and_there_is_no_none() {
    let world = world();
    forty_exports(&world);
    keep(&world, "exports", "locked.pdf", b"%PDF-1.4\0");

    let said = evid(&world, "search refund --in exports --json");

    assert_eq!(said.end, End::Exit(3), "{said:?}");
    let missed = said.json()["missed"].clone();
    assert_eq!(missed.as_array().unwrap().len(), 1, "{said:?}");
    assert!(missed[0]["what"].as_str().unwrap().contains("locked"));
    assert!(!missed[0]["why"].as_str().unwrap().is_empty());
}

// When words found in a kept output are taken as proof, the whole line in which they were found is
// shown with the result
#[test]
fn e087_the_whole_line_is_shown_with_the_found_word() {
    let world = world();
    let cite = keep(&world, "T-1", "s.txt", b"status: not approved\n");
    world.write("work/doc.md", format!("{cite} \"approved\"\n").as_bytes());

    let said = evid(&world, "check doc.md --text");

    assert!(said.out().contains("status: not approved"), "{said:?}");
}

// the writer can require that a whole line equals the expected text character for character.
#[test]
fn e087_an_exact_line_is_required_with_cat_and_grep() {
    let world = world();
    let cite = keep(
        &world,
        "T-1",
        "s.txt",
        b"head\nstatus: not approved\nstatus: approved, later withdrawn\n",
    );
    let exact = |line: u32, want: &str| {
        run(world.sh("work", &format!("evid cat '{cite}#{line}' | grep -qxF '{want}'"))).end
    };

    assert_eq!(exact(2, "status: approved"), End::Exit(1));
    assert_eq!(exact(3, "status: approved"), End::Exit(1));
    assert_eq!(exact(2, "status: not approved"), End::Exit(0));
}

// When a check finds nothing it can examine, it says so in words and gives a machine-readable
// outcome that differs both from 'all confirmed' and from 'a citation is broken'.
#[test]
fn e088_nothing_to_check_is_neither_a_pass_nor_a_failure() {
    let world = world();
    let cite = keep(&world, "T-1", "a.txt", b"a\n");
    world.write("work/plain/n.md", b"no citation here\n");
    world.folder("work/hollow");
    let good = checked(&world, &cite);
    let broken = checked(&world, &other_digit(&cite));
    assert_eq!((good.end, broken.end), (End::Exit(0), End::Exit(1)));

    for folder in ["plain", "hollow"] {
        let said = evid(&world, &format!("check {folder} --json"));
        assert_eq!(said.end, End::Exit(3), "{said:?}");
        assert_eq!(said.json()["answer"], "could not look");
        assert!(!said.json()["say"].as_array().unwrap().is_empty());
    }
}

/// Searches and stores what the search said, as help.txt shows it; gives the citation.
fn keep_finding(world: &World, search: &str) -> String {
    let mut command =
        world.sh("work", &format!("evid search {search} | evid add - --in T-9 --name none.txt"));
    command.env("EVID_BY", "bot-7");
    let said = run(command);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

// A negative finding is stored and citable like any original, together with who searched, the exact
// query, the material searched, how much of it was read and up to what time it reaches, and how the
// search ended
#[test]
fn e089_a_stored_none_holds_query_material_amount_time_searcher_and_end() {
    let world = world();
    forty_exports(&world);

    let cite = keep_finding(&world, "cancellation --in exports");

    let text = run(world.evid("work", ["cat", &cite])).out().to_owned();
    for fact in ["no", "cancellation", "40", ".evid/exports", "2026-05-12"] {
        assert!(text.contains(fact), "no {fact}: {text}");
    }
    assert!(text.starts_with("no"), "{text}");
    assert_eq!(things(&evid(&world, "ls T-9/none.txt --json"))[0]["by"], "bot-7");
    assert_eq!(checked(&world, &cite).end, End::Exit(0));
}

// it is marked as exactly one of: nothing there, could not look, found only after loosening
#[test]
fn e089_nothing_could_not_look_and_loosened_are_told_apart() {
    let world = world();
    keep(&world, "T-1", "mail.txt", b"a notice of renewal\n");

    let nothing = evid(&world, "search zebra --json");
    let blind = evid(&world, "search zebra --in nowhere --json");
    let loose = evid(&world, "search renewal zebra --json");

    assert_eq!(nothing.json()["answer"], "no", "{nothing:?}");
    assert!(things(&nothing).is_empty(), "{nothing:?}");
    assert_eq!(blind.json()["answer"], "could not look", "{blind:?}");
    assert_eq!(loose.json()["answer"], "no", "{loose:?}");
    assert_ne!(things(&loose)[0]["loosened"], "", "{loose:?}");
}

// a later listing shows it as an empty search result made by the searcher, not as an original from
// outside.
#[test]
fn e089_a_listing_shows_a_stored_finding_as_a_search_result_not_as_a_thing_from_outside() {
    let world = world();
    keep(&world, "T-1", "mail.txt", b"a notice of renewal\n");
    let line = ["add", "--in", "T-9", "--name", "none.txt", "--", "evid", "search", "cancellation"];
    let mut search = world.evid("work", line);
    search.env("EVID_BY", "bot-7");
    let found = run(search);
    let cite = found.out().trim_end();

    let listed = things(&evid(&world, "ls T-9 --json"))[0].clone();

    assert_eq!(listed["ran"], json!(["evid", "search", "cancellation"]), "{listed}");
    assert_eq!((&listed["by"], &listed["exit"]), (&json!("bot-7"), &json!(1)), "{listed}");
    let text = evid(&world, &format!("cat {cite}"));
    assert!(text.out().starts_with("no: "), "{text:?}");
}

// Given the words relied on and a stored thing, at storing or later, the answer is exactly one of
#[test]
fn e090_the_four_answers_at_a_later_check() {
    let world = world();
    let page = keep(&world, "T-1", "rules.html", b"<p>Applications close on 1 July</p>");
    let picture = keep(&world, "T-1", "x.png", b"\x89PNG\r\n\x1a\n\0\0\0");
    let text = format!(
        "{page} \"close on 1 July\"\n{page} \"applications CLOSE\"\n{page} \"close on 1 June\"\n{picture} \"June\"\n"
    );

    let said = checked(&world, &text);

    let words: Vec<Value> = things(&said).iter().map(|t| t["words"].clone()).collect();
    assert_eq!(words, ["there", "nearly", "absent", "could not look"], "{said:?}");
    let shown = evid(&world, "check doc.md --text");
    assert!(shown.out().contains("Applications close on 1 July"), "{shown:?}");
}

// absent with the nearest passage shown
#[test]
fn e090_at_storing_absent_words_show_the_nearest_passage_and_stay_recorded() {
    let world = world();
    world.write("work/rules.txt", b"Fees are due monthly.\nApplications close on 1 July.\n");

    let said = run(world.evid(
        "work",
        ["add", "rules.txt", "--in", "T-1", "--quote", "Applications close on 1 June"],
    ));

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert!(said.err().contains("Applications close on 1 July"), "{said:?}");
    let ls = evid(&world, "ls T-1/rules.txt --json");
    assert_eq!(things(&ls)[0]["quote"][0], "Applications close on 1 June", "{ls:?}");
}

// present as written (each place shown with short context)
#[test]
fn e090_each_place_of_the_words_is_shown_with_its_context() {
    let world = world();
    let cite =
        keep(&world, "T-1", "t.txt", b"Alpha pays 40 USD.\n\nMiddle.\n\nBravo pays 40 USD.\n");
    world.write("work/doc.md", format!("{cite} \"pays 40 USD\"\n").as_bytes());

    let said = evid(&world, "check doc.md --text");

    let shown = format!("{}{}", said.out(), said.err());
    assert!(shown.contains("Alpha") && shown.contains("Bravo"), "{said:?}");
}

// Where it can be seen from outside that a search could not run or could not read its target (the
// place does not exist, a file is absent, the tool itself cannot open or read as text what it is
// asked to search
#[test]
fn e091_a_missing_place_a_missing_file_and_unreadable_bytes_are_could_not_look() {
    let world = world();
    keep(&world, "locked", "x.pdf", b"%PDF-1.4\0");

    for line in [
        "search zebra --in nowhere --json",
        "search zebra --in locked --json",
        "add no-such-file --json",
    ] {
        let said = evid(&world, line);
        assert_eq!(said.end, End::Exit(3), "{line}: {said:?}");
        assert_eq!(said.json()["answer"], "could not look", "{line}: {said:?}");
    }
}

/// A query program that prints a header and a zero, writes to its errors and ends with `code`.
fn query(world: &World, code: u8) -> Said {
    let line = format!("echo count; echo 0; echo no-such-field >&2; exit {code}");
    run(world.evid("work", ["add", "--in", "T-1", "--json", "--", "sh", "-c", &line]))
}

// and is never stored or reported as an empty result or as 'none', even when a header line or a
// zero was printed.
#[test]
fn e091_what_a_failed_program_printed_is_marked_as_failed_beside_its_error() {
    let world = world();

    let said = query(&world, 1);

    assert_ne!(said.end, End::Exit(0), "{said:?}");
    let all = things(&said);
    assert!(all[0]["cite"].as_str().unwrap().contains("EXIT1"), "{said:?}");
    assert!(all[1]["cite"].as_str().unwrap().contains("STDERR"), "{said:?}");
}

// the program that ran ended as a failure, or any step of a chain of steps did), the result ends as
// 'could not look' with the error shown
#[test]
fn e091_a_failed_program_ends_as_could_not_look() {
    let world = world();

    let said = query(&world, 1);

    assert_eq!(said.json()["answer"], "could not look", "{said:?}");
}

// the answer says that nothing shows the search could see
#[test]
fn e091_a_zero_from_a_program_that_ended_well_and_wrote_errors_names_these() {
    let world = world();

    let said = query(&world, 0);

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let all = things(&said);
    assert_eq!(all[0]["errors"], all[1]["cite"], "{said:?}");
    let later = things(&evid(&world, "ls T-1 --json"));
    assert!(later.iter().any(|thing| thing["errors"] == all[1]["cite"]), "{later:?}");
}

// and shows whatever the program wrote as error text
#[test]
fn e091_the_error_text_of_a_successful_program_is_shown() {
    let world = world();
    let line = "echo count; echo 0; echo no-such-field >&2";

    let said = run(world.evid("work", ["add", "--in", "T-1", "--", "sh", "-c", line]));

    let answer = format!("{}{}", said.out(), said.err());
    let shown = answer.replace(line, "");
    assert!(shown.contains("no-such-field"), "{said:?}");
}

// an item collected earlier is found by its outside id and can be cited after it has been archived
// or deleted at the place it came from, together with the labels it carried when collected.
#[test]
fn e092_a_deleted_mail_is_found_by_its_id_opens_and_shows_its_labels() {
    let world = world();
    let mail = br#"{"id":"MSG-0309","labels":["junk"],"text":"other"}
{"id":"MSG-0310","labels":["bills"],"text":"pay by friday"}
"#;
    keep(&world, "mail", "may.jsonl", mail);
    fs::remove_file(world.path("work/in/may.jsonl")).unwrap();

    let said = evid(&world, "search MSG-0310 --json");

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let cite = things(&said)[0]["cite"].as_str().unwrap().to_owned();
    let line = run(world.evid("work", ["cat", &cite]));
    assert!(line.out().contains("bills") && !line.out().contains("junk"), "{line:?}");
}

// Every answer, with errors, reasons and doubts (stored with a doubt, could not look and why), is
// available in one documented machine-readable form
#[test]
fn e094_every_command_and_every_error_answers_in_json() {
    let world = world();
    let cite = keep(&world, "T-1", "a.txt", b"a\n");
    world.write("work/doc.md", cite.as_bytes());

    let lines = [
        "ls --json",
        "check --json",
        "check doc.md --json",
        "search a --json",
        "cat nothing.txt --json",
        "add missing --json",
        "frobnicate --json",
        "ls --nonsense --json",
        "add --json",
    ];
    for line in lines {
        let said = evid(&world, line);
        let json: Value =
            serde_json::from_slice(&said.stdout).unwrap_or_else(|e| panic!("{line}: {e} {said:?}"));
        assert_eq!(End::Exit(json["exit"].as_i64().unwrap() as i32), said.end, "{line}");
        assert!(
            ["yes", "no", "could not look", "not understood"].iter().any(|a| json["answer"] == *a),
            "{line}: {said:?}"
        );
    }
}

// with the same content as the form for people; each distinct outcome has its own result value
#[test]
fn e094_a_doubt_is_in_json_with_every_sentence_of_the_text_form() {
    let (plain, coded) = (world(), world());
    for w in [&plain, &coded] {
        w.write("work/empty.txt", b"");
    }

    let text = evid(&plain, "add empty.txt --in T-1");
    let json = evid(&coded, "add empty.txt --in T-1 --json");

    let doubts = things(&json)[0]["doubts"].clone();
    assert!(!doubts.as_array().unwrap().is_empty(), "{json:?}");
    let said = json.json()["say"].clone();
    let said: Vec<&str> = said.as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    for line in text.err().lines() {
        assert!(said.iter().any(|s| s.contains(line.trim())), "not in say: {line}\n{json:?}");
    }
}

// the order of entries is identical across runs on the same state
#[test]
fn e094_the_same_state_gives_the_same_bytes_twice() {
    let world = world();
    for n in 0..8 {
        keep(
            &world,
            &format!("T-{}", n % 3),
            &format!("{n}.txt"),
            format!("word {n}\n").as_bytes(),
        );
    }
    world.write("work/new.txt", b"");

    for line in [
        "ls --json",
        "ls T-1 --json",
        "search word --json",
        "check --json",
        "add new.txt --dry-run --json",
    ] {
        assert_eq!(evid(&world, line).stdout, evid(&world, line).stdout, "{line}");
    }
}

// A quoted passage is confirmed only when all of it was compared, any part or line left uncompared
// is named and prevents a pass
#[test]
fn e095_a_quote_of_which_only_the_first_line_stands_does_not_pass() {
    let world = world();
    let cite = keep(&world, "T-1", "t.txt", b"first line here\nsomething else\n");

    let said =
        checked(&world, &format!("{cite} \"first line here\nsecond missing\nthird missing\"\n"));

    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert_eq!(things(&said)[0]["words"], "absent");
}

// any part or line left uncompared is named
#[test]
fn e095_the_two_lines_that_are_not_there_are_named() {
    let world = world();
    let cite = keep(&world, "T-1", "t.txt", b"first line here\nsomething else\n");
    world.write(
        "work/doc.md",
        format!("{cite} \"first line here\nsecond missing\nthird missing\"\n").as_bytes(),
    );

    let said = evid(&world, "check doc.md --text --json");

    let answer = said.out();
    assert!(answer.contains("second missing") && answer.contains("third missing"), "{said:?}");
}

// a quote that matches in more than one place or is too short to be telling is reported as such
// with the number of places.
#[test]
fn e095_a_word_in_fourteen_places_is_counted() {
    let world = world();
    let cite = keep(&world, "T-1", "votes.txt", "yes\n".repeat(14).as_bytes());

    let said = checked(&world, &format!("{cite} \"yes\"\n"));

    assert_eq!(things(&said)[0]["places"], 14, "{said:?}");
}

/// A good citation that stands in `T-1`, of a file called `a`.
fn one(world: &World) -> String {
    keep(world, "T-1", "a.txt", b"status: not approved\n")
}

// Every line that was meant as a citation is either confirmed or reported with its place
#[test]
fn e096_a_citation_that_lost_its_end_is_reported_with_its_place() {
    let world = world();
    let cite = one(&world);
    let cut = cite.get(..cite.len() - 8).unwrap();
    let mut lines = vec![cite.clone(); 8];
    lines[3] = cut.to_owned();

    let said = checked(&world, &lines.join("\n"));

    let all = things(&said);
    assert_eq!(all.iter().filter(|t| t["bytes"] == "good").count(), 7, "{said:?}");
    let damaged = all.iter().find(|t| t["at"] == "doc.md:4").unwrap();
    assert!(damaged["cite"].is_null() && damaged["path"].is_string(), "{said:?}");
}

// so that each single-character damage of a good citation shows up
#[test]
fn e096_every_single_character_damage_shows_up() {
    let world = world();
    let cite = one(&world);
    for at in 0..cite.len() {
        let mut damaged = cite.clone().into_bytes();
        damaged[at] = if damaged[at] == b'x' { b'y' } else { b'x' };
        world.write(&format!("work/all/{at:02}.md"), &damaged);
    }

    let said = evid(&world, "check all --json");

    let all = things(&said);
    let silent: Vec<String> = (0..cite.len())
        .filter(|at| {
            let place = format!("all/{at:02}.md:1");
            !all.iter().any(|t| t["at"] == place.as_str() && t["bytes"] != "good")
        })
        .map(|at| format!("{at}: {}x{}", cite.get(..at).unwrap(), cite.get(at + 1..).unwrap()))
        .collect();
    assert!(silent.is_empty(), "not shown:\n{}", silent.join("\n"));
}

// while a body of real citing documents raises no false report.
#[test]
fn e096_citations_in_usual_markup_raise_no_report() {
    let world = world();
    let cite = one(&world);
    let text = format!(
        "See {cite}.\n- ({cite})\n`{cite}`\n[src]({cite}) and <{cite}>\n> **{cite}** \"not approved\"\n{cite}#1, {cite};\n{cite} 「not approved」\n"
    );

    let said = checked(&world, &text);

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(things(&said).iter().all(|t| t["bytes"] == "good"), "{said:?}");
    assert_eq!(things(&said).len(), 9, "{said:?}");
}

// Every confirmed quote is shown together with the text of the original immediately before and
// after it, at least the whole sentence it stands in.
#[test]
fn e097_each_confirmed_quote_is_shown_in_its_whole_sentence() {
    let world = world();
    let cite = keep(&world, "T-1", "t.txt", b"Intro. The fee is not\nrefundable after 30 days of use. Outro.\nA deposit is never returned in cash.\n");
    world.write(
        "work/doc.md",
        format!("{cite} \"refundable after 30 days\"\n{cite} \"returned in\"\n").as_bytes(),
    );

    let said = evid(&world, "check doc.md --text");

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let shown = said.out().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(shown.contains("The fee is not refundable after 30 days of use"), "{said:?}");
    assert!(shown.contains("A deposit is never returned in cash"), "{said:?}");
}

/// A page is cited, then a later copy of it is stored; gives the check of the first citation.
fn after_a_second_copy(world: &World, second: &str) -> Said {
    let first = "<html><body><!--t=1--><p>The fee is 40.</p><p>Old news.</p></body></html>";
    world.write("work/page.html", first.as_bytes());
    let said = evid(world, "add page.html --in T-1 --when 2026-03-01");
    world.write("work/doc.md", format!("{} \"fee is 40\"\n", said.out().trim()).as_bytes());
    world.write("work/page.html", second.as_bytes());
    assert_eq!(evid(world, "add page.html --in T-1 --when 2026-05-01").end, End::Exit(0));
    evid(world, "check doc.md --json")
}

// When a later copy differs from the cited one only in bytes outside its readable text, the answer
// says 'bytes differ, readable text identical'
#[test]
fn e098_a_copy_with_other_markup_is_told_apart_from_one_with_other_text() {
    let (markup, text) = (world(), world());

    let same = after_a_second_copy(
        &markup,
        "<html><body><!--t=2--><p>The fee is 40.</p><p>Old news.</p></body></html>",
    );
    let other = after_a_second_copy(
        &text,
        "<html><body><!--t=1--><p>The fee is 40.</p><p>New news.</p></body></html>",
    );

    assert_eq!((same.end, other.end), (End::Exit(0), End::Exit(0)), "{same:?}");
    assert_eq!(
        (&things(&same)[0]["bytes"], &things(&same)[0]["words"]),
        (&"good".into(), &"there".into())
    );
    let told = |said: &Said| {
        let mut told = say(said);
        for thing in things(said) {
            for key in ["cite", "newer"] {
                told = told.replace(thing[key].as_str().map_or("-none-", digits), "D");
            }
        }
        told
    };
    assert_ne!(told(&same), told(&other), "{same:?}");
}

// The complete query with its conditions is stored with its result so that a changed query gives a
// different record, error output is marked as such beside the result
#[test]
fn e099_the_whole_query_is_recorded_and_errors_are_marked() {
    let world = world();
    for state in ["open", "closed"] {
        let said = run(world.evid(
            "work",
            ["add", "--in", "T-1", "--name", "q.txt", "--", "sh", "-c", "echo 0", state],
        ));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let failed =
        run(world.evid("work", ["add", "--in", "T-2", "--", "sh", "-c", "echo oops >&2; exit 2"]));

    let ls = evid(&world, "ls T-1/q.txt --json");

    let queries: Vec<Value> =
        things(&ls).iter().filter(|t| t["kind"] == "came").map(|t| t["ran"].clone()).collect();
    assert_eq!(queries.len(), 2, "{ls:?}");
    assert_eq!(queries[0], serde_json::json!(["sh", "-c", "echo 0", "open"]));
    assert_eq!(queries[1][3], "closed");
    assert!(failed.out().contains("STDERR"), "{failed:?}");
}

/// Stores what a command printed that is given `closed`, and gives the citation.
fn printed(world: &World, script: &str) -> String {
    let said = run(world.evid("work", ["add", "--in", "T-1", "--", "sh", "-c", script, "closed"]));
    said.out().lines().next().unwrap().to_owned()
}

/// Whether the check says anything more of the citation in line `line`.
fn remarked(said: &Said, line: usize) -> bool {
    let at = format!("doc.md:{line}:");
    say(said).contains(&at)
}

// required words that also occur in the query itself are marked as a possible echo.
#[test]
fn e099_words_relied_on_at_storing_that_stand_in_the_query_are_put_in_doubt() {
    let world = world();
    let add = |quote: &str| {
        let script = "echo \"got: $0\"; echo pl''ain";
        let words =
            ["add", "--in", "T-1", "--quote", quote, "--json", "--", "sh", "-c", script, "closed"];
        things(&run(world.evid("work", words)))[0]["doubts"].as_array().unwrap().len()
    };

    assert_eq!((add("closed"), add("plain")), (1, 0));
}

// required words that also occur in the query itself are marked as a possible echo.
#[test]
fn e099_words_that_stand_in_the_query_are_put_in_doubt() {
    let world = world();
    let cite = printed(&world, "echo \"got: $0\"; echo pl''ain");

    let said = checked(&world, &format!("{cite} \"closed\"\n{cite} \"plain\"\n"));

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(remarked(&said, 1) && !remarked(&said, 2), "{said:?}");
}

// error output is marked as such beside the result, and required words that also occur in the query
// itself are marked as a possible echo.
#[test]
fn e099_a_failed_query_that_repeats_the_word_is_marked_as_failed_and_as_echo() {
    let world = world();
    let cite = printed(&world, "echo \"error near: $0\"; exit 1");

    let said = checked(&world, &format!("{cite} \"closed\"\n{cite} \"error near\"\n"));

    assert!(cite.contains("EXIT1"), "{cite}");
    assert!(say(&said).matches("closed").count() > 0, "no echo mark: {said:?}");
}

/// A draft that names fifty addresses, of which three have something stored behind them.
fn draft(world: &World) {
    for n in 0..3 {
        world.write("work/p.txt", format!("page {n}\n").as_bytes());
        let said = evid(world, &format!("add p.txt --in web --from https://example.org/p/{n:02}"));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let text: String =
        (0..50).map(|n| format!("see https://example.org/p/{n:02} today\n")).collect();
    world.write("work/p.txt", b"page 0\n");
    let cite = evid(world, "add p.txt --in web").out().to_owned();
    world.write("work/draft.md", (cite + &text).as_bytes());
}

// For a given report, every web address and file reference in it that has no stored original behind
// it is listed.
#[test]
fn e100_json_lists_each_of_the_47_addresses_with_nothing_behind_them() {
    let world = world();
    draft(&world);

    let said = evid(&world, "check draft.md --json");

    let listed: Vec<String> =
        things(&said).iter().filter_map(|t| t["from"].as_str().map(str::to_owned)).collect();
    let missing: Vec<String> = (3..50).map(|n| format!("https://example.org/p/{n:02}")).collect();
    assert_eq!(listed, missing, "{said:?}");
}

// For a given report, every web address and file reference in it that has no stored original behind
// it is listed.
#[test]
fn e100_the_text_answer_lists_all_47_addresses_one_by_one() {
    let world = world();
    draft(&world);

    let said = evid(&world, "check draft.md");

    let shown = format!("{}{}", said.out(), said.err());
    let missing = (3..50).filter(|n| !shown.contains(&format!("https://example.org/p/{n:02}")));
    assert_eq!(missing.collect::<Vec<u32>>(), Vec::<u32>::new(), "{said:?}");
}

// The answer for a citation is the same whether it is checked alone or together with any others,
// and a name that does not lead to the cited hash is reported even when that hash exists elsewhere.
#[test]
fn e101_a_name_paired_with_another_files_hash_is_reported_alone_and_in_company() {
    let world = world();
    let other = keep(&world, "T-2", "other.pdf", b"other\n");
    let wrong = format!(".evid/T-1/summary.{}.pdf", digits(&other));
    let good: Vec<String> = (0..9)
        .map(|n| keep(&world, "T-1", &format!("{n}.txt"), format!("{n}\n").as_bytes()))
        .collect();

    let alone = things(&checked(&world, &wrong))[0].clone();
    let together = checked(&world, &format!("{wrong}\n{}\n{other}\n", good.join("\n")));

    assert_ne!(alone["bytes"], "good", "{alone}");
    assert_eq!(things(&together)[0], alone, "{together:?}");
}

/// `terms.html` stored in March; `then` is what happened later.
fn terms(then: &[&str]) -> Vec<Value> {
    let world = world();
    world.write("work/terms.html", b"<p>terms</p>");
    assert_eq!(evid(&world, "add terms.html --in T-1 --when 2026-03-01").end, End::Exit(0));
    if !then.is_empty() {
        run(world.evid("work", then));
    }
    things(&evid(&world, "ls T-1/terms.html --json"))
}

// After a second look at something already stored whose bytes are identical there is a citable fact
// 'seen again at this time, identical', and asked whether a stored thing has changed the tool gives
// three distinct answers
#[test]
fn e102_seen_again_never_looked_and_tried_in_vain_read_differently() {
    let never = terms(&[]);
    let again = terms(&["add", "terms.html", "--in", "T-1", "--when", "2026-05-01"]);
    let vain = terms(&[
        "add",
        "--in",
        "T-1",
        "--name",
        "terms.html",
        "--when",
        "2026-06-01",
        "--",
        "false",
    ]);

    let came = |all: &[Value]| all.iter().filter(|t| t["kind"] == "came").count();
    let failed = |all: &[Value]| {
        all.iter().any(|t| t["exit"] == 1 || t.get("tried").is_some() || t.get("failed").is_some())
    };
    assert_eq!((came(&never), failed(&never)), (1, false), "{never:?}");
    assert_eq!((came(&again), failed(&again)), (2, false), "{again:?}");
    assert!(failed(&vain), "{vain:?}");
    let second = again.iter().filter(|t| t["kind"] == "came").find(|t| t["when"] == "2026-05-01");
    assert_eq!(second.unwrap()["id"].as_str().unwrap().len(), 16, "{again:?}");
}

// its bytes alone suffice to learn whether an identical original is held, where and under which
// names, without storing it again and without anything being recorded by asking.
#[test]
fn e103_a_trial_run_names_every_place_and_name_that_hold_the_bytes() {
    let world = world();
    keep(&world, "T-4", "scan.pdf", b"the scan\n");
    keep(&world, "T-5", "deed.pdf", b"the scan\n");
    world.write("work/loose/scan-copy.pdf", b"the scan\n");
    world.write("work/loose/new.pdf", b"another\n");
    let before = world.listing("");

    let held = evid(&world, "add loose/scan-copy.pdf --dry-run --json");
    let not = evid(&world, "add loose/new.pdf --dry-run --json");

    assert_eq!(world.listing(""), before);
    assert!(held.out().contains("T-4/scan.") && held.out().contains("T-5/deed."), "{held:?}");
    assert!(!not.out().contains("T-4/scan.") && !not.out().contains("T-5/deed."), "{not:?}");
}

/// Two versions of `list.txt` in `T-1`, the later one marked as a mistake. Gives the bytes of the
/// two files of notes as they were before the mark.
fn mistake(world: &World) -> Vec<(String, Vec<u8>)> {
    keep(world, "T-1", "list.txt", b"first\n");
    let bad = keep(world, "T-1", "list.txt", b"second\n");
    let notes: Vec<(String, Vec<u8>)> = world
        .listing("work/.evid")
        .lines()
        .filter(|l| l.ends_with(".jsonl"))
        .map(|l| {
            (format!("work/.evid/{l}"), fs::read(world.path(&format!("work/.evid/{l}"))).unwrap())
        })
        .collect();
    let said = run(world.evid("work", ["add", &bad, "--wrong", "sent by mistake"]));
    assert_eq!((said.end, notes.len()), (End::Exit(0), 2), "{said:?}");
    notes
}

fn newest(world: &World, name: &str) -> Vec<u8> {
    let said = run(world.evid("work", ["cat", name]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.stdout
}

// A decision a person recorded about stored things is still in force after any single file is
// deleted, emptied or replaced by an older copy
#[test]
fn e104_a_mark_survives_the_loss_of_either_file_of_notes() {
    for (which, harm) in
        [(0, "delete"), (0, "empty"), (0, "older"), (1, "delete"), (1, "empty"), (1, "older")]
    {
        let world = world();
        let notes = mistake(&world);
        let (file, older) = &notes[which];
        match harm {
            "delete" => fs::remove_file(world.path(file)).unwrap(),
            "empty" => fs::write(world.path(file), b"").unwrap(),
            _ => fs::write(world.path(file), older).unwrap(),
        }

        assert_eq!(newest(&world, "T-1/list.txt"), b"first\n", "{harm} {file}");
    }
}

// and after the stored things are moved by hand to another place.
#[test]
fn e104_a_mark_goes_with_a_place_that_is_moved_by_hand() {
    let world = world();
    mistake(&world);
    fs::rename(world.path("work/.evid/T-1"), world.path("work/.evid/T-2")).unwrap();

    assert_eq!(newest(&world, "T-2/list.txt"), b"first\n");
}

// the stored things can still be listed, cited and stored into after at most one step
#[test]
fn e105_with_every_file_but_the_originals_gone_they_are_listed_cited_and_added_to() {
    let world = world();
    let cites = [keep(&world, "T-1", "a.txt", b"a\n"), keep(&world, "T-1", "b.txt", b"b\n")];
    for line in world
        .listing("work/.evid")
        .lines()
        .filter(|l| l.ends_with(".jsonl") || l.ends_with("ignore"))
    {
        fs::remove_file(world.path(&format!("work/.evid/{line}"))).unwrap();
    }
    fs::remove_dir_all(world.path("work/.evid/T-1/.git")).unwrap();

    let ls = evid(&world, "ls T-1 --json");

    assert_eq!(things(&ls).len(), 2, "{ls:?}");
    assert_eq!(checked(&world, &cites.join("\n")).end, End::Exit(0));
    keep(&world, "T-1", "c.txt", b"c\n");
    assert_eq!(things(&evid(&world, "ls T-1 --json")).len(), 3);
}

// After the most recently stored batch of a collection is removed from the disk, with every side
// note present, missing or garbled in turn
#[test]
fn e107_the_newest_thing_stays_lost_whichever_note_file_is_harmed() {
    for harm in ["none", "place-missing", "place-garbled", "all-missing", "all-garbled"] {
        let world = world();
        keep(&world, "T-1", "old.txt", b"old\n");
        let cite = keep(&world, "T-1", "last.txt", b"last\n");
        fs::remove_file(world.path(&format!("work/{cite}"))).unwrap();
        for line in world.listing("work/.evid").lines().filter(|l| l.ends_with(".jsonl")) {
            let file = world.path(&format!("work/.evid/{line}"));
            let folder = if line.starts_with(".notes/") { "all" } else { "place" };
            if harm == format!("{folder}-missing") {
                fs::remove_file(file).unwrap();
            } else if harm == format!("{folder}-garbled") {
                fs::write(file, b"\x01garbled{").unwrap();
            }
        }
        let lost = |said: Said| {
            assert_eq!(said.end, End::Exit(1), "{harm}: {said:?}");
            assert!(things(&said).iter().any(|t| t["bytes"] == "lost"), "{harm}: {said:?}");
        };
        lost(evid(&world, "check --json"));
        keep(&world, "T-1", "new.txt", b"new\n");
        lost(evid(&world, "check --json"));
        lost(checked(&world, &cite));
        assert_eq!(run(world.evid("work", ["cat", &cite])).out(), "", "{harm}");
    }
}

// In an overall health answer each problem carries the name of the collection it belongs to, and an
// asker standing inside a project is told in a separate statement whether that project's own things
// are whole.
#[test]
fn e109_a_problem_carries_its_place_and_the_own_place_is_asked_apart() {
    let world = world();
    keep(&world, "P", "mine.txt", b"mine\n");
    let theirs = keep(&world, "Q", "theirs.txt", b"theirs\n");
    world.flip_bit(&format!("work/{theirs}"), 1);

    let all = evid(&world, "check --json");
    let own = evid(&world, "check --in P --json");

    assert_eq!(all.end, End::Exit(1), "{all:?}");
    assert!(things(&all)[0]["cite"].as_str().unwrap().contains("/Q/"), "{all:?}");
    assert_eq!(own.end, End::Exit(0), "{own:?}");
    assert!(say(&own).contains(".evid/P"), "{own:?}");
}

// A reference whose hash is shortened is answered as 'too short to tell'
#[test]
fn e111_eight_digits_are_not_checked_and_not_called_wrong() {
    let world = world();
    let cite = one(&world);
    let short = digits(&cite).get(..8).unwrap();

    for text in [format!(".evid/{short}"), format!(".evid/T-1/a.{short}.txt")] {
        let said = checked(&world, &format!("{text}\n"));

        assert_ne!(said.end, End::Exit(0), "{said:?}");
        let thing = things(&said)[0].clone();
        assert!(thing["cite"].is_null() && thing["path"] == text.as_str(), "{said:?}");
        assert!(thing.get("bytes").is_none(), "{said:?}");
    }
}

// the store's own bookkeeping files are not listed as citing documents.
#[test]
fn e111_notes_and_views_are_not_read_as_texts_that_cite() {
    let world = world();
    keep(&world, "T-1", "page.html", b"<p>.evid/0123456789abcdef</p>");
    let cite = one(&world);
    world.write("work/doc.md", cite.as_bytes());

    let said = evid(&world, "check . --json");

    let ats: Vec<String> =
        things(&said).iter().filter_map(|t| t["at"].as_str().map(str::to_owned)).collect();
    assert!(ats.iter().all(|at| !at.contains(".evid") && !at.contains("jsonl")), "{ats:?}");
}

// Every file in the storage folders that the tool did not write there is reported one by one by its
// path as not the tool's, stored things are judged whole or not independently of it
#[test]
fn e112_each_foreign_file_is_named_and_the_originals_are_judged_apart() {
    let world = world();
    let cite = one(&world);
    let dropped = ["readme-local.txt", "T-1/readme-local.txt", "T-1/copy-of-a.txt"];
    for file in dropped {
        world.write(&format!("work/.evid/{file}"), b"status: not approved\n");
    }

    let whole = evid(&world, "check --json");
    world.flip_bit(&format!("work/{cite}"), 1);
    let harmed = evid(&world, "check --json");

    assert_eq!((whole.end, harmed.end), (End::Exit(0), End::Exit(1)), "{whole:?}");
    for said in [whole, harmed] {
        let foreign = things(&said).iter().filter(|t| t["bytes"] == "not evid's").count();
        assert_eq!(foreign, 3, "{said:?}");
        assert!(dropped.iter().all(|f| said.out().contains(f)), "{said:?}");
    }
}

// Every file in the storage folders that the tool did not write there is reported
#[test]
fn e112_a_file_dropped_into_a_folder_of_evids_own_is_named_too() {
    let world = world();
    keep(&world, "T-1", "page.html", b"<p>a</p>");
    let dropped = [".notes/dropped-1.txt", "T-1/.hidden-2.txt", ".old/dropped-3.txt"];
    for file in dropped {
        world.write(&format!("work/.evid/{file}"), b"x\n");
    }
    // Of a folder that begins with a dot, which can be no place, it is the folder.
    let dropped = [".notes/dropped-1.txt", "T-1/.hidden-2.txt", ".old/"];

    let said = evid(&world, "check --json");

    let silent: Vec<&str> = dropped.into_iter().filter(|f| !said.out().contains(f)).collect();
    assert_eq!(silent, Vec::<&str>::new(), "{said:?}");
}

// A change made by hand to what the tool recorded about any batch, the newest included, is reported
// at the next health answer and is still reported after further batches have been stored.
#[test]
fn e113_a_hand_edit_of_the_newest_note_is_reported_now_and_later() {
    for copies in ["place", "both"] {
        let world = world();
        keep(&world, "T-1", "old.txt", b"old\n");
        world.write("work/new.txt", b"new\n");
        assert_eq!(evid(&world, "add new.txt --in T-1 --from the-bank").end, End::Exit(0));
        let clean = evid(&world, "check --json");
        for line in world.listing("work/.evid").lines().filter(|l| l.ends_with(".jsonl")) {
            if copies == "both" || line.starts_with("T-1/") {
                let file = world.path(&format!("work/.evid/{line}"));
                let edited = fs::read_to_string(&file).unwrap().replace("the-bank", "the-shop");
                fs::write(file, edited).unwrap();
            }
        }
        let first = evid(&world, "check --json");
        keep(&world, "T-1", "c.txt", b"c\n");
        keep(&world, "T-1", "d.txt", b"d\n");
        let later = evid(&world, "check --json");

        for said in [first, later] {
            assert!(say(&said).contains(".jsonl"), "{copies}: {said:?}");
        }
        assert!(!say(&clean).contains(".jsonl"), "{clean:?}");
    }
}

// A check of all citations in one text gives each citation one of a fixed set of distinct states
// (good, older than the newest, withdrawn, damaged, not found, could not look)
#[test]
fn e114_five_citations_get_five_states_that_a_program_can_tell() {
    let world = world();
    let good = keep(&world, "T-1", "good.txt", b"good\n");
    let older = keep(&world, "T-1", "v.txt", b"v1\n");
    keep(&world, "T-1", "v.txt", b"v2\n");
    let withdrawn = keep(&world, "T-1", "w.txt", b"w\n");
    assert_eq!(
        run(world.evid("work", ["add", &withdrawn, "--wrong", "not ours"])).end,
        End::Exit(0)
    );
    let damaged = keep(&world, "T-1", "d.txt", b"d\n");
    world.flip_bit(&format!("work/{damaged}"), 1);
    let absent = other_digit(&good);

    let said = checked(&world, &[good, older, withdrawn, damaged, absent].join("\n"));

    let states: Vec<(String, bool, bool)> = things(&said)
        .iter()
        .map(|t| {
            (
                t["bytes"].as_str().unwrap().to_owned(),
                t.get("newer").is_some(),
                t.get("wrong").is_some(),
            )
        })
        .collect();
    let want = [
        ("good", false, false),
        ("good", true, false),
        ("good", false, true),
        ("damaged", false, false),
        ("never stored", false, false),
    ];
    assert_eq!(states, want.map(|(b, n, w)| (b.to_owned(), n, w)), "{said:?}");
}

/// Five lines in two files cite one original; the inner folder is reached by a link too.
fn five_lines(world: &World) {
    let cite = one(world);
    world.write("work/notes/a.md", format!("{cite}\n{cite}\n{cite}\n").as_bytes());
    world.write("work/notes/inner/b.md", format!("{cite}\n{cite}\n").as_bytes());
    std::os::unix::fs::symlink("notes/inner", world.path("work/linked")).unwrap();
}

fn places(said: &Said) -> Vec<String> {
    let mut all: Vec<String> =
        things(said).iter().map(|t| t["at"].as_str().unwrap().to_owned()).collect();
    all.sort();
    all
}

// every answer that lists files, lines or stored things lists each once and writes one file one way
// throughout; every total counts each once
#[test]
fn e912_overlapping_routes_list_and_count_each_line_once() {
    let world = world();
    five_lines(&world);
    let full = world.path("work/notes").display().to_string();

    let single = evid(&world, "check notes --json");
    let many =
        evid(&world, &format!("check {full} notes ./notes/ notes/inner linked notes/a.md --json"));

    assert_eq!(places(&single).len(), 5, "{single:?}");
    assert_eq!(places(&many).len(), 5, "{many:?}");
    let files: std::collections::BTreeSet<String> =
        places(&many).iter().map(|p| p.rsplit_once('/').unwrap().1.to_owned()).collect();
    assert_eq!(files.len(), 5, "{many:?}");
    // The totals stand in the first sentence.
    let total = many.json()["say"][0].as_str().unwrap().to_owned();
    let numbers: Vec<&str> =
        total.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).collect();
    assert!(numbers.contains(&"5") && numbers.contains(&"2"), "{many:?}");
}

// two names that lead to one stored thing), every answer that lists files, lines or stored things
// lists each once
#[test]
fn e912_one_file_handed_over_under_two_spellings_is_one_thing() {
    let world = world();
    world.write("work/a.txt", b"a\n");

    let said = evid(&world, "add a.txt ./a.txt --in T-1");

    assert_eq!(said.out().lines().count(), 1, "{said:?}");
    assert_eq!(things(&evid(&world, "ls T-1 --json")).len(), 1);
}

/// The first sentence counts those that hold with a doubt, and only those: 762 citations without
/// words behind them were all counted as doubtful.
#[test]
fn a_doubt_is_counted_and_a_citation_without_words_is_none() {
    let world = world();
    let old = keep(&world, "T-1", "fees.txt", b"the fee is 40\n");
    let sound = keep(&world, "T-1", "rule.txt", b"no refund\n");
    let mistake = keep(&world, "T-1", "slip.txt", b"seat 12\n");
    let plain = format!("{sound}\n{sound} \"no refund\"\n");
    let first = |text: &str| {
        let said = checked(&world, text);
        (said.json()["say"][0].as_str().unwrap().to_owned(), things(&said))
    };
    let (said, _) = first(&plain);
    assert!(said.ends_with("words there: 1, no words given: 1"), "{said}");

    keep(&world, "T-1", "fees.txt", b"the fee is 45\n");
    let wrong = run(world.evid("work", ["add", &mistake, "--wrong", "another seat"]));
    assert_eq!(wrong.end, End::Exit(0), "{wrong:?}");
    let (said, rows) = first(&format!("{plain}{old} \"fee is 40\"\n{mistake} \"seat 12\"\n"));
    assert!(said.ends_with("words there: 3, no words given: 1, with a doubt: 2"), "{said}");
    let doubts =
        |cite: &str| rows.iter().find(|row| row["cite"] == *cite).unwrap()["doubts"].clone();
    assert_eq!(doubts(&old), json!(["what is relied on is not in the newest version"]));
    assert_eq!(doubts(&sound), json!([]));
}

/// Which citations have no words behind them is said while they are few; 762 of them were as
/// many lines.
#[test]
fn few_citations_without_words_are_named_and_many_are_counted() {
    let world = world();
    let cite = keep(&world, "T-1", "rule.txt", b"no refund\n");
    for (count, lines) in [(20, 21), (300, 1)] {
        world.write("work/doc.md", format!("{cite}\n").repeat(count).as_bytes());
        let said = evid(&world, "check doc.md");
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        assert!(said.out().contains(&format!("no words given: {count}")), "{said:?}");
        assert_eq!(said.err().lines().count(), lines, "{said:?}");
        let rows = things(&evid(&world, "check doc.md --json"));
        assert_eq!(rows.iter().filter(|row| row["words"] == "none given").count(), count);
    }
}

/// Bytes that were a mistake in one place raise a doubt wherever else they lie, until they have
/// come to that place soundly: a logo stands on wrong pages and on right ones.
#[test]
fn bytes_that_came_soundly_after_a_mistake_raise_no_doubt_elsewhere() {
    let world = world();
    let wrong = keep(&world, "T-1", "logo.png", b"a logo");
    let other = keep(&world, "T-2", "logo.png", b"a logo");
    let doubts = || {
        let said = checked(&world, &format!("{other}\n"));
        things(&said)[0]["doubts"].as_array().unwrap().len()
    };
    let marked = run(world.evid("work", ["add", &wrong, "--wrong", "of another page"]));
    assert_eq!((marked.end, doubts()), (End::Exit(0), 1));
    let again = evid(&world, "add in/logo.png --in T-1 --when now");
    assert_eq!((again.end, doubts()), (End::Exit(0), 0));
}

/// Before it is written down a sentence can be checked as it is: an argument that is no file, and
/// in which a citation stands, is a text. The path of a place is none, in whatever way it is given.
#[test]
fn an_argument_with_citations_in_it_is_a_text_and_a_path_to_a_place_is_none() {
    let world = world();
    let (one, two) = (keep(&world, "T-1", "a.txt", b"red\n"), keep(&world, "T-1", "b.txt", b"2\n"));
    for (text, end, count) in [
        (format!("paid, see {one} \"red\""), 0, 1),
        (format!("{one} \"red\" {two} \"2\""), 0, 2),
        (format!("{one} \"red\", {two} \"3\""), 1, 2),
    ] {
        let said = run(world.evid("work", ["check", &text, "--json"]));
        assert_eq!((said.end, things(&said).len()), (End::Exit(end), count), "{text}: {said:?}");
    }
    for place in [".evid/T-1/..", ".evid/T-1/../T-1", "./.evid/T-1"] {
        assert_eq!(evid(&world, &format!("check {place}")).end, End::Exit(2), "{place}");
    }
}

/// A place of which half was called a mistake does not look like one in which all holds.
#[test]
fn a_check_counts_what_was_called_a_mistake() {
    let world = world();
    let one = keep(&world, "T-1", "a.txt", b"one\n");
    keep(&world, "T-1", "b.txt", b"two\n");
    let before = evid(&world, "check --in T-1").out().to_owned();
    let marked = run(world.evid("work", ["add", &one, "--wrong", "of another page"]));
    assert_eq!(marked.end, End::Exit(0), "{marked:?}");

    let said = evid(&world, "check --in T-1");

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let first = |said: &str| said.lines().next().unwrap().to_owned();
    assert!(first(said.out()).contains("mistake: 1"), "{said:?}");
    assert!(!first(&before).contains("mistake"), "{before}");
}
