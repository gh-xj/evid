//! Puts files in place: whole or not at all, and never over something that is there; and adds
//! lines at the end of files that only grow. Whatever is stored, one file or ten thousand,
//! goes the same way: every file is staged under a temporary name, one flush makes the bytes
//! of all of them safe, each gets its name, one flush makes the names safe.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};

use super::disk::{self, Disk, Doubt, Real, folder_of};
use super::hash::{Hash, Spilled, hash_stream, pour};
use super::read::{NotRead, open_plain};
use super::{Failed, names};

/// Bytes that are whole under a temporary name, and under no final name yet. `place_all`
/// gives them one; `discard` takes them away again. A `Staged` that is dropped leaves its
/// file where it is, for a check to find: nothing goes behind anybody's back.
#[derive(Debug)]
#[must_use = "staged bytes have no name yet: place them, discard them, or drop them by name"]
pub struct Staged {
    temporary: PathBuf,
    hash: Hash,
    size: u64,
    doubt: Option<Doubt>,
}

/// What became of one file that was to get its name.
#[derive(Debug)]
pub enum Placed {
    /// The name is new, and it is on the disk for good. With it comes what the disk could
    /// not promise: nothing on APFS and HFS+, both doubts on FAT32 and exFAT (measured).
    New(Vec<Doubt>),
    /// The name was taken. What stands there is as it was, and the staged thing comes back.
    Taken(Staged),
    /// Nothing was changed. The bytes are under their temporary name still, and come back.
    Not(Staged, Failed),
    /// The bytes stand under their name, but nobody can say that this outlasts a power cut.
    Unconfirmed(Failed),
}

/// Why nothing was staged. Whatever the reason, no final name was touched.
#[derive(Debug)]
pub enum NotStaged {
    /// The source could not be read to its end. What had come until then is kept, and lies
    /// at this path if the disk took it.
    Source { cause: io::Error, kept: Option<PathBuf> },
    /// The disk did not take the bytes. Half a file may be left, if this says so.
    Disk { failed: Failed, left: Option<Failed> },
}

impl fmt::Display for NotStaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotStaged::Source { cause, kept } => {
                write!(f, "it could not be read to its end: {cause}")?;
                kept.iter().try_for_each(|kept| write!(f, "; what had come lies in {kept:?}"))
            }
            NotStaged::Disk { failed, left } => {
                write!(f, "{failed}")?;
                left.iter().try_for_each(|left| write!(f, "; and half a file is left: {left}"))
            }
        }
    }
}

impl std::error::Error for NotStaged {}

/// Writes all that a source gives to a new temporary file in the folder and hands it to the
/// disk. The folder has to be on the disk of the final name, or see `Staged::again_in`.
pub fn stage(folder: &Path, source: &mut dyn Read) -> Result<Staged, NotStaged> {
    stage_on(&Real, folder, source)
}

/// The same for what can be made again: if its source breaks off, nothing is left of it.
pub fn stage_made(folder: &Path, source: &mut dyn Read) -> Result<Staged, NotStaged> {
    stage(folder, source).map_err(|not| match not {
        NotStaged::Source { cause, kept } => {
            let kept = kept.filter(|half| Real.remove(half).is_err());
            NotStaged::Source { cause, kept }
        }
        disk @ NotStaged::Disk { .. } => disk,
    })
}

fn stage_on<D: Disk>(disk: &D, folder: &Path, source: &mut dyn Read) -> Result<Staged, NotStaged> {
    half_on(disk, folder, source).map_err(|(not, half)| without(disk, half, not))
}

/// Removes half a file, which is of use to nobody, and on a full disk in the way; and says
/// so, if it is left.
fn without<D: Disk>(disk: &D, half: Option<PathBuf>, not: NotStaged) -> NotStaged {
    let doing = "removing the temporary file";
    let removed = |half: PathBuf| {
        disk.remove(&half).map_err(|cause| Failed { doing, path: half, cause }).err()
    };
    match not {
        NotStaged::Disk { failed, .. } => NotStaged::Disk { failed, left: half.and_then(removed) },
        source @ NotStaged::Source { .. } => source,
    }
}

/// The same, but what the disk took of a file before it failed stays, and its path comes back.
fn half_on<D: Disk>(
    disk: &D,
    folder: &Path,
    source: &mut dyn Read,
) -> Result<Staged, (NotStaged, Option<PathBuf>)> {
    let (temporary, (mut file, doubt)) = temporary_in(folder, |name| disk.new_file(name))
        .map_err(|failed| (NotStaged::Disk { failed, left: None }, None))?;
    let failed = |doing, cause| Failed { doing, path: temporary.clone(), cause };
    let poured = pour(source, &mut |piece| file.write_all(piece));
    let handed = disk.hand_over(&file).map_err(|cause| failed("flushing", cause));
    let refused = match (poured, handed) {
        (Ok((hash, size)), Ok(())) => return Ok(Staged { temporary, hash, size, doubt }),
        (Err(Spilled::Source(cause)), handed) => {
            // These bytes may exist nowhere else: they stay, and the answer says where.
            let kept = handed.ok().map(|()| temporary);
            return Err((NotStaged::Source { cause, kept }, None));
        }
        (Err(Spilled::Sink(cause)), _) => failed("writing", cause),
        (Ok(_), Err(unflushed)) => unflushed,
    };
    Err((NotStaged::Disk { failed: refused, left: None }, Some(temporary)))
}

/// A source that can be read only once, and what it gave last.
struct Once<'s> {
    source: &'s mut dyn Read,
    last: Vec<u8>,
    given: u64,
}

impl Read for Once<'_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let read = self.source.read(room)?;
        if let Some(piece) = room.get(..read).filter(|piece| !piece.is_empty()) {
            (self.last, self.given) = (piece.to_vec(), self.given + read as u64);
        }
        Ok(read)
    }
}

/// Stages what exists only once. If the disk of the folder fails on the way, what had come
/// and what still comes is staged in another one, and with it comes why. If that fails too,
/// the first half stays where it is.
pub fn stage_once(
    folder: &Path,
    other: &dyn Fn() -> Option<PathBuf>,
    source: &mut dyn Read,
) -> Result<(Staged, Option<NotStaged>), String> {
    let mut once = Once { source, last: Vec::new(), given: 0 };
    let (not, half) = match half_on(&Real, folder, &mut once) {
        Ok(staged) => return Ok((staged, None)),
        Err((not @ NotStaged::Disk { .. }, half)) => (not, half),
        Err((not, _)) => return Err(not.to_string()),
    };
    let lies = half.iter().map(|half| format!("; the first part of it lies in {half:?}"));
    let lies: String = lies.collect();
    let Some(other) = other() else { return Err(format!("{not}{lies}")) };
    let Once { source, last, given } = once;
    let first: Box<dyn Read> = match half.as_ref().map(|half| disk::open_no_link(half)) {
        Some(Ok(first)) => Box::new(first),
        Some(Err(_)) | None => Box::new(io::empty()),
    };
    let mut counted = Once { source, last: Vec::new(), given: 0 };
    let before = given - last.len() as u64;
    let mut all = first.take(before).chain(last.as_slice()).chain(&mut counted);
    let staged = stage(&other, &mut all).map_err(|also| format!("{not}{lies}; and {also}"))?;
    if staged.size() != given + counted.given {
        let rest = staged.path().to_owned();
        return Err(format!("{not}{lies}, and cannot be read; the rest lies in {rest:?}"));
    }
    Ok((staged, Some(without(&Real, half, not))))
}

/// Takes what a storing left that was cut short, by the path of its temporary file, for
/// staged. It is on its disk by the next flush that `place_all` makes. Only a temporary file
/// is taken: what is staged can be removed.
pub fn adopt(path: &Path) -> io::Result<Staged> {
    if !path.file_name().is_some_and(names::is_temporary) {
        return Err(io::Error::new(ErrorKind::InvalidInput, "this is no temporary file of evid"));
    }
    let mut file = disk::open_no_link(path)?;
    let (hash, size) = hash_stream(&mut file)?;
    Real.hand_over(&file)?;
    Ok(Staged { temporary: path.to_owned(), hash, size, doubt: disk::is_writable(&file) })
}

impl Staged {
    /// The SHA-256 of the bytes, worked out from the very bytes that were written.
    pub fn hash(&self) -> Hash {
        self.hash
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Where the bytes are now, to be read before they have a name.
    pub fn path(&self) -> &Path {
        &self.temporary
    }

    /// The same bytes staged once more, in a folder on another disk: a name is given by a
    /// move, and nothing moves from one disk to another in one step. The first copy stays
    /// until somebody discards it.
    pub fn again_in(&self, folder: &Path) -> Result<Staged, NotStaged> {
        let unread = |cause| NotStaged::Source { cause, kept: Some(self.temporary.clone()) };
        let mut file = disk::open_no_link(&self.temporary).map_err(unread)?;
        file.rewind().map_err(unread)?;
        let again = stage(folder, &mut file)?;
        if again.hash != self.hash {
            return Err(unread(io::Error::other("the bytes changed on the way")));
        }
        Ok(again)
    }

    /// Opens it to be read, whatever becomes of its name.
    pub fn open(&self) -> Result<File, NotRead> {
        open_plain(&self.temporary)
    }

    /// Removes the temporary file: for bytes that stand under a name already. Nothing but a
    /// temporary file can be removed through evid.
    pub fn discard(self) -> Result<(), Failed> {
        let failed = |cause| Failed {
            doing: "removing the temporary file",
            path: self.temporary.clone(),
            cause,
        };
        Real.remove(&self.temporary).map_err(failed)
    }
}

/// Removes a staged file that will get no name, and says why it does not; and, if it could
/// not be removed, that it is left.
pub fn discarded(staged: Staged, why: impl fmt::Display) -> String {
    match staged.discard() {
        Ok(()) => why.to_string(),
        Err(left) => format!("{why}; and it is left behind: {left}"),
    }
}

/// Gives each of the staged files its name, by a step that cannot replace what is there, and
/// returns when all names are safe. The folders that hold the names, up to `root`, are made
/// safe with them: they may have been made a moment ago. The answers come in their order.
pub fn place_all(root: &Path, staged: Vec<(Staged, PathBuf)>) -> Vec<Placed> {
    place_on(&Real, root, staged)
}

fn place_on<D: Disk>(disk: &D, root: &Path, staged: Vec<(Staged, PathBuf)>) -> Vec<Placed> {
    let from = staged.iter().map(|(staged, _)| folder_of(&staged.temporary).to_owned()).collect();
    if let Err(failed) = settle(disk, &from) {
        let not = |(staged, _)| Placed::Not(staged, failed.again());
        return staged.into_iter().map(not).collect();
    }
    let named = staged.into_iter().map(|(one, at)| (name(disk, one, &at), at));
    let named: Vec<(Placed, PathBuf)> = named.collect();
    // New or taken, nobody may count on a name before the folder has it on the disk: whoever
    // was there first may have been killed before it came that far.
    let there = named.iter().filter(|(placed, _)| !matches!(placed, Placed::Not(..)));
    let settled = settle(disk, &with_folders_above(root, there.map(|(_, at)| at)));
    let sure = |(placed, _)| match (placed, &settled) {
        (placed @ Placed::Not(..), _) | (placed, Ok(())) => placed,
        (Placed::Taken(staged), Err(failed)) => Placed::Not(staged, failed.again()),
        (_, Err(failed)) => Placed::Unconfirmed(failed.again()),
    };
    named.into_iter().map(sure).collect()
}

fn name<D: Disk>(disk: &D, staged: Staged, at: &Path) -> Placed {
    let failed = |cause| Failed { doing: "giving the name", path: at.to_owned(), cause };
    match may_stay(at).and_then(|()| disk.move_new(&staged.temporary, at)) {
        Ok(another) => Placed::New(staged.doubt.into_iter().chain(another).collect()),
        Err(taken) if taken.kind() == ErrorKind::AlreadyExists => Placed::Taken(staged),
        Err(cause) => Placed::Not(staged, failed(cause)),
    }
}

/// Adds lines at the end of files that only grow, each made if it is not there, and returns
/// when they are safe. The lines of one file land together, whoever else writes to it. What
/// a power cut left of a line before stays behind a line end of its own. Where it fails it says
/// how many of the files, from the first, have their lines all the same.
pub fn append_all(root: &Path, lines: &[(PathBuf, String)]) -> Result<(), (usize, Failed)> {
    append_on(&Real, root, lines)
}

fn append_on<D: Disk>(
    disk: &D,
    root: &Path,
    lines: &[(PathBuf, String)],
) -> Result<(), (usize, Failed)> {
    for (number, (path, lines)) in lines.iter().enumerate() {
        let failed = |doing| move |cause| (number, Failed { doing, path: path.clone(), cause });
        let opened = may_stay(path).and_then(|()| disk.end_of(path));
        let (mut file, last) = opened.map_err(failed("opening"))?;
        let torn = last.is_some_and(|last| last != b'\n');
        let whole = if torn { format!("\n{lines}") } else { lines.clone() };
        // One write, never two: between two, another writer could come.
        let written = file.write(whole.as_bytes()).map_err(failed("writing"))?;
        if written != whole.len() {
            return Err(failed("writing")(ErrorKind::StorageFull.into()));
        }
        disk.hand_over(&file).map_err(failed("flushing"))?;
    }
    // Without that a power cut may take the files away again.
    settle(disk, &with_folders_above(root, lines.iter().map(|(path, _)| path)))
        .map_err(|why| (0, why))
}

/// Makes a folder with those above it that are missing, but none above `root`: a whole path
/// would grow in the wrong place on the day when a disk is away. It says whether it made
/// one. The names are safe when something was placed in it, or added.
pub fn make_folder(root: &Path, path: &Path) -> Result<bool, Failed> {
    make_folder_on(&Real, root, path)
}

fn make_folder_on<D: Disk>(disk: &D, root: &Path, path: &Path) -> Result<bool, Failed> {
    let failed = |cause| Failed { doing: "making the folder", path: path.to_owned(), cause };
    if disk.is_folder(path).is_ok_and(|is_folder| is_folder) {
        return Ok(false);
    }
    if path != root && path.starts_with(root) {
        make_folder_on(disk, root, folder_of(path))?;
    }
    match may_stay(path).and_then(|()| disk.new_folder(path)) {
        Ok(()) => Ok(true),
        // Another writer was quicker.
        Err(_) if disk.is_folder(path).is_ok_and(|is_folder| is_folder) => Ok(false),
        Err(cause) => Err(failed(cause)),
    }
}

/// The folders in which the names of these files stand, and those above them, up to `root`.
fn with_folders_above<'p>(
    root: &Path,
    files: impl Iterator<Item = &'p PathBuf>,
) -> BTreeSet<PathBuf> {
    let above = |file: &'p PathBuf| {
        let up = folder_of(file).ancestors();
        up.take_while(|folder| folder.starts_with(root)).map(Path::to_owned)
    };
    files.flat_map(above).collect()
}

fn settle<D: Disk>(disk: &D, folders: &BTreeSet<PathBuf>) -> Result<(), Failed> {
    let some = || folders.first().cloned().unwrap_or_default();
    let failed = |cause| Failed { doing: "flushing the folders at", path: some(), cause };
    disk.settle(folders).map_err(failed)
}

/// Makes something new under a temporary name in a folder. A name that happens to be taken
/// is drawn again.
fn temporary_in<T>(
    folder: &Path,
    mut make: impl FnMut(&Path) -> io::Result<T>,
) -> Result<(PathBuf, T), Failed> {
    let mut draws = 0;
    loop {
        let temporary = folder.join(names::temporary());
        match make(&temporary) {
            Ok(made) => return Ok((temporary, made)),
            Err(taken) if taken.kind() == ErrorKind::AlreadyExists && draws < 8 => draws += 1,
            Err(cause) => {
                return Err(Failed {
                    doing: "making something under the temporary name",
                    path: temporary,
                    cause,
                });
            }
        }
    }
}

/// Whether something that stays may have the name at the end of this path: not if there is
/// none, and not if it is reserved.
fn may_stay(path: &Path) -> io::Result<()> {
    let why = "this is no name for something that stays: it is empty, a temporary name, or \
               begins with `._` as the companions do that macOS keeps beside files";
    let is_reserved = path.file_name().is_none_or(names::is_reserved);
    if is_reserved { Err(io::Error::new(ErrorKind::InvalidInput, why)) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, OsString};
    use std::path::Component;
    use std::rc::Rc;

    use super::super::is_temporary;
    use super::*;

    // A disk in memory: any one call fails, any one flush only says that it flushed, and the
    // power goes at any moment, whereupon of all that was not flushed any part may be lost.

    type Names = BTreeMap<OsString, usize>;
    type World = BTreeMap<PathBuf, Option<Vec<u8>>>;

    #[derive(Clone)]
    enum Thing {
        /// `handed` was given to the disk, `safe` outlasts a cut whatever happens.
        File {
            now: Vec<u8>,
            handed: Vec<u8>,
            safe: Vec<u8>,
        },
        Folder {
            now: Names,
            safe: Names,
            since: Vec<(OsString, Option<usize>)>,
        },
    }

    #[derive(Clone, Copy, Default)]
    struct Fault {
        fails_at: Option<usize>,
        dead_from: Option<usize>,
        lies_at: Option<usize>,
    }

    #[derive(Clone, Default)]
    struct State {
        things: Vec<Thing>,
        calls: usize,
        flushes: Vec<usize>,
        fault: Fault,
    }

    #[derive(Clone, Default)]
    struct Sim(Rc<RefCell<State>>);
    struct SimFile(Sim, usize);

    impl State {
        fn asked(&mut self) -> io::Result<usize> {
            let call = self.calls;
            self.calls += 1;
            if self.fault.dead_from.is_some_and(|dead| call >= dead) {
                return Err(io::Error::other("the power is off"));
            }
            if self.fault.fails_at == Some(call) {
                return Err(io::Error::other("the disk failed"));
            }
            Ok(call)
        }

        fn asked_to_flush(&mut self) -> io::Result<bool> {
            let call = self.asked()?;
            self.flushes.push(call);
            Ok(self.fault.lies_at != Some(call))
        }

        fn find(&self, path: &Path) -> Option<usize> {
            let mut at = 0;
            for part in path.components() {
                if let Component::Normal(name) = part {
                    let Thing::Folder { now, .. } = &self.things[at] else { return None };
                    at = *now.get(name)?;
                }
            }
            Some(at)
        }

        fn change(&mut self, path: &Path, thing: Option<usize>) -> io::Result<()> {
            let folder = path.parent().and_then(|folder| self.find(folder));
            let folder = folder.ok_or(ErrorKind::NotFound)?;
            let name = path.file_name().map(OsStr::to_owned).ok_or(ErrorKind::NotFound)?;
            let Thing::Folder { now, since, .. } = &mut self.things[folder] else { panic!() };
            match thing {
                Some(number) => now.insert(name.clone(), number),
                None => now.remove(&name),
            };
            since.push((name, thing));
            Ok(())
        }

        fn add(&mut self, path: &Path, thing: Thing) -> io::Result<usize> {
            if self.find(path).is_some() {
                return Err(ErrorKind::AlreadyExists.into());
            }
            self.things.push(thing);
            let number = self.things.len() - 1;
            self.change(path, Some(number))?;
            Ok(number)
        }

        fn walk(&self, at: usize, path: &Path, kept: &BTreeMap<usize, usize>, world: &mut World) {
            match &self.things[at] {
                Thing::File { now, safe, .. } => {
                    let part = match kept.get(&at).copied().unwrap_or(0) {
                        0 => safe.clone(),
                        1 => now[..safe.len() + (now.len() - safe.len()) / 2].to_vec(),
                        _ => now.clone(),
                    };
                    world.insert(path.to_owned(), Some(part));
                }
                Thing::Folder { safe, since, .. } => {
                    world.insert(path.to_owned(), None);
                    let mut names = safe.clone();
                    for (name, thing) in since.iter().take(kept.get(&at).copied().unwrap_or(0)) {
                        match thing {
                            Some(number) => names.insert(name.clone(), *number),
                            None => names.remove(name),
                        };
                    }
                    for (name, below) in names {
                        self.walk(below, &path.join(name), kept, world);
                    }
                }
            }
        }
    }

    impl Sim {
        /// A disk with a store on it, `/s`, that is safe.
        fn new() -> Sim {
            let disk = Sim::default();
            let folder = Thing::Folder { now: Names::new(), safe: Names::new(), since: Vec::new() };
            disk.0.borrow_mut().things.push(folder);
            disk.new_folder(Path::new("/s")).unwrap();
            disk.settle(&[PathBuf::from("/"), PathBuf::from("/s")].into()).unwrap();
            disk.arm(Fault::default());
            disk
        }

        fn arm(&self, fault: Fault) {
            let mut state = self.0.borrow_mut();
            (state.calls, state.fault) = (0, fault);
            state.flushes.clear();
        }

        /// Every state in which a power cut at this moment can leave the disk: of the changes
        /// to each folder any first part, of what was written to each file none, half or all.
        fn after_a_power_cut(&self) -> Vec<World> {
            let state = self.0.borrow();
            let open = state.things.iter().enumerate().map(|(number, thing)| match thing {
                Thing::Folder { since, .. } => (number, since.len()),
                Thing::File { now, safe, .. } => (number, if now == safe { 0 } else { 2 }),
            });
            let open: Vec<(usize, usize)> = open.filter(|(_, turns)| *turns > 0).collect();
            let mut kept: BTreeMap<usize, usize> = open.iter().map(|(at, _)| (*at, 0)).collect();
            let mut worlds = Vec::new();
            loop {
                let mut world = World::new();
                state.walk(0, Path::new("/"), &kept, &mut world);
                worlds.push(world);
                let turned = open.iter().any(|(at, turns)| {
                    let wheel = kept.get_mut(at).unwrap();
                    *wheel = if *wheel < *turns { *wheel + 1 } else { 0 };
                    *wheel != 0
                });
                if !turned {
                    return worlds;
                }
            }
        }
    }

    impl Disk for Sim {
        type File = SimFile;

        fn new_file(&self, path: &Path) -> io::Result<(SimFile, Option<Doubt>)> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let file = Thing::File { now: Vec::new(), handed: Vec::new(), safe: Vec::new() };
            Ok((SimFile(self.clone(), state.add(path, file)?), None))
        }

        fn end_of(&self, path: &Path) -> io::Result<(SimFile, Option<u8>)> {
            let there = self.0.borrow().find(path);
            let Some(number) = there else {
                return self.new_file(path).map(|(new, _)| (new, None));
            };
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let Thing::File { now, .. } = &state.things[number] else { panic!("no file") };
            Ok((SimFile(self.clone(), number), now.last().copied()))
        }

        fn hand_over(&self, file: &SimFile) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            if state.asked_to_flush()?
                && let Thing::File { now, handed, .. } = &mut state.things[file.1]
            {
                *handed = now.clone();
            }
            Ok(())
        }

        fn settle(&self, folders: &BTreeSet<PathBuf>) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            if !state.asked_to_flush()? {
                return Ok(());
            }
            for folder in folders {
                let number = state.find(folder).ok_or(ErrorKind::NotFound)?;
                let Thing::Folder { now, safe, since } = &mut state.things[number] else {
                    panic!("{folder:?} is no folder")
                };
                *safe = now.clone();
                since.clear();
            }
            for thing in &mut state.things {
                if let Thing::File { handed, safe, .. } = thing {
                    *safe = handed.clone();
                }
            }
            Ok(())
        }

        fn new_folder(&self, path: &Path) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let folder = Thing::Folder { now: Names::new(), safe: Names::new(), since: Vec::new() };
            state.add(path, folder).map(drop)
        }

        fn is_folder(&self, path: &Path) -> io::Result<bool> {
            let state = self.0.borrow();
            let number = state.find(path).ok_or(ErrorKind::NotFound)?;
            Ok(matches!(state.things[number], Thing::Folder { .. }))
        }

        fn move_new(&self, from: &Path, to: &Path) -> io::Result<Option<Doubt>> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let number = state.find(from).ok_or(ErrorKind::NotFound)?;
            if state.find(to).is_some() {
                return Err(ErrorKind::AlreadyExists.into());
            }
            state.change(to, Some(number))?;
            state.change(from, None)?;
            Ok(None)
        }

        fn remove(&self, path: &Path) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            state.find(path).ok_or(ErrorKind::NotFound)?;
            state.change(path, None)
        }
    }

    impl Write for SimFile {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut state = self.0.0.borrow_mut();
            state.asked()?;
            let Thing::File { now, .. } = &mut state.things[self.1] else { panic!("no file") };
            now.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// What a storing was told: these files stand for good, this line is in both notes files.
    #[derive(Default)]
    struct Told {
        files: Vec<&'static str>,
        lines: Vec<&'static str>,
    }

    const FILES: [(&str, &[u8]); 3] =
        [("/s/T/a", b"what came"), ("/s/T/b", b"is what stays"), ("/s/T/sub/c", b"and more")];
    const LINE: &str = "a b c came";

    /// A whole hand-over as `add` does it: the places, all bytes, all names, then the notes,
    /// one line for all here, in two files.
    fn hand_over(disk: &Sim, files: &[(&'static str, &'static [u8])]) -> Told {
        let (root, mut told) = (Path::new("/s"), Told::default());
        for folder in ["/s/T/sub", "/s/.notes/T"] {
            if make_folder_on(disk, root, Path::new(folder)).is_err() {
                return told;
            }
        }
        let mut staged = Vec::new();
        for (name, bytes) in files {
            let at = PathBuf::from(name);
            let Ok(one) = stage_on(disk, at.parent().unwrap(), &mut &**bytes) else { return told };
            staged.push((one, at));
        }
        let placed = place_on(disk, root, staged);
        for ((name, _), placed) in files.iter().zip(&placed) {
            if let Placed::New(_) | Placed::Taken(_) = placed {
                told.files.push(name);
            }
        }
        if told.files.len() < files.len() {
            return told;
        }
        let notes = ["/s/T/notes", "/s/.notes/T/notes"].map(|at| (at.into(), format!("{LINE}\n")));
        if append_on(disk, root, &notes).is_ok() {
            told.lines.push(LINE);
        }
        told
    }

    /// What has to hold of every world: a final name has its whole bytes; a notes file has
    /// whole lines and at most one torn piece for each cut that there was;
    /// a whole line is there only with all files it speaks of; and what was told is there.
    fn holds(world: &World, told: &Told, before: Before) -> Result<(), String> {
        let one_more = if std::ptr::fn_addr_eq(before, a_killed_writer as Before) { 2 } else { 1 };
        for (path, bytes) in world {
            let temporary = path.file_name().is_some_and(is_temporary);
            let Some(bytes) = bytes else { continue };
            if temporary {
                continue;
            }
            if path.ends_with("notes") {
                let lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
                let is_whole = |line: &&&[u8]| **line == LINE.as_bytes() || **line == b"old";
                let torn = lines.iter().filter(|line| !line.is_empty() && !is_whole(line)).count();
                if torn > one_more {
                    return Err(format!("{path:?} has {torn} torn lines"));
                }
                let all = FILES.iter().all(|(name, _)| world.contains_key(Path::new(name)));
                if lines.contains(&LINE.as_bytes()) && !all {
                    return Err(format!("{path:?} speaks of what is not there"));
                }
            } else if !FILES.iter().any(|(name, whole)| Path::new(name) == path && *whole == bytes)
            {
                return Err(format!("{path:?} holds {bytes:?}"));
            }
        }
        for name in &told.files {
            if !world.contains_key(Path::new(name)) {
                return Err(format!("{name} was said to be there for good and is not"));
            }
        }
        for line in &told.lines {
            for notes in ["/s/T/notes", "/s/.notes/T/notes"] {
                let bytes = world.get(Path::new(notes)).cloned().flatten().unwrap_or_default();
                if !bytes.split(|b| *b == b'\n').any(|there| there == line.as_bytes()) {
                    return Err(format!("{notes} was said to have the line and has not"));
                }
            }
        }
        Ok(())
    }

    /// Before the hand-over: nothing; or a name that another writer was killed over, and a
    /// torn line in one of the notes files.
    fn nothing(_: &Sim) {}
    fn a_killed_writer(disk: &Sim) {
        let root = Path::new("/s");
        make_folder_on(disk, root, Path::new("/s/T")).unwrap();
        make_folder_on(disk, root, Path::new("/s/.notes/T")).unwrap();
        let staged = stage_on(disk, Path::new("/s/T"), &mut &b"what came"[..]).unwrap();
        disk.move_new(&staged.temporary, Path::new("/s/T/a")).unwrap();
        let (mut notes, _) = disk.end_of(Path::new("/s/T/notes")).unwrap();
        notes.write_all(b"old\na b c ca").unwrap();
        disk.hand_over(&notes).unwrap();
        disk.settle(&[PathBuf::from("/s"), PathBuf::from("/s/.notes")].into()).unwrap();
    }
    /// What lay on the disk before evid came.
    type Before = fn(&Sim);
    const BEFORE: [(&str, Before); 2] =
        [("an empty store", nothing), ("after a killed writer", a_killed_writer)];

    fn disk_for(before: Before, fault: Fault) -> Sim {
        let disk = Sim::new();
        before(&disk);
        disk.arm(fault);
        disk
    }

    fn cut_at_every_call(before: Before, lies_at: Option<usize>) -> Result<usize, String> {
        let undisturbed = disk_for(before, Fault::default());
        hand_over(&undisturbed, &FILES);
        let calls = undisturbed.0.borrow().calls;
        let mut worlds = 0;
        for cut in 0..=calls {
            let disk = disk_for(before, Fault { dead_from: Some(cut), lies_at, fails_at: None });
            let told = hand_over(&disk, &FILES);
            for world in disk.after_a_power_cut() {
                worlds += 1;
                holds(&world, &told, before)
                    .map_err(|b| format!("off at call {cut} of {calls}: {b}"))?;
            }
        }
        Ok(worlds)
    }

    #[test]
    fn whenever_the_power_goes_all_that_was_said_holds_and_nothing_is_half_there() {
        for (name, before) in BEFORE {
            let worlds = cut_at_every_call(before, None).unwrap_or_else(|b| panic!("{name}: {b}"));
            println!("{name}: {worlds} worlds after a cut, all hold");
            assert!(worlds > 1000, "{name}: {worlds}");
        }
    }

    #[test]
    fn without_any_one_flush_a_power_cut_shows_what_is_missing() {
        let undisturbed = disk_for(nothing, Fault::default());
        hand_over(&undisturbed, &FILES);
        let flushes = undisturbed.0.borrow().flushes.clone();
        // Each of the three files and of the two notes files is handed over, and there are
        // three flushes for all of them together.
        assert_eq!(flushes.len(), 3 + 1 + 1 + 2 + 1);
        for flush in flushes {
            assert!(cut_at_every_call(nothing, Some(flush)).is_err(), "nobody misses {flush}");
        }
    }

    #[test]
    fn when_any_one_call_fails_nothing_is_half_there_and_the_next_try_goes_through() {
        for (name, before) in BEFORE {
            let undisturbed = disk_for(before, Fault::default());
            hand_over(&undisturbed, &FILES);
            let calls = undisturbed.0.borrow().calls;
            for failing in 0..calls {
                let fails_at = Some(failing);
                let disk = disk_for(before, Fault { fails_at, dead_from: None, lies_at: None });
                let told = hand_over(&disk, &FILES);
                assert!(told.lines.is_empty(), "{name}: call {failing} failed unheard");
                disk.arm(Fault::default());
                let told = hand_over(&disk, &FILES);
                assert_eq!((told.files.len(), told.lines.len()), (3, 1), "{name}: {failing}");
                for world in disk.after_a_power_cut() {
                    holds(&world, &told, before)
                        .unwrap_or_else(|b| panic!("{name}, {failing}: {b}"));
                }
            }
        }
    }
}
