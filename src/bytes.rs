//! The bytes on the disk. This is the one part of evid that changes a disk, and so the part
//! where it would lose something if it ever did. Nothing in here knows what a layout, a
//! note or a command is: it knows bytes, their hash, names, files and folders.
//!
//! What it holds to:
//!
//! - A file comes to be whole or not at all. Its bytes are written under a temporary name
//!   and flushed to the disk; only then does it get its final name, by a step that cannot
//!   replace what is there; then the folder is flushed, so that the name outlasts a power
//!   cut. No file that exists is ever opened for writing, replaced or changed. A folder that
//!   was filled under a temporary name gets its final name in the same way.
//! - Nothing is deleted but a temporary file, by the very call that made it or was handed it.
//! - A temporary name begins with `.~evid-`. Nothing is given a final name that begins so,
//!   and what a killed run left is known by that beginning: it is listed, never removed.
//!   Nor is anything given a final name that begins with `._`, on any disk (see below).
//! - Bytes are handed back only when they have the hash that was expected. If not, the
//!   answer is one of three: other bytes stand there, the name is gone, or evid could not look.
//! - A folder on the way to a name may be a link, and is followed as the system follows it.
//!   A link that stands at a temporary or a final name itself is never followed: to a
//!   writer the name is taken, to a reader it has changed.
//!
//! What a disk really does was measured on disk images, on macOS 27, and tests/bytes measures
//! it again whenever the long tests run. `NotInOneStep` and `NotReadOnly` are the two doubts
//! that come back with a name that was given all the same (`Doubt`).
//!
//! | disk | a rename that cannot replace | read-only | one name for |
//! |---|---|---|---|
//! | APFS | yes | yes | `A` and `a`; `é` in one character and in two |
//! | APFS that tells case apart | yes | yes | `é` in one character and in two |
//! | HFS+ | yes | yes | `A` and `a`; `é`, which it hands back in two |
//! | FAT32, exFAT | no (ENOTSUP): `NotInOneStep` | no: `NotReadOnly` | as HFS+ |
//!
//! All of them flush a file and a folder as far as the disk itself (F_FULLFSYNC), and all of
//! them say that the disk is full while the bytes are written, not later. On FAT32 and exFAT
//! macOS keeps what such a disk has no place for in a companion beside the file, `._` and
//! its name: every file and folder had one when this was measured. It comes, moves and goes
//! with its file, and it is no original. An original that was stored as `._one` was
//! overwritten by the system when `one` was stored beside it: that is why `._` is reserved.
//!
//! What could not be made safe, and is said instead:
//!
//! - On FAT32 and exFAT a name is given in two steps, look and then move. The writers of
//!   evid lock the folder for it (without the lock, all 24 of 24 that raced were given the one
//!   name). A program that is not evid and makes the same name in the same instant is not
//!   held off. Such a disk keeps no journal either: whether a move outlasts a power cut in
//!   the middle of it is the disk's affair. Network disks (SMB, NFS) were not measured at all.
//! - A disk that says it has flushed and has not cannot be found out.
//! - A placeholder of a file-syncing service is known on macOS only, by a flag of the file.
//!   A file that becomes one between the look and the read is fetched by the system.
//! - `Gone` is as true as the folder that was asked: the empty folder at which a disk that
//!   is away would be mounted has no names either. A store has to know itself by something.
//! - A program that changes a file in place while evid hands its bytes on is caught only at
//!   the end of that reading.
//! - A folder under a temporary name whose final name was taken cannot be removed through
//!   evid. It stays, and `leftovers` lists it.
//! - Only `._` is reserved because a system was seen to write there. Other names that a
//!   system writes of its own accord, as the Finder does `.DS_Store`, were not measured and
//!   are given like any other: a layout does well to give names of its own making.
//! - Whoever may write into a folder of evid can put a link where a temporary name was.
//!   evid then moves the link and does not follow it, and `open` says later what stands there.
//! - evid was written on macOS, and all that is called measured here was measured there. On
//!   Linux only its tests speak for it, in CI: no disk of Linux was measured by hand, and
//!   where a comment names ext4, it says what is expected of it.

mod disk;
mod hash;
mod names;
mod read;
mod write;

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use disk::Doubt;
pub use hash::{Hash, NotAHash, Prefix, hash_stream};
pub use names::{Differs, Leftover, Namesake, is_reserved, is_temporary, leftovers, namesakes};
pub use read::{Checked, Found, ReadError, Unseen, open};
pub use write::{
    NotPlaced, NotStaged, Placed, Staged, StagedFolder, make_folder, stage, stage_folder,
};

/// The system refused something: what evid was doing, to which path, and what the system said.
#[derive(Debug)]
pub struct Failed {
    pub doing: Doing,
    pub path: PathBuf,
    pub cause: io::Error,
}

/// What evid was doing to a path when the system refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    MakingTemporary,
    Writing,
    Flushing,
    Placing,
    FlushingFolder,
    Removing,
    MakingFolder,
    Listing,
    LookingAt,
    Opening,
    Reading,
}

impl fmt::Display for Doing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Doing::MakingTemporary => "making something under the temporary name",
            Doing::Writing => "writing",
            Doing::Flushing => "flushing",
            Doing::Placing => "giving the name",
            Doing::FlushingFolder => "flushing the folder",
            Doing::Removing => "removing the temporary file",
            Doing::MakingFolder => "making the folder",
            Doing::Listing => "listing",
            Doing::LookingAt => "looking at",
            Doing::Opening => "opening",
            Doing::Reading => "reading",
        })
    }
}

/// One line. A path is shown in quotes, with what does not print written out, so that a
/// name with a line break in it cannot pass for a second line.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:?}: ", self.doing, self.path)?;
        if self.cause.kind() == io::ErrorKind::StorageFull {
            f.write_str("the disk is full")
        } else {
            write!(f, "{}", self.cause)
        }
    }
}

impl std::error::Error for Failed {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{env, fs, io, process};

    use super::*;

    /// A folder of a test's own, under the system's folder for temporary files. It goes with
    /// all that is in it when the test is over.
    pub(super) struct Scratch(PathBuf);

    impl Scratch {
        pub(super) fn new(name: &str) -> Scratch {
            static MADE: AtomicUsize = AtomicUsize::new(0);
            let number = MADE.fetch_add(1, Ordering::Relaxed);
            let name = format!("evid-unit-{}-{number}-{name}", process::id());
            let path = env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Scratch(path)
        }

        pub(super) fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            // If it cannot be removed, the test that left it is the one to say why.
            drop(fs::remove_dir_all(&self.0));
        }
    }

    fn failed(cause: io::Error) -> Failed {
        Failed { doing: Doing::Writing, path: "a\nb".into(), cause }
    }

    #[test]
    fn a_refusal_says_in_one_line_what_was_done_to_which_path_and_keeps_its_cause() {
        let refusal = failed(io::ErrorKind::PermissionDenied.into());
        assert_eq!(refusal.to_string(), r#"writing "a\nb": permission denied"#);
        let cause = std::error::Error::source(&refusal).unwrap();
        assert_eq!(cause.to_string(), "permission denied");
    }

    #[test]
    fn a_full_disk_is_called_a_full_disk() {
        let refusal = failed(io::ErrorKind::StorageFull.into());
        assert_eq!(refusal.to_string(), r#"writing "a\nb": the disk is full"#);
    }
}
