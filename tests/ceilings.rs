//! The ceilings that keep evid small. Each one goes red with a sentence that says what to cut.
//!
//! A ceiling may be raised only in a commit that says what was removed in exchange.
//! To lower one needs no reason. The numbers in clippy.toml are ceilings of the same kind.
#![cfg(test)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use evid::surface::SURFACE;

/// Commands in the table.
const COMMANDS: usize = 7;
/// Flags in the table: those of evid and those of every command together.
const FLAGS: usize = 24;
/// Lines of docs/help.txt, the words that come before the rows of the table.
const HELP_LINES: usize = 25;
/// Characters in a line of help, in the file and as printed.
const HELP_WIDTH: usize = 100;
/// Lines of docs/format.md, the one page from which a reader in another language is written.
const FORMAT_LINES: usize = 100;
/// Lines under src/ that are neither blank nor comment nor test.
const CODE_LINES: usize = 4_000;
/// Crates that Cargo.toml names, of every kind.
const DIRECT_DEPENDENCIES: usize = 8;
/// Packages in Cargo.lock besides evid: all that the named crates bring with them.
const LOCKED_PACKAGES: usize = 40;
/// Files under src/ that name the terminal's two streams.
const FILES_THAT_PRINT: usize = 1;

#[test]
fn commands() {
    let count = SURFACE.commands.len();
    assert!(
        count <= COMMANDS,
        "{count} commands, the ceiling is {COMMANDS}: \
         take one out, or let one do the work of two, before another comes in"
    );
}

#[test]
fn flags() {
    let of_commands: usize = SURFACE.commands.iter().map(|command| command.flags.len()).sum();
    let count = SURFACE.flags.len() + of_commands;
    assert!(
        count <= FLAGS,
        "{count} flags in all, the ceiling is {FLAGS}: \
         take out one that no real use needed, before another comes in"
    );
}

#[test]
fn help() {
    let words = read("docs/help.txt");
    let lines = words.lines().count();
    assert!(
        lines <= HELP_LINES,
        "docs/help.txt has {lines} lines, the ceiling is {HELP_LINES}: \
         say less there, the rows of the table are printed after it anyway"
    );
    not_too_wide("docs/help.txt", &words);
    not_too_wide("evid --help", &printed(&["--help"]));
    for command in SURFACE.commands {
        let said = printed(&[command.name, "--help"]);
        not_too_wide(&format!("evid {} --help", command.name), &said);
    }
}

#[test]
fn format() {
    let page = match fs::read_to_string(root().join("docs/format.md")) {
        Ok(page) => page,
        // The format is not written down yet.
        Err(none) if none.kind() == io::ErrorKind::NotFound => return,
        Err(other) => panic!("docs/format.md is there and cannot be read: {other}"),
    };
    let lines = page.lines().count();
    assert!(
        lines <= FORMAT_LINES,
        "docs/format.md has {lines} lines, the ceiling is {FORMAT_LINES}: \
         a format that does not fit one page has a rule too many, take that rule out of the format"
    );
}

#[test]
fn code() {
    let count: usize = rust_files().iter().map(|file| code_lines(&shown(file), &read(file))).sum();
    assert!(
        count <= CODE_LINES,
        "{count} lines of code under src/, the ceiling is {CODE_LINES}: \
         delete a feature, or what a feature no longer needs, before more is written"
    );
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
    let (_, count) = locked();
    assert!(
        count <= LOCKED_PACKAGES,
        "{count} packages in Cargo.lock besides evid, the ceiling is {LOCKED_PACKAGES}: \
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

/// The counter itself: it must not take code for something else, or the ceiling guards nothing.
#[test]
fn only_code_is_counted_as_code() {
    let source =
        "//! About.\n\nuse std::fs;\n\n/// Does.\nfn does() {\n    // why\n    fs::x();\n}\n";
    assert_eq!(code_lines("a.rs", source), 4);
    let tests = "\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn holds() {\n    }\n}\n";
    assert_eq!(code_lines("a.rs", &format!("{source}{tests}")), 4);
    assert_eq!(code_lines("a.rs", "/* not a\n   line comment */\n"), 2);
}

#[test]
#[should_panic(expected = "a.rs: the tests are not the last thing in the file")]
fn code_after_the_tests_is_not_left_out_in_silence() {
    code_lines("a.rs", "fn a() {}\n\n#[cfg(test)]\nmod tests {\n}\n\nfn hidden() {}\n");
}

#[test]
#[should_panic(expected = "a.rs: `#[cfg(test)]` stands before something else than `mod tests {`")]
fn code_behind_a_test_mark_is_not_left_out_in_silence() {
    code_lines("a.rs", "fn a() {}\n\n#[cfg(test)]\nfn hidden() {\n}\n");
}

/// The lines of a source file that are code: not blank, not a `//` comment, and not the unit
/// tests, which are one `mod tests` under `#[cfg(test)]` at the very end of the file. Anything
/// else under that mark would be left out of the count unseen, so it is refused.
fn code_lines(file: &str, source: &str) -> usize {
    let (code, tests) = source.split_once("\n#[cfg(test)]\n").unwrap_or((source, ""));
    let tests: Vec<&str> = tests.trim_end().lines().collect();
    if let Some(first) = tests.first() {
        let shape = "one `mod tests` at the end of the file holds its unit tests";
        assert!(
            *first == "mod tests {",
            "{file}: `#[cfg(test)]` stands before something else than `mod tests {{`: {shape}"
        );
        let end = tests.iter().position(|line| *line == "}");
        assert!(
            end == Some(tests.len() - 1),
            "{file}: the tests are not the last thing in the file: {shape}"
        );
    }
    let is_code = |line: &&str| !line.trim().is_empty() && !line.trim().starts_with("//");
    code.lines().filter(is_code).count()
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
            width <= HELP_WIDTH,
            "{what}, line {} has {width} characters, the ceiling is {HELP_WIDTH}: say it shorter",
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
