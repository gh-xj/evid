//! The bytes on a real disk and among real processes: writers that are killed at any moment,
//! writers that race for one name or add lines to one file, a disk that fills up, and disks
//! that cannot do what APFS can. The unit tests in src/bytes try the same promises on a disk in memory, where the
//! power can go; here it is the real system that answers.
//!
//! Each test says what it costs. Those marked "long" are left out of a plain `cargo test`;
//! `cargo test -- --include-ignored` runs them, and so does CI.
#![cfg(test)]

mod images;
mod kill;
mod one;
mod race;
mod writer;

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{env, fs, process};

use evid::bytes::{Hash, Placed, Staged, open, place_all, stage};

/// A folder of a test's own, under the system's folder for temporary files. It goes with
/// all that is in it when the test is over, also when the test fails.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("evid-bytes-{}-{number}-{name}", process::id()));
        fs::create_dir(&path).unwrap();
        Scratch(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // If it cannot be removed, the test that left it is the one to say why.
        drop(fs::remove_dir_all(&self.0));
    }
}

/// Held by whoever has writers at work. The tests of this file run side by side, and a
/// writer that is timed to be killed in the middle of a write must not be slowed down by the
/// two dozen of a race next door.
static WRITERS_AT_WORK: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    WRITERS_AT_WORK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many bytes each writer of these tests writes.
const SIZE: usize = 128 * 1024;

/// The bytes of the writer with this number. They begin with the number, so that half a file
/// still says whose it is, and no two writers have the same.
fn content(number: u64) -> Vec<u8> {
    let mut bytes = number.to_le_bytes().to_vec();
    bytes.extend((8..SIZE as u64).map(|at| (at * 31 + number * 17) as u8));
    bytes
}

/// Fails unless the file holds all the bytes of the writer with this number, as `open` sees it.
fn is_whole(path: &Path, number: u64) {
    let bytes = content(number);
    let mut checked =
        open(path, &Hash::of(&bytes).whole()).unwrap_or_else(|unread| panic!("{unread}"));
    let mut read = Vec::new();
    checked.read_to_end(&mut read).unwrap();
    assert!(read == bytes, "{path:?} was opened as whole and reads otherwise");
}

/// The names in a folder, in order. Left out are the companions that macOS itself puts
/// beside every file on a disk that keeps no attributes (`._name`, on FAT32 and exFAT).
fn names_in(folder: &Path) -> Vec<OsString> {
    let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name());
    let mut names: Vec<OsString> =
        names.filter(|name| !name.as_encoded_bytes().starts_with(b"._")).collect();
    names.sort();
    names
}

/// A line of the writer with this number, so long, and with the line end. It says whose it is
/// and which of that writer's lines, so that a torn or a mixed one is seen.
fn line(writer: u64, at: u64, length: usize) -> String {
    let mut line = format!("writer {writer} line {at} ");
    let filler = char::from(b'a' + (writer % 26) as u8);
    line.extend(std::iter::repeat_n(filler, length.saturating_sub(line.len() + 1)));
    line.push('\n');
    line
}

/// What stands in a file of such lines.
#[derive(Debug, Default)]
struct Lines {
    /// Whose line and which, in the order in which they stand.
    whole: Vec<(u64, u64)>,
    /// Lines that are the beginning of a line and no more, or zeros behind that.
    torn: usize,
    /// Line ends with nothing before them.
    empty: usize,
}

/// Reads a file of lines of this length. It fails on anything that no writer wrote.
fn lines_in(path: &Path, length: usize) -> Lines {
    let text = fs::read_to_string(path).unwrap();
    assert!(text.ends_with('\n'), "{path:?} does not end in a whole line");
    let mut lines = Lines::default();
    for found in text.split_terminator('\n') {
        // Where a killed write had not come to its bytes yet, macOS may leave zeros.
        let begun = found.trim_end_matches('\0');
        let words: Vec<&str> = begun.splitn(5, ' ').collect();
        let whose = match words.as_slice() {
            ["writer", writer, "line", at, _] => writer.parse().ok().zip(at.parse().ok()),
            _ => None,
        };
        if found.is_empty() {
            lines.empty += 1;
        } else if let Some((writer, at)) = whose {
            let whole = line(writer, at, length);
            if found == whole.trim_end_matches('\n') {
                lines.whole.push((writer, at));
            } else {
                assert!(whole.starts_with(begun), "{path:?} has a mixed line of {writer}, {at}");
                lines.torn += 1;
            }
        } else {
            // Torn before the line could say whose it is.
            let is_one = "writer ".starts_with(begun) || begun.starts_with("writer ");
            let shown: String = begun.chars().take(80).collect();
            let what = format!("{shown:?} of {} bytes", found.len());
            assert!(is_one && begun.len() < 40, "{path:?} has a line that nobody wrote: {what}");
            lines.torn += 1;
        }
    }
    lines
}

/// What became of one staged file that was to get this name.
fn place(staged: Staged, at: &Path) -> Placed {
    let root = at.parent().unwrap();
    let mut placed = place_all(root, vec![(staged, at.to_path_buf())]);
    assert_eq!(placed.len(), 1);
    placed.remove(0)
}

/// Stages bytes in a folder.
fn staged_in(folder: &Path, mut bytes: &[u8]) -> Staged {
    stage(folder, &mut bytes).unwrap()
}
