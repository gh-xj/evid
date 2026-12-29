//! Hands bytes back only when they are the ones that were expected. Otherwise it says which
//! of three things is the case: other bytes stand there, the name is gone, or evid could not
//! look. The third says nothing about the bytes, and is never passed off as one of the others.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek};
use std::path::{Path, PathBuf};

use super::hash::{Hash, Hashing, hash_stream};
use super::{Doing, disk};

/// A file that held the expected bytes when it was opened, to be read from its beginning.
/// It is hashed once more while it is read. If the bytes are others by then, the read that
/// reaches the end is an error, and whoever was given bytes knows not to trust them.
#[derive(Debug)]
pub struct Checked {
    file: File,
    size: u64,
    expected: Hash,
    again: Option<Hashing>,
}

/// Why no bytes were handed back.
#[derive(Debug)]
pub enum ReadError {
    /// Something stands at the name, and it is not the bytes that were expected.
    Changed { path: PathBuf, found: Found },
    /// Nothing stands at the name, and the folder that would hold it is there. Whether that
    /// is the folder of the store or the empty one at which a disk that is away would be
    /// mounted, cannot be told from here: whoever asks has to know its store by something.
    Gone { path: PathBuf },
    /// evid could not look. This says nothing about the bytes.
    Unseen { path: PathBuf, why: Unseen },
}

/// What stands at a name in place of the bytes that were expected.
#[derive(Debug)]
pub enum Found {
    /// Other bytes: their hash, and how many they are.
    Bytes { hash: Hash, size: u64 },
    /// No file: a folder, a pipe, or a link. evid follows no link that stands at a name.
    NotAFile(fs::FileType),
}

/// Why evid could not look at a file.
#[derive(Debug)]
pub enum Unseen {
    /// Only a placeholder is on this computer. A file-syncing service has the bytes, and
    /// evid does not make it fetch them.
    Placeholder,
    /// A folder on the way to the file is not there, as when a disk is away. This is the
    /// first one that is missing.
    NoFolder(PathBuf),
    /// The system refused: there is no permission, or the disk gave an error.
    Refused { doing: Doing, cause: io::Error },
}

/// Opens a file for reading if it holds the bytes with the expected hash, all of which are
/// read once to find out. A link at the name is not followed, a pipe there is not waited
/// for, and a placeholder is not fetched: it is known by its flags before anything is read.
pub fn open(path: &Path, expected: &Hash) -> Result<Checked, ReadError> {
    let unseen = |doing| move |cause| sorted(path, doing, cause);
    let seen = fs::symlink_metadata(path).map_err(unseen(Doing::LookingAt))?;
    if let Some(answer) = unreadable(path, &seen) {
        return Err(answer);
    }
    let mut file = disk::open_no_link(path).map_err(unseen(Doing::Opening))?;
    // Between the look and the open, the name may have come to stand for something else.
    let opened = file.metadata().map_err(unseen(Doing::LookingAt))?;
    if let Some(answer) = unreadable(path, &opened) {
        return Err(answer);
    }
    let (hash, size) = hash_stream(&mut file).map_err(unseen(Doing::Reading))?;
    if hash != *expected {
        let found = Found::Bytes { hash, size };
        return Err(ReadError::Changed { path: path.to_owned(), found });
    }
    file.rewind().map_err(unseen(Doing::Reading))?;
    Ok(Checked { file, size, expected: *expected, again: Some(Hashing::default()) })
}

impl Checked {
    /// How many bytes there are.
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl Read for Checked {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(room)?;
        let piece = room.get(..read).unwrap_or_default();
        if !piece.is_empty() {
            if let Some(again) = &mut self.again {
                again.take(piece);
            }
        } else if !room.is_empty()
            && let Some(again) = self.again.take()
            && again.done() != self.expected
        {
            // This was the end, and the bytes on the way to it were not the expected ones.
            let changed = "the file was changed while it was read";
            return Err(io::Error::new(ErrorKind::InvalidData, changed));
        }
        Ok(read)
    }
}

/// The answer for something that is no file, or of which only a placeholder is here.
/// `None`: it is a file, and its bytes are on this computer.
fn unreadable(path: &Path, seen: &fs::Metadata) -> Option<ReadError> {
    if !seen.is_file() {
        let found = Found::NotAFile(seen.file_type());
        Some(ReadError::Changed { path: path.to_owned(), found })
    } else if disk::is_placeholder(seen) {
        Some(ReadError::Unseen { path: path.to_owned(), why: Unseen::Placeholder })
    } else {
        None
    }
}

/// Sorts a refusal of the system: the name is gone, a folder on the way is missing, the
/// bytes are kept elsewhere, or it is a refusal and no more is known.
fn sorted(path: &Path, doing: Doing, cause: io::Error) -> ReadError {
    let why = if cause.kind() == ErrorKind::NotFound {
        // Gone is said only of a name whose folder is there to be asked.
        match missing_folder(path) {
            Ok(None) => return ReadError::Gone { path: path.to_owned() },
            Ok(Some(folder)) => Unseen::NoFolder(folder.to_owned()),
            Err(cause) => Unseen::Refused { doing: Doing::LookingAt, cause },
        }
    } else if disk::is_kept_elsewhere(&cause) {
        Unseen::Placeholder
    } else {
        Unseen::Refused { doing, cause }
    };
    ReadError::Unseen { path: path.to_owned(), why }
}

/// The highest folder above a path that is not there: for a disk that is away, the place
/// where it would be. `None`: the folder that would hold the name is there.
fn missing_folder(path: &Path) -> io::Result<Option<&Path>> {
    let mut missing = None;
    for above in path.ancestors().skip(1).take_while(|above| !above.as_os_str().is_empty()) {
        match fs::metadata(above) {
            Ok(_) => break,
            Err(none) if none.kind() == ErrorKind::NotFound => missing = Some(above),
            Err(unseen) => return Err(unseen),
        }
    }
    Ok(missing)
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Changed { path, found: Found::Bytes { hash, size } } => {
                write!(f, "{path:?} has changed: it holds {size} bytes with the hash {hash}")
            }
            ReadError::Changed { path, found: Found::NotAFile(kind) } => {
                let what = if kind.is_symlink() { "a link" } else { "something that is no file" };
                write!(f, "{path:?} has changed: {what} stands there")
            }
            ReadError::Gone { path } => {
                write!(f, "{path:?} is gone: its folder is there and has no such name")
            }
            ReadError::Unseen { path, why } => {
                write!(f, "could not look at {path:?}: ")?;
                match why {
                    Unseen::Placeholder => {
                        f.write_str("only a placeholder is here, a syncing service has the bytes")
                    }
                    Unseen::NoFolder(folder) => {
                        write!(f, "the folder {folder:?} is not there, as when a disk is away")
                    }
                    Unseen::Refused { doing, cause } => write!(f, "{doing} it: {cause}"),
                }
            }
        }
    }
}

impl std::error::Error for ReadError {}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;

    use super::super::tests::Scratch;
    use super::*;

    const BYTES: &[u8] = b"what came is what stays\n";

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
        let mut checked = open(&path, &Hash::of(BYTES)).unwrap();
        assert_eq!(checked.size(), BYTES.len() as u64);
        let mut read = Vec::new();
        checked.read_to_end(&mut read).unwrap();
        assert_eq!(read, BYTES);
    }

    #[test]
    fn an_empty_file_holds_the_bytes_of_nothing() {
        let scratch = Scratch::new("read-empty");
        let path = scratch.path().join("empty");
        fs::write(&path, b"").unwrap();
        let mut read = Vec::new();
        open(&path, &Hash::of(b"")).unwrap().read_to_end(&mut read).unwrap();
        assert_eq!(read, b"");
    }

    #[test]
    fn other_bytes_are_changed_and_the_answer_says_which_they_are() {
        let (_scratch, path) = kept("read-changed");
        let error = open(&path, &Hash::of(b"something else")).unwrap_err();
        let ReadError::Changed { found: Found::Bytes { hash, size }, .. } = &error else {
            panic!("{error:?}")
        };
        assert_eq!((*hash, *size), (Hash::of(BYTES), BYTES.len() as u64));
        assert!(error.to_string().contains("has changed"), "{error}");
    }

    #[test]
    fn a_name_that_is_not_in_its_folder_is_gone() {
        let (scratch, _) = kept("read-gone");
        let path = scratch.path().join("never-was");
        let error = open(&path, &Hash::of(BYTES)).unwrap_err();
        let ReadError::Gone { path: gone } = &error else { panic!("{error:?}") };
        assert_eq!(gone, &path);
    }

    #[test]
    fn a_folder_that_is_not_there_is_not_looked_at_and_that_is_not_gone() {
        let (scratch, _) = kept("read-away");
        let disk = scratch.path().join("disk");
        let error = open(&disk.join("store/ab/original"), &Hash::of(BYTES)).unwrap_err();
        let ReadError::Unseen { why: Unseen::NoFolder(missing), .. } = &error else {
            panic!("{error:?}")
        };
        assert_eq!(missing, &disk, "the highest folder that is missing is named");
        assert!(error.to_string().contains("as when a disk is away"), "{error}");
    }

    #[test]
    fn a_file_that_may_not_be_read_is_not_looked_at_and_that_is_not_changed() {
        let (_scratch, path) = kept("read-forbidden");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&path).is_ok() {
            // Whoever runs the tests may read everything (root): there is nothing to refuse.
            return;
        }
        let error = open(&path, &Hash::of(BYTES)).unwrap_err();
        let ReadError::Unseen { why: Unseen::Refused { doing, cause }, .. } = &error else {
            panic!("{error:?}")
        };
        assert_eq!((*doing, cause.kind()), (Doing::Opening, ErrorKind::PermissionDenied));
    }

    #[test]
    fn a_folder_that_may_not_be_entered_is_not_looked_at_and_that_is_not_gone() {
        let (scratch, path) = kept("read-closed");
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o000)).unwrap();
        let answer = open(&path, &Hash::of(BYTES));
        let missing = open(&scratch.path().join("never-was"), &Hash::of(BYTES));
        fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o700)).unwrap();
        if answer.is_ok() {
            // Whoever runs the tests may enter everything (root).
            return;
        }
        for error in [answer.unwrap_err(), missing.unwrap_err()] {
            let ReadError::Unseen { why: Unseen::Refused { cause, .. }, .. } = &error else {
                panic!("{error:?}")
            };
            assert_eq!(cause.kind(), ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn a_link_at_the_name_is_not_followed_even_to_the_right_bytes() {
        let (scratch, path) = kept("read-link");
        let link = scratch.path().join("link");
        symlink(&path, &link).unwrap();
        let error = open(&link, &Hash::of(BYTES)).unwrap_err();
        let ReadError::Changed { found: Found::NotAFile(kind), .. } = &error else {
            panic!("{error:?}")
        };
        assert!(kind.is_symlink());
        assert!(error.to_string().contains("a link stands there"), "{error}");
    }

    #[test]
    fn a_folder_on_the_way_may_be_a_link() {
        let (scratch, _) = kept("read-through");
        let through = scratch.path().join("through");
        symlink(scratch.path(), &through).unwrap();
        assert!(open(&through.join("original"), &Hash::of(BYTES)).is_ok());
    }

    #[test]
    fn a_folder_or_a_pipe_at_the_name_is_no_file_and_a_pipe_is_not_waited_for() {
        let scratch = Scratch::new("read-no-file");
        let folder = scratch.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let pipe = scratch.path().join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        for path in [folder, pipe] {
            let error = open(&path, &Hash::of(BYTES)).unwrap_err();
            let ReadError::Changed { found: Found::NotAFile(kind), .. } = &error else {
                panic!("{error:?}")
            };
            assert!(!kind.is_file() && !kind.is_symlink());
        }
    }

    #[test]
    fn bytes_that_change_while_they_are_read_end_in_an_error() {
        let (_scratch, path) = kept("read-meanwhile");
        let mut checked = open(&path, &Hash::of(BYTES)).unwrap();
        fs::write(&path, b"WHAT came is what stays\n").unwrap();
        let mut read = Vec::new();
        let error = checked.read_to_end(&mut read).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn a_read_with_no_room_says_nothing_about_the_end() {
        let (_scratch, path) = kept("read-no-room");
        let mut checked = open(&path, &Hash::of(BYTES)).unwrap();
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
        let kept_elsewhere = sorted(path, Doing::Reading, ErrorKind::Deadlock.into());
        let ReadError::Unseen { why, .. } = &kept_elsewhere else { panic!("{kept_elsewhere:?}") };
        if cfg!(target_os = "macos") {
            let Unseen::Placeholder = why else { panic!("{why:?}") };
        }
        let broken = sorted(path, Doing::Reading, ErrorKind::UnexpectedEof.into());
        let said = broken.to_string();
        assert_eq!(said, r#"could not look at "/a/b": reading it: unexpected end of file"#);
    }

    #[test]
    fn every_answer_is_one_line_whatever_the_name() {
        let path = Path::new("a\nb");
        let error = open(path, &Hash::of(BYTES)).unwrap_err();
        assert_eq!(error.to_string().lines().count(), 1, "{error}");
    }
}
