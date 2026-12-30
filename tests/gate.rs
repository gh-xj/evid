//! What comes in, and what does not. Whatever is handed over is stored, or refused before a
//! byte of it is read: there is no third way. And no command, no flag, no kind of note and no
//! key comes in without a case and a word in the pages.
#![cfg(test)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::{env, fs};

use common::{WITHOUT, World, run};
use evid::surface::SURFACE;
use serde_json::Value;

const TESTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");

/// Whatever flags stand together, each with a value that it understands.
const FLAGS: [&str; 7] = [
    "--in T-1/a",
    "--from 'https://example.org/x?y=1#z'",
    "--quote 'forty two'",
    "--when 2020-05-03",
    "--name n.txt",
    "--dry-run",
    "--wrong 'by mistake'",
];

/// Whatever is handed over, and how many originals that makes.
const THINGS: [(&str, usize); 8] = [
    ("letter.txt", 1),
    ("folder", 2),
    ("letter.txt folder/noise.bin", 2),
    ("-", 1),
    ("-- sh -c 'echo forty two; touch ran'", 1),
    ("letter.txt -- sh -c 'touch ran; cat letter.txt; echo oh >&2'", 3),
    ("nothing.txt", 1),
    ("folder/noise.bin", 1),
];

/// Hands one thing over with one set of flags, in a folder of its own, and gives back what is
/// not as it should be.
fn hand_over(world: &World, number: usize) -> Option<String> {
    let (things, count) = THINGS[number % THINGS.len()];
    let has = |flag: usize| (number / THINGS.len()) & (1 << flag) != 0;
    let flags: Vec<&str> = (0..FLAGS.len()).filter(|flag| has(*flag)).map(|f| FLAGS[f]).collect();
    let (before, behind) = things
        .split_once("--")
        .map_or((things, ""), |(files, _)| (files, things.get(files.len()..).unwrap_or_default()));
    let call = format!("evid add {before} {} {behind}", flags.join(" "));
    let folder = format!("work/{number}");
    world.folder(&format!("{folder}/.evid"));
    world.write(&format!("{folder}/letter.txt"), b"forty two\n");
    world.write(&format!("{folder}/nothing.txt"), b"");
    world.write(&format!("{folder}/folder/noise.bin"), &[0, 255, 13, 10, 0]);
    world.write(&format!("{folder}/folder/deep/b.txt"), b"forty two\nand more\n");
    let then = world.listing(&folder);
    // What evid leaves of its standard input is counted behind it.
    let said = run(world.sh(&folder, &format!("{{ {call}; echo $?; wc -c; }} < letter.txt")));
    let now = world.listing(&folder);
    let mut lines: Vec<&str> = said.out().lines().collect();
    let left = lines.pop()?.trim() == "10";
    let exit = lines.pop()?;
    let originals =
        now.lines().filter(|path| path.contains(".evid/T-1/a/") || path.contains("/inbox/"));
    // Beside the originals of a place lie its notes, and what tells git to stay out.
    let is_original =
        |path: &&str| !path.ends_with('/') && !path.contains("/.git/") && !path.contains("/notes.");
    let originals = originals.filter(is_original).count();
    let (is_trial, is_wrong) = (has(5), has(6));
    let is_mixed = is_wrong && (flags.len() > 1 + usize::from(is_trial) || !behind.is_empty());
    let is_right = match exit {
        "2" => now == then && left,
        _ if is_mixed => false,
        _ if is_trial => now == then,
        _ if is_wrong => originals == 0,
        "0" | "1" | "3" => originals == count && lines.len() == count,
        _ => false,
    };
    (!is_right).then(|| format!("{call}\n{said:?}\n{now}"))
}

#[test]
fn whatever_is_handed_over_is_stored_or_refused_before_a_byte_is_read() {
    let world = World::empty();
    let all: Vec<usize> = (0..THINGS.len() << FLAGS.len()).collect();
    let some = |numbers: &[usize]| -> Vec<String> {
        numbers.iter().filter_map(|number| hand_over(&world, *number)).collect()
    };
    let wrong: Vec<String> = thread::scope(|scope| {
        let parts: Vec<_> = all.chunks(128).map(|part| scope.spawn(|| some(part))).collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), all.len(), wrong.join("\n"));
}

/// All that evid writes of a thing, one after the other.
const STORY: &str = "
    printf 'a\n' > a.txt
    EVID_BY=ana evid add a.txt --in T-1 --from https://example.org/a --when 2020-05-03 --quote a
    evid add a.txt --in T-1 --name b.txt -- sh -c 'echo c; echo d >&2; exit 4'
    evid add .evid/T-1/a.*.txt --wrong 'the other one'
    evid add $(grep wrong .evid/.notes/*.jsonl | cut -c8-23) --wrong 'it was the right one'
    cat .evid/.notes/*.jsonl";

#[test]
fn a_note_has_no_kind_and_no_key_that_the_page_does_not_name() {
    let world = World::empty();
    world.folder("work/.evid");
    let said = run(world.sh("work", STORY));
    let page = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/format.md")).unwrap();
    let page = page.split("\n## A note\n").nth(1).unwrap().split("\n## ").next().unwrap();
    let named: BTreeSet<&str> = page.split('`').skip(1).step_by(2).collect();
    let (mut kinds, mut keys) = (BTreeSet::new(), BTreeSet::new());
    for line in said.out().lines().filter(|line| line.starts_with('{')) {
        let line: Value = serde_json::from_str(line).unwrap();
        kinds.insert(line["kind"].as_str().unwrap().to_owned());
        keys.extend(line.as_object().unwrap().keys().cloned());
    }
    assert_eq!(kinds, BTreeSet::from(["came".to_owned(), "wrong".to_owned()]), "{said:?}");
    let unnamed: Vec<&String> =
        keys.iter().chain(&kinds).filter(|key| !named.contains(key.as_str())).collect();
    assert!(unnamed.is_empty(), "{unnamed:?} are not in docs/format.md");
    // The story has every key that there is, or the test shows nothing.
    let missed: Vec<&&str> = evid::note::KEYS.iter().filter(|key| !keys.contains(**key)).collect();
    assert!(missed.is_empty(), "{missed:?} are in no note: {said:?}");
}

/// The programs of all tests, as cargo has built them beside this one: of each the latest.
fn programs() -> Vec<PathBuf> {
    let beside = env::current_exe().unwrap().parent().unwrap().to_owned();
    let mut programs = BTreeMap::new();
    for entry in fs::read_dir(beside).unwrap().map(Result::unwrap) {
        let name = entry.file_name().into_string().unwrap();
        let Some((test, _)) = name.rsplit_once('-').filter(|_| !name.contains('.')) else {
            continue;
        };
        let made = (entry.metadata().unwrap().modified().unwrap(), entry.path());
        let latest = programs.entry(test.to_owned()).or_insert_with(|| made.clone());
        *latest = made.max(latest.clone());
    }
    let is_test = |test: &String| Path::new(TESTS).join(format!("{test}.rs")).exists();
    programs.retain(|test, _| is_test(test));
    programs.into_values().map(|(_, program)| program).collect()
}

/// The tests of a question that go red with an evid that does not understand a word.
fn red_without(programs: &[PathBuf], word: &str, case: &str) -> Vec<String> {
    let prefix = format!("e{}_", case.trim_start_matches("E-"));
    let mut red = Vec::new();
    for program in programs {
        let mut tests = Command::new(program);
        let said = tests.args([&prefix, "--test-threads=4"]).env(WITHOUT, word).output().unwrap();
        let said = String::from_utf8_lossy(&said.stdout).into_owned();
        let names = said.lines().filter_map(|line| line.strip_suffix(" ... FAILED"));
        red.extend(names.map(|name| name.trim_start_matches("test ").to_owned()));
    }
    red
}

#[test]
fn every_command_and_flag_is_needed_by_the_case_that_it_names() {
    let of_commands = SURFACE.commands.iter().map(|command| (command.name, command.case));
    let flags = SURFACE.commands.iter().flat_map(|command| command.flags).chain(SURFACE.flags);
    let all: BTreeSet<(&str, &str)> =
        flags.map(|flag| (flag.name, flag.case)).chain(of_commands).collect();
    let programs = programs();
    assert!(!programs.is_empty(), "cargo named no tests");
    let not_needed: Vec<String> = thread::scope(|scope| {
        let one = |(word, case): (&'static str, &'static str)| {
            let is_needed = !red_without(&programs, word, case).is_empty();
            (!is_needed).then(|| format!("{word}: no test of {case} goes red without it"))
        };
        let runs: Vec<_> = all.iter().map(|each| scope.spawn(move || one(*each))).collect();
        runs.into_iter().filter_map(|run| run.join().unwrap()).collect()
    });
    for (word, _) in all {
        let worlds = fs::read_dir(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let worlds = worlds.map(|entry| entry.unwrap().path());
        let is_of_it = |path: &PathBuf| path.to_string_lossy().ends_with(word);
        worlds
            .filter(is_of_it)
            .filter(|path| is_apart(path, word))
            .for_each(|path| common::remove(&path));
    }
    assert!(not_needed.is_empty(), "{}", not_needed.join("\n"));
}

/// Whether a folder of worlds is one of a run without this word, not that of the tests as such.
fn is_apart(path: &Path, word: &str) -> bool {
    let name = path.file_name().unwrap().to_string_lossy();
    let test = name.strip_suffix(word).unwrap_or_default();
    Path::new(TESTS).join(format!("{test}.rs")).exists()
}
