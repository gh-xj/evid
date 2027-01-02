#![cfg(test)]
//! What stands behind a citation: several quotes, and words that a page has only in its data.

mod common;

use std::time::{Duration, Instant};

use common::{End, Said, World, run};
use serde_json::Value;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn sh(world: &World, line: &str) -> Said {
    run(world.sh("work", line))
}

fn stored(world: &World, name: &str, text: &str) -> String {
    world.write(&format!("work/{name}"), text.as_bytes());
    let said = sh(world, &format!("evid add {name} --in T-1 --from the-bank"));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

/// Checks this text, and gives how it ended and the row of its only citation.
fn checked(world: &World, text: &str) -> (End, Value) {
    checked_in(world, "text.md", text)
}

/// The same in a file with this name.
fn checked_in(world: &World, name: &str, text: &str) -> (End, Value) {
    world.write(&format!("work/{name}"), text.as_bytes());
    let said = sh(world, &format!("evid check {name} --json"));
    let things = said.json()["things"].as_array().unwrap().clone();
    assert_eq!(things.len(), 1, "{text}: {said:?}");
    (said.end, things[0].clone())
}

fn quotes(row: &Value) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let all = row["quotes"].as_array().into_iter().flatten();
    all.map(|one| (text(&one["quote"]), text(&one["words"]))).collect()
}

// Each of several quotes behind one citation is compared with the original, and one that does not
// stand there makes the answer no, named by its words.
#[test]
fn e224_every_quote_behind_a_citation_is_compared() {
    let world = world();
    let cite =
        stored(&world, "fees.txt", "The fee is waived.\nPay by May.\n年费 100 元，次年起。\n");
    let two = [("The fee is waived.", "there"), ("Pay by May.", "there")];
    let wrong = [("The fee is waived.", "there"), ("Pay by June.", "absent")];
    for (behind, end, expected) in [
        ("\"The fee is waived.\" \"Pay by May.\"", 0, &two[..]),
        ("\"The fee is waived.\", \"Pay by May.\"", 0, &two),
        ("\"The fee is waived.\"; \"Pay by June.\"", 1, &wrong),
        ("\"The fee is waived.\" / \"Pay by June.\"", 1, &wrong),
        ("\"The fee is waived.\" … \"Pay by June.\"", 1, &wrong),
        ("\"The fee is waived.\",\n\"Pay by June.\"", 1, &wrong),
        ("“The fee is waived.”“Pay by June.”", 1, &wrong),
        ("“The fee is waived.”，“Pay by May.”", 0, &two),
        ("「年费 100 元」「次年起」", 0, &[("年费 100 元", "there"), ("次年起", "there")]),
        ("「年费 100 元」、「次月起」", 1, &[("年费 100 元", "there"), ("次月起", "absent")]),
        ("\"The fee is waived.\": \"Pay by June.\"", 1, &wrong),
        ("“The fee is waived.”：“Pay by May.”", 0, &two),
        ("\"The fee is waived.\"\"Pay by June.\"", 1, &wrong),
        // What was left out between them is written in several ways.
        ("“The fee is waived.”……“Pay by June.”", 1, &wrong),
        ("\"The fee is waived.\" ... \"Pay by June.\"", 1, &wrong),
        ("\"The fee is waived.\"...\"Pay by May.\"", 0, &two),
        ("\"The fee is waived.\" …, ……\n\"Pay by June.\"", 1, &wrong),
        ("\"The fee is waived.\"......\"Pay by June.\"", 1, &wrong),
        ("\"\"\"Pay by June.\"\"\"", 1, &[("Pay by June.", "absent")]),
        // What came of the worst of them came of the citation.
        ("\"No fee.\" \"PAY BY MAY.\"", 1, &[("No fee.", "absent"), ("PAY BY MAY.", "nearly")]),
        // What follows in other marks, or behind a word, is somebody else's.
        ("\"The fee is waived.\" and \"Pay by June.\"", 0, &two[..1]),
        ("\"The fee is waived.\". \"Pay by June.\"", 0, &two[..1]),
        ("\"The fee is waived.\" “Pay by June.”", 0, &two[..1]),
        ("\"The fee is waived.\"\n\"Pay by June.\"", 0, &two[..1]),
        ("\"The fee is waived.\",\n\n\"Pay by June.\"", 0, &two[..1]),
        ("\"The fee is waived.\"\" Pay by June.\"", 0, &two[..1]),
    ] {
        let (ended, row) = checked(&world, &format!("See {cite} {behind}\n"));
        assert_eq!(ended, End::Exit(end), "{behind}: {row}");
        let expected = expected.iter().map(|(words, how)| ((*words).to_owned(), (*how).to_owned()));
        assert_eq!(quotes(&row), expected.collect::<Vec<_>>(), "{behind}");
        assert_eq!(row["words"], if end == 0 { "there" } else { "absent" }, "{behind}");
    }
    // A person reads which one it is.
    let text = format!("> {cite} \"The fee is waived.\",\n> \"Pay by June.\"\n");
    world.write("work/text.md", text.as_bytes());
    let said = sh(&world, "evid check text.md");
    assert!(said.out().contains("Pay by June.") && !said.out().contains("\"The fee"), "{said:?}");
}

/// A colon says that the words follow. Behind a path that stands alone in marks, as a name in a
/// record does, it says that of something else; and a mark may also close what was opened before
/// the path, with a colon and a blank at the end of it.
#[test]
fn words_behind_a_colon_are_those_of_the_citation() {
    let world = world();
    let cite = stored(&world, "fees.txt", "The fee is waived.\n");
    for (text, end, words) in [
        ("CITE: \"The fee is waived.\"", 0, "there"),
        ("CITE: \"The fee is 45.\"", 1, "absent"),
        ("`CITE`: \"The fee is 45.\"", 1, "absent"),
        ("CITE#1：“The fee is 45.”", 1, "absent"),
        ("> CITE:\n> \"The fee is 45.\"", 1, "absent"),
        ("{\"CITE\": \"The fee is 45.\"}", 0, "none given"),
        ("{'CITE': \"The fee is 45.\"}", 0, "none given"),
        ("「CITE」：「The fee is 45.」", 0, "none given"),
        // The path and the words in one string.
        ("{\"why\": \"CITE: \\\"The fee is 45.\\\"\"}", 1, "absent"),
        ("{\"why\": \"CITE: \\\"The fee is waived.\\\"\"}", 0, "there"),
        ("why: \"CITE: “The fee is 45.”\"", 1, "absent"),
        ("「CITE：“The fee is 45.”」", 1, "absent"),
        ("say 'CITE: \"The fee is 45.\"'", 1, "absent"),
        ("day,why\nMay,\"CITE: \"\"The fee is 45.\"\"\"", 1, "absent"),
        // The string ends behind the path.
        ("{\"why\": \"see CITE: \", \"state\": \"done\"}", 0, "none given"),
        ("{\"why\": \"he wrote \\\"see CITE: \\\" and \\\"more\\\"\"}", 0, "none given"),
        ("say(\"see CITE: \" + more + \".\")", 0, "none given"),
        ("day,why\nMay,\"see CITE: \"\nJune,\"more\"", 0, "none given"),
        ("\"\"\"See CITE: \"\"\"\nmore = \"more\"", 0, "none given"),
        // A mark for inches opened nothing.
        ("A 12\" pipe, CITE: \"The fee is 45.\"", 1, "absent"),
        ("A 12\" pipe, CITE: \"... fee is 45.\"", 1, "absent"),
        ("He wrote \"it is waived, CITE:\" and \"I paid\".", 0, "none given"),
    ] {
        let (ended, row) = checked(&world, &text.replace("CITE", &cite));
        assert_eq!((ended, &row["words"]), (End::Exit(end), &Value::from(words)), "{text}: {row}");
    }
}

/// Behind a colon a mark closes what is open before the path, in its line, and in code any sign but
/// a letter may follow it. Where none is open, or none stands there, a sign begins words as a letter
/// does.
#[test]
fn a_mark_behind_a_path_closes_only_what_is_open_before_it() {
    let world = world();
    let cite = stored(&world, "fees.txt", "It costs $45 a year, the wall is .065 in.\n");
    for (text, words) in [
        ("x = \"see CITE: \"+more+\".\"", "none given"),
        ("echo \"see CITE: \"$more\" and so on\"", "none given"),
        ("say(f\"{one} 'CITE': \").\")", "none given"),
        (r#"{"run": "echo \"see CITE: \"$more"}"#, "none given"),
        (r#"{"text": "see \"CITE\" ", "next": "more"}"#, "none given"),
        ("He paid \"$45\" (CITE \"$46 a year\")", "absent"),
        ("CITE：\"$46 a year\"", "absent"),
        ("\"CITE\" \"$46 a year\"", "absent"),
        // A mark for inches opened nothing, nor did the end of what begins in a line above.
        ("| 1/2\" pipe | CITE \".090 in\" |", "absent"),
        ("| 1/2\" pipe | CITE \".065 in\" |", "there"),
        ("He read \"one\nand two,\" see CITE \"$46 a year\"", "absent"),
        // One that is spoken of closes nothing either.
        ("Split on `\"`: CITE \"-9 degrees\"", "absent"),
        ("The `\"` mark, see CITE \"$46 a year\"", "absent"),
        ("| \" | CITE \"> 9 days\" |", "absent"),
        ("Delimiter '\"' used: CITE \"(or less)\"", "absent"),
        // A path, and a path and its line, in the marks that a blank in it needs.
        ("see 'CITE#1' \"$46 a year\"", "absent"),
        ("{'CITE#1': \"$46 a year\"}", "none given"),
        // The end of a line, and a tab, in a string of JSON.
        (r#"{"why": "CITE:\r\n\"$46 a year\""}"#, "absent"),
        (r#"{"why": "CITE#L1\n\"$46 a year\""}"#, "absent"),
        (r#"{"why": "CITE\t\"$46 a year\""}"#, "absent"),
        // What names no line of it ends where the sentence does.
        ("See CITE#L3. \"$46 a year\" was never said", "none given"),
    ] {
        let (_, row) = checked(&world, &text.replace("CITE", &cite));
        assert_eq!(row["words"], words, "{text}: {row}");
    }
}

/// A text says the same by itself, in a string of JSON, and in a cell of a table, where each mark
/// is written twice; also in one of them within another.
#[test]
fn a_text_says_the_same_in_json_and_in_a_table() {
    let world = world();
    let text = "It costs $45 a year.\nThe wall is .065 in.\n\"No\" was the answer.\n\\d+ C:\\new\n\
                > Is a 12\" pipe\n> in the \"gold\" tier?\n";
    let cite = stored(&world, "fees.txt", text);
    let cases: [(&str, &[&str]); 36] = [
        ("See CITE \"It costs $45 a year.\"", &["there"]),
        ("CITE: \"$46 a year\";", &["absent"]),
        ("see \"CITE\" \".090 in\"", &["absent"]),
        ("see \"CITE#2\"  \".065 in\" / \"(or less)\", and so on", &["there", "absent"]),
        ("`CITE#1-2`: “$45 a year” ... “$46 a year”,", &["there", "absent"]),
        ("「CITE」 \"$46 a year\"\n\nmore", &["absent"]),
        ("see 'CITE#1' \"$46 a year\"", &["absent"]),
        ("CITE \"\"No\" was the answer\"", &["there"]),
        ("CITE: \"\"No\" was an answer\"", &["absent"]),
        ("CITE (“\"No\" was the answer”, “\"No\" was it”)", &[]),
        ("CITE “\"No\" was the answer”, “\"No\" was it”", &["there", "absent"]),
        ("see \"CITE#4\" \"\\d+ C:\\new\"", &["there"]),
        ("CITE \"C:\\old\", \"C:\\new\"", &["absent", "there"]),
        ("A 12\" pipe, \"one\" and “CITE” \"$46 a year\"", &["absent"]),
        ("He said: \"one, two,\" (CITE \"$45 a year\", \"(or less)\")", &["there", "absent"]),
        ("> CITE\n> \"$46 a\n> year\"", &["absent"]),
        ("CITE\r\n\"$46 a year\"", &["absent"]),
        ("> CITE\n> “$46 a\n> year”", &["absent"]),
        ("> CITE: “$45 a\n> year”,\n> “$46 a year”", &["there", "absent"]),
        ("CITE:\r\n“$46 a year”", &["absent"]),
        ("CITE\t“$46 a year”;\t“$45 a year”", &["absent", "there"]),
        ("- CITE\n- \"$46 a year\" begins the next item", &[]),
        ("see \"CITE\".", &[]),
        ("\"one\" and CITE, as well as \"two\"", &[]),
        // Marks of their own on each line of the words, and below the first one.
        ("CITE “Is a 12\" pipe\nin the \"gold\" tier?”", &["absent"]),
        ("see CITE “> Is a 12\" pipe\n> in the\n\"gold\" tier?”", &["there"]),
        ("> CITE \"> Is a 12\" pipe\n> > in the \"gold\" tier?\"", &["there"]),
        ("CITE 「12\" pipe」", &["there"]),
        ("CITE \"> 99 days\"", &["absent"]),
        ("CITE: \"，年费\", \"|zebra\"", &["absent", "absent"]),
        // Code in which a string ends behind the path.
        ("Steps\nlog(\"see CITE: \", \"retry\")", &[]),
        ("print(\"see CITE: \" + more)", &[]),
        ("raise Error(\"see CITE: \" + str(e))", &[]),
        ("{\"why\": \"see CITE: \", \"ok\": 1}", &[]),
        ("{\"why\": \"see CITE \", \"ok\": \"yes\"}", &[]),
        ("log(\"CITE 「12\\\" pipe」\")", &["there"]),
    ];
    let string = |text: &str| serde_json::to_string(text).unwrap();
    let cell = |text: &str| format!("\"{}\"", text.replace('"', "\"\""));
    for (text, expected) in cases {
        let text = text.replace("CITE", &cite);
        let record = format!("{{\"why\": {}, \"next\": \"$5\"}}", string(&text));
        for (name, written) in [
            ("text.md", text.clone()),
            ("text.json", record.clone()),
            ("text.jsonl", format!("{{\"n\":1,\"why\":{}}}", string(&text))),
            (
                "text.log",
                format!("12:00 [info] got {{\"n\": 1, \"said\": {}}} ok", string(&record)),
            ),
            ("text.md", format!("```json\n{{\n  \"n\": [\n    {}\n  ]\n}}\n```", string(&text))),
            ("text.csv", format!("May,\"a \"\"b\"\"\",{},$5,\"next\"", cell(&text))),
            ("text.CSV", format!("{}\n\"next\"", cell(&text))),
            ("text.csv", format!("1;{}; {} ;end", cell("a\nb"), cell(&record))),
            ("text.tsv", format!("May\t{}\t\"end\"", cell(&text))),
        ] {
            let (_, row) = checked_in(&world, name, &format!("{written}\n"));
            let words: Vec<String> = quotes(&row).into_iter().map(|(_, words)| words).collect();
            assert_eq!(words, expected, "{name}: {written}: {row}");
        }
    }
}

/// What only looks like a string or a cell, in a text that is none, is read as it stands.
#[test]
fn marks_and_backslashes_in_a_plain_text_are_what_they_are() {
    let world = world();
    let text = "name=\"\" and more\nsay \"hi\" now\nC:\\tmp\\logs, \\d+\\.\\d+ here\n";
    let cite = stored(&world, "code.txt", text);
    for (text, words) in [
        ("CITE “name=\"\" and more”", "there"),
        ("- CITE: 「name=\"\" and more」", "there"),
        ("CITE “say \"\"hi\"\" now”", "absent"),
        ("CITE “C:\\tmp\\logs” and the test prints \\\"ok\\\".", "there"),
        ("- CITE “\\d+\\.\\d+ here”\n- its test calls print(\\\"ok\\\")", "there"),
        ("say = 'see CITE\\n“name and more”'", "absent"),
        ("say = 'see CITE\\n“say \"hi\" now”'", "there"),
    ] {
        let (_, row) = checked(&world, &text.replace("CITE", &cite));
        assert_eq!(row["words"], words, "{text}: {row}");
    }
}

/// A path that is all of a string or of a cell stands in marks as it may anywhere; and the line of a
/// citation is the one in which it stands, also in a cell of several lines.
#[test]
fn a_path_that_is_all_of_a_cell_stands_in_marks() {
    let world = world();
    let cite = stored(&world, "fees.txt", "The fee is waived.\n");
    for (name, text, words, line) in [
        ("text.md", "[\"CITE\"] \"The fee is 45.\"", "absent", 1),
        ("text.tsv", "1\n\"CITE\"\t\"The fee is 45.\"", "absent", 2),
        ("text.tsv", "1\nCITE\t\"The fee is 45.\"", "absent", 2),
        ("text.csv", "1\n\"CITE\",\"The fee is 45.\"", "none given", 2),
        ("text.csv", "1,\"a\nb\nsee CITE\n\"\"The fee is 45.\"\"\"", "absent", 3),
        (
            "text.json",
            "{\"a\": [\n\"a\\nb\",\n\"x\\ny CITE\\n\\\"The fee is 45.\\\"\"]}",
            "absent",
            3,
        ),
    ] {
        let (_, row) = checked_in(&world, name, &text.replace("CITE", &cite));
        assert_eq!(row["words"], words, "{text}: {row}");
        assert_eq!(row["at"], format!("{name}:{line}"), "{text}: {row}");
    }
    // What begins a hundred thousand lists of JSON and ends none of them takes no time.
    let text = format!("{}{cite} \"The fee is waived.\"\n", "[".repeat(300_000));
    let (ended, row) = checked(&world, &text);
    assert_eq!((ended, &row["words"]), (End::Exit(0), &Value::from("there")));
}

/// A log of events may be one line of megabytes. Each citation in it is read as fast as in a line of
/// its own: what stands before it is not looked through again.
#[test]
fn thousands_of_citations_in_one_line_are_read_as_fast_as_in_as_many() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two\n");
    let event = format!("{{\"why\": \"see {cite} \\\"one two\\\" there\"}}");
    let time = |between: &str| {
        let events = vec![event.as_str(); 16_000].join(between);
        world.write("work/events.json", events.as_bytes());
        let start = Instant::now();
        let said = run(world.evid("work", ["check", "events.json"]));
        assert_eq!(said.end, End::Exit(0), "{}", said.err());
        start.elapsed()
    };
    let (many, one) = (time("\n"), time(", "));
    assert!(one < many * 4 + Duration::from_secs(1), "{many:?} in many lines, {one:?} in one");
}

/// `rg` finds words in the view of a page too. Who cites its path means the page, which has other
/// lines; and the words are looked for.
#[test]
fn the_path_of_a_view_means_its_original_as_a_whole() {
    let world = world();
    let page = stored(&world, "page.html", "<p>Terms</p><p>The <b>fee</b> is waived.</p>\n");
    sh(&world, "evid search waived");
    let view = sh(&world, "ls .evid/.text-*/T-1/*").out().trim().to_owned();
    for (behind, end, words) in [
        (" \"The fee is waived.\"", 0, "there"),
        (" \"The fee is 45.\"", 1, "absent"),
        ("#1 \"The fee is waived.\"", 0, "there"),
        ("#2 \"The fee is 45.\"", 1, "absent"),
    ] {
        let (ended, row) = checked(&world, &format!("See {view}{behind}\n"));
        let expected = (End::Exit(end), &Value::from(words), &Value::from(page.as_str()));
        assert_eq!((ended, &row["words"], &row["means"]), expected, "{behind}: {row}");
    }
}

/// In a list of citations the next one is no quote of the one before it.
#[test]
fn a_path_in_the_same_marks_is_the_next_citation() {
    let world = world();
    let one = stored(&world, "fees.txt", "The fee is waived.\n");
    let two = stored(&world, "days.txt", "Pay by May.\n");
    let text = format!("[\"{one}\" \"The fee is waived.\", \"{two}\" \"Pay by May.\"]\n");
    world.write("work/text.md", text.as_bytes());
    let said = sh(&world, "evid check text.md --json");
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let rows = said.json()["things"].as_array().unwrap().clone();
    let all: Vec<Vec<(String, String)>> = rows.iter().map(quotes).collect();
    let there = |words: &str| vec![(words.to_owned(), "there".to_owned())];
    assert_eq!(all, [there("The fee is waived."), there("Pay by May.")], "{said:?}");
}

/// A citation may be the digits alone, in a list too. Digits that nothing here has are words.
#[test]
fn known_digits_in_the_same_marks_are_the_next_citation() {
    let world = world();
    let one = stored(&world, "fees.txt", "The fee is waived.\n");
    let two = stored(&world, "days.txt", "Pay by May.\n");
    let digits = two.rsplit('.').nth(1).unwrap();
    let text = format!("{one} \"The fee is waived.\", \"{digits}\" \"Pay by May.\"\n");
    world.write("work/text.md", text.as_bytes());
    let said = sh(&world, "evid check text.md --json");
    let count = said.json()["things"].as_array().unwrap().len();
    assert_eq!((said.end, count), (End::Exit(0), 2), "{said:?}");
    let (ended, row) =
        checked(&world, &format!("{one} \"The fee is waived.\", \"a1b2c3d4e5f60718\"\n"));
    assert_eq!((ended, quotes(&row).len()), (End::Exit(1), 2), "{row}");
}

/// Whoever writes the words before the citation begins the next item of a list with the next words:
/// they are not of the citation above them.
#[test]
fn what_the_next_item_of_a_list_begins_with_is_not_of_the_citation_above_it() {
    let world = world();
    let cite = stored(&world, "two.txt", "first words\nsecond words\n");
    let words = |text: &str| checked(&world, text).1["words"].clone();
    for mark in ["- ", "  - ", "+ ", "> - ", "* ", "  * ", "> * ", "/**\n * * "] {
        let text = format!("{mark}\"first words\" {cite}#1\n{mark}\"second words\" and more\n");
        assert_eq!(words(&text), "none given", "{text}");
        let text = format!("{mark}{cite}#1 \"first words\",\n{mark}\"second words\" too\n");
        assert_eq!(words(&text), "there", "{text}");
    }
    assert_eq!(words(&format!("See {cite}#1\n* \"second words\" and more\n")), "none given");
    // Below it in the same item, in a comment, and in a diff they are.
    let marks = [("- ", "  "), ("", ""), ("> ", "> "), ("-- ", "-- "), ("/*\n * ", " * ")];
    for (mark, next) in marks.into_iter().chain([("/** ", " * "), ("* ", "  ")]) {
        let text = format!("{mark}{cite}#1\n{next}\"second words\"\n");
        assert_eq!(words(&text), "absent", "{text}");
    }
    assert_eq!(words(&format!("+{cite}#1\n+\"second words\"\n")), "absent");
}

/// A sentence may go on with words in the same marks that are the writer's own: the answer says how
/// to part them.
#[test]
fn words_of_the_writer_right_behind_a_quote_are_told_how_to_stand_apart() {
    let world = world();
    let cite = stored(&world, "fees.txt", "年费 100 元，次年起。\n");
    let (ended, _) = checked(&world, &format!("见 {cite}“次年起”、“重要”的部分。\n"));
    assert_eq!(ended, End::Exit(1));
    let said = sh(&world, "evid check text.md");
    assert!(said.err().contains("a word without marks"), "{said:?}");
    let (ended, _) = checked(&world, &format!("见 {cite}“次年起”，也是“重要”的部分。\n"));
    assert_eq!(ended, End::Exit(0));
}

/// In JSON the marks around the words are `\"`, and those of the next key are none of them.
#[test]
fn quotes_in_a_string_of_json_end_with_that_string() {
    let world = world();
    let cite = stored(&world, "fees.txt", "The fee is waived.\nPay by May.\n");
    let line = |more: &str| {
        format!("{{\"why\":\"{cite} \\\"The fee is waived.\\\"{more}\", \"state\":\"done\"}}\n")
    };
    let (ended, row) = checked(&world, &line(""));
    assert_eq!((ended, quotes(&row).len()), (End::Exit(0), 1), "{row}");
    let (ended, row) = checked(&world, &line(", \\\"Pay by June.\\\""));
    assert_eq!((ended, quotes(&row).len()), (End::Exit(1), 2), "{row}");
}

/// A page of which a reader sees most only after its scripts ran.
const PAGE: &str = r#"<html><head><title>Help</title>
<script type="application/json">{"faq":[{"a":"Each deposit is insured to $250,000 &amp; it won\u0027t cost you."},
{"a":"<p>We <b>never<\/b> charge for that.<\/p>"},{"id":4711}]}</script>
<style>.note { content: "ask at the desk" }</style></head>
<body data-text="{&quot;t&quot;:&quot;Transfers aren&#x27;t reversed&quot;}"><p>Welcome to the bank.</p></body></html>"#;

// A quote that a reader saw on a page, and that the stored page holds only in what it carries for
// its scripts, is answered as there with a doubt that says so, never as absent
#[test]
fn e225_words_that_a_page_has_only_in_its_data_are_there_and_in_doubt() {
    let world = world();
    let cite = stored(&world, "help.html", PAGE);
    for (words, end, how, doubts) in [
        ("Welcome to the bank.", 0, "there", 0),
        ("insured to $250,000 & it won't cost you", 0, "there", 1),
        ("We never charge for that.", 0, "there", 1),
        ("Transfers aren't reversed", 0, "there", 1),
        ("We always charge for that.", 1, "absent", 0),
        // Data is full of names and numbers, and how a page looks is no word of it.
        ("4711", 1, "absent", 0),
        ("ask at the desk", 1, "absent", 0),
    ] {
        let (ended, row) = checked(&world, &format!("{cite} \"{words}\"\n"));
        assert_eq!((ended, &row["words"]), (End::Exit(end), &Value::from(how)), "{words}: {row}");
        assert_eq!(row["doubts"].as_array().unwrap().len(), doubts, "{words}: {row}");
    }
    // The same when the words are told as it is stored, and later when its store is checked.
    let add = "evid add help.html --in T-1 --quote 'never charge for that'";
    let said = sh(&world, add);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.err().contains("doubt"), "{said:?}");
    let said = sh(&world, "evid check --json").json();
    assert_eq!((&said["exit"], &said["doubtful"]), (&Value::from(0), &Value::from(1)), "{said}");
}

/// What stands in two values, or in two scripts, is nobody's sentence.
#[test]
fn words_are_not_put_together_from_two_pieces_of_data() {
    let world = world();
    let page = "<a title=\"We never\">a</a><a title=\"refund\nanyone\">b</a>\
        <script>x = 'ask us'</script><script>y = 'at noon'</script><p>Welcome.</p>";
    let cite = stored(&world, "help.html", page);
    for (words, end) in [("refund anyone", 0), ("We never refund anyone", 1), ("us' y = 'at", 1)] {
        let (ended, row) = checked(&world, &format!("{cite} \"{words}\"\n"));
        assert_eq!(ended, End::Exit(end), "{words}: {row}");
    }
}

// and a search that finds nothing else says where it stands.
#[test]
fn e225_a_search_says_that_only_the_data_of_a_page_has_the_words() {
    let world = world();
    let cite = stored(&world, "help.html", PAGE);
    let said = sh(&world, "evid search never charge --json");
    let found = said.json();
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert_eq!(found["things"][0]["cite"], cite.as_str(), "{found}");
    assert!(!found["things"][0]["loosened"].as_str().unwrap().is_empty(), "{found}");
    // How a page looks is no word of it.
    let said = sh(&world, "evid search desk --json");
    assert_eq!((said.end, said.json()["things"].as_array().unwrap().len()), (End::Exit(1), 0));
}
