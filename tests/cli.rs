//! evid as whoever uses it meets it: a command line in, an exit code and two streams out.
//! These tests know nothing of the inside, so they hold for any program that is called evid.
#![cfg(test)]

use std::fs;
use std::io;
use std::process::{Command, Output, Stdio};

fn evid(words: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_evid")).args(words).output().unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn help_is_the_page_in_docs_and_then_a_line_for_each_thing_it_understands() {
    let said = evid(&["--help"]);
    let (out, err) = (text(said.stdout), text(said.stderr));
    let words = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/help.txt")).unwrap();
    assert_eq!((said.status.code(), err.as_str()), (Some(0), ""));
    assert!(out.starts_with(words.trim_end()), "{out}");
    for flag in ["--help", "--version"] {
        let rows = out.lines().filter(|line| line.trim_start().starts_with(flag)).count();
        assert_eq!(rows, 1, "{flag} has one line in:\n{out}");
    }
}

#[test]
fn version_is_the_one_in_cargo_toml() {
    let said = evid(&["--version"]);
    let (out, err) = (text(said.stdout), text(said.stderr));
    assert_eq!((said.status.code(), err.as_str()), (Some(0), ""));
    assert_eq!(out, format!("evid {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn what_is_not_understood_is_refused_in_one_line_that_says_what_to_write() {
    let lines: [&[&str]; 9] = [
        &[],
        &[""],
        &["frob"],
        &["frob", "--help"],
        &["--frob"],
        &["-h"],
        &["--"],
        &["--help=yes"],
        &["--help", "--help"],
    ];
    for words in lines {
        let said = evid(words);
        let (out, err) = (text(said.stdout), text(said.stderr));
        assert_eq!(said.status.code(), Some(2), "{words:?}");
        assert_eq!(out, "", "{words:?}: nothing was done, so nothing is said on standard output");
        assert_eq!(err.matches('\n').count(), 1, "{words:?}: {err}");
        let shaped = err.starts_with("evid: ") && err.contains(": write ") && err.ends_with('\n');
        assert!(shaped, "{words:?}: {err}");
    }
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
