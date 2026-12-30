//! One writer at a time on the disk that the tests run on: what each call of the byte layer
//! leaves there, and what it says.
#![cfg(test)]

use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::{env, fs};

use evid::bytes::{
    Doubt, Hash, NotRead, NotStaged, Placed, adopt, append_all, discarded, is_temporary,
    make_folder, open, stage, stage_once,
};

use super::{Scratch, names_in, place, staged_in};

const SMALL: &[u8] = b"an original\n";
const OTHER: &[u8] = b"something else\n";

/// Stores bytes under a name that is free, and says what the disk could not promise.
fn stored(folder: &Path, at: &Path, bytes: &[u8]) -> Vec<Doubt> {
    match place(staged_in(folder, bytes), at) {
        Placed::New(doubts) => doubts,
        other @ (Placed::Taken(_) | Placed::Not(..) | Placed::Unconfirmed(_)) => {
            panic!("{other:?}")
        }
    }
}

fn is_temporary_only(names: &[OsString]) -> bool {
    names.iter().all(|name| is_temporary(name))
}

#[test]
fn bytes_get_their_name_whole_and_read_only() {
    let scratch = Scratch::new("write");
    let at = scratch.path().join("original");
    let staged = staged_in(scratch.path(), SMALL);
    assert_eq!((staged.hash(), staged.size()), (Hash::of(SMALL), SMALL.len() as u64));
    let before = names_in(scratch.path());
    assert!(before.len() == 1 && is_temporary_only(&before), "{before:?}");

    let Placed::New(doubts) = place(staged, &at) else { panic!("the name was not given") };
    assert_eq!(names_in(scratch.path()), ["original"]);
    assert_eq!(fs::read(&at).unwrap(), SMALL);
    let mode = fs::metadata(&at).unwrap().permissions().mode();
    assert_eq!(mode & 0o222 == 0, !doubts.contains(&Doubt::NotReadOnly), "{mode:o}");
    // The disk that tests run on keeps both promises: APFS does (measured), and ext4,
    // where CI runs them on Linux, is expected to.
    assert_eq!(doubts, [], "is the folder for temporary files on FAT32 or exFAT?");
}

#[test]
fn a_name_that_is_taken_stays_as_it_is_and_the_bytes_come_back() {
    let scratch = Scratch::new("write-taken");
    let at = scratch.path().join("original");
    stored(scratch.path(), &at, SMALL);
    let written = fs::metadata(&at).unwrap().modified().unwrap();

    let Placed::Taken(staged) = place(staged_in(scratch.path(), OTHER), &at) else {
        panic!("the name was given twice")
    };
    assert_eq!(fs::read(&at).unwrap(), SMALL);
    assert_eq!(fs::metadata(&at).unwrap().modified().unwrap(), written);
    // Whoever wants to know what stands there asks for its own bytes, and is told.
    let there = open(&at, &staged.hash().whole()).unwrap_err();
    let NotRead::Changed(found) = &there else { panic!("{there:?}") };
    assert!(found.contains(&Hash::of(SMALL).to_string()), "{found}");
    // The bytes that came back are whole under their temporary name, until they are told to go.
    assert_eq!(fs::read(staged.path()).unwrap(), OTHER);
    assert_eq!(names_in(scratch.path()).len(), 2);
    staged.discard().unwrap();
    assert_eq!(names_in(scratch.path()), ["original"]);
}

#[test]
fn a_link_or_a_folder_at_the_name_takes_it_and_nothing_goes_through_or_into_it() {
    let scratch = Scratch::new("write-link");
    let aim = scratch.path().join("aim");
    symlink(&aim, scratch.path().join("link")).unwrap();
    fs::create_dir(scratch.path().join("folder")).unwrap();
    for name in ["link", "folder"] {
        let at = scratch.path().join(name);
        let Placed::Taken(back) = place(staged_in(scratch.path(), SMALL), &at) else {
            panic!("{name} was replaced or gone into")
        };
        back.discard().unwrap();
    }
    assert!(!aim.exists(), "the link leads nowhere, as before");
    assert_eq!(names_in(&scratch.path().join("folder")), [] as [&str; 0]);
    assert_eq!(names_in(scratch.path()), ["folder", "link"]);
}

#[test]
fn where_the_folder_is_not_there_nothing_is_made_and_the_bytes_wait() {
    let scratch = Scratch::new("write-no-folder");
    let below = scratch.path().join("below");
    let mut source = SMALL;
    let not_staged = stage(&below, &mut source).unwrap_err();
    let NotStaged::Disk { failed, left: None } = not_staged else { panic!("{not_staged:?}") };
    assert_eq!(
        (failed.doing, failed.cause.kind()),
        ("making something under the temporary name", ErrorKind::NotFound)
    );

    let staged = staged_in(scratch.path(), SMALL);
    let at = below.join("original");
    let mut placed = evid::bytes::place_all(scratch.path(), vec![(staged, at.clone())]);
    let Some(Placed::Not(staged, failed)) = placed.pop() else { panic!("{placed:?}") };
    assert!(!below.exists());
    // It says what could not be done to which path: nothing is wrong with the folders that
    // are there.
    assert_eq!(
        (failed.doing, failed.cause.kind(), &failed.path),
        ("giving the name", ErrorKind::NotFound, &at),
        "{failed}"
    );
    assert!(make_folder(scratch.path(), &below).unwrap());
    assert!(matches!(place(staged, &at), Placed::New(_)));
    assert_eq!(fs::read(&at).unwrap(), SMALL);
    assert_eq!(names_in(scratch.path()), ["below"]);
}

#[test]
fn a_name_whose_folder_is_not_there_does_not_make_the_others_of_its_batch_unsure() {
    let scratch = Scratch::new("write-batch");
    let root = scratch.path();
    let batch = vec![
        (staged_in(root, SMALL), root.join("original")),
        (staged_in(root, OTHER), root.join("below/original")),
    ];
    let placed = evid::bytes::place_all(root, batch);
    assert_eq!(fs::read(root.join("original")).unwrap(), SMALL);
    assert!(matches!(placed.as_slice(), [Placed::New(_), Placed::Not(..)]), "{placed:?}");
}

#[test]
fn nothing_gets_a_reserved_name_or_no_name_for_its_final_one() {
    let scratch = Scratch::new("write-reserved");
    for name in [".~evid-0123456789abcdef", ".~EVID-x", "._.~evid-x", "._original", ".."] {
        let at = scratch.path().join(name);
        let mut placed =
            evid::bytes::place_all(scratch.path(), vec![(staged_in(scratch.path(), SMALL), at)]);
        let Some(Placed::Not(staged, failed)) = placed.pop() else { panic!("{name}: {placed:?}") };
        assert_eq!(
            (failed.doing, failed.cause.kind()),
            ("giving the name", ErrorKind::InvalidInput)
        );
        staged.discard().unwrap();
    }
    assert_eq!(names_in(scratch.path()), [] as [&str; 0]);
}

/// Reserved names that a folder or a file of lines could be given.
const RESERVED: [&str; 4] = [".~evid-0123456789abcdef", ".~EVID-x", "._.~evid-x", "._original"];

#[test]
fn no_folder_is_made_under_a_reserved_name() {
    let scratch = Scratch::new("folder-reserved");
    for name in RESERVED {
        let made = make_folder(scratch.path(), &scratch.path().join(name));
        let failed = made.expect_err(name);
        assert_eq!(failed.cause.kind(), ErrorKind::InvalidInput, "{failed}");
    }
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[test]
fn no_file_of_lines_is_made_under_a_reserved_name() {
    let scratch = Scratch::new("lines-reserved");
    for name in RESERVED {
        let lines = [(scratch.path().join(name), "a line\n".to_owned())];
        let (_, failed) = append_all(scratch.path(), &lines).expect_err(name);
        assert_eq!(failed.cause.kind(), ErrorKind::InvalidInput, "{failed}");
    }
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[test]
fn a_source_that_breaks_gets_no_name_and_what_had_come_is_kept() {
    /// Gives so many bytes, and then an error.
    struct Breaks(usize);
    impl Read for Breaks {
        fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
            let now = self.0.min(room.len());
            self.0 -= now;
            room[..now].fill(5);
            if now == 0 { Err(ErrorKind::ConnectionReset.into()) } else { Ok(now) }
        }
    }
    let scratch = Scratch::new("write-breaks");
    let not_staged = stage(scratch.path(), &mut Breaks(1_000_000)).unwrap_err();
    let said = not_staged.to_string();
    let NotStaged::Source { cause, kept: Some(kept) } = not_staged else { panic!("{said}") };
    assert_eq!(cause.kind(), ErrorKind::ConnectionReset);
    assert!(said.contains(&format!("what had come lies in {kept:?}")), "{said}");
    assert!(fs::read(&kept).unwrap() == vec![5; 1_000_000]);
    assert!(is_temporary_only(&names_in(scratch.path())));
    assert_eq!(names_in(scratch.path()).len(), 1);

    // It is the same for bytes that come once: the other folder is for a disk that fails.
    let other = || panic!("no other folder is asked for");
    let said = stage_once(scratch.path(), &other, &mut Breaks(10)).unwrap_err();
    assert!(said.contains("what had come lies in"), "{said}");
}

#[test]
fn nothing_at_all_and_many_megabytes_are_stored_alike() {
    let scratch = Scratch::new("write-sizes");
    let empty = scratch.path().join("empty");
    stored(scratch.path(), &empty, b"");
    assert_eq!(open(&empty, &Hash::of(b"").whole()).unwrap().size(), 0);

    let large: Vec<u8> = (0..5_000_000u32).map(|i| (i % 253) as u8).collect();
    let staged = staged_in(scratch.path(), &large);
    assert_eq!((staged.hash(), staged.size()), (Hash::of(&large), 5_000_000));
    assert!(matches!(place(staged, &scratch.path().join("large")), Placed::New(_)));
    assert!(fs::read(scratch.path().join("large")).unwrap() == large);
}

#[test]
fn a_name_may_hold_a_line_break_and_one_that_the_disk_refuses_is_an_error_and_no_more() {
    let scratch = Scratch::new("write-names");
    let two_lines = scratch.path().join("two\nlines");
    stored(scratch.path(), &two_lines, SMALL);
    assert_eq!(fs::read(&two_lines).unwrap(), SMALL);

    // Not UTF-8: APFS refuses such a name (measured), and ext4 is expected to take it.
    let odd = scratch.path().join(OsStr::from_bytes(b"not\xffutf8"));
    match place(staged_in(scratch.path(), SMALL), &odd) {
        Placed::New(_) => assert_eq!(fs::read(&odd).unwrap(), SMALL),
        Placed::Not(staged, failed) => {
            assert_eq!(failed.doing, "giving the name");
            assert_eq!(failed.to_string().lines().count(), 1);
            staged.discard().unwrap();
        }
        other @ (Placed::Taken(_) | Placed::Unconfirmed(_)) => panic!("{other:?}"),
    }
    let long = scratch.path().join("n".repeat(300));
    let Placed::Not(staged, failed) = place(staged_in(scratch.path(), SMALL), &long) else {
        panic!("a name of 300 bytes was given")
    };
    assert_eq!(
        (failed.doing, failed.cause.kind()),
        ("giving the name", ErrorKind::InvalidFilename)
    );
    staged.discard().unwrap();
    assert!(names_in(scratch.path()).iter().all(|name| !is_temporary(name)));
}

#[test]
fn a_folder_is_made_once_and_found_after_that() {
    let scratch = Scratch::new("write-make");
    let root = scratch.path();
    let folder = root.join("folder");
    assert!(make_folder(root, &folder).unwrap());
    assert!(!make_folder(root, &folder).unwrap());
    assert!(folder.is_dir());
    assert!(make_folder(root, &folder.join("a/b")).unwrap());
    assert!(folder.join("a/b").is_dir());

    // A link that leads to a folder is as good as one. A file is none, and neither is a link
    // that leads nowhere.
    symlink(&folder, root.join("link")).unwrap();
    assert!(!make_folder(root, &root.join("link")).unwrap());
    fs::write(root.join("file"), SMALL).unwrap();
    symlink(root.join("nowhere"), root.join("dangling")).unwrap();
    for name in ["file", "dangling"] {
        let failed = make_folder(root, &root.join(name)).unwrap_err();
        assert_eq!(
            (failed.doing, failed.cause.kind()),
            ("making the folder", ErrorKind::AlreadyExists)
        );
    }
    assert!(!root.join("nowhere").exists());
}

#[test]
fn a_folder_is_never_made_with_the_parents_of_the_root() {
    let scratch = Scratch::new("make-root");
    let away = scratch.path().join("disk");
    let root = away.join("store");
    for path in [root.clone(), root.join("a/b")] {
        let failed = make_folder(&root, &path).unwrap_err();
        assert_eq!(failed.cause.kind(), ErrorKind::NotFound, "{failed}");
        assert!(!away.exists(), "{path:?} made a parent of the root");
    }
    // A folder that is not under the root gets none of its parents.
    let failed = make_folder(scratch.path(), &env::temp_dir().join("evid-never/a")).unwrap_err();
    assert_eq!(failed.cause.kind(), ErrorKind::NotFound, "{failed}");
    // The root itself is made where its own folder is there, with all below it.
    fs::create_dir(&away).unwrap();
    assert!(make_folder(&root, &root.join("a/b")).unwrap());
}

#[test]
fn what_is_staged_and_then_forgotten_stays_and_is_known_by_its_name() {
    let scratch = Scratch::new("write-forgotten");
    drop(staged_in(scratch.path(), SMALL));
    let names = names_in(scratch.path());
    assert!(names.len() == 1 && is_temporary_only(&names), "{names:?}");
}

#[test]
fn a_folder_on_the_way_may_be_a_link() {
    let scratch = Scratch::new("write-through");
    let (real, through) = (scratch.path().join("real"), scratch.path().join("through"));
    fs::create_dir(&real).unwrap();
    symlink(&real, &through).unwrap();
    stored(&through, &through.join("original"), SMALL);
    assert_eq!(fs::read(real.join("original")).unwrap(), SMALL);
}

#[test]
fn what_is_left_is_adopted_and_gets_its_name() {
    let scratch = Scratch::new("adopt");
    let left = staged_in(scratch.path(), SMALL).path().to_owned();
    let adopted = adopt(&left).unwrap();
    assert_eq!((adopted.hash(), adopted.size()), (Hash::of(SMALL), SMALL.len() as u64));
    assert_eq!(adopted.path(), left);
    assert!(matches!(place(adopted, &scratch.path().join("original")), Placed::New(_)));
    assert_eq!(names_in(scratch.path()), ["original"]);
    assert_eq!(fs::read(scratch.path().join("original")).unwrap(), SMALL);

    // Nothing is adopted that is not there, and no link is followed.
    assert_eq!(adopt(&left).unwrap_err().kind(), ErrorKind::NotFound);
    symlink(scratch.path().join("original"), &left).unwrap();
    assert!(adopt(&left).is_err());
}

#[test]
fn bytes_are_staged_again_in_another_folder_and_the_first_copy_stays() {
    let scratch = Scratch::new("again");
    let other = scratch.path().join("other");
    fs::create_dir(&other).unwrap();
    let first = staged_in(scratch.path(), SMALL);
    let again = first.again_in(&other).unwrap();
    assert_eq!((again.hash(), again.size()), (first.hash(), first.size()));
    assert!(again.path().starts_with(&other) && again.path() != first.path());
    for staged in [&first, &again] {
        assert_eq!(fs::read(staged.path()).unwrap(), SMALL);
    }
    again.discard().unwrap();

    // Bytes that changed on the way are not taken for the same, and the answer says where
    // they lie.
    fs::set_permissions(first.path(), fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(first.path(), OTHER).unwrap();
    let not = first.again_in(&other).unwrap_err();
    let NotStaged::Source { kept: Some(kept), cause } = &not else { panic!("{not:?}") };
    assert_eq!(kept, first.path());
    assert!(cause.to_string().contains("changed"), "{cause}");
}

#[test]
fn what_is_discarded_is_gone_and_one_that_cannot_be_removed_is_said_to_be_left() {
    let scratch = Scratch::new("discarded");
    assert_eq!(discarded(staged_in(scratch.path(), SMALL), "it is not wanted"), "it is not wanted");
    assert_eq!(names_in(scratch.path()), [] as [&str; 0]);

    let staged = staged_in(scratch.path(), SMALL);
    let left = staged.path().to_owned();
    let mode = |mode| fs::set_permissions(scratch.path(), fs::Permissions::from_mode(mode));
    mode(0o500).unwrap();
    let said = discarded(staged, "it is not wanted");
    mode(0o700).unwrap();
    if !left.exists() {
        // Whoever runs the tests may write everywhere (root).
        return;
    }
    let begins = "it is not wanted; and it is left behind: removing the temporary file ";
    assert!(said.starts_with(begins), "{said}");
    assert!(said.contains(&format!("{left:?}")), "{said}");
}

#[test]
fn what_comes_once_lands_in_the_second_folder_when_the_first_is_not_there() {
    let scratch = Scratch::new("once");
    let other = scratch.path().join("other");
    fs::create_dir(&other).unwrap();
    let missing = scratch.path().join("missing");
    let second = || Some(other.clone());
    let (staged, why) = stage_once(&missing, &second, &mut &SMALL[..]).unwrap();
    assert!(matches!(why, Some(NotStaged::Disk { .. })), "{why:?}");
    assert!(staged.path().starts_with(&other));
    assert_eq!(fs::read(staged.path()).unwrap(), SMALL);
    staged.discard().unwrap();

    // Without a second folder, and with one that fails too, the answer says why.
    let said = stage_once(&missing, &|| None, &mut &SMALL[..]).unwrap_err();
    assert!(said.contains("missing"), "{said}");
    let also = scratch.path().join("also-missing");
    let said = stage_once(&missing, &|| Some(also.clone()), &mut &SMALL[..]).unwrap_err();
    assert!(said.contains("; and ") && said.contains("also-missing"), "{said}");
}

#[test]
fn a_line_that_is_added_behind_a_torn_one_stands_on_a_line_of_its_own() {
    let scratch = Scratch::new("torn");
    let notes = scratch.path().join("notes");
    let other = scratch.path().join("other");
    fs::write(&notes, "old\nhalf a li").unwrap();
    let lines = [(notes.clone(), "new\n".to_owned()), (other.clone(), "new\n".to_owned())];
    append_all(scratch.path(), &lines).unwrap();
    assert_eq!(fs::read_to_string(&notes).unwrap(), "old\nhalf a li\nnew\n");
    assert_eq!(fs::read_to_string(&other).unwrap(), "new\n");
    append_all(scratch.path(), &lines).unwrap();
    assert_eq!(fs::read_to_string(&notes).unwrap(), "old\nhalf a li\nnew\nnew\n");
}

#[test]
fn lines_are_added_through_no_link_and_to_no_file_that_is_read_only() {
    let scratch = Scratch::new("lines-closed");
    let original = scratch.path().join("original");
    stored(scratch.path(), &original, SMALL);
    let aim = scratch.path().join("aim");
    fs::write(&aim, "as it was\n").unwrap();
    let link = scratch.path().join("link");
    symlink(&aim, &link).unwrap();
    for path in [&link, &original] {
        if path == &original && fs::File::options().append(true).open(path).is_ok() {
            // Whoever runs the tests may write everywhere (root).
            continue;
        }
        let lines = [scratch.path().join("other"), path.clone()];
        let lines = lines.map(|path| (path, "a line\n".to_owned()));
        let (done, failed) = append_all(scratch.path(), &lines).unwrap_err();
        assert_eq!((done, failed.doing), (1, "opening"), "{failed}");
    }
    assert_eq!(fs::read(&aim).unwrap(), "as it was\n".as_bytes());
    assert_eq!(fs::read(&original).unwrap(), SMALL);
}
