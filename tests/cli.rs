//! evid as whoever uses it meets it: a command line in, an exit code and two streams out.
//! But for the table of what it understands, these tests know nothing of the inside.
#![cfg(test)]

mod common;

use std::fs;
use std::io;
use std::process::{Command, Output, Stdio};

use evid::surface::{HELP, SURFACE, VERSION};

fn evid(words: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_evid")).args(words).output().unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn help_is_the_page_in_docs_and_names_each_thing_that_is_understood() {
    let said = evid(&["--help"]);
    let (out, err) = (text(said.stdout), text(said.stderr));
    let words = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/help.txt")).unwrap();
    assert_eq!((said.status.code(), err.as_str()), (Some(0), ""));
    assert_eq!(out, words);
    let commands = SURFACE.commands.iter().map(|command| format!("\n  evid {} ", command.name));
    let of_commands = SURFACE.commands.iter().flat_map(|command| command.flags);
    // Whoever reads the help has found the first of these, and the second is told by it.
    let flags = of_commands.chain(SURFACE.flags).filter(|flag| **flag != HELP && **flag != VERSION);
    for word in commands.chain(flags.map(|flag| flag.name.to_owned())) {
        assert!(out.contains(&word), "{word:?} is understood, and the help does not name it");
    }
}

#[test]
fn version_is_the_one_in_cargo_toml_and_says_which_build_it_is() {
    let said = evid(&["--version"]);
    let (out, err) = (text(said.stdout), text(said.stderr));
    assert_eq!((said.status.code(), err.as_str()), (Some(0), ""));
    let build = out.strip_prefix(&format!("evid {}+", env!("CARGO_PKG_VERSION")));
    assert!(build.is_some_and(|build| build.trim_end().len() > 6), "{out}");
}

#[test]
fn what_is_not_understood_is_refused_in_one_line_that_says_what_to_write() {
    let lines: [&[&str]; 17] = [
        &[],
        &[""],
        &["frob"],
        &["frob", "--help"],
        &["--frob"],
        &["-h"],
        &["--"],
        &["--help=yes"],
        &["--help", "--help"],
        &["add", "x", "--in", "a", "--in", "b"],
        &["add"],
        &["add", "x", "--in"],
        &["add", "x", "--in", ""],
        &["add", "x", "--in", "--from", "y"],
        &["add", "x", "--in y"],
        &["ls", "--force"],
        &["search", "-w", "x"],
    ];
    for words in lines {
        let said = evid(words);
        let (out, err) = (text(said.stdout), text(said.stderr));
        assert_eq!(said.status.code(), Some(2), "{words:?}");
        assert_eq!(out, "", "{words:?}: nothing was done, so nothing is said on standard output");
        assert_eq!(err.matches('\n').count(), 1, "{words:?}: {err}");
        let shaped = err.contains(": write ") && err.ends_with('\n');
        assert!(shaped, "{words:?}: {err}");
    }
}

/// What stands behind `--` is the command's. A place that landed there was meant for evid,
/// unless evid has one too: so nothing is run, for a command that ran cannot be run back.
#[test]
fn a_place_behind_the_dashes_is_not_handed_to_the_command() {
    let lost = evid(&["add", "--", "echo", "hello", "--in", "T-12"]);
    assert_eq!((lost.status.code(), text(lost.stdout)), (Some(2), String::new()));
    let said = text(lost.stderr);
    assert!(said.contains("write evid add --in PLACE -- COMMAND ARGS"), "{said}");
}

#[cfg(unix)]
#[test]
fn a_word_that_is_not_utf8_is_refused_without_harm_to_the_terminal() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let odd = OsString::from_vec(vec![0xff, 0x1b, b'[', b'2', b'J', b'\n']);
    let said = Command::new(env!("CARGO_BIN_EXE_evid")).arg(odd).output().unwrap();
    let err = text(said.stderr);
    assert_eq!(said.status.code(), Some(2));
    assert!(err.is_ascii() && !err.contains('\x1b') && err.matches('\n').count() == 1, "{err:?}");
}

#[test]
fn a_reader_that_has_gone_ends_it_quietly() {
    let (reader, writer) = io::pipe().unwrap();
    drop(reader);
    let mut evid = Command::new(env!("CARGO_BIN_EXE_evid"));
    let said = evid.arg("--help").stdout(writer).stderr(Stdio::piped()).output().unwrap();
    assert_eq!((said.status.code(), text(said.stderr).as_str()), (Some(0), ""));
}

/// Somebody deleted the folder in which a shell still stands. "No such file or directory" by
/// itself sends its reader to look for a file that was never asked for.
#[cfg(unix)]
#[test]
fn it_says_that_the_folder_it_was_called_in_is_gone() {
    let folder = common::ground().join("cli-gone");
    std::fs::create_dir_all(&folder).unwrap();
    let gone = format!("cd '{}' && rmdir '{0}' && exec \"$0\" ls", folder.display());
    let said = Command::new("sh").args(["-c", &gone, env!("CARGO_BIN_EXE_evid")]).output().unwrap();
    let err = text(said.stderr);
    assert_eq!(said.status.code(), Some(3), "{err}");
    assert!(err.contains("the folder in which evid was called"), "{err}");
}
