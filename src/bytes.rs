//! The bytes on the disk. This is the one part of evid that changes a disk, and so the part
//! where it would lose something if it ever did. Nothing in here knows what a layout, a
//! note or a command is: it knows bytes, their hash, names, files and folders.
//!
//! What it holds to:
//!
//! - A file comes to be whole or not at all. Its bytes are written under a temporary name
//!   and flushed to the disk; only then does it get its final name, by a step that cannot
//!   replace what is there; then the folder is flushed, so that the name outlasts a power
//!   cut. No file that exists is ever replaced or changed; only notes grow at their end.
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
pub(crate) use disk::{begin_work, date_output, in_turn, is_at_work, is_placeholder};
pub use hash::{Hash, Prefix, hash_stream};
pub use names::{is_reserved, is_temporary};
pub(crate) use read::ELSEWHERE;
pub use read::{
    Checked, NotRead, Proving, called, open, open_behind, open_plain, open_proving, read,
};
pub use write::{
    NotStaged, Placed, Staged, adopt, append_all, discarded, make_folder, place_all, stage,
    stage_made, stage_once,
};

/// The system refused something: what evid was doing, to which path, and what the system said.
#[derive(Debug)]
pub struct Failed {
    pub doing: &'static str,
    pub path: PathBuf,
    pub cause: io::Error,
}

impl Failed {
    /// The same refusal, for another thing that it stopped too.
    pub fn again(&self) -> Failed {
        let cause = match self.cause.raw_os_error() {
            Some(number) => io::Error::from_raw_os_error(number),
            None => io::Error::new(self.cause.kind(), self.cause.to_string()),
        };
        Failed { doing: self.doing, path: self.path.clone(), cause }
    }
}

/// One line. A path is shown in quotes, with what does not print written out, so that a
/// name with a line break in it cannot pass for a second line.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let full = self.cause.kind() == io::ErrorKind::StorageFull;
        let cause = if full { "the disk is full".to_owned() } else { self.cause.to_string() };
        write!(f, "{} {:?}: {cause}", self.doing, self.path)
    }
}
