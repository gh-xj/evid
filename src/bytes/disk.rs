//! The one file of evid that changes a disk. What stands above it speaks to a `Disk` in nine
//! kinds of step. `Real` takes them to the system; the tests of `write` have a disk in memory
//! that fails at any step and loses power at any moment.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{mem, thread};

use rustix::fs::{CWD, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

/// What a disk could not promise of something that it did take. This is no failure: the
/// thing is stored, and the doubt is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// The disk has no step that gives a name and cannot replace what is there. So evid
    /// looked whether the name was free, and then moved.
    NotInOneStep,
    /// The disk does not keep a file read-only: it can be opened for writing afterwards.
    NotReadOnly,
}

/// Every way in which evid changes a disk, and the two questions it asks on the way.
pub(super) trait Disk {
    type File: Write;

    /// A new file to write to, born read-only. A name that is there is an error, also when
    /// a link stands there that leads nowhere.
    fn new_file(&self, path: &Path) -> io::Result<(Self::File, Option<Doubt>)>;

    /// A file that only grows, opened at its end and made if it is not there, with its last
    /// byte. All that is written to it in one call lands together, whoever else writes.
    fn end_of(&self, path: &Path) -> io::Result<(Self::File, Option<u8>)>;

    /// Hands the bytes of the file to the disk. They are safe after the next `settle`.
    fn hand_over(&self, file: &Self::File) -> io::Result<()>;

    /// Returns when the names in these folders, and all bytes that were handed over on the
    /// disks where they lie, outlast a power cut. It costs one flush for each disk.
    fn settle(&self, folders: &BTreeSet<PathBuf>) -> io::Result<()>;

    /// A new folder. A name that is there is an error.
    fn new_folder(&self, path: &Path) -> io::Result<()>;

    /// Whether a folder stands at the name, or a link that leads to one.
    fn is_folder(&self, path: &Path) -> io::Result<bool>;

    /// Gives a file another name on the same disk. A name that is there is the error
    /// `AlreadyExists`, and what stands there stays as it is.
    fn move_new(&self, from: &Path, to: &Path) -> io::Result<Option<Doubt>>;

    /// Removes a file. Only ever called for a temporary file, by the call that made it or
    /// was handed it.
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The disk as the system offers it.
pub(super) struct Real;

impl Disk for Real {
    type File = File;

    fn new_file(&self, path: &Path) -> io::Result<(File, Option<Doubt>)> {
        // Whoever makes a file may write to it through this one handle, whatever its mode:
        // so the file is read-only from its first moment, and no second step makes it so.
        let file = OpenOptions::new().write(true).create_new(true).mode(0o400).open(path)?;
        let doubt = is_writable(&file);
        Ok((file, doubt))
    }

    fn end_of(&self, path: &Path) -> io::Result<(File, Option<u8>)> {
        let flags = OFlags::RDWR | OFlags::APPEND | OFlags::CREATE | OFlags::NOFOLLOW;
        let mode = Mode::RUSR | Mode::WUSR;
        let mut file = File::from(rustix::fs::open(path, flags | OFlags::CLOEXEC, mode)?);
        if file.metadata()?.len() == 0 {
            return Ok((file, None));
        }
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        Ok((file, last.first().copied()))
    }

    fn hand_over(&self, file: &File) -> io::Result<()> {
        // On macOS this brings the bytes to the disk, whose own memory `settle` empties for
        // all files at once. On Linux `settle` does both, and no step is needed here.
        if cfg!(target_os = "macos") { Ok(rustix::fs::fsync(file)?) } else { Ok(()) }
    }

    fn settle(&self, folders: &BTreeSet<PathBuf>) -> io::Result<()> {
        let mut disks = BTreeMap::new();
        for folder in folders {
            let open = File::open(folder)?;
            self.hand_over(&open)?;
            disks.insert(open.metadata()?.dev(), open);
        }
        disks.values().try_for_each(settle_one)
    }

    fn new_folder(&self, path: &Path) -> io::Result<()> {
        DirBuilder::new().mode(0o700).create(path)
    }

    fn is_folder(&self, path: &Path) -> io::Result<bool> {
        Ok(fs::metadata(path)?.is_dir())
    }

    fn move_new(&self, from: &Path, to: &Path) -> io::Result<Option<Doubt>> {
        // RENAME_EXCL on macOS, RENAME_NOREPLACE on Linux. Never plain `rename`, which
        // replaces a file without a word, and an empty folder too.
        match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
            Ok(()) => Ok(None),
            Err(refused) => {
                let refused = io::Error::from(refused);
                // Linux says of a disk without such a rename that the flag is not valid.
                if cannot(&refused) || refused.kind() == ErrorKind::InvalidInput {
                    in_two_steps(from, to)
                } else {
                    Err(refused)
                }
            }
        }
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

/// The doubt about a file that is not read-only: FAT32 and exFAT know no modes. What cannot
/// be confirmed is a doubt as well.
pub(super) fn is_writable(file: &File) -> Option<Doubt> {
    let is_read_only = file.metadata().is_ok_and(|seen| seen.permissions().mode() & 0o222 == 0);
    if is_read_only { None } else { Some(Doubt::NotReadOnly) }
}

/// Empties the memory of one disk, through a folder that lies on it. On macOS `sync_all` is
/// F_FULLFSYNC, which asks the disk itself for all that it was handed.
#[cfg(not(target_os = "linux"))]
fn settle_one(folder: &File) -> io::Result<()> {
    folder.sync_all()
}

/// On Linux one call brings all that is not yet safe of one file system to its disk.
#[cfg(target_os = "linux")]
fn settle_one(folder: &File) -> io::Result<()> {
    Ok(rustix::fs::syncfs(folder)?)
}

/// For a disk that has no rename which cannot replace (FAT32 and exFAT, measured): look, then
/// move. The folder is locked meanwhile, so that of two writers of evid one sees the other's
/// name. The lock goes when the handle does, also when this process is killed.
fn in_two_steps(from: &Path, to: &Path) -> io::Result<Option<Doubt>> {
    let folder = File::open(folder_of(to))?;
    lock_soon(&folder, 100)?;
    match fs::symlink_metadata(to) {
        Ok(_) => Err(ErrorKind::AlreadyExists.into()),
        Err(free) if free.kind() == ErrorKind::NotFound => {
            fs::rename(from, to)?;
            Ok(Some(Doubt::NotInOneStep))
        }
        Err(unseen) => Err(unseen),
    }
}

/// Locks a folder, or goes on without after so many times five milliseconds. Whoever is at work
/// holds `.evid` until it ends, this run too (`begin_work`): to wait for that is to wait for
/// oneself. What gets a name there has the same bytes, whoever writes it.
fn lock_soon(folder: &File, times: u32) -> io::Result<()> {
    for _ in 0..times {
        match folder.try_lock() {
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::Error(refused)) if !cannot(&refused) => return Err(refused),
            Ok(()) | Err(TryLockError::Error(_)) => return Ok(()),
        }
    }
    Ok(())
}

/// Whether the system says that this disk cannot do what was asked of it. It is known by its
/// number: std has no kind for ENOTSUP on macOS, and that is what FAT32 and exFAT answer.
fn cannot(refused: &io::Error) -> bool {
    let numbers = [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOSYS].map(Errno::raw_os_error);
    refused.kind() == ErrorKind::Unsupported
        || refused.raw_os_error().is_some_and(|number| numbers.contains(&number))
}

/// The folder that holds a name. A name that stands alone is in the folder where evid runs.
pub(super) fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        Some(_) | None => Path::new("."),
    }
}

/// Opens a file for reading. It follows no link that stands at the name, and it does not
/// wait if a pipe has come to stand there: whoever opens looks afterwards at what was opened.
pub(super) fn open_no_link(path: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    Ok(File::from(rustix::fs::open(path, flags, Mode::empty())?))
}

/// Says until this run ends that it is at work in a folder: what it wrote and has not named yet
/// was not cut short. A disk that knows no locks goes without.
pub fn begin_work(folder: &Path) {
    if let Ok(file) = open_no_link(folder)
        && file.lock_shared().is_ok()
    {
        mem::forget(file);
    }
}

/// Whether a run is at work there. Two that ask this at once are in each other's way for a
/// moment: so it is asked more than once.
pub fn is_at_work(folder: &Path) -> bool {
    let is_held = || {
        let held = open_no_link(folder).map(|file| file.try_lock());
        matches!(held, Ok(Err(TryLockError::WouldBlock)))
    };
    let again = |number: u64| {
        thread::sleep(Duration::from_millis(number));
        is_held()
    };
    (0..5).all(again)
}

/// Does something while no other run does the like in this folder. It waits its turn, but not for
/// ever: one that was stopped in the middle of it would hold up all others.
pub fn in_turn<T>(folder: &Path, work: impl FnOnce() -> T) -> T {
    let folder = open_no_link(folder);
    if let Ok(folder) = &folder {
        drop(lock_soon(folder, 1000));
    }
    work()
}

/// Dates the file into which an output went, if it has so many bytes and no more: those that
/// were written there now. No file of a store is ever dated.
pub(crate) fn date_output(out: &impl AsFd, size: u64, time: SystemTime) -> io::Result<()> {
    let file = File::from(out.as_fd().try_clone_to_owned()?);
    let seen = file.metadata()?;
    if seen.is_file() && seen.len() == size { file.set_modified(time) } else { Ok(()) }
}

/// SF_DATALESS, as the headers of macOS call it: the bytes of the file are not on this
/// computer. Real placeholders showed the flags 0x40000060 and no blocks.
#[cfg(target_os = "macos")]
const DATALESS: u32 = 0x4000_0000;

/// Whether only a placeholder is on this computer: a file-syncing service keeps the bytes
/// elsewhere, and to read would fetch them.
#[cfg(target_os = "macos")]
pub(crate) fn is_placeholder(seen: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    seen.st_flags() & DATALESS != 0
}

/// No other system has such a mark that evid knows of.
#[cfg(not(target_os = "macos"))]
pub(crate) fn is_placeholder(_: &fs::Metadata) -> bool {
    false
}

/// Whether an error says that the bytes are with a file-syncing service which did not hand
/// them over: macOS answers such a read with EDEADLK.
pub(super) fn is_kept_elsewhere(error: &io::Error) -> bool {
    cfg!(target_os = "macos") && error.kind() == ErrorKind::Deadlock
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{FileTypeExt, symlink};
    use std::process::Command;
    use std::sync::{Barrier, mpsc};
    use std::thread;
    use std::time::Duration;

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

    /// A way to give a name: the one of the system, or the one for a disk that has none.
    type Move = fn(&Path, &Path) -> io::Result<Option<Doubt>>;

    fn in_one_step(from: &Path, to: &Path) -> io::Result<Option<Doubt>> {
        Real.move_new(from, to)
    }

    const MOVES: [(Move, Option<Doubt>); 2] =
        [(in_one_step, None), (in_two_steps, Some(Doubt::NotInOneStep))];

    /// A folder with one of everything that can stand at a name, and a file to move.
    fn furnished(name: &str) -> (Scratch, PathBuf) {
        let scratch = Scratch::new(name);
        let at = |name: &str| scratch.path().join(name);
        fs::write(at("file"), b"a file").unwrap();
        fs::create_dir(at("empty")).unwrap();
        fs::create_dir(at("full")).unwrap();
        fs::write(at("full/inside"), b"inside").unwrap();
        symlink(at("nowhere"), at("dangling")).unwrap();
        symlink(at("file"), at("link")).unwrap();
        let coming = at("coming");
        fs::write(&coming, b"coming").unwrap();
        (scratch, coming)
    }

    /// Everything in a folder and below it, with what each thing is and holds.
    fn all_in(folder: &Path) -> Vec<(PathBuf, String)> {
        let mut all = Vec::new();
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let seen = fs::symlink_metadata(&path).unwrap();
            if seen.is_dir() {
                all.push((path.clone(), "a folder".to_owned()));
                all.extend(all_in(&path));
            } else if seen.is_symlink() {
                all.push((path.clone(), format!("a link to {:?}", fs::read_link(&path).unwrap())));
            } else {
                all.push((path.clone(), format!("{:?}", fs::read(&path).unwrap())));
            }
        }
        all.sort();
        all
    }

    #[test]
    fn a_name_that_is_taken_by_anything_at_all_is_not_given_again() {
        for (move_new, _) in MOVES {
            let (scratch, coming) = furnished("disk-taken");
            let before = all_in(scratch.path());
            for taken in ["file", "empty", "full", "dangling", "link"] {
                let refused = move_new(&coming, &scratch.path().join(taken)).unwrap_err();
                assert_eq!(refused.kind(), ErrorKind::AlreadyExists, "{taken}");
                assert_eq!(all_in(scratch.path()), before, "{taken}");
            }
        }
    }

    #[test]
    fn a_name_given_to_what_has_it_already_changes_nothing() {
        // The upper layer never asks for this: a temporary name is no final name. APFS says
        // done to the very same name and taken to a second name of the same file (measured).
        for (move_new, _) in MOVES {
            let (scratch, coming) = furnished("disk-same");
            let twin = scratch.path().join("twin");
            fs::hard_link(&coming, &twin).unwrap();
            let before = all_in(scratch.path());
            for same in [&coming, &twin] {
                let answer = move_new(&coming, same);
                assert!(
                    answer.is_ok() || answer.is_err_and(|e| e.kind() == ErrorKind::AlreadyExists)
                );
                assert_eq!(all_in(scratch.path()), before);
            }
        }
    }

    #[test]
    fn a_free_name_is_given_and_the_way_it_was_given_is_said() {
        for (move_new, doubt) in MOVES {
            let (scratch, coming) = furnished("disk-free");
            let free = scratch.path().join("free");
            assert_eq!(move_new(&coming, &free).unwrap(), doubt);
            assert_eq!(fs::read(&free).unwrap(), b"coming");
            assert!(!coming.exists());
            let missing = move_new(&coming, &scratch.path().join("other")).unwrap_err();
            assert_eq!(missing.kind(), ErrorKind::NotFound);
        }
    }

    #[test]
    fn of_many_that_give_one_name_at_once_one_does_and_the_others_find_it_taken() {
        for (move_new, _) in MOVES {
            let scratch = Scratch::new("disk-race");
            let at = scratch.path().join("final");
            let start = Barrier::new(16);
            let won = thread::scope(|scope| {
                let racers: Vec<_> = (0..16u8)
                    .map(|racer| {
                        let (start, at) = (&start, &at);
                        let own = scratch.path().join(format!("own-{racer}"));
                        fs::write(&own, [racer; 4096]).unwrap();
                        scope.spawn(move || {
                            start.wait();
                            match move_new(&own, at) {
                                Ok(_) => Some(racer),
                                Err(taken) if taken.kind() == ErrorKind::AlreadyExists => None,
                                Err(other) => panic!("{other}"),
                            }
                        })
                    })
                    .collect();
                let won = racers.into_iter().filter_map(|racer| racer.join().unwrap());
                won.collect::<Vec<u8>>()
            });
            let [winner] = won.as_slice() else { panic!("{won:?} all think they gave the name") };
            assert_eq!(fs::read(&at).unwrap(), [*winner; 4096]);
            // The files of the others are where they were, whole.
            assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 16);
        }
    }

    #[test]
    fn a_new_file_takes_no_name_that_is_there_and_goes_through_no_link() {
        let (scratch, _) = furnished("disk-new");
        let before = all_in(scratch.path());
        for taken in ["file", "empty", "dangling", "link"] {
            let Err(refused) = Real.new_file(&scratch.path().join(taken)) else {
                panic!("{taken} was opened")
            };
            assert_eq!(refused.kind(), ErrorKind::AlreadyExists, "{taken}");
        }
        assert_eq!(all_in(scratch.path()), before);
    }

    #[test]
    fn a_new_file_is_read_only_from_the_start_and_still_takes_what_its_maker_writes() {
        let scratch = Scratch::new("disk-read-only");
        let path = scratch.path().join("new");
        let (mut file, doubt) = Real.new_file(&path).unwrap();
        assert_eq!(doubt, None);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o222, 0);
        file.write_all(b"written").unwrap();
        Real.hand_over(&file).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"written");
    }

    #[test]
    fn a_folder_or_a_link_that_leads_to_one_is_a_folder() {
        let (scratch, _) = furnished("disk-is-folder");
        symlink(scratch.path().join("empty"), scratch.path().join("to-folder")).unwrap();
        let is_folder = |name: &str| Real.is_folder(&scratch.path().join(name));
        assert!(is_folder("empty").unwrap());
        assert!(is_folder("to-folder").unwrap());
        assert!(!is_folder("file").unwrap());
        assert!(!is_folder("link").unwrap());
        for name in ["never-was", "dangling"] {
            assert_eq!(is_folder(name).unwrap_err().kind(), ErrorKind::NotFound, "{name}");
        }
    }

    #[test]
    fn a_file_that_grows_is_made_if_need_be_and_gives_its_last_byte() {
        let scratch = Scratch::new("disk-end");
        let path = scratch.path().join("notes");
        let (mut file, last) = Real.end_of(&path).unwrap();
        assert_eq!(last, None);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        file.write_all(b"one").unwrap();
        let (mut again, last) = Real.end_of(&path).unwrap();
        assert_eq!(last, Some(b'e'));
        // Both write at the end, whoever wrote last.
        again.write_all(b" two").unwrap();
        file.write_all(b" three").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one two three");
    }

    #[test]
    fn a_file_that_grows_is_reached_through_no_link() {
        let (scratch, _) = furnished("disk-end-link");
        let before = all_in(scratch.path());
        for link in ["link", "dangling"] {
            let refused = Real.end_of(&scratch.path().join(link)).unwrap_err();
            assert_eq!(refused.raw_os_error(), Some(Errno::LOOP.raw_os_error()), "{link}");
        }
        assert_eq!(all_in(scratch.path()), before);
    }

    #[test]
    fn no_link_is_followed_to_be_read() {
        let scratch = Scratch::new("disk-no-link");
        let at = |name: &str| scratch.path().join(name);
        fs::write(at("file"), b"a file").unwrap();
        symlink(at("file"), at("link")).unwrap();
        symlink(at("nowhere"), at("dangling")).unwrap();
        assert!(open_no_link(&at("file")).is_ok());
        for link in ["link", "dangling"] {
            let refused = open_no_link(&at(link)).unwrap_err();
            let too_many_links = Errno::LOOP.raw_os_error();
            assert_eq!(refused.raw_os_error(), Some(too_many_links), "{link}");
        }
    }

    #[test]
    fn folders_are_flushed_only_if_they_are_there() {
        let scratch = Scratch::new("disk-flush");
        Real.settle(&[scratch.path().to_owned()].into()).unwrap();
        let both = [scratch.path().to_owned(), scratch.path().join("never-was")].into();
        assert_eq!(Real.settle(&both).unwrap_err().kind(), ErrorKind::NotFound);
    }

    #[test]
    fn a_pipe_at_the_name_is_opened_without_waiting_for_somebody_to_write_into_it() {
        let scratch = Scratch::new("disk-pipe");
        let pipe = scratch.path().join("pipe");
        assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        // In a thread of its own: if the open waits, it waits for ever, and the test says so.
        let (say, hear) = mpsc::channel();
        thread::spawn(move || say.send(open_no_link(&pipe)).unwrap());
        let opened = hear.recv_timeout(Duration::from_secs(10)).expect("the open waits");
        assert!(opened.unwrap().metadata().unwrap().file_type().is_fifo());
    }

    #[test]
    fn what_a_disk_cannot_do_is_known_by_its_number_where_std_has_no_kind_for_it() {
        for number in [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::NOSYS] {
            assert!(cannot(&io::Error::from(number)), "{number:?}");
        }
        assert!(cannot(&ErrorKind::Unsupported.into()));
        for other in [Errno::EXIST, Errno::NOENT, Errno::ACCESS, Errno::NOSPC, Errno::IO] {
            assert!(!cannot(&io::Error::from(other)), "{other:?}");
        }
    }

    #[test]
    fn a_name_that_stands_alone_is_in_the_folder_where_evid_runs() {
        assert_eq!(folder_of(Path::new("name")), Path::new("."));
        assert_eq!(folder_of(Path::new("folder/name")), Path::new("folder"));
        assert_eq!(folder_of(Path::new("/name")), Path::new("/"));
    }
}
