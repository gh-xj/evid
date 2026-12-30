//! Names that nothing which stays may have: evid's own temporary ones, and companions.

use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, Hasher, RandomState};

/// How every temporary name begins. The dot keeps it out of `ls` and of `rg`. `.~` is how
/// programs mark a file that is still being written; Dropbox says in its help ("files not
/// syncing") that it leaves such names alone, which evid has not measured.
const TEMPORARY: &str = ".~evid-";

/// What macOS puts before the name of a file to name its companion, on a disk that cannot
/// keep attributes with the file itself (FAT32, exFAT). The companion comes, moves and goes
/// with its file (measured), and after a kill one can be left behind like the file.
const COMPANION: &[u8] = b"._";

/// Whether a name is one of evid's temporary names, or the companion of one.
pub fn is_temporary(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    let name = name.strip_prefix(COMPANION).unwrap_or(name);
    let start = name.get(..TEMPORARY.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(TEMPORARY.as_bytes()))
}

/// Whether nothing that stays may have this name. That is so for a temporary name, and for
/// every name that begins with `._`. On FAT32 and exFAT macOS keeps a companion of that name
/// beside a file; an original that was named so was overwritten by the system there, as
/// soon as the file it seemed to belong to was stored (measured). The rule is the same on
/// every disk, so that what one disk holds can be copied to another. By this, whoever lists
/// a folder also knows what in it is no original.
pub fn is_reserved(name: &OsStr) -> bool {
    is_temporary(name) || name.as_encoded_bytes().starts_with(COMPANION)
}

/// A temporary name that nobody has had: 64 bits that std draws from the system's own
/// randomness for its hash maps. It is short and plain, so that every disk takes it.
pub(super) fn temporary() -> OsString {
    let drawn = RandomState::new().build_hasher().finish();
    format!("{TEMPORARY}{drawn:016x}").into()
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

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
    fn a_name_that_begins_as_a_companion_does_is_reserved_and_is_not_temporary() {
        for name in ["._original", "._", "._.~evid-0123", ".~evid-0123"] {
            assert!(is_reserved(OsStr::new(name)), "{name:?}");
        }
        for name in ["original", ".original", "_.original", ".", "", "a._b"] {
            assert!(!is_reserved(OsStr::new(name)), "{name:?}");
        }
        assert!(!is_temporary(OsStr::new("._original")));
        assert!(is_reserved(OsStr::from_bytes(b"._\xff")));
    }

    #[test]
    fn two_temporary_names_are_never_the_same() {
        let mut drawn: Vec<OsString> = (0..1000).map(|_| temporary()).collect();
        drawn.sort();
        drawn.dedup();
        assert_eq!(drawn.len(), 1000);
    }
}
