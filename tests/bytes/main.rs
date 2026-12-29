//! The bytes on a real disk and among real processes: writers that are killed at any moment,
//! writers that race for one name, a disk that fills up, and disks that cannot do what APFS
//! and ext4 can. The unit tests in src/bytes try the same promises on a disk in memory, where
//! the power can go; here it is the real system that answers.
//!
//! Each test says what it costs. Those marked "long" are left out of a plain `cargo test`;
//! `cargo test -- --include-ignored` runs them, and so does CI.
#![cfg(test)]

mod images;
mod kill;
mod race;
mod writer;

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{env, fs, process};

use evid::bytes::{Hash, open};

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
    let mut checked = open(path, &Hash::of(&bytes)).unwrap_or_else(|unread| panic!("{unread}"));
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
