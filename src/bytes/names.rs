//! Names: which of them are evid's own temporary ones, and which differ from another only in
//! a way that some disks do not tell apart.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::path::Path;
use std::time::Duration;

use unicode_normalization::UnicodeNormalization;

use super::{Doing, Failed, disk};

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

/// How a name in a folder differs from the name that was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Differs {
    /// Not at all: it is the same, byte for byte.
    InNothing,
    /// Only in capital and small letters, as `Notes.txt` and `notes.TXT`.
    InCase,
    /// Only in the Unicode form of its letters, as `é` in one character and `e` with an accent.
    InForm,
    /// In both of these and in nothing else.
    InCaseAndForm,
}

/// A name in a folder that is the name asked for, or would be on a disk that folds names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Namesake {
    pub name: OsString,
    pub differs: Differs,
}

/// Finds every name in a folder that is the given name once case and Unicode form are set
/// aside, and says how each differs. It reads the list of the folder and compares by itself.
/// So the answer is the same on a disk that folds names, where the name asked for answers
/// under another spelling, and on one that does not, where both can stand side by side.
///
/// Case is what Unicode's own tables say, as on APFS (measured: `straße` and `STRASSE` are
/// one name there). Other disks fold less, and APFS tells `ı` from `i`: evid would rather
/// name a namesake that a disk tells apart than miss one. A name that is not UTF-8 has no
/// namesake but itself.
pub fn namesakes(folder: &Path, name: &OsStr) -> Result<Vec<Namesake>, Failed> {
    let mut found = Vec::new();
    for other in list(folder)? {
        if let Some(differs) = compare(name, &other) {
            found.push(Namesake { name: other, differs });
        }
    }
    Ok(found)
}

/// How two names differ, if in nothing but case and form.
fn compare(asked: &OsStr, other: &OsStr) -> Option<Differs> {
    if asked == other {
        return Some(Differs::InNothing);
    }
    let (asked, other) = (asked.to_str()?, other.to_str()?);
    let same = |fold: fn(&str) -> String| fold(asked) == fold(other);
    if same(form) {
        Some(Differs::InForm)
    } else if same(case) {
        Some(Differs::InCase)
    } else if same(|name| form(&case(&name.nfd().collect::<String>()))) {
        Some(Differs::InCaseAndForm)
    } else {
        None
    }
}

/// A name with every letter in one Unicode form.
fn form(name: &str) -> String {
    name.nfc().collect()
}

/// A name with the difference between capital and small letters taken out: made capital and
/// then small again, which also turns `ß` into `ss` and the two small sigmas into one.
fn case(name: &str) -> String {
    name.chars().flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect()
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

    /// `é` as one character and as two.
    const ONE: &str = "caf\u{e9}";
    const TWO: &str = "cafe\u{301}";

    fn differs(asked: &str, other: &str) -> Option<Differs> {
        compare(OsStr::new(asked), OsStr::new(other))
    }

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

    #[test]
    fn names_differ_in_case_in_form_in_both_or_are_other_names() {
        let cases = [
            ("Notes.txt", "Notes.txt", Some(Differs::InNothing)),
            ("Notes.txt", "notes.TXT", Some(Differs::InCase)),
            (ONE, TWO, Some(Differs::InForm)),
            // The sign for the unit and the letter of the alphabet.
            ("\u{212b}", "\u{c5}", Some(Differs::InForm)),
            ("CAF\u{c9}", TWO, Some(Differs::InCaseAndForm)),
            ("stra\u{df}e", "STRASSE", Some(Differs::InCase)),
            ("\u{3c3}", "\u{3c2}", Some(Differs::InCase)),
            ("\u{fb01}x", "fix", Some(Differs::InCase)),
            ("i", "\u{131}", Some(Differs::InCase)),
            ("i", "\u{130}", None),
            ("Notes.txt", "Notes.txt ", None),
            ("Notes.txt", "Note.txt", None),
            ("a", "\u{430}", None),
            ("", "a", None),
        ];
        for (asked, other, expected) in cases {
            assert_eq!(differs(asked, other), expected, "{asked:?} and {other:?}");
            assert_eq!(differs(other, asked), expected, "{other:?} and {asked:?}");
        }
    }

    #[test]
    fn a_name_that_is_not_utf8_has_no_namesake_but_itself() {
        let odd = OsStr::from_bytes(b"a\xff");
        assert_eq!(compare(odd, odd), Some(Differs::InNothing));
        assert_eq!(compare(odd, OsStr::from_bytes(b"A\xff")), None);
        assert_eq!(compare(odd, OsStr::new("a")), None);
    }

    /// The disk under the tests may fold names (APFS) or not (as is expected of ext4). Either
    /// way: what stands in the folder under another spelling is found and said to be one.
    #[test]
    fn a_namesake_in_a_folder_is_found_whether_or_not_the_disk_folds_names() {
        let scratch = Scratch::new("namesakes");
        fs::write(scratch.path().join("Notes.txt"), "first").unwrap();
        fs::write(scratch.path().join(ONE), "one").unwrap();
        fs::write(scratch.path().join("other"), "other").unwrap();

        let found = namesakes(scratch.path(), OsStr::new("NOTES.TXT")).unwrap();
        assert_eq!(found, [Namesake { name: "Notes.txt".into(), differs: Differs::InCase }]);

        let found = namesakes(scratch.path(), OsStr::new(TWO)).unwrap();
        let [found] = found.as_slice() else { panic!("{found:?}") };
        // HFS+, FAT32 and exFAT hand a name back in two characters, whatever it was given.
        let kept = (found.name == ONE && found.differs == Differs::InForm)
            || (found.name == TWO && found.differs == Differs::InNothing);
        assert!(kept, "{found:?}");

        assert_eq!(namesakes(scratch.path(), OsStr::new("none")).unwrap(), []);
    }

    #[test]
    fn where_the_disk_tells_them_apart_all_spellings_are_found_side_by_side() {
        let scratch = Scratch::new("side-by-side");
        fs::write(scratch.path().join("Notes.txt"), "first").unwrap();
        let second = scratch.path().join("NOTES.TXT");
        if fs::OpenOptions::new().write(true).create_new(true).open(second).is_err() {
            // The disk folds case: there is no second name to find. tests/bytes has a disk
            // image that tells them apart, for the machines where this one does not.
            return;
        }
        let found = namesakes(scratch.path(), OsStr::new("notes.txt")).unwrap();
        let names: Vec<&OsStr> = found.iter().map(|found| found.name.as_os_str()).collect();
        assert_eq!(names, ["NOTES.TXT", "Notes.txt"]);
        assert!(found.iter().all(|found| found.differs == Differs::InCase), "{found:?}");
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
        for failed in
            [leftovers(&missing).unwrap_err(), namesakes(&missing, OsStr::new("a")).unwrap_err()]
        {
            assert_eq!((failed.doing, failed.path.as_path()), (Doing::Listing, missing.as_path()));
            assert_eq!(failed.cause.kind(), io::ErrorKind::NotFound);
        }
    }
}
