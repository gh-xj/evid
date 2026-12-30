//! Disks that are not the one the tests run on, as images that hdiutil makes: FAT32 and
//! exFAT, which have no rename that cannot replace and keep nothing read-only; APFS that
//! tells capital letters from small ones; HFS+; and disks of two megabytes that fill up.
//!
//! hdiutil is part of macOS. Where it is missing, as on Linux, each of these tests says that
//! it was skipped and tests nothing. (macOS 27 calls hdiutil deprecated in favour of
//! `diskutil image`, and still runs it.) An image is detached again when its test is over;
//! if the test is killed, it stays attached under the folder for temporary files until
//! somebody ejects it (its volume is called EVIDTEST).

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::fs::{CWD, RenameFlags, renameat_with};

use evid::bytes::{
    Doubt, NotStaged, Placed, Staged, adopt, is_temporary, make_folder, stage, stage_once,
};

use super::kill::{kill_writers, kill_writers_of_lines};
use super::race::{race_for_a_file, race_for_the_end};
use super::writer::Task;
use super::{Scratch, content, is_whole, names_in, place, staged_in};

/// `é` as one character and as two.
const ONE: &str = "caf\u{e9}";
const TWO: &str = "cafe\u{301}";

/// What a disk does with names that differ in case only.
enum Case {
    Folded,
    ToldApart,
}

/// How a disk hands back a name that it was given with `é` in one character.
enum Form {
    AsGiven,
    InTwo,
}

/// What a disk does with names, as measured on macOS 26 and 27. A test fails when a disk does
/// otherwise. Whether it renames in one step without replacing is asked of the disk itself:
/// FAT32 does in the system of one GitHub machine (macOS 26), and does not in macOS 27.
struct Does {
    /// It keeps modes and whatever else macOS adds to a file; FAT32 and exFAT do not.
    keeps_read_only: bool,
    case: Case,
    form: Form,
}

/// A disk image that is attached, and is detached again when the test is over.
struct Image {
    mount: PathBuf,
    _scratch: Scratch,
}

/// Held by whoever runs hdiutil. Side by side, one attach in some dozens came back with "no
/// mountable file systems" (seen once in 64).
static ONE_HDIUTIL: Mutex<()> = Mutex::new(());

/// Runs hdiutil, one at a time. `None`: there is no hdiutil here.
fn hdiutil(words: &[&OsStr]) -> Option<Output> {
    let _one = ONE_HDIUTIL.lock().unwrap_or_else(PoisonError::into_inner);
    let mut tries = 0;
    loop {
        tries += 1;
        match Command::new("hdiutil").args(words).output() {
            // On GitHub's machines it says so now and then, and does it a moment later.
            Ok(ran) if tries < 20 && String::from_utf8_lossy(&ran.stderr).contains("busy") => {
                thread::sleep(Duration::from_secs(1));
            }
            Ok(ran) => return Some(ran),
            Err(none) if none.kind() == ErrorKind::NotFound => return None,
            Err(other) => panic!("hdiutil could not be started: {other}"),
        }
    }
}

/// Fails with what hdiutil said, unless it did what it was asked.
fn done(ran: &Output, words: &[&OsStr]) {
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "hdiutil {words:?}: {said}");
}

impl Image {
    /// Makes an image of so many megabytes in a format that `hdiutil create -fs` knows, and
    /// attaches it where neither the Finder nor anybody else looks. `None`: no hdiutil.
    fn attach(name: &str, megabytes: u32, format: &str) -> Option<Image> {
        let scratch = Scratch::new(name);
        let (file, mount) = (scratch.path().join("image.dmg"), scratch.path().join("disk"));
        fs::create_dir(&mount).unwrap();
        let size = format!("{megabytes}m");
        let create = ["create", "-size", &size, "-fs", format, "-volname", "EVIDTEST", "-o"];
        let mut create = create.map(OsStr::new).to_vec();
        create.push(file.as_os_str());
        let attach = ["attach", "-nobrowse", "-noautoopen", "-mountpoint"];
        let mut attach = attach.map(OsStr::new).to_vec();
        attach.extend([mount.as_os_str(), file.as_os_str()]);

        let Some(created) = hdiutil(&create) else {
            // Written past the test harness, which shows what a test says only when it fails.
            let skipped = format!(
                "SKIPPED {name}: there is no hdiutil on this system (it is part of macOS), \
                 so there is no disk image, and nothing was tested\n"
            );
            io::stderr().write_all(skipped.as_bytes()).unwrap();
            return None;
        };
        done(&created, &create);
        // An attach that fails is tried once more after a rest: the failure seen was
        // hdiutil's own, and an image that cannot be attached at all fails twice. That it
        // was tried again is said past the test harness, so that it shows in every log.
        let first = hdiutil(&attach)?;
        if !first.status.success() {
            let said = String::from_utf8_lossy(&first.stderr);
            let said: Vec<&str> = said.lines().map(str::trim).collect();
            let again = format!("RETRIED {name}: hdiutil attach said: {}\n", said.join("; "));
            io::stderr().write_all(again.as_bytes()).unwrap();
            thread::sleep(Duration::from_secs(1));
            done(&hdiutil(&attach)?, &attach);
        }
        Some(Image { mount, _scratch: scratch })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        let detach = |words: &[&str]| {
            let mut words = words.iter().map(OsStr::new).collect::<Vec<_>>();
            words.push(self.mount.as_os_str());
            hdiutil(&words).is_some_and(|ran| ran.status.success())
        };
        if !detach(&["detach"]) && !detach(&["detach", "-force"]) {
            eprintln!("{:?} could not be detached: eject EVIDTEST by hand", self.mount);
        }
    }
}

/// Stores the bytes of a writer under a name. `Err`: the name was taken, and here they are.
fn stored(folder: &Path, name: &str, number: u64) -> Result<Vec<Doubt>, Staged> {
    match place(staged_in(folder, &content(number)), &folder.join(name)) {
        Placed::New(doubts) => Ok(doubts),
        Placed::Taken(staged) => Err(staged),
        other @ (Placed::Not(..) | Placed::Unconfirmed(_)) => panic!("{other:?}"),
    }
}

/// Fails if a temporary file is left in the folder.
fn no_temporary_in(folder: &Path) {
    let names = names_in(folder);
    assert!(!names.iter().any(|name| is_temporary(name)), "{names:?}");
}

/// Whether the disk has a rename that cannot replace, tried on two files of its own.
fn renames_in_one_step(folder: &Path) -> bool {
    let (from, to) = (folder.join("from"), folder.join("to"));
    fs::write(&from, "").unwrap();
    let asked = renameat_with(CWD, &from, CWD, &to, RenameFlags::NOREPLACE);
    fs::remove_file(if asked.is_ok() { to } else { from }).unwrap();
    asked.is_ok()
}

fn a_file_is_stored_once_and_the_doubts_are_said(store: &Path, does: &Does) {
    let one_step = renames_in_one_step(store);
    let mut expected = vec![];
    expected.extend((!does.keeps_read_only).then_some(Doubt::NotReadOnly));
    expected.extend((!one_step).then_some(Doubt::NotInOneStep));
    assert_eq!(stored(store, "original", 1).unwrap(), expected);
    is_whole(&store.join("original"), 1);
    let mode = fs::metadata(store.join("original")).unwrap().permissions().mode();
    assert_eq!(mode & 0o222 == 0, does.keeps_read_only, "{mode:o}");

    let lost = stored(store, "original", 2).unwrap_err();
    is_whole(&store.join("original"), 1);
    lost.discard().unwrap();
    assert_eq!(names_in(store), ["original"]);
}

/// Taken is taken: by a folder with something in it and by an empty one, which a plain rename
/// could replace.
fn a_folder_at_the_name_takes_it(store: &Path) {
    for folder in ["empty", "full"] {
        assert!(make_folder(store, &store.join(folder)).unwrap());
    }
    stored(&store.join("full"), "who", 3).unwrap();
    for taken in ["empty", "full"] {
        let back = stored(store, taken, 4).unwrap_err();
        is_whole(back.path(), 4);
        back.discard().unwrap();
    }
    assert_eq!(names_in(&store.join("empty")), [] as [&str; 0]);
    assert_eq!(names_in(&store.join("full")), ["who"]);
    is_whole(&store.join("full/who"), 3);
}

/// Which names a disk takes for one, and in which form it hands a name back.
fn names_that_differ_in_case_or_form(store: &Path, does: &Does) {
    stored(store, "Notes.txt", 5).unwrap();
    let has = |name: &str| names_in(store).iter().any(|there| there == name);
    match does.case {
        Case::Folded => {
            stored(store, "NOTES.TXT", 6).unwrap_err().discard().unwrap();
            assert!(has("Notes.txt") && !has("NOTES.TXT"), "{:?}", names_in(store));
        }
        Case::ToldApart => {
            stored(store, "NOTES.TXT", 6).unwrap();
            assert!(has("Notes.txt") && has("NOTES.TXT"), "{:?}", names_in(store));
            is_whole(&store.join("NOTES.TXT"), 6);
        }
    }
    is_whole(&store.join("Notes.txt"), 5);

    // Every disk measured takes `é` in one character and in two for one name.
    stored(store, ONE, 7).unwrap();
    stored(store, TWO, 8).unwrap_err().discard().unwrap();
    let kept = match does.form {
        Form::AsGiven => ONE,
        Form::InTwo => TWO,
    };
    assert!(has(kept), "{:?}", names_in(store));
    is_whole(&store.join(TWO), 7);
}

/// Why nothing is given a name that begins with `._`. On a disk that has no room for what
/// macOS adds to a file, the system keeps that in a companion of such a name, and what
/// stood there before is written over or taken away: on FAT32 and exFAT, in macOS 26 and 27.
fn the_system_takes_whatever_is_named_as_a_companion_is(store: &Path, does: &Does) {
    let mine = b"a file that some other program made, and named as a companion is named";
    fs::write(store.join("._beside"), mine).unwrap();
    stored(store, "beside", 10).unwrap();
    let still_mine = fs::read(store.join("._beside")).is_ok_and(|bytes| bytes == mine);
    assert_eq!(still_mine, does.keeps_read_only, "what stood at ._beside");

    // So evid gives nobody such a name, on any disk.
    let staged = staged_in(store, &content(11));
    let Placed::Not(staged, failed) = place(staged, &store.join("._original")) else {
        panic!("a name of the system's companions was given")
    };
    assert_eq!(failed.cause.kind(), ErrorKind::InvalidInput, "{failed}");
    staged.discard().unwrap();
    assert_eq!(names_in(store), ["beside"]);
}

/// A thing gets its name by a move, and nothing moves from one disk to another in one step:
/// bytes that were staged on the disk of the tests are not placed on the image. They stay
/// where they are, whole, and nothing of them is copied over.
fn nothing_is_placed_from_another_disk(store: &Path) {
    let elsewhere = Scratch::new("another-disk");
    let staged = staged_in(elsewhere.path(), &content(12));
    let Placed::Not(staged, failed) = place(staged, &store.join("from-afar")) else {
        panic!("bytes were placed from one disk on another")
    };
    assert_eq!((failed.doing, failed.cause.kind()), ("giving the name", ErrorKind::CrossesDevices));
    assert_eq!(names_in(store), [] as [&str; 0]);
    let [left] = names_in(elsewhere.path()).try_into().unwrap();
    is_whole(&elsewhere.path().join(left), 12);

    // Staged once more on the disk of the name, they get it, and the first copy is still there.
    let again = staged.again_in(store).unwrap();
    assert!(matches!(place(again, &store.join("from-afar")), Placed::New(_)));
    is_whole(&store.join("from-afar"), 12);
    assert_eq!(names_in(elsewhere.path()).len(), 1);
    staged.discard().unwrap();
}

/// All that is tried on a disk: the same steps as on the disk of the tests, then the
/// races, then the kills. Each part has a folder of its own, made on the image.
fn on_an_image(name: &str, format: &str, does: &Does) {
    // 34 megabytes: hdiutil makes no FAT32 that is smaller.
    let Some(image) = Image::attach(name, 34, format) else { return };
    let folder = |name: &str| {
        let folder = image.mount.join(name);
        make_folder(&image.mount, &folder).unwrap();
        folder
    };
    let store = folder("store");
    a_file_is_stored_once_and_the_doubts_are_said(&store, does);
    a_folder_at_the_name_takes_it(&store);
    names_that_differ_in_case_or_form(&store, does);
    the_system_takes_whatever_is_named_as_a_companion_is(&folder("beside"), does);
    nothing_is_placed_from_another_disk(&folder("afar"));

    a_run_does_not_wait_for_itself(&folder("run"));

    let barrier = image.mount.join("barrier");
    race_for_a_file(&folder("race-files"), &barrier);
    race_for_the_end(&folder("race-lines"), &barrier);
    kill_writers(Task::File, &folder("kill-files"), 40);
    kill_writers_of_lines(&folder("kill-lines"), 20);
}

#[test]
#[ignore = "long: a disk image, 72 writers that race and 60 that are killed, about 8 seconds"]
fn fat32_keeps_nothing_read_only_and_evid_says_what_the_disk_cannot_do() {
    let does = Does { keeps_read_only: false, case: Case::Folded, form: Form::InTwo };
    on_an_image("fat32", "MS-DOS FAT32", &does);
}

#[test]
#[ignore = "long: a disk image, 72 writers that race and 60 that are killed, about 8 seconds"]
fn exfat_keeps_nothing_read_only_and_evid_says_what_the_disk_cannot_do() {
    let does = Does { keeps_read_only: false, case: Case::Folded, form: Form::InTwo };
    on_an_image("exfat", "ExFAT", &does);
}

#[test]
#[ignore = "long: a disk image, 72 writers that race and 60 that are killed, about 8 seconds"]
fn apfs_that_tells_case_apart_keeps_both_spellings_and_every_promise() {
    let does = Does { keeps_read_only: true, case: Case::ToldApart, form: Form::AsGiven };
    on_an_image("apfs-case", "Case-sensitive APFS", &does);
}

#[test]
#[ignore = "long: a disk image, 72 writers that race and 60 that are killed, about 8 seconds"]
fn hfs_keeps_every_promise_and_hands_names_back_in_another_form() {
    let does = Does { keeps_read_only: true, case: Case::Folded, form: Form::InTwo };
    on_an_image("hfs", "HFS+", &does);
}

/// A run says that it is at work by a lock on `.evid`, and gives names in that folder meanwhile:
/// on a disk where a name takes a lock of its own it waited for itself, for ever.
fn a_run_does_not_wait_for_itself(folder: &Path) {
    fs::create_dir(folder.join(".evid")).unwrap();
    fs::write(folder.join("note.txt"), "one line\n").unwrap();
    let mut evid = Command::new(env!("CARGO_BIN_EXE_evid"));
    evid.args(["add", "note.txt", "--in", "T-1"]).current_dir(folder).env("HOME", folder);
    let mut run = evid.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    for _ in 0..200 {
        if let Some(end) = run.try_wait().unwrap() {
            assert!(end.success(), "evid add in a new store: {end}");
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    run.kill().unwrap();
    run.wait().unwrap();
    panic!("evid add in a new store at {folder:?} was not done after 20 seconds");
}

/// A disk of two megabytes is given four to write.
fn fills_up(name: &str, format: &str) {
    let Some(image) = Image::attach(name, 2, format) else { return };
    let store = image.mount.join("store");
    make_folder(&image.mount, &store).unwrap();
    stored(&store, "before", 1).unwrap();

    let mut too_much = io::repeat(7).take(4 << 20);
    let not_staged = stage(&store, &mut too_much).unwrap_err();
    let NotStaged::Disk { failed, left: None } = &not_staged else { panic!("{not_staged:?}") };
    assert_eq!(failed.cause.kind(), ErrorKind::StorageFull, "{failed}");
    // Every disk measured says so while the bytes are written, not when they are flushed.
    assert_eq!(failed.doing, "writing", "{failed}");
    assert!(not_staged.to_string().ends_with(": the disk is full"), "{not_staged}");

    // Nothing has a final name that had none before, and half a file is not left either.
    assert_eq!(names_in(&store), ["before"]);
    no_temporary_in(&store);
    is_whole(&store.join("before"), 1);
    // The room that the half file took is free again.
    stored(&store, "after", 2).unwrap();
    is_whole(&store.join("after"), 2);
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn apfs_that_fills_up_in_the_middle_of_a_write_keeps_no_part_of_the_file() {
    fills_up("full-apfs", "APFS");
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn fat_that_fills_up_in_the_middle_of_a_write_keeps_no_part_of_the_file() {
    fills_up("full-fat", "MS-DOS");
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn exfat_that_fills_up_in_the_middle_of_a_write_keeps_no_part_of_the_file() {
    fills_up("full-exfat", "ExFAT");
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn hfs_that_fills_up_in_the_middle_of_a_write_keeps_no_part_of_the_file() {
    fills_up("full-hfs", "HFS+");
}

/// Bytes that come once, more of them than a small disk has room for.
fn once() -> impl Read {
    io::repeat(7).take(3 << 20).chain(io::repeat(9).take(1 << 20))
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn what_comes_once_lands_whole_in_the_second_folder_when_the_first_fills_up_half_way() {
    let Some(image) = Image::attach("once", 2, "APFS") else { return };
    let other = Scratch::new("once-other");
    let at_home = || Some(other.path().to_owned());
    let (staged, why) = stage_once(&image.mount, &at_home, &mut once()).unwrap();
    let Some(NotStaged::Disk { failed, .. }) = &why else { panic!("{why:?}") };
    assert_eq!((failed.doing, failed.cause.kind()), ("writing", ErrorKind::StorageFull));
    assert!(staged.path().starts_with(other.path()));
    let mut expected = Vec::new();
    once().read_to_end(&mut expected).unwrap();
    assert!(fs::read(staged.path()).unwrap() == expected, "not the bytes that came");
    assert_eq!(staged.size(), expected.len() as u64);
    // The half that the first disk took is gone.
    let left = names_in(&image.mount);
    assert!(!left.iter().any(|name| is_temporary(name)), "{left:?}");
    staged.discard().unwrap();
}

#[test]
#[ignore = "long: a disk image of 2 MB, about 2 seconds"]
fn when_both_folders_fail_the_answer_names_where_the_first_half_lies() {
    let Some(image) = Image::attach("once-both", 2, "APFS") else { return };
    let (first, second) = (image.mount.join("first"), image.mount.join("second"));
    for folder in [&first, &second] {
        assert!(make_folder(&image.mount, folder).unwrap());
    }
    let other = || Some(second.clone());
    let said = stage_once(&first, &other, &mut once()).unwrap_err();
    let [half] = names_in(&first).try_into().unwrap();
    let half = first.join(half);
    assert!(said.contains(&format!("the first part of it lies in {half:?}")), "{said}");
    assert!(said.contains("; and "), "{said}");
    // It holds the beginning of what came.
    let half = fs::read(half).unwrap();
    assert!(!half.is_empty() && half.iter().all(|byte| *byte == 7), "{} bytes", half.len());
    assert_eq!(names_in(&second), [] as [&str; 0]);
}

/// What a storing left that was cut short gets its name as anything does: what the disk
/// cannot promise of it is the same.
#[test]
#[ignore = "long: a disk image, about 2 seconds"]
fn on_fat32_what_is_adopted_comes_with_the_same_doubts_as_what_is_staged() {
    let Some(image) = Image::attach("adopt-fat32", 34, "MS-DOS FAT32") else { return };
    let new = stored(&image.mount, "staged", 1).unwrap();
    let left = staged_in(&image.mount, &content(2)).path().to_owned();
    let adopted = adopt(&left).unwrap();
    let Placed::New(doubts) = place(adopted, &image.mount.join("adopted")) else {
        panic!("the name was not given")
    };
    is_whole(&image.mount.join("adopted"), 2);
    assert_eq!(doubts, new);
}
