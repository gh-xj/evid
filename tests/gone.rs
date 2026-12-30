//! evid does not pretend. In a store where all is well, every file and every folder is taken
//! away once, locked once and damaged once, one at a time, and then everything is asked again:
//! each command answers as before, or it names what is wrong.
#![cfg(test)]

mod common;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;

use common::{End, Said, World, run};
use serde_json::Value;

/// How the store comes to be.
const STORES: [&str; 8] = [
    "evid add old/fee.html --in T-12 --when 2026-05-03 --quote 'costs 45 a year'",
    "evid add fee.html --in T-12 --when 2026-06-03",
    "evid add chat.txt --in chat/2031 --when 2026-05-04",
    "evid add --in T-12/runs --name o.txt --when 2026-05-05 -- sh -c 'echo out; echo err >&2; exit 1'",
    "evid add bad.txt --in T-12 --when 2026-05-06",
    "evid add T-12/bad.txt --wrong 'the wrong page'",
    "evid add fee.html --in other --when 2026-06-03",
    "evid search nowhere > nowhere.out; true",
];

/// What is asked of it, before and after. `CITES` is a text that cites four things.
const ASKS: [&str; 16] = [
    "ls",
    "ls T-12",
    "ls T-12/fee.html",
    "ls chat",
    "ls nowhere",
    "cat T-12/fee.html",
    "cat fee.html --text",
    "cat chat.txt",
    "cat T-12/bad.txt",
    "search year",
    "search year --in T-12",
    "search nowhere",
    "check",
    "check --in chat",
    "check note.md",
    "check note.md --text",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Harm {
    Gone,
    Locked,
    Damaged,
}

fn ask(world: &World, folder: &str, ask: &str) -> Said {
    run(world.sh(folder, &format!("evid {ask} --json")))
}

/// Every file and folder below here, each with the path from the first folder.
fn all_below(folder: &Path, above: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let path = format!("{above}/{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            all_below(&entry.path(), &path, found);
        }
        found.push(path);
    }
}

/// Does it to a file or a folder. Whether it could be done is the answer: a folder is not
/// damaged, nor is an empty file.
fn harm(path: &Path, how: Harm) -> bool {
    match how {
        Harm::Gone if path.is_dir() => fs::remove_dir_all(path).unwrap(),
        Harm::Gone => fs::remove_file(path).unwrap(),
        Harm::Locked => fs::set_permissions(path, Permissions::from_mode(0o000)).unwrap(),
        Harm::Damaged => {
            let mut bytes = if path.is_dir() { Vec::new() } else { fs::read(path).unwrap() };
            let middle = bytes.len() / 2;
            let Some(byte) = bytes.get_mut(middle) else { return false };
            *byte ^= 1;
            fs::set_permissions(path, Permissions::from_mode(0o600)).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }
    true
}

/// An answer in its parts: how it ended, and each sentence, thing and missed thing in it; none
/// has what belongs to one copy of the store.
fn parts(said: &Said, folder: &str) -> (End, Vec<String>) {
    let bare =
        |value: &Value| value.to_string().replace(folder, "COPY").replace("work/whole", "COPY");
    let answer: Value = serde_json::from_str(said.out()).unwrap_or(Value::Null);
    let all = ["say", "things", "missed"].iter().filter_map(|key| answer[key].as_array());
    (said.end, all.flatten().map(bare).collect())
}

/// Whether an answer that changed says why: what is new in it names the file or the folder, by
/// its path, its name or its digits; a list of places names the place.
fn names(new: &[&String], ask: &str, path: &str) -> bool {
    let inside = path.trim_start_matches(".evid/").trim_start_matches(".text-2/");
    let name = inside.rsplit('/').next().unwrap();
    let digits = name.split('.').find(|part| part.len() == 16);
    let place = inside.rsplit_once('/').map(|(place, _)| format!("\"place\":\"{place}\""));
    let is_named = |part: &&String| {
        part.contains(inside)
            || part.contains(name)
            || digits.is_some_and(|digits| part.contains(digits))
            || ask == "ls" && place.as_ref().is_some_and(|place| part.contains(place))
    };
    new.iter().any(is_named)
}

/// Answers that may change without a word, and why.
fn is_true_as_it_is(ask: &str, path: &str, (end, now): &(End, Vec<String>)) -> bool {
    // What is asked of one place says beside it what is elsewhere, as it is now. If that is
    // less than before, the answer is still true, as long as it is the same answer.
    let is_elsewhere = ask.contains("T-12") && !path.contains("T-12") && path != ".evid";
    let is_same = |things: usize| *end == End::Exit(0) && now.len() >= things;
    // What was called a mistake and is taken out then is only counted; `evid ls` names it.
    let is_mistake =
        ask == "check" && path.contains("bad.") && now.concat().contains("taken out: 1");
    is_elsewhere && is_same(2) || is_mistake
}

#[test]
fn whatever_is_gone_locked_or_damaged_is_named_by_every_command_that_it_touches() {
    let world = World::empty();
    let page = |fee: &str| format!("<html><title>Fees</title><p>The card costs {fee} a year.</p>");
    world.write("work/whole/old/fee.html", page("45").as_bytes());
    world.write("work/whole/fee.html", page("50").as_bytes());
    world.write("work/whole/chat.txt", b"Ann: the fee is due this year\nBob: ok\n");
    world.write("work/whole/bad.txt", b"a mistake\n");
    world.folder("work/whole/.evid");
    let stored = STORES.map(|line| run(world.sh("work/whole", line)).out().to_owned()).concat();
    let cites: Vec<&str> = stored.lines().collect();
    assert_eq!(cites.len(), 7, "{stored}");
    world.write("work/whole/note.md", stored.as_bytes());
    let mut paths = vec![".evid".to_owned()];
    all_below(&world.path("work/whole/.evid"), ".evid", &mut paths);
    assert!(paths.len() > 30, "{paths:?}");
    let before = ASKS.map(|line| parts(&ask(&world, "work/whole", line), "work/whole"));

    let harms = [Harm::Gone, Harm::Locked, Harm::Damaged];
    let cases: Vec<(usize, &String, Harm)> = harms
        .iter()
        .flat_map(|how| paths.iter().map(move |path| (path, *how)))
        .enumerate()
        .map(|(number, (path, how))| (number, path, how))
        .collect();
    let one = |(number, path, how): &(usize, &String, Harm)| {
        let folder = format!("work/copy{number}");
        let copied = run(world.sh("work", &format!("cp -Rp whole copy{number}")));
        assert_eq!(copied.end, End::Exit(0), "{copied:?}");
        let harmed = world.path(&folder).join(path);
        if !harm(&harmed, *how) {
            return Vec::new();
        }
        let mut silent = Vec::new();
        for (line, before) in ASKS.iter().zip(&before) {
            let said = ask(&world, &folder, line);
            let now = parts(&said, &folder);
            let new: Vec<&String> = now.1.iter().filter(|part| !before.1.contains(part)).collect();
            if now != *before && !names(&new, line, path) && !is_true_as_it_is(line, path, &now) {
                silent.push(format!("{how:?} {path}: evid {line}: {said:?}"));
            }
        }
        if *how == Harm::Locked {
            fs::set_permissions(&harmed, Permissions::from_mode(0o700)).unwrap();
        }
        silent
    };
    let silent: Vec<String> = thread::scope(|scope| {
        let parts = cases.chunks(cases.len().div_ceil(8));
        let parts: Vec<_> = parts
            .map(|part| scope.spawn(|| part.iter().flat_map(&one).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(
        silent.is_empty(),
        "{} answers changed without a word:\n{}",
        silent.len(),
        silent.join("\n")
    );
}
