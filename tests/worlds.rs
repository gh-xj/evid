//! What has to come out the same in every world. One story, a line for each thing that evid
//! does, is played as it is, without the views, and in another place: the same facts and the
//! same exit codes come out. Then: whatever the names have become, a citation opens; whatever
//! a content is, it is kept as it came; and every command line that evid prints as advice runs,
//! from any folder, and takes nothing away.
#![cfg(test)]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::{End, Said, World, run, run_with_stdin};
use serde_json::{Value, json};

/// The story, as lines for the shell. The first part stores, the second asks.
const STORES: [&str; 10] = [
    "evid add page.html --in T-12 --from https://example.org/fees --when 2026-05-03 \
     --quote 'waived in year one'",
    "evid add new/page.html --in T-12 --from https://example.org/fees --when 2026-06-03",
    "evid add chat.jsonl box.mbox empty.txt --in T-9 --when '2026-05-04 10:00'",
    "evid add --in T-12/runs --name orders.txt --when 2026-05-05 -- printf 'a,b\\n1,2\\n'",
    "evid add --in T-12/runs --name orders.txt --when 2026-05-06 -- sh -c 'echo no; exit 3'",
    "echo none | evid add - --in bank --name look.txt --when 2026-05-07",
    "evid add page.html --in other --name first.html --when 2026-05-03",
    "evid add folder --in T-20 --when 2026-05-08 --quote 'not in it'",
    "evid add chat.jsonl --in wrong --when 2026-05-08",
    "evid add wrong/chat.jsonl --wrong 'belongs to T-9'",
];
const ASKS: [&str; 22] = [
    "evid ls",
    "evid ls T-12",
    "evid ls T-12/page.html",
    "evid ls nowhere",
    "evid cat T-12/page.html",
    "evid cat T-12/page.html --text",
    "evid cat page.html",
    "evid cat orders.txt",
    "evid cat wrong/chat.jsonl",
    "evid search waived",
    "evid search waived --in T-12/page.html",
    "evid search 'weiter so' --from ben",
    "evid search --when '2031-05-03 09:10..2031-05-03 09:20'",
    "evid search nowhere at all",
    "evid search anything --in nowhere",
    "evid check",
    "evid check --in T-12",
    "evid check --in T-9 --every 1d",
    "evid check note.md",
    "evid check note.md --text",
    "evid check plain.md",
    "evid check .evid/T-9/chat.0123456789abcdef.jsonl",
];

/// Lays out in this folder what the story hands over, and the texts that cite it.
fn lay_out(world: &World, folder: &str) {
    let page =
        |fee: &str| format!("<html><title>Fees</title><p>The annual <b>fee</b> is {fee}.</p>");
    let file = |name: &str, bytes: &[u8]| world.write(&format!("{folder}/{name}"), bytes);
    world.folder(&format!("{folder}/.evid"));
    file("page.html", page("waived in year one").as_bytes());
    file("new/page.html", page("20 USD").as_bytes());
    let chat = "{\"time\":\"2031-05-03 09:14:02\",\"sender\":\"Ana\",\"text\":\"\\u4e0b\\u5468\"}\n\
                {\"time\":\"2031-05-03 09:15:40\",\"sender\":\"Ben\",\"text\":\"weiter so\"}\n";
    file("chat.jsonl", chat.as_bytes());
    let letter = "From ana@example.org Sat May  3 18:20:05 2031\nFrom: ana@example.org\n\
                  Date: Sat, 3 May 2031 18:20:05 +0000\nSubject: =?utf-8?q?caf=C3=A9?=\n\n\
                  The fee is waived.\n\n";
    file("box.mbox", letter.repeat(2).as_bytes());
    file("empty.txt", b"");
    file("folder/one.txt", b"one\n");
    file("folder/below/two.csv", b"a,b\n1,2\n");
    file("plain.md", b"No citation, but https://example.org/other is named.\n");
}

/// Plays the story in a folder of a new world: before each line `between` may do something to
/// the store. What comes back is one answer for each line.
fn play(folder: &str, between: &dyn Fn(&Path)) -> Vec<(String, Value)> {
    let world = World::empty();
    lay_out(&world, folder);
    let store = world.path(folder).join(".evid");
    let mut told = Vec::new();
    for (number, line) in STORES.iter().chain(&ASKS).enumerate() {
        between(&store);
        if number == STORES.len() {
            world.write(&format!("{folder}/note.md"), note(&told).as_bytes());
        }
        // A command that is to be run stands behind `--`: the flag has to stand before it.
        let line = line.replacen("evid ", "evid --json ", 1);
        let said = run(world.sh(folder, &line));
        assert_eq!(said.err(), "", "{line}: {said:?}");
        told.push((format!("{:?} {line}", said.end), facts(said.json())));
    }
    told
}

/// A text that cites what the story has stored, well and badly.
fn note(told: &[(String, Value)]) -> String {
    let cite = |line: usize, thing: usize| {
        let (said, answer) = &told[line];
        let cite = &answer["things"][thing]["cite"];
        cite.as_str().unwrap_or_else(|| panic!("no citation: {said} {answer}")).to_owned()
    };
    format!(
        "{} \"waived in year one\"\n{} \"waived in year two\"\n{}#2 \"weiter so\"\n{}\n{}\n\
         .evid/T-12/page.0123456789abcdef.html\n",
        cite(0, 0),
        cite(0, 0),
        cite(2, 0),
        cite(3, 0),
        cite(8, 0),
    )
}

/// Of an answer what a program relies on: no sentence, and nothing that differs from one
/// computer or moment to the next.
fn facts(answer: Value) -> Value {
    let is_moment = |value: &Value| value.as_str().is_some_and(|text| text.starts_with("20"));
    match answer {
        Value::Object(keys) => {
            let own = keys.into_iter().filter(|(key, value)| match key.as_str() {
                "evid" | "say" | "id" | "path" | "lies" | "dated" | "why" | "look" | "new" => false,
                "at" => !is_moment(value),
                _ => true,
            });
            let of = |(key, value): (String, Value)| match key.as_str() {
                "doubts" => {
                    (key, json!(value.as_array().map_or(value.clone(), |all| all.len().into())))
                }
                _ => (key, facts(value)),
            };
            Value::Object(own.map(of).collect())
        }
        Value::Array(all) => all.into_iter().map(facts).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => answer,
    }
}

/// Deletes all views of a store: they are what stands in folders called `.text-1` and so on.
fn without_views(store: &Path) {
    for entry in fs::read_dir(store).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap().to_string_lossy().starts_with(".text-") {
            fs::remove_dir_all(path).unwrap();
        }
    }
}

fn assert_same(one: Vec<(String, Value)>, other: Vec<(String, Value)>) {
    assert_eq!(one.len(), other.len());
    for (one, other) in one.iter().zip(&other) {
        assert_eq!(one, other);
    }
}

#[test]
fn the_story_says_what_it_should_and_not_the_same_everywhere() {
    let told = play("work/p", &|_| {});
    let ends = |wanted: &str| told.iter().filter(|(said, _)| said.starts_with(wanted)).count();
    // Without all four ends in it the story would prove little.
    assert_eq!((ends("Exit(0)"), ends("Exit(1)"), ends("Exit(3)")), (21, 8, 3), "{told:#?}");
    let words = |told: &(String, Value)| told.1["things"].clone();
    let check: BTreeMap<String, String> = words(&told[STORES.len() + 18])
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["at"].to_string(), format!("{} {}", row["bytes"], row["words"])))
        .collect();
    let check: Vec<&str> = check.values().map(String::as_str).collect();
    let good = [
        r#""good" "there""#,
        r#""good" "absent""#,
        r#""good" "there""#,
        r#""good" "none given""#,
        r#""good" "none given""#,
        r#""never stored" "none given""#,
    ];
    assert_eq!(check, good);
}

#[test]
fn without_the_views_the_same_facts_come_out() {
    assert_same(play("work/p", &|_| {}), play("work/p", &without_views));
}

#[test]
fn in_another_place_the_same_facts_come_out() {
    assert_same(play("work/p", &|_| {}), play("home/Tage und 日記/it's here", &|_| {}));
}

/// Gives every folder and every original below here another name; the digits stay in it.
fn rename_all(folder: &Path) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("notes.") {
            continue;
        }
        if path.is_dir() {
            rename_all(&path);
            fs::rename(&path, folder.join(format!("was {name}"))).unwrap();
        } else {
            let digits = name.split_once('.').map_or(name.as_str(), |(_, rest)| rest);
            fs::rename(&path, folder.join(format!("X.{digits}"))).unwrap();
        }
    }
}

#[test]
fn whatever_the_names_have_become_every_citation_opens_and_says_so() {
    let world = World::empty();
    lay_out(&world, "work/p");
    let mut cites = Vec::new();
    for line in STORES {
        cites.extend(run(world.sh("work/p", line)).out().lines().map(str::to_owned));
    }
    assert_eq!(cites.len(), 12);
    let cite = |line: &String| line.split(' ').next().unwrap().to_owned();
    let before: Vec<Said> =
        cites.iter().map(|line| run(world.evid("work/p", ["cat", &cite(line)]))).collect();

    rename_all(&world.path("work/p/.evid"));

    for (line, before) in cites.iter().zip(before) {
        let now = run(world.evid("work/p", ["cat", &cite(line), "--json"]));
        assert_eq!(now.json()["things"][0]["bytes"], "moved", "{line}: {now:?}");
        let now = run(world.evid("work/p", ["cat", &cite(line)]));
        assert_eq!((now.end, &now.stdout), (End::Exit(0), &before.stdout), "{line}");
    }
    world.write("work/p/note.md", cites.join("\n").as_bytes());
    let said = run(world.evid("work/p", ["check", "note.md", "--json"]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
}

#[test]
fn whatever_a_content_is_it_is_kept_as_it_came() {
    let world = World::empty();
    world.folder("work/.evid");
    let noise: Vec<u8> = (0..70_000_u64).map(|n| (n * n % 251 + n / 7) as u8).collect();
    let key = ["-----BEGIN", "EXAMPLE PRIVATE", "KEY-----\nabc\n"].join(" ");
    world.write("work/first.txt", b"first\n");
    assert_eq!(run(world.evid("work", ["add", "first.txt", "--in", "T"])).end, End::Exit(0));
    let notes = run(world.sh("work", "cat .evid/T/notes.*")).stdout;
    let named: [(&str, &[u8]); 6] = [
        ("noise.pdf", &noise),
        ("nothing.html", b""),
        ("key.txt", key.as_bytes()),
        ("notes.ana@laptop-0000.jsonl", &notes),
        ("half.eml", b"\xff\xfe\0\0From: \n\n"),
        ("broken.json", b"{\"a\": \"\\ud83d\\u"),
    ];
    for (name, bytes) in named {
        for words in [vec!["add", name], vec!["add", "-", "--name", name]] {
            world.write(&format!("work/{name}"), bytes);
            let said =
                run_with_stdin(world.evid("work", words.iter().chain(&["--in", "T"])), bytes);
            // Where nothing came through a pipe, what writes into it may have failed.
            let is_none = bytes.is_empty() && words[1] == "-";
            assert_eq!(said.end, End::Exit(if is_none { 3 } else { 0 }), "{name}: {said:?}");
            let cite = said.out().trim_end();
            let back = run(world.evid("work", ["cat", cite]));
            assert_eq!((back.end, back.stdout.as_slice()), (End::Exit(0), bytes), "{name}");
            let hash = run(world.sh("work", &format!("shasum -a 256 '{cite}'")));
            let digits: String = hash.out().chars().take(16).collect();
            assert!(cite.contains(&digits), "{name}: {cite} {hash:?}");
        }
    }
    let check = run(world.evid("work", ["check"]));
    assert_eq!(check.end, End::Exit(0), "{check:?}");
}

/// The bytes of every file below a folder.
fn bytes_below(folder: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            bytes_below(&path, found);
        } else {
            found.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
}

/// The command lines that evid prints as advice: each stands at the end of its line, behind a
/// colon. One that shows only the form, with a word such as PLACE in it, is none.
fn advice(said: &Said) -> Vec<String> {
    let forms = ["THING", "PLACE", "WHAT", "WORDS", "TEXT", "FILE", "COMMAND", "DAY", "SPAN"];
    let is_form = |line: &str| line.split([' ', '/']).any(|word| forms.contains(&word));
    let of_line = |line: &str| {
        let starts = [(": evid ", "evid"), (": write evid ", "evid"), (": mkdir ", "mkdir")];
        let found =
            starts.iter().filter_map(|(start, word)| Some((line.rsplit_once(start)?.1, word)));
        found.min_by_key(|(rest, _)| rest.len()).map(|(rest, word)| format!("{word} {rest}"))
    };
    let lines = said.out().lines().chain(said.err().lines());
    lines.filter_map(of_line).filter(|line| !is_form(line)).collect()
}

#[test]
fn every_command_line_that_is_printed_as_advice_runs_and_takes_nothing_away() {
    let world = World::empty();
    lay_out(&world, "work/it's p");
    world.write("work/it's p/.evid/T-12/.~evid-0123456789abcdef", b"half a fi");
    world.write("work/it's p/old.txt", b"old\n");
    world.set_modified("work/it's p/old.txt", common::moment("2026-01-31T10:00:00Z"));
    world.folder("home/elsewhere");
    let scenes = [
        // Older than the newest: what would make it the newest one.
        ("work/it's p", "evid add page.html --in T-12 --when 2026-06-03", 0),
        ("work/it's p", "evid add new/page.html --in T-12 --when 2026-05-03", 1),
        // Its own date is old: perhaps it was read then.
        ("work/it's p", "evid add old.txt --in T-12", 1),
        ("work/it's p", "evid add old.txt --in T-12 --name 'the old one.txt'", 1),
        // A mistake can be taken back.
        ("work/it's p", "evid add T-12/old.txt --wrong 'not this'", 1),
        // What was cut short can be stored.
        ("work/it's p", "evid check", 1),
        // A thing where a place goes, and a place where a thing goes.
        ("work/it's p", "evid cat T-12", 1),
        ("work/it's p", "evid check T-12", 1),
        ("work/it's p", "evid check --in T-12/page.html", 1),
        // No store but the one at home.
        ("home/elsewhere", "echo one | evid add - --in T-1", 1),
    ];
    for (folder, line, count) in scenes {
        let said = run(world.sh(folder, line));
        let lines = advice(&said);
        assert_eq!(lines.len(), count, "{line}: {lines:?} in {said:?}");
        for advice in lines {
            let mut before = BTreeMap::new();
            bytes_below(&world.path(""), &mut before);
            let said = run(world.sh("tmp", &advice));
            assert!(matches!(said.end, End::Exit(0 | 1)), "{line}: {advice}: {said:?}");
            for (path, bytes) in before {
                // What was cut short has become an original; notes grow at their end.
                let is_moved = path.to_string_lossy().contains(".~evid-");
                let now = fs::read(&path).unwrap_or_default();
                assert!(is_moved || now.starts_with(&bytes), "{advice}: {path:?} is not as it was");
            }
        }
    }
}
