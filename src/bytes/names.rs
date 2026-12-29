//! Names: which of them are evid's own temporary ones, and which of those are still there.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::path::Path;
use std::time::Duration;

use super::{Doing, Failed, disk};

/// How every temporary name begins. The dot keeps it out of `ls` and of `rg`. `.~` is how
/// programs mark a file that is still being written; Dropbox says in its help ("files not
/// syncing") that it leaves such names alone, which evid has not measured.
const TEMPORARY: &str = ".~evid-";

/// What macOS puts before the name of a file to name its companion, on a disk that cannot
/// keep attributes with the file itself (FAT32, exFAT). The companion comes, moves and goes
/// with its file (measured), and after a kill one can be left behind like the file.
const COMPANION: &[u8] = b"._";

/// Whether a name is one of evid's temporary names, or the companion of one. No original has
/// such a name: `place` and `make_folder` refuse to give it.
pub fn is_temporary(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    let name = name.strip_prefix(COMPANION).unwrap_or(name);
    let start = name.get(..TEMPORARY.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(TEMPORARY.as_bytes()))
}

/// A temporary name that nobody has had: 64 bits that std draws from the system's own
/// randomness for its hash maps. It is short and plain, so that every disk takes it.
pub(super) fn temporary() -> OsString {
    let drawn = RandomState::new().build_hasher().finish();
    format!("{TEMPORARY}{drawn:016x}").into()
}

/// A temporary name that is still in a folder: either it is being written this moment, or a
/// run was killed and left it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leftover {
    pub name: OsString,
    /// How long ago it was last written to. Nothing, if the clock says that this is yet to come.
    pub age: Duration,
}

/// Lists the temporary names in a folder, not in the folders below it. It removes nothing:
/// whether one is old enough to be litter is for whoever reads the list to judge.
pub fn leftovers(folder: &Path) -> Result<Vec<Leftover>, Failed> {
    let mut found = Vec::new();
    for name in list(folder)?.into_iter().filter(|name| is_temporary(name)) {
        let path = folder.join(&name);
        match fs::symlink_metadata(&path) {
            Ok(seen) => {
                let written = seen.modified().ok().and_then(|at| at.elapsed().ok());
                found.push(Leftover { name, age: written.unwrap_or_default() });
            }
            // Its writer came to an end after the folder was listed.
            Err(gone) if gone.kind() == io::ErrorKind::NotFound => {}
            Err(cause) => return Err(Failed { doing: Doing::LookingAt, path, cause }),
        }
    }
    Ok(found)
}

/// The names in a folder, in the order of their bytes. A folder of which only a placeholder
/// is on this computer is not listed: that would fetch it.
fn list(folder: &Path) -> Result<Vec<OsString>, Failed> {
    let failed = |cause| Failed { doing: Doing::Listing, path: folder.to_owned(), cause };
    if disk::is_placeholder(&fs::metadata(folder).map_err(failed)?) {
        let placeholder = "only a placeholder of the folder is on this computer";
        return Err(failed(io::Error::other(placeholder)));
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(failed)? {
        names.push(entry.map_err(failed)?.file_name());
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::super::tests::Scratch;
    use super::*;

    #[test]
    fn a_temporary_name_is_known_by_its_beginning_and_nothing_else_is_one() {
        let name = temporary();
        assert!(is_temporary(&name), "{name:?}");
        assert_eq!(name.len(), ".~evid-".len() + 16);
        for yes in [".~evid-", ".~evid-0123", ".~EVID-0123", "._.~evid-0123", ".~evid-\n"] {
            assert!(is_temporary(OsStr::new(yes)), "{yes:?}");
        }
        for no in ["", ".", ".~evid", "~evid-0123", "a.~evid-0123", ".evid-0123", "._", "._a"] {
            assert!(!is_temporary(OsStr::new(no)), "{no:?}");
        }
        assert!(is_temporary(OsStr::from_bytes(b".~evid-\xff")));
        assert!(!is_temporary(OsStr::from_bytes(b"\xff.~evid-")));
    }

    #[test]
    fn two_temporary_names_are_never_the_same() {
        let mut drawn: Vec<OsString> = (0..1000).map(|_| temporary()).collect();
        drawn.sort();
        drawn.dedup();
        assert_eq!(drawn.len(), 1000);
    }

    #[test]
    fn what_is_left_is_listed_with_its_age_and_stays_where_it_is() {
        let scratch = Scratch::new("leftovers");
        let names = [temporary(), temporary()];
        fs::write(scratch.path().join(&names[0]), "half").unwrap();
        fs::create_dir(scratch.path().join(&names[1])).unwrap();
        fs::write(scratch.path().join("an-original"), "whole").unwrap();
        fs::create_dir(scratch.path().join("below")).unwrap();
        fs::write(scratch.path().join("below").join(temporary()), "not looked for").unwrap();

        let found = leftovers(scratch.path()).unwrap();
        let mut expected = names.to_vec();
        expected.sort();
        let listed: Vec<OsString> = found.iter().map(|left| left.name.clone()).collect();
        assert_eq!(listed, expected);
        assert!(found.iter().all(|left| left.age < Duration::from_secs(60)), "{found:?}");
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 4, "nothing was removed");
    }

    #[test]
    fn a_folder_that_cannot_be_listed_is_an_error_that_names_it() {
        let scratch = Scratch::new("no-folder");
        let missing = scratch.path().join("missing");
        let failed = leftovers(&missing).unwrap_err();
        assert_eq!((failed.doing, failed.path.as_path()), (Doing::Listing, missing.as_path()));
        assert_eq!(failed.cause.kind(), io::ErrorKind::NotFound);
    }
}
