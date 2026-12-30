//! The ceilings that keep evid small. Each one goes red with a sentence that says what to cut.
//!
//! The numbers stand in docs/TASTE.md, under "Staying small", and are read from there: only the
//! owner raises one. To lower one needs no reason. The two that stand here, and those in
//! clippy.toml, are ceilings of the same kind.
#![cfg(test)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use evid::surface::SURFACE;

/// Crates that Cargo.toml names, of every kind.
const DIRECT_DEPENDENCIES: usize = 8;
/// Files under src/ that name the terminal's two streams.
const FILES_THAT_PRINT: usize = 1;
/// Characters in a line of the help and of docs/format.md.
const WIDTH: usize = 100;

/// The number in bold that stands before these words on the page of the charter.
fn ceiling(what: &str) -> usize {
    let page = read("docs/TASTE.md");
    let (_, page) = page.split_once("\n## Staying small\n").unwrap();
    let ceilings = page.lines().next().unwrap();
    let mut before = ceilings.split(what);
    let (Some(before), Some(_)) = (before.next(), before.next()) else {
        panic!("docs/TASTE.md gives no ceiling for {what:?} in the line under \"Staying small\"");
    };
    let number = before.trim_end().strip_suffix("**").and_then(|before| before.rsplit("**").next());
    number.and_then(|number| number.parse().ok()).unwrap_or_else(|| {
        panic!("docs/TASTE.md has no number in bold right before {what:?}");
    })
}

#[test]
fn commands() {
    let (count, ceiling) = (SURFACE.commands.len(), ceiling("commands"));
    assert!(
        count <= ceiling,
        "{count} commands, the ceiling is {ceiling}: \
         take one out, or let one do the work of two, before another comes in"
    );
}

#[test]
fn flags() {
    let of_commands: usize = SURFACE.commands.iter().map(|command| command.flags.len()).sum();
    let (count, ceiling) = (SURFACE.flags.len() + of_commands, ceiling("flags"));
    assert!(
        count <= ceiling,
        "{count} flags in all, the ceiling is {ceiling}: \
         take out one that no real use needed, before another comes in"
    );
}

#[test]
fn help() {
    let words = printed(&["--help"]);
    let (lines, ceiling) = (words.lines().count(), ceiling("lines of help"));
    assert!(
        lines <= ceiling,
        "the help has {lines} lines, the ceiling is {ceiling}: \
         say less there, or take out what needs so many words"
    );
    not_too_wide("docs/help.txt", &words);
    // The same page is all that is ever printed as help.
    for command in SURFACE.commands {
        assert_eq!(printed(&[command.name, "--help"]), words, "evid {} --help", command.name);
    }
}

#[test]
fn format() {
    let page = read("docs/format.md");
    let (lines, ceiling) = (page.lines().count(), ceiling("lines of `docs/format.md`"));
    assert!(
        lines <= ceiling,
        "docs/format.md has {lines} lines, the ceiling is {ceiling}: \
         a format that does not fit one page has a rule too many, take that rule out of the format"
    );
    not_too_wide("docs/format.md", &page);
}

#[test]
fn direct_dependencies() {
    let (direct, _) = locked();
    let count = direct.len();
    assert!(
        count <= DIRECT_DEPENDENCIES,
        "{count} direct dependencies ({}), the ceiling is {DIRECT_DEPENDENCIES}: \
         drop one, or write the little that is used of it here, before another comes in",
        direct.join(", ")
    );
}

#[test]
fn locked_packages() {
    let ((_, count), ceiling) = (locked(), ceiling("crates in `Cargo.lock`"));
    assert!(
        count <= ceiling,
        "{count} packages in Cargo.lock besides evid, the ceiling is {ceiling}: \
         take the dependency that brings the most with it out, or turn off what is not used of it"
    );
}

#[test]
fn printing() {
    let names_a_stream = |source: &str| source.contains("stdout()") || source.contains("stderr()");
    let files = rust_files();
    let files: Vec<String> =
        files.iter().filter(|file| names_a_stream(&read(file))).map(|file| shown(file)).collect();
    assert!(
        files.len() <= FILES_THAT_PRINT,
        "{} files name the terminal ({}), the ceiling is {FILES_THAT_PRINT}: \
         hand the words to src/print.rs and write to no stream anywhere else",
        files.len(),
        files.join(", ")
    );
}

/// The names of the direct dependencies of evid, and the number of all other packages, as
/// Cargo.lock has them. That file is written by cargo, in one shape.
fn locked() -> (Vec<String>, usize) {
    let lock = read("Cargo.lock");
    let (own, others): (Vec<&str>, Vec<&str>) = lock
        .split("\n[[package]]\n")
        .skip(1)
        .partition(|package| package.starts_with("name = \"evid\"\n"));
    let [own] = own.as_slice() else {
        panic!("Cargo.lock has {} packages called evid, it must have one", own.len());
    };
    let direct = match own.split_once("\ndependencies = [\n") {
        None => Vec::new(),
        Some((_, list)) => {
            list.lines().take_while(|line| *line != "]").map(name_in_a_list).collect()
        }
    };
    (direct, others.len())
}

/// ` "name",` or ` "name 1.2.3",` as it stands in a list of Cargo.lock.
fn name_in_a_list(line: &str) -> String {
    let entry = line.trim().trim_end_matches(',').trim_matches('"');
    entry.split(' ').next().unwrap_or(entry).to_owned()
}

fn not_too_wide(what: &str, text: &str) {
    for (number, line) in text.lines().enumerate() {
        let width = line.chars().count();
        assert!(
            width <= WIDTH,
            "{what}, line {} has {width} characters, the ceiling is {WIDTH}: say it shorter",
            number + 1
        );
    }
}

/// What evid prints for a command line that it understands.
fn printed(words: &[&str]) -> String {
    let said = Command::new(env!("CARGO_BIN_EXE_evid")).args(words).output().unwrap();
    assert!(said.status.success(), "evid {words:?} ended with {}", said.status);
    String::from_utf8(said.stdout).unwrap()
}

/// Every Rust file under src/.
fn rust_files() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root().join("src")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn read(file: impl AsRef<Path>) -> String {
    let path = root().join(file);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A path as it is said in a message: from the root of the repository.
fn shown(file: &Path) -> String {
    file.strip_prefix(root()).unwrap_or(file).display().to_string()
}

/// The root of the repository.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}
