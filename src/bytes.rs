//! The bytes on the disk. Nothing in here knows what a layout, a note or a command is: it
//! knows bytes, their hash, names, files and folders. So far it can hash bytes, and hand them
//! back only when they are the ones that were expected.

mod disk;
mod hash;
mod read;

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use hash::{Hash, NotAHash, Prefix, hash_stream};
pub use read::{Checked, Found, ReadError, Unseen, open};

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
