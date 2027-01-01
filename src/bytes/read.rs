//! Hands bytes back only when they are the ones that were expected. Otherwise it says which
//! of three things is the case: something else stands there, the name is gone, or evid could
//! not look. The third says nothing about the bytes, and never passes for one of the others.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;

use crate::room;

use super::disk;
use super::hash::{Hash, Hashing, Prefix, hash_stream};

/// A file that is hashed while it is read, from its beginning. If its bytes are not the
/// expected ones, the read that reaches the end is an error, and whoever was given bytes
/// knows not to trust them.
#[derive(Debug)]
pub struct Proving {
    file: File,
    expected: Prefix,
    hashing: Option<Hashing>,
}

/// A file that held the expected bytes when it was opened, and proves it once more while it
/// is read.
#[derive(Debug)]
pub struct Checked {
    again: Proving,
    size: u64,
    hash: Hash,
}

/// Why no bytes were handed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRead {
    /// This stands at the name, and it is not what was expected.
    Changed(String),
    /// Nothing stands at the name, and the folder that would hold it is there. Whether that
    /// is the folder that was meant, or the empty one at which a disk that is away would be
    /// mounted, cannot be told from here.
    Gone,
    /// evid could not look, for this reason. It says nothing about the bytes.
    Unseen(String),
}

impl fmt::Display for NotRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotRead::Changed(found) => write!(f, "it holds something else now: {found}"),
            NotRead::Gone => f.write_str("its folder is there, and it is not"),
            NotRead::Unseen(why) => f.write_str(why),
        }
    }
}

/// Opens the file at a name, whatever its bytes are. A link there is not followed, a pipe is
/// not waited for, and a placeholder is not fetched: it is known by its flags before anything
/// is read.
pub fn open_plain(path: &Path) -> Result<File, NotRead> {
    let unseen = |cause| sorted(path, &cause);
    readable(&fs::symlink_metadata(path).map_err(unseen)?)?;
    let file = disk::open_no_link(path).map_err(unseen)?;
    // Between the look and the open, the name may have come to stand for something else.
    readable(&file.metadata().map_err(unseen)?)?;
    Ok(file)
}

/// Opens a file for reading if it holds the bytes with the expected hash, all of which are
/// read once to find out.
pub fn open(path: &Path, expected: &Prefix) -> Result<Checked, NotRead> {
    let unseen = |cause| sorted(path, &cause);
    let mut file = open_plain(path)?;
    let (hash, size) = hash_stream(&mut file).map_err(unseen)?;
    if !expected.fits(&hash) {
        return Err(changed(size, &hash));
    }
    file.rewind().map_err(unseen)?;
    Ok(Checked { again: Proving::new(file, expected), size, hash })
}

/// The same at a path that somebody else wrote: links are followed there, as they were by whoever
/// read the file before.
pub fn open_behind(path: &Path, expected: &Prefix) -> Result<Checked, NotRead> {
    let real = fs::canonicalize(path).map_err(|cause| sorted(path, &cause))?;
    open(&real, expected)
}

/// Opens a file of which the bytes are compared only while they are read: for whoever reads
/// all of it once, and can drop what it was given.
pub fn open_proving(path: &Path, expected: &Prefix) -> Result<Proving, NotRead> {
    Ok(Proving::new(open_plain(path)?, expected))
}

/// All bytes of a file, if they are the expected ones.
pub fn read(path: &Path, expected: &Prefix) -> Result<Vec<u8>, NotRead> {
    let unseen = |cause| sorted(path, &cause);
    let mut file = open_plain(path)?;
    let size = file.metadata().map_or(0, |file| file.len());
    let mut bytes = room::memory(usize::try_from(size).unwrap_or_default() + 1);
    file.read_to_end(&mut bytes).map_err(unseen)?;
    let (hash, size) = hash_stream(&mut bytes.as_slice()).map_err(unseen)?;
    if expected.fits(&hash) { Ok(bytes) } else { Err(changed(size, &hash)) }
}

fn changed(size: u64, hash: &Hash) -> NotRead {
    NotRead::Changed(format!("{size} bytes with the hash {hash}"))
}

impl Checked {
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The whole hash of the bytes, of which perhaps only the first digits were known.
    pub fn hash(&self) -> Hash {
        self.hash
    }
}

impl Read for Checked {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        self.again.read(room)
    }
}

impl Proving {
    fn new(file: File, expected: &Prefix) -> Proving {
        Proving { file, expected: expected.clone(), hashing: Some(Hashing::default()) }
    }
}

impl Read for Proving {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(room)?;
        let piece = room.get(..read).unwrap_or_default();
        if !piece.is_empty() {
            if let Some(hashing) = &mut self.hashing {
                hashing.take(piece);
            }
        } else if !room.is_empty()
            && let Some(hashing) = self.hashing.take()
            && !self.expected.fits(&hashing.done())
        {
            // This was the end, and the bytes on the way to it were not the expected ones.
            let changed = "it holds something else now";
            return Err(io::Error::new(ErrorKind::InvalidData, changed));
        }
        Ok(read)
    }
}

/// What stands at a name where no plain file does.
pub fn called(kind: fs::FileType) -> &'static str {
    match kind {
        _ if kind.is_symlink() => "a link",
        _ if kind.is_dir() => "a folder",
        _ if kind.is_fifo() => "a named pipe",
        _ => "a socket or a device",
    }
}

/// Whether it is a file whose bytes are on this computer.
fn readable(seen: &fs::Metadata) -> Result<(), NotRead> {
    if !seen.is_file() {
        Err(NotRead::Changed(called(seen.file_type()).to_owned()))
    } else if disk::is_placeholder(seen) {
        Err(NotRead::Unseen(ELSEWHERE.to_owned()))
    } else {
        Ok(())
    }
}

/// Said of a file whose bytes a file-syncing service holds. evid does not make it fetch them.
pub(crate) const ELSEWHERE: &str = "only a placeholder is on this computer, not its bytes";

/// Sorts a refusal of the system. Gone is said only of a name whose folder is there to be
/// asked: if a folder on the way is missing, as when a disk is away, nobody can say.
fn sorted(path: &Path, cause: &io::Error) -> NotRead {
    if disk::is_kept_elsewhere(cause) {
        return NotRead::Unseen(ELSEWHERE.to_owned());
    }
    if cause.kind() != ErrorKind::NotFound {
        return NotRead::Unseen(cause.to_string());
    }
    let above = path.ancestors().skip(1).filter(|above| !above.as_os_str().is_empty());
    match above.take_while(|above| fs::metadata(above).is_err()).last() {
        Some(missing) => NotRead::Unseen(format!("the folder {missing:?} is not there")),
        None => NotRead::Gone,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;

    /// A folder of a test's own, which goes with all that is in it when the test is over.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let mut path = std::env::temp_dir();
            path.push(format!("evid-unit-{}-{name}", std::process::id()));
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

    const BYTES: &[u8] = b"what came is what stays\n";

    fn expected() -> Prefix {
        Hash::of(BYTES).whole()
    }

    fn changed(path: &Path) -> String {
        match open(path, &expected()).unwrap_err() {
            NotRead::Changed(found) => found,
            other @ (NotRead::Gone | NotRead::Unseen(_)) => panic!("{other:?}"),
        }
    }

    fn unseen(answer: Result<Checked, NotRead>) -> String {
        match answer.unwrap_err() {
            NotRead::Unseen(why) => why,
            other @ (NotRead::Changed(_) | NotRead::Gone) => panic!("{other:?}"),
        }
    }

    /// A folder with one file in it that holds `BYTES`.
    fn kept(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let path = scratch.path().join("original");
        fs::write(&path, BYTES).unwrap();
        (scratch, path)
    }

    #[test]
    fn the_expected_bytes_are_handed_back() {
        let (_scratch, path) = kept("read");
        let mut checked = open(&path, &expected()).unwrap();
        assert_eq!((checked.size(), checked.hash()), (BYTES.len() as u64, Hash::of(BYTES)));
        let mut read = Vec::new();
        checked.read_to_end(&mut read).unwrap();
        assert_eq!(read, BYTES);
    }

    #[test]
    fn the_first_digits_are_enough_to_ask_by() {
        let (_scratch, path) = kept("read-short");
        assert_eq!(super::read(&path, &Hash::of(BYTES).short()).unwrap(), BYTES);
    }

    #[test]
    fn an_empty_file_holds_the_bytes_of_nothing() {
        let scratch = Scratch::new("read-empty");
        let path = scratch.path().join("empty");
        fs::write(&path, b"").unwrap();
        let mut read = Vec::new();
        open(&path, &Hash::of(b"").whole()).unwrap().read_to_end(&mut read).unwrap();
        assert_eq!(read, b"");
    }

    #[test]
    fn other_bytes_are_changed_and_the_answer_says_which_they_are() {
        let (_scratch, path) = kept("read-changed");
        let error = open(&path, &Hash::of(b"something else").whole()).unwrap_err();
        let NotRead::Changed(found) = &error else { panic!("{error:?}") };
        assert_eq!(found, &format!("{} bytes with the hash {}", BYTES.len(), Hash::of(BYTES)));
        assert!(error.to_string().contains("it holds something else now"), "{error}");
    }

    #[test]
    fn a_name_that_is_not_in_its_folder_is_gone() {
        let (scratch, _) = kept("read-gone");
        let error = open(&scratch.path().join("never-was"), &expected()).unwrap_err();
        assert_eq!(error, NotRead::Gone);
    }

    #[test]
    fn a_folder_that_is_not_there_is_not_looked_at_and_that_is_not_gone() {
        let (scratch, _) = kept("read-away");
        let disk = scratch.path().join("disk");
        let why = unseen(open(&disk.join("store/ab/original"), &expected()));
        // The highest folder that is missing is named.
        assert_eq!(why, format!("the folder {disk:?} is not there"));
    }

    #[test]
    fn a_file_that_may_not_be_read_is_not_looked_at_and_that_is_not_changed() {
        let (_scratch, path) = kept("read-forbidden");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&path).is_ok() {
            // Whoever runs the tests may read everything (root): there is nothing to refuse.
            return;
        }
        let why = unseen(open(&path, &expected()));
        assert!(why.contains("Permission denied"), "{why}");
    }

    #[test]
    fn a_folder_that_may_not_be_entered_is_not_looked_at_and_that_is_not_gone() {
        let (scratch, path) = kept("read-closed");
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o000)).unwrap();
        let answer = open(&path, &expected());
        let missing = open(&scratch.path().join("never-was"), &expected());
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o700)).unwrap();
        if answer.is_ok() {
            // Whoever runs the tests may enter everything (root).
            return;
        }
        for answer in [answer, missing] {
            let why = unseen(answer);
            assert!(why.contains("Permission denied"), "{why}");
        }
    }

    #[test]
    fn a_link_at_the_name_is_not_followed_even_to_the_right_bytes() {
        let (scratch, path) = kept("read-link");
        let link = scratch.path().join("link");
        symlink(&path, &link).unwrap();
        assert_eq!(changed(&link), "a link");
    }

    #[test]
    fn a_folder_on_the_way_may_be_a_link() {
        let (scratch, _) = kept("read-through");
        let through = scratch.path().join("through");
        symlink(scratch.path(), &through).unwrap();
        assert!(open(&through.join("original"), &expected()).is_ok());
    }

    #[test]
    fn a_folder_or_a_pipe_at_the_name_is_no_file_and_a_pipe_is_not_waited_for() {
        let scratch = Scratch::new("read-no-file");
        let folder = scratch.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let pipe = scratch.path().join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        for (path, called) in [(folder, "a folder"), (pipe, "a named pipe")] {
            assert_eq!(changed(&path), called);
        }
    }

    #[test]
    fn bytes_that_change_while_they_are_read_end_in_an_error() {
        let (_scratch, path) = kept("read-meanwhile");
        let mut checked = open(&path, &expected()).unwrap();
        fs::write(&path, b"WHAT came is what stays\n").unwrap();
        let mut read = Vec::new();
        let error = checked.read_to_end(&mut read).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn a_read_with_no_room_says_nothing_about_the_end() {
        let (_scratch, path) = kept("read-no-room");
        let mut checked = open(&path, &expected()).unwrap();
        assert_eq!(checked.read(&mut []).unwrap(), 0);
        let mut read = Vec::new();
        checked.read_to_end(&mut read).unwrap();
        assert_eq!(read, BYTES);
    }

    #[test]
    fn a_file_that_is_here_is_no_placeholder() {
        let (_scratch, path) = kept("read-here");
        assert!(!disk::is_placeholder(&fs::symlink_metadata(&path).unwrap()));
    }

    #[test]
    fn a_refusal_to_fetch_is_a_placeholder_and_any_other_refusal_keeps_its_cause() {
        let path = Path::new("/a/b");
        let kept_elsewhere = sorted(path, &ErrorKind::Deadlock.into());
        if cfg!(target_os = "macos") {
            assert_eq!(kept_elsewhere, NotRead::Unseen(ELSEWHERE.to_owned()));
        }
        let broken = sorted(path, &ErrorKind::UnexpectedEof.into());
        assert_eq!(broken, NotRead::Unseen("unexpected end of file".to_owned()));
    }

    #[test]
    fn every_answer_is_one_line_whatever_the_name() {
        for path in ["a\nb", "a\nb/c"] {
            let error = open(Path::new(path), &expected()).unwrap_err();
            assert_eq!(error.to_string().lines().count(), 1, "{error}");
        }
    }
}
