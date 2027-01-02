#![cfg(test)]
//! What an answer tells: to a program that lets something pass or not, and to who asks for
//! something that is not there.

mod common;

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

/// Runs the line, which has to end so.
fn ends(world: &World, line: &str, end: i32) -> Said {
    let said = sh(world, line);
    assert_eq!(said.end, End::Exit(end), "{line}: {said:?}");
    said
}

fn stored(world: &World, name: &str, text: &str, more: &str) -> String {
    world.write(&format!("work/{name}"), text.as_bytes());
    ends(world, &format!("evid add {name} --in T-1 {more}"), 0).out().trim().to_owned()
}

// From the answer for programs a gate can tell a text of which every citation is whole, every quote
// stands there, and nothing is in doubt from any other, without reading a sentence.
#[test]
fn e226_a_gate_needs_no_sentence_to_tell_a_sound_text_from_any_other() {
    let world = world();
    let fee = stored(&world, "fee.txt", "The fee is 45.\n", "--from the-bank");
    world.write("work/door.txt", b"The door is red.\n");
    let failed = "evid add --in T-1 --name door.txt -- sh -c 'cat door.txt; exit 1'";
    let failed = ends(&world, failed, 3).out().trim().to_owned();
    let passes = |text: &str| {
        world.write("work/text.md", text.as_bytes());
        let answer = sh(&world, "evid check text.md --json").json();
        let things = answer["things"].as_array().unwrap();
        answer["exit"] == 0
            && answer["doubtful"] == 0
            && things
                .iter()
                .filter(|thing| !thing["cite"].is_null() || !thing["path"].is_null())
                .all(|thing| thing["words"] == "there")
    };
    assert!(passes(&format!("{fee} \"The fee is 45.\"\n")));
    assert!(passes(&format!("{fee} \"The fee is 45.\" \"fee\"\n")));
    // An address that nothing stored came from is no citation.
    assert!(passes(&format!("{fee} \"The fee is 45.\", see https://example.org/other\n")));
    // Nor is a place, nor a file of evid's own, with a line of it or without.
    world.folder("work/.evid/web/example.org/page-5f821ad4");
    for beside in [
        ".evid/T-1",
        ".evid/T-9/",
        ".evid/web/example.org",
        ".evid/web/example.org/page-5f821ad4",
        ".evid/web/example.org/page-5f821ad4里还有",
        ".evid/.notes/a.txt",
        ".evid/.notes/T-1/notes.ana@desk.jsonl#3",
        ".evid/T-1/notes.ana@desk.jsonl:3",
        ".evid/T-1/notes.root@3f2a9c1d77ab-3f2a.jsonl#4",
    ] {
        assert!(passes(&format!("{fee} \"The fee is 45.\", the rest in {beside}\n")), "{beside}");
    }
    let digits = fee.rsplit('.').nth(1).unwrap();
    for text in [
        format!(
            "{fee} \"The fee is 45.\" and {}\n",
            fee.replace(digits, digits.get(..10).unwrap())
        ),
        format!("{fee} \"The fee is 45.\" and .evid/T-1 \"45\"\n"),
        format!("{fee} \"The fee is 45.\" and .evid/T-1: \"45\"\n"),
        format!("{fee} \"The fee is 45.\" and .evid/T-1/fee#1\n"),
        format!("{fee} \"The fee is 45.\" and .evid/web/example.org/page-5f821ad5\n"),
        format!("{fee} \"The fee is 54.\"\n"),
        format!("{fee} \"The fee is 45.\" \"54\"\n"),
        format!("{fee}\n"),
        format!("{fee} \"The fee is 45.\" and .evid/T-1/fee.txt\n"),
        format!("{fee} \"The fee is 45.\" and .evid/T-1/fee.0000000000000000.txt \"45\"\n"),
        format!("{failed} \"The door is red.\"\n"),
    ] {
        assert!(!passes(&text), "{text}");
    }
}

/// A person reads the same in the first sentence, and a check of the store names each thing.
#[test]
fn what_is_in_doubt_or_not_whole_stands_in_front_and_with_each_thing() {
    let world = world();
    let fee = stored(&world, "fee.txt", "The fee is 45.\n", "--from the-bank");
    world.write("work/door.txt", b"The door is red.\n");
    let failed = "evid add --in T-1 --name door.txt -- sh -c 'cat door.txt; exit 1'";
    let failed = ends(&world, failed, 3).out().trim().to_owned();
    let text = format!("{fee} \"fee\", {failed} \"door\", .evid/T-1/fee.txt, .evid/T-1/a.txt\n");
    world.write("work/text.md", text.as_bytes());
    let said = ends(&world, "evid check text.md", 3);
    let first = said.out().lines().next().unwrap();
    assert!(first.contains("with a doubt: 1") && first.contains("not whole: 2"), "{first}");
    assert!(first.contains(" of .evid;"), "{first}");
    let answer = ends(&world, "evid check --json", 0).json();
    assert_eq!((&answer["doubtful"], &answer["store"]), (&Value::from(1), &Value::from(".evid")));
    let things = answer["things"].as_array().unwrap();
    assert_eq!((things.len(), &things[0]["cite"]), (1, &Value::from(failed)), "{answer}");
}

/// A text may be handed over as it is, with all its lines. The answer does not begin with them.
#[test]
fn the_first_sentence_about_a_text_from_the_command_line_is_one_line() {
    let world = world();
    let fee = stored(&world, "fee.txt", "The fee is 45.\n", "--from the-bank");
    for begin in ["My report\nSee", &"On and on. ".repeat(30)] {
        let said = ends(&world, &format!("evid check '{begin} {fee} \"The door\"'"), 1);
        let first = said.out().lines().next().unwrap();
        assert!(first.contains("words there: 0") && !first.contains(begin), "{said:?}");
    }
}

/// A line that no thing can have is a slip of whoever wrote it, not a wish for the whole thing.
#[test]
fn a_line_that_no_thing_can_have_is_refused_and_not_left_out() {
    let world = world();
    let fee = stored(&world, "fee.txt", "The fee is 45.\n", "--from the-bank");
    for odd in [
        "#nonsense",
        "#",
        "#-1",
        "#0",
        "#9-3",
        "#L1",
        "#99999999999999999999999",
        // More than one line, in ways that are not known here.
        "#1,3",
        "#1, 3",
        "#1、3",
        "#1-",
        "#1–3",
        "#1..3",
        "#1:3",
        "#1/3",
        "#1-L3",
        "#1a",
        "#1 2",
        "#1..",
        "#1.,",
        "#1?",
        "#1;fee",
    ] {
        for command in ["cat", "ls"] {
            let said = ends(&world, &format!("evid {command} '{fee}{odd}'"), 2);
            assert_eq!(said.out(), "", "{command} {odd}");
        }
    }
    // What stands around a citation in a text is read over, as before.
    for beside in ["#1", ".", " \"The fee\"", ")", "`,"] {
        assert_eq!(ends(&world, &format!("evid cat '{fee}{beside}'"), 0).out(), "The fee is 45.\n");
    }
    for odd in ["#L1", "#1,3", "#1–3", "#1-", "#1a"] {
        world.write("work/text.md", format!("{fee}{odd} \"The fee\"\n").as_bytes());
        let said = ends(&world, "evid check text.md", 0);
        assert!(said.err().contains(&format!("{odd}: names no line")), "{odd}: {said:?}");
        world.write("work/text.md", format!("{fee}{odd} \"The door\"\n").as_bytes());
        ends(&world, "evid check text.md", 1);
    }
    // A sentence goes on behind a line as it does behind any word.
    for behind in ["#1, 3 times", "#1.", "#1; then", "#1—so", "#1说", "#1，4 月", "#1)", "#1:"]
    {
        world.write("work/text.md", format!("({fee}{behind}\n").as_bytes());
        let said = ends(&world, "evid check text.md", 0);
        assert!(!said.err().contains("names no line"), "{behind}: {said:?}");
    }
}

/// In Chinese and Japanese texts Latin letters and digits stand in a wide form too.
#[test]
fn wide_letters_and_digits_are_whole_words_like_the_narrow_ones() {
    let world = world();
    let cite = stored(&world, "wide.txt", "ＡＬＰＨＡ ｃｏｎｔｒｏｌ １２ 号\n", "--from a-club");
    for words in ["alpha", "alpha control", "ＡＬＰＨＡ", "12", "control 12", "12号"] {
        let said = ends(&world, &format!("evid search '{words}'"), 0);
        assert!(said.out().contains(&cite), "{words}: {said:?}");
    }
    for words in ["lph", "1", "ont"] {
        ends(&world, &format!("evid search '{words}'"), 1);
    }
}

/// `nothing here ever came from ...` beside a line that did come from there is two answers.
#[test]
fn what_only_an_older_version_came_from_is_not_said_to_have_never_come() {
    let world = world();
    stored(&world, "fee.txt", "The fee is 45.\n", "--from old-bank");
    stored(&world, "fee.txt", "The fee is 54.\n", "--from new-bank");
    let said = ends(&world, "evid search fee --from old-bank", 1);
    assert!(!said.out().contains("ever came") && said.out().contains("The fee is 45."), "{said:?}");
    let said = ends(&world, "evid search fee --from no-bank", 3);
    assert!(said.out().contains("ever came"), "{said:?}");
}

/// Both ways of asking when somebody looked last have one answer.
#[test]
fn a_failed_try_is_no_look_in_a_list_either() {
    let world = world();
    ends(&world, "evid add --in feed --name day.txt -- sh -c 'echo no; exit 1'", 3);
    let row = |world: &World| {
        let answer = ends(world, "evid ls --json", 0).json();
        let row = answer["things"].as_array().unwrap()[0].clone();
        (row["look"].is_null(), row["new"].is_null())
    };
    assert_eq!(row(&world), (true, true));
    ends(&world, "evid add --in feed --name day.txt -- echo yes", 0);
    assert_eq!(row(&world), (false, false));
    // The line that is said for a try that is not needed any more settles it.
    ends(&world, "evid add --in feed --name day.txt -- sh -c 'echo no; exit 1'", 3);
    let late = ends(&world, "evid check --in feed --every 1d", 1);
    let line = late.err().lines().find(|line| line.contains("--wrong")).unwrap();
    let line = line.get(line.find("evid add").unwrap()..).unwrap();
    ends(&world, line, 0);
    ends(&world, "evid check --in feed --every 1d", 0);
}
