//! One file changes the disk: src/bytes/disk.rs. No other file under src/ names a call that
//! writes, moves or removes, and no file at all names one that removes a folder, changes a
//! file that is there, or replaces one. So whoever wants to know what evid can do to a disk
//! reads one file, and the disk in memory that stands in for it in the tests stands in for
//! all of it.
//!
//! This is a rule of the kind "only this one file may", which a lint cannot hold (see
//! clippy.toml). It reads the source as text: it is a tripwire for the honest, not a proof.
//! The unit tests of a file are left out, because tests set their own stage with std.
#![cfg(test)]

use std::fs;
use std::path::{Path, PathBuf};

/// The one file that may change the disk.
const THE_WRITER: &str = "src/bytes/disk.rs";

/// How a call that changes a disk is written, or the way to one is opened.
const CHANGES: [&str; 17] = [
    "OpenOptions",
    "File::create",
    "fs::write",
    "fs::copy",
    "rename(",
    "remove_file",
    "remove_dir",
    "create_dir",
    "hard_link",
    "symlink(",
    "soft_link",
    "set_permissions",
    "set_len",
    "set_times",
    "set_modified",
    "rustix::fs",
    "rustix::io",
];

/// What not even the writer does: remove a folder, open a file that may be there for
/// writing, cut one short, add to one, copy over one, or change what may be done with one.
const NEVER: [&str; 10] = [
    "remove_dir",
    "File::create",
    "fs::write",
    "fs::copy",
    ".create(true)",
    ".append(",
    ".truncate(",
    "set_len",
    "set_permissions",
    "set_times",
];

/// How the way to a network is opened. evid fetches nothing and tells nobody anything.
const NET: [&str; 6] =
    ["std::net", "TcpStream", "UdpSocket", "UnixStream", "UnixListener", "rustix::net"];

/// The places in a source where a word stands as a name of its own, not as the end of a
/// longer one (`is_symlink(` does not name `symlink(`), each with the number of its line.
/// Comments are left out, and so are the unit tests at the end of the file.
fn named(source: &str, word: &str) -> Vec<usize> {
    let code = source.split_once("\n#[cfg(test)]\n").map_or(source, |(code, _)| code);
    let begins_a_name = |before: &str| {
        !before.chars().next_back().is_some_and(|last| last.is_alphanumeric() || last == '_')
    };
    let in_code = |line: &&str| !line.trim_start().starts_with("//");
    let lines = code.lines().enumerate().filter(|(_, line)| in_code(line));
    let names = |line: &str| {
        line.match_indices(word).any(|(at, _)| line.get(..at).is_some_and(begins_a_name))
    };
    lines.filter(|(_, line)| names(line)).map(|(number, _)| number + 1).collect()
}

/// Every Rust file under src/, as a path from the root and its text.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    let mut folders = vec![root.join("src")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path: PathBuf = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let shown = path.strip_prefix(root).unwrap().display().to_string();
                found.push((shown, fs::read_to_string(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn only_one_file_names_a_call_that_changes_the_disk() {
    let sources = sources();
    assert!(sources.iter().any(|(file, _)| file == THE_WRITER), "{THE_WRITER} is not there");
    for (file, source) in sources.iter().filter(|(file, _)| file != THE_WRITER) {
        for word in CHANGES {
            let lines = named(source, word);
            assert!(
                lines.is_empty(),
                "{file} names `{word}` in line {lines:?}: only {THE_WRITER} changes the disk. \
                 Ask it for the step, through the trait `Disk`, so that the tests can fail it \
                 and cut its power"
            );
        }
    }
}

#[test]
fn the_writer_removes_no_folder_and_changes_no_file_that_is_there() {
    let sources = sources();
    let (_, writer) = sources.iter().find(|(file, _)| file == THE_WRITER).unwrap();
    for word in NEVER {
        let lines = named(writer, word);
        assert!(
            lines.is_empty(),
            "{THE_WRITER} names `{word}` in line {lines:?}: evid adds to a disk and changes \
             nothing that is there, and the one thing it removes is a temporary file of its own"
        );
    }
    // A file is opened for writing in one place, and there it has to be new.
    let opened = named(writer, ".write(true)");
    assert_eq!(opened, named(writer, ".write(true).create_new(true)"), "{THE_WRITER}");
    assert_eq!(opened.len(), 1, "{THE_WRITER} opens a file for writing in lines {opened:?}");
    // One line removes, and one moves in a way that could replace: the second step of the
    // two on a disk that has no better, after the look.
    for (word, what) in [
        ("remove_file", "removes a file"),
        ("fs::rename(", "moves and replaces"),
        // Only the file into which the shell sent an output, never one of a store.
        ("set_modified", "dates a file"),
    ] {
        let lines = named(writer, word);
        assert_eq!(lines.len(), 1, "{THE_WRITER} {what} in lines {lines:?}, one is the ceiling");
    }
}

#[test]
fn no_file_opens_a_connection_and_two_run_a_command() {
    let mut runs = Vec::new();
    for (file, source) in sources() {
        for word in NET {
            let lines = named(&source, word);
            assert!(
                lines.is_empty(),
                "{file} names `{word}` in line {lines:?}: evid fetches nothing"
            );
        }
        if !named(&source, "Command::new").is_empty() {
            runs.push(file);
        }
    }
    // What stands behind `--`; and the program of the system that gives the text of a PDF.
    assert_eq!(runs, ["src/command.rs", "src/text.rs"], "nothing else is run");
}

/// The reader of source itself: it must see a call where one is, or the rule guards nothing.
#[test]
fn a_call_is_seen_where_it_stands_and_not_in_a_comment_a_test_or_a_longer_name() {
    let source = "use std::fs;\n\
                  // fs::write(a, b) would be wrong\n\
                  fn a() { fs::write(a, b); }\n\
                  fn b() { if kind.is_symlink() { symlink(a, b) } }\n\
                  fn c() { fs::symlink_metadata(a); other_rename(a); }\n\
                  \n#[cfg(test)]\nmod tests {\n    fn d() { fs::write(a, b); }\n}\n";
    assert_eq!(named(source, "fs::write"), [3]);
    assert_eq!(named(source, "symlink("), [4]);
    assert_eq!(named(source, "rename("), [] as [usize; 0]);
    assert_eq!(named(source, "remove_dir"), [] as [usize; 0]);
}
