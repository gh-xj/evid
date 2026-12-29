//! Puts files and folders in place: whole or not at all, and never over something that is
//! there. A thing is made under a temporary name first (`stage`, `stage_folder`) and gets its
//! final name in a second step (`place`), which hands it back when the name is taken.

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use super::disk::{Disk, Doubt, Real, folder_of};
use super::hash::{Hash, Spilled, pour};
use super::{Doing, Failed, names};

/// Bytes that are whole and on the disk under a temporary name, and under no final name
/// yet. `place` gives them one; `discard` takes them away again. A `Staged` that is dropped
/// leaves its file where it is, for `leftovers` to find: nothing goes behind anybody's back.
#[derive(Debug)]
#[must_use = "staged bytes have no name yet: place them, discard them, or drop them by name"]
pub struct Staged {
    temporary: PathBuf,
    hash: Hash,
    size: u64,
    doubt: Option<Doubt>,
}

/// A new folder under a temporary name. It is filled like any folder, through `path`, and
/// then gets its final name together with all that is in it. One that is never placed stays
/// where it is, for `leftovers` to find.
#[derive(Debug)]
#[must_use = "a staged folder has no name yet: place it, or drop it by name"]
pub struct StagedFolder {
    temporary: PathBuf,
}

/// What `place` did.
#[derive(Debug)]
#[must_use = "the name may have been taken, and then the staged thing is in here"]
pub enum Placed<S> {
    /// The name is new, and it is on the disk for good. With it comes what the disk could
    /// not promise: nothing on APFS and HFS+, both doubts on FAT32 and exFAT (measured).
    New(Vec<Doubt>),
    /// The name was taken. What stands there is as it was, and the staged thing comes back.
    /// Whether the same bytes stand there, `open` says when it is asked for them by their
    /// hash: it opens them, or it answers with the hash of what is there instead.
    Taken(S),
}

/// Why `place` failed.
#[derive(Debug)]
pub enum NotPlaced<S> {
    /// Nothing was changed. The thing is under its temporary name still, and comes back.
    Still(S, Failed),
    /// The thing stands under its final name, whole, but the folder could not be flushed:
    /// after a power cut the name may be gone. To place the same bytes there once more
    /// finds the name taken, and flushes the folder again.
    Unconfirmed(Failed),
}

/// Why nothing was staged. Whatever the reason, no final name was touched.
#[derive(Debug)]
pub enum NotStaged {
    /// The source could not be read to its end.
    Source {
        cause: io::Error,
        /// The temporary file, if it could not be removed again and is still there.
        left: Option<Failed>,
    },
    /// The disk did not take the bytes.
    Disk {
        failed: Failed,
        /// The temporary file, if it could not be removed again and is still there.
        left: Option<Failed>,
    },
}

impl fmt::Display for NotStaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let left = match self {
            NotStaged::Source { cause, left } => {
                write!(f, "the source could not be read to its end: {cause}")?;
                left
            }
            NotStaged::Disk { failed, left } => {
                write!(f, "{failed}")?;
                left
            }
        };
        match left {
            Some(left) => write!(f, "; and half a file is left: {left}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for NotStaged {}

impl<S> fmt::Display for NotPlaced<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotPlaced::Still(_, failed) => write!(f, "{failed}; nothing was changed"),
            NotPlaced::Unconfirmed(failed) => {
                write!(f, "the name is given, but may not outlast a power cut: {failed}")
            }
        }
    }
}

impl<S: fmt::Debug> std::error::Error for NotPlaced<S> {}

/// Writes all that a source gives to a new temporary file in the folder, and returns when
/// the bytes are on the disk. The folder has to be on the disk of the final name: a thing
/// gets its name by a move, and nothing moves from one disk to another in one step.
pub fn stage(folder: &Path, source: &mut dyn Read) -> Result<Staged, NotStaged> {
    stage_on(&Real, folder, source)
}

fn stage_on<D: Disk>(disk: &D, folder: &Path, source: &mut dyn Read) -> Result<Staged, NotStaged> {
    let (temporary, (mut file, doubt)) = temporary_in(folder, |name| disk.new_file(name))
        .map_err(|failed| NotStaged::Disk { failed, left: None })?;
    let failed = |doing, cause| Failed { doing, path: temporary.clone(), cause };
    let poured = pour(source, &mut |piece| file.write_all(piece));
    let mut not_staged = match poured {
        Ok((hash, size)) => match disk.flush(&file) {
            Ok(()) => return Ok(Staged { temporary, hash, size, doubt }),
            Err(cause) => NotStaged::Disk { failed: failed(Doing::Flushing, cause), left: None },
        },
        Err(Spilled::Sink(cause)) => {
            NotStaged::Disk { failed: failed(Doing::Writing, cause), left: None }
        }
        Err(Spilled::Source(cause)) => NotStaged::Source { cause, left: None },
    };
    // Half a file is of use to nobody, and on a full disk it is in the way. This call made
    // it a moment ago and it never had another name: it can go.
    drop(file);
    if let Err(cause) = disk.remove(&temporary) {
        let (NotStaged::Source { left, .. } | NotStaged::Disk { left, .. }) = &mut not_staged;
        *left = Some(failed(Doing::Removing, cause));
    }
    Err(not_staged)
}

impl Staged {
    /// The SHA-256 of the bytes, worked out from the very bytes that were written.
    pub fn hash(&self) -> Hash {
        self.hash
    }

    /// How many bytes there are.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Gives the bytes their final name, by a step that cannot replace what is there, and
    /// returns when the folder has the name on the disk. A name that is taken stays as it
    /// is, also when a link stands there: `open` says whether the same bytes are behind it.
    pub fn place(self, at: &Path) -> Result<Placed<Staged>, NotPlaced<Staged>> {
        self.place_on(&Real, at)
    }

    fn place_on<D: Disk>(self, disk: &D, at: &Path) -> Result<Placed<Staged>, NotPlaced<Staged>> {
        let (temporary, doubt) = (self.temporary.clone(), self.doubt);
        put(disk, self, &temporary, doubt, at)
    }

    /// Removes the temporary file: for bytes that stand under their final name already,
    /// put there by somebody else. Nothing but a temporary file can be removed through evid.
    pub fn discard(self) -> Result<(), Failed> {
        let failed = |cause| Failed { doing: Doing::Removing, path: self.temporary.clone(), cause };
        Real.remove(&self.temporary).map_err(failed)
    }
}

/// Makes a new, empty folder under a temporary name in the given folder.
pub fn stage_folder(folder: &Path) -> Result<StagedFolder, Failed> {
    stage_folder_on(&Real, folder)
}

fn stage_folder_on<D: Disk>(disk: &D, folder: &Path) -> Result<StagedFolder, Failed> {
    let (temporary, ()) = temporary_in(folder, |name| disk.new_folder(name))?;
    Ok(StagedFolder { temporary })
}

impl StagedFolder {
    /// Where it is now: the folder to `stage` into and to `place` in.
    pub fn path(&self) -> &Path {
        &self.temporary
    }

    /// Gives the folder its final name, with all that is in it, by a step that cannot
    /// replace a folder that is there nor mix with it. Each file in it was flushed when it
    /// was placed, and the folder's list with it: so it is whole before it has its name.
    pub fn place(self, at: &Path) -> Result<Placed<StagedFolder>, NotPlaced<StagedFolder>> {
        self.place_on(&Real, at)
    }

    fn place_on<D: Disk>(
        self,
        disk: &D,
        at: &Path,
    ) -> Result<Placed<StagedFolder>, NotPlaced<StagedFolder>> {
        let temporary = self.temporary.clone();
        put(disk, self, &temporary, None, at)
    }
}

/// Makes a folder, or finds it made, and returns when its name is on the disk. It makes one
/// level only, in a folder that is there: a whole path would grow in the wrong place on the
/// day when a disk is away. A link at the name is not taken for a folder.
pub fn make_folder(path: &Path) -> Result<(), Failed> {
    make_folder_on(&Real, path)
}

fn make_folder_on<D: Disk>(disk: &D, path: &Path) -> Result<(), Failed> {
    let failed = |doing, at: &Path, cause| Failed { doing, path: at.to_owned(), cause };
    if path.file_name().is_none_or(names::is_reserved) {
        return Err(failed(Doing::MakingFolder, path, no_final_name()));
    }
    if let Err(cause) = disk.new_folder(path) {
        let is_there = cause.kind() == ErrorKind::AlreadyExists
            && disk.is_folder(path).is_ok_and(|is_folder| is_folder);
        if !is_there {
            return Err(failed(Doing::MakingFolder, path, cause));
        }
    }
    // Made now or found: whoever made it may have been killed before its name was flushed.
    let above = folder_of(path);
    disk.flush_folder(above).map_err(|cause| failed(Doing::FlushingFolder, above, cause))
}

/// Moves what is under a temporary name to its final one and flushes the folder of that.
fn put<D: Disk, S>(
    disk: &D,
    staged: S,
    temporary: &Path,
    doubt: Option<Doubt>,
    at: &Path,
) -> Result<Placed<S>, NotPlaced<S>> {
    let failed = |doing, path: &Path, cause| Failed { doing, path: path.to_owned(), cause };
    if at.file_name().is_none_or(names::is_reserved) {
        return Err(NotPlaced::Still(staged, failed(Doing::Placing, at, no_final_name())));
    }
    let moved = disk.move_new(temporary, at);
    // New or taken, nobody may count on the name before the folder has it on the disk:
    // whoever was there first may have been killed before it came that far.
    let folder = folder_of(at);
    let flush =
        || disk.flush_folder(folder).map_err(|cause| failed(Doing::FlushingFolder, folder, cause));
    match moved {
        Ok(another) => match flush() {
            Ok(()) => Ok(Placed::New(doubt.into_iter().chain(another).collect())),
            Err(unflushed) => Err(NotPlaced::Unconfirmed(unflushed)),
        },
        Err(taken) if taken.kind() == ErrorKind::AlreadyExists => match flush() {
            Ok(()) => Ok(Placed::Taken(staged)),
            Err(unflushed) => Err(NotPlaced::Still(staged, unflushed)),
        },
        Err(cause) => Err(NotPlaced::Still(staged, failed(Doing::Placing, at, cause))),
    }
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
                return Err(Failed { doing: Doing::MakingTemporary, path: temporary, cause });
            }
        }
    }
}

/// What is said of a name that nothing may be given: one that is no name, or a reserved one.
fn no_final_name() -> io::Error {
    let why = "this is no name for something that stays: it is empty, a temporary name, or \
               begins with `._` as the companions do that macOS keeps beside files";
    io::Error::new(ErrorKind::InvalidInput, why)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, OsString};
    use std::fmt::Debug;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Component;
    use std::rc::Rc;

    use super::super::tests::Scratch;
    use super::super::{Found, ReadError, is_temporary, leftovers, open};
    use super::*;

    // A disk in memory, to try what no real disk lets anybody try: that any one call fails,
    // and that the power goes at any moment.

    /// The names in a folder, each with the number of the thing that it stands for.
    type Names = BTreeMap<OsString, usize>;

    /// One step in which names of a folder change: each gets a thing, or loses its own.
    type Change = Vec<(OsString, Option<usize>)>;

    /// All that a disk holds: each path, with the bytes of a file or `None` for a folder.
    type World = BTreeMap<PathBuf, Option<Vec<u8>>>;

    #[derive(Clone)]
    enum Thing {
        /// `now` is what a program reads. `safe` is what was flushed, and all that a power
        /// cut leaves of the file.
        File { now: Vec<u8>, safe: Vec<u8> },
        /// `safe` are the names that were flushed, `since` the changes after that. Of those a
        /// power cut leaves any first part: the system writes them out in their order, when
        /// it likes.
        Folder { now: Names, safe: Names, since: Vec<Change> },
    }

    impl Thing {
        fn folder() -> Thing {
            Thing::Folder { now: Names::new(), safe: Names::new(), since: Vec::new() }
        }

        fn is_folder(&self) -> bool {
            match self {
                Thing::Folder { .. } => true,
                Thing::File { .. } => false,
            }
        }
    }

    /// What goes wrong on the disk in memory, and at which call.
    #[derive(Clone, Copy, Default)]
    struct Fault {
        /// This call fails, once.
        fails_at: Option<usize>,
        /// From this call on the power is off: every call fails, and nothing changes any more.
        dead_from: Option<usize>,
        /// This call is a flush that says yes and does nothing.
        lies_at: Option<usize>,
    }

    #[derive(Clone, Default)]
    struct State {
        things: Vec<Thing>,
        /// How often the disk was asked to change something since the fault was armed.
        calls: usize,
        /// Which of these calls were flushes.
        flushes: Vec<usize>,
        fault: Fault,
    }

    #[derive(Clone, Default)]
    struct Sim(Rc<RefCell<State>>);

    struct SimFile(Sim, usize);

    fn apply(names: &mut Names, change: &Change) {
        for (name, thing) in change {
            match thing {
                Some(number) => names.insert(name.clone(), *number),
                None => names.remove(name),
            };
        }
    }

    impl State {
        /// Counts a call, and fails it if that is what is to go wrong.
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

        /// Counts a flush. `false`: this one only says that it flushed.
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

        /// The folder that holds a path, and the name of the path in it.
        fn slot(&self, path: &Path) -> io::Result<(usize, OsString)> {
            let folder = path.parent().and_then(|folder| self.find(folder));
            let name = path.file_name().map(OsStr::to_owned);
            folder.zip(name).ok_or(ErrorKind::NotFound.into())
        }

        fn change(&mut self, folder: usize, change: Change) {
            let Thing::Folder { now, since, .. } = &mut self.things[folder] else {
                panic!("thing {folder} is no folder")
            };
            apply(now, &change);
            since.push(change);
        }

        fn add(&mut self, path: &Path, thing: Thing) -> io::Result<usize> {
            let (folder, name) = self.slot(path)?;
            if self.find(path).is_some() {
                return Err(ErrorKind::AlreadyExists.into());
            }
            self.things.push(thing);
            let number = self.things.len() - 1;
            self.change(folder, vec![(name, Some(number))]);
            Ok(number)
        }

        /// What the disk holds when, of the changes that each folder saw since its last
        /// flush, only the first `kept` have reached it, and of the files what was flushed.
        fn world(&self, kept: &BTreeMap<usize, usize>) -> World {
            let mut world = World::new();
            self.walk(0, Path::new("/"), kept, &mut world);
            world
        }

        fn walk(
            &self,
            number: usize,
            path: &Path,
            kept: &BTreeMap<usize, usize>,
            world: &mut World,
        ) {
            match &self.things[number] {
                Thing::File { safe, .. } => {
                    world.insert(path.to_owned(), Some(safe.clone()));
                }
                Thing::Folder { safe, since, .. } => {
                    world.insert(path.to_owned(), None);
                    let mut names = safe.clone();
                    for change in since.iter().take(kept[&number]) {
                        apply(&mut names, change);
                    }
                    for (name, below) in names {
                        self.walk(below, &path.join(name), kept, world);
                    }
                }
            }
        }
    }

    impl Sim {
        /// A disk with one folder on it, `/s`, that is flushed.
        fn new() -> Sim {
            let disk = Sim::default();
            disk.0.borrow_mut().things.push(Thing::folder());
            disk.new_folder(Path::new("/s")).unwrap();
            disk.flush_folder(Path::new("/")).unwrap();
            disk.arm(Fault::default());
            disk
        }

        /// From here on the calls are counted anew, and this is what goes wrong.
        fn arm(&self, fault: Fault) {
            let mut state = self.0.borrow_mut();
            (state.calls, state.fault) = (0, fault);
            state.flushes.clear();
        }

        fn calls(&self) -> usize {
            self.0.borrow().calls
        }

        fn flushes(&self) -> Vec<usize> {
            self.0.borrow().flushes.clone()
        }

        /// Every state in which a power cut at this moment can leave the disk.
        fn after_a_power_cut(&self) -> Vec<World> {
            let state = self.0.borrow();
            let folders =
                state.things.iter().enumerate().filter_map(|(number, thing)| match thing {
                    Thing::Folder { since, .. } => Some((number, since.len())),
                    Thing::File { .. } => None,
                });
            let folders: Vec<(usize, usize)> = folders.collect();
            // Every combination in turn, as the wheels of a meter go round.
            let mut kept: BTreeMap<usize, usize> =
                folders.iter().map(|(number, _)| (*number, 0)).collect();
            let mut worlds = Vec::new();
            loop {
                worlds.push(state.world(&kept));
                let turned = folders.iter().any(|(number, changes)| {
                    let wheel = kept.get_mut(number).unwrap();
                    *wheel = if *wheel < *changes { *wheel + 1 } else { 0 };
                    *wheel != 0
                });
                if !turned {
                    return worlds;
                }
            }
        }

        /// What a program sees that looks at the disk now.
        fn seen_now(&self) -> World {
            let mut settled = self.0.borrow().clone();
            for thing in &mut settled.things {
                match thing {
                    Thing::File { now, safe } => *safe = now.clone(),
                    Thing::Folder { now, safe, since } => {
                        *safe = now.clone();
                        since.clear();
                    }
                }
            }
            settled.world(&(0..settled.things.len()).map(|number| (number, 0)).collect())
        }
    }

    impl Disk for Sim {
        type File = SimFile;

        fn new_file(&self, path: &Path) -> io::Result<(SimFile, Option<Doubt>)> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let number = state.add(path, Thing::File { now: Vec::new(), safe: Vec::new() })?;
            Ok((SimFile(self.clone(), number), None))
        }

        fn flush(&self, file: &SimFile) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            if state.asked_to_flush()?
                && let Thing::File { now, safe } = &mut state.things[file.1]
            {
                *safe = now.clone();
            }
            Ok(())
        }

        fn new_folder(&self, path: &Path) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            state.add(path, Thing::folder()).map(drop)
        }

        fn is_folder(&self, path: &Path) -> io::Result<bool> {
            let state = self.0.borrow();
            let number = state.find(path).ok_or(ErrorKind::NotFound)?;
            Ok(state.things[number].is_folder())
        }

        fn move_new(&self, from: &Path, to: &Path) -> io::Result<Option<Doubt>> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let (folder, old) = state.slot(from)?;
            let (same, new) = state.slot(to)?;
            assert_eq!(folder, same, "this disk moves things within one folder only");
            let number = state.find(from).ok_or(ErrorKind::NotFound)?;
            if state.find(to).is_some() {
                return Err(ErrorKind::AlreadyExists.into());
            }
            // One step for both names, as on a disk that keeps a journal.
            state.change(folder, vec![(old, None), (new, Some(number))]);
            Ok(None)
        }

        fn flush_folder(&self, folder: &Path) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            let truly = state.asked_to_flush()?;
            let number = state.find(folder).ok_or(ErrorKind::NotFound)?;
            if truly && let Thing::Folder { now, safe, since } = &mut state.things[number] {
                *safe = now.clone();
                since.clear();
            }
            Ok(())
        }

        fn remove(&self, path: &Path) -> io::Result<()> {
            let mut state = self.0.borrow_mut();
            state.asked()?;
            let (folder, name) = state.slot(path)?;
            state.find(path).ok_or(ErrorKind::NotFound)?;
            state.change(folder, vec![(name, None)]);
            Ok(())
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

    const BYTES: &[u8] = b"what came is what stays";
    const OTHER: &[u8] = b"and this is something else";

    /// A source that gives its bytes five at a time, so that a file is written in many steps.
    struct Drips(&'static [u8]);

    impl Read for Drips {
        fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
            let (now, later) = self.0.split_at(self.0.len().min(5).min(room.len()));
            room[..now.len()].copy_from_slice(now);
            self.0 = later;
            Ok(now.len())
        }
    }

    /// Paths, each with the bytes of the file or `None` for a folder. It serves twice: for
    /// all that may ever stand under a final name in a scenario, and for what a scenario was
    /// told is there for good before it ended.
    type Finals = &'static [(&'static str, Option<&'static [u8]>)];

    /// What is on the disk before, what is then done on it, and what may come of that.
    type Scenario = (fn(&Sim), fn(&Sim) -> Finals, Finals);

    const FILE: Finals = &[("/s/final", Some(BYTES))];
    const FOLDER: Finals =
        &[("/s/arrival", None), ("/s/arrival/a", Some(BYTES)), ("/s/arrival/b", Some(OTHER))];
    const MADE: Finals = &[("/s/made", None)];

    fn nothing(_: &Sim) {}

    /// Another writer came as far as the final name and was killed before it flushed the folder.
    fn a_name_not_flushed(disk: &Sim) {
        let staged = stage_on(disk, Path::new("/s"), &mut Drips(BYTES)).unwrap();
        disk.move_new(&staged.temporary, Path::new("/s/final")).unwrap();
    }

    fn a_folder_not_flushed(disk: &Sim) {
        disk.new_folder(Path::new("/s/made")).unwrap();
    }

    /// Stages bytes and gives them a name: all that storing a file is.
    fn a_file(disk: &Sim) -> Finals {
        let Ok(staged) = stage_on(disk, Path::new("/s"), &mut Drips(BYTES)) else { return &[] };
        match staged.place_on(disk, Path::new("/s/final")) {
            Ok(Placed::New(_) | Placed::Taken(_)) => FILE,
            Err(_) => &[],
        }
    }

    /// Fills a folder with two files and gives it a name.
    fn a_folder(disk: &Sim) -> Finals {
        let Ok(folder) = stage_folder_on(disk, Path::new("/s")) else { return &[] };
        for (name, bytes) in [("a", BYTES), ("b", OTHER)] {
            let Ok(staged) = stage_on(disk, folder.path(), &mut Drips(bytes)) else { return &[] };
            if staged.place_on(disk, &folder.path().join(name)).is_err() {
                return &[];
            }
        }
        match folder.place_on(disk, Path::new("/s/arrival")) {
            Ok(Placed::New(_) | Placed::Taken(_)) => FOLDER,
            Err(_) => &[],
        }
    }

    fn a_made_folder(disk: &Sim) -> Finals {
        match make_folder_on(disk, Path::new("/s/made")) {
            Ok(()) => MADE,
            Err(_) => &[],
        }
    }

    const SCENARIOS: [(&str, Scenario); 5] = [
        ("a file", (nothing, a_file, FILE)),
        ("a folder", (nothing, a_folder, FOLDER)),
        ("a file whose name another writer did not flush", (a_name_not_flushed, a_file, FILE)),
        ("a folder that is made", (nothing, a_made_folder, MADE)),
        ("a folder that another writer did not flush", (a_folder_not_flushed, a_made_folder, MADE)),
    ];

    /// What has to hold of a disk at every moment and after every power cut. Under a final
    /// name stands the whole thing or nothing; a folder with a final name lacks nothing;
    /// every other name is a temporary one; and what evid said is there for good, is there.
    fn holds(world: &World, finals: Finals, told: Finals) -> Result<(), String> {
        let bytes_of = |whole: &Option<&[u8]>| whole.map(<[u8]>::to_vec);
        for (path, bytes) in world {
            let temporary = path.components().any(|part| is_temporary(part.as_os_str()));
            let whole =
                |(name, whole): &(&str, _)| Path::new(name) == path && bytes_of(whole) == *bytes;
            let before = path == Path::new("/") || path == Path::new("/s");
            if !(before || temporary || finals.iter().any(whole)) {
                return Err(format!("{path:?} holds {bytes:?}"));
            }
        }
        for (name, _) in finals {
            let folder = Path::new(name).parent().unwrap();
            let lacks = world.contains_key(folder) && !world.contains_key(Path::new(name));
            if folder != Path::new("/s") && lacks {
                return Err(format!("{folder:?} is there without {name:?}"));
            }
        }
        for (name, whole) in told {
            if world.get(Path::new(name)) != Some(&bytes_of(whole)) {
                return Err(format!("{name:?} was said to be there for good and is not"));
            }
        }
        Ok(())
    }

    /// A disk on which a scenario is prepared, and then the fault armed.
    fn disk_for(scenario: Scenario, fault: Fault) -> Sim {
        let disk = Sim::new();
        (scenario.0)(&disk);
        disk.arm(fault);
        disk
    }

    /// Runs a scenario with the power going off before each of its calls in turn, and after
    /// the last, and looks at every state that the disk can be left in.
    fn cut_at_every_call(scenario: Scenario, lies_at: Option<usize>) -> Result<(), String> {
        let (_, run, finals) = scenario;
        let undisturbed = disk_for(scenario, Fault::default());
        run(&undisturbed);
        let calls = undisturbed.calls();
        for cut in 0..=calls {
            let disk = disk_for(scenario, Fault { dead_from: Some(cut), lies_at, fails_at: None });
            let told = run(&disk);
            for world in disk.after_a_power_cut() {
                let said = |broken| format!("power off at call {cut} of {calls}: {broken}");
                holds(&world, finals, told).map_err(said)?;
            }
        }
        Ok(())
    }

    #[test]
    fn whenever_the_power_goes_a_final_name_holds_the_whole_thing_or_nothing() {
        for (name, scenario) in SCENARIOS {
            cut_at_every_call(scenario, None).unwrap_or_else(|broken| panic!("{name}: {broken}"));
        }
    }

    /// The flushes that guard nothing in the scenario where they stand, each for a reason
    /// that is no fault. In another scenario the same line of code is needed.
    const NOT_NEEDED_HERE: [(&str, usize); 2] = [
        // The list of the folder is flushed again when its second file has its name.
        ("a folder", 1),
        // The bytes that were staged never get a name: the name was taken.
        ("a file whose name another writer did not flush", 0),
    ];

    #[test]
    fn without_any_one_flush_a_power_cut_shows_what_is_missing() {
        for (name, scenario) in SCENARIOS {
            let undisturbed = disk_for(scenario, Fault::default());
            (scenario.1)(&undisturbed);
            let flushes = undisturbed.flushes();
            assert!(!flushes.is_empty(), "{name}");
            for (nth, flush) in flushes.iter().enumerate() {
                let needed = cut_at_every_call(scenario, Some(*flush)).is_err();
                let expected = !NOT_NEEDED_HERE.contains(&(name, nth));
                assert_eq!(needed, expected, "{name}: flush {nth} of {}", flushes.len());
            }
        }
    }

    #[test]
    fn when_any_one_call_fails_nothing_is_half_there_and_the_next_try_goes_through() {
        for (name, scenario) in SCENARIOS {
            let (_, run, finals) = scenario;
            let undisturbed = disk_for(scenario, Fault::default());
            run(&undisturbed);
            for failing in 0..undisturbed.calls() {
                let fault = Fault { fails_at: Some(failing), dead_from: None, lies_at: None };
                let disk = disk_for(scenario, fault);
                let told = run(&disk);
                assert!(told.is_empty(), "{name}: call {failing} failed, and nobody was told");
                let said = |broken| panic!("{name}, call {failing} failed: {broken}");
                holds(&disk.seen_now(), finals, told).unwrap_or_else(said);

                disk.arm(Fault::default());
                let told = run(&disk);
                assert_eq!(told, finals, "{name}: after call {failing} failed, a second try");
                for world in disk.after_a_power_cut() {
                    holds(&world, finals, told).unwrap_or_else(said);
                }
            }
        }
    }

    #[test]
    fn half_a_file_that_cannot_be_removed_is_named_in_the_answer() {
        // The disk takes the new file and two pieces of it, and then nothing more: neither
        // the third piece nor the removal of what there is.
        let disk = Sim::new();
        disk.arm(Fault { dead_from: Some(3), fails_at: None, lies_at: None });
        let not_staged = stage_on(&disk, Path::new("/s"), &mut Drips(BYTES)).unwrap_err();
        let NotStaged::Disk { failed, left: Some(left) } = not_staged else {
            panic!("{not_staged:?}")
        };
        assert_eq!((failed.doing, left.doing), (Doing::Writing, Doing::Removing));
        assert_eq!(failed.path, left.path);
        assert!(is_temporary(left.path.file_name().unwrap()));
    }

    #[test]
    fn a_name_whose_folder_could_not_be_flushed_is_not_called_stored() {
        let fails_at_the_flush = Fault { fails_at: Some(1), dead_from: None, lies_at: None };
        let disk = Sim::new();
        let staged = stage_on(&disk, Path::new("/s"), &mut Drips(BYTES)).unwrap();
        disk.arm(fails_at_the_flush);
        let not_placed = staged.place_on(&disk, Path::new("/s/final")).unwrap_err();
        let NotPlaced::Unconfirmed(failed) = not_placed else { panic!("{not_placed:?}") };
        assert_eq!((failed.doing, failed.path.as_path()), (Doing::FlushingFolder, Path::new("/s")));

        // The name is taken now. As long as the folder cannot be flushed, that is no answer
        // either, and the bytes that were staged come back.
        let staged = stage_on(&disk, Path::new("/s"), &mut Drips(BYTES)).unwrap();
        disk.arm(fails_at_the_flush);
        let not_placed = staged.place_on(&disk, Path::new("/s/final")).unwrap_err();
        let NotPlaced::Still(staged, failed) = not_placed else { panic!("{not_placed:?}") };
        assert_eq!(failed.doing, Doing::FlushingFolder);
        let Ok(Placed::Taken(_)) = staged.place_on(&disk, Path::new("/s/final")) else {
            panic!("the name was not taken")
        };
    }

    #[test]
    fn a_temporary_name_that_is_taken_is_drawn_again_but_not_for_ever() {
        let mut tries = 0;
        let fourth = |_: &Path| {
            tries += 1;
            if tries < 4 { Err(ErrorKind::AlreadyExists.into()) } else { Ok(()) }
        };
        let (path, ()) = temporary_in(Path::new("/s"), fourth).unwrap();
        assert!(is_temporary(path.file_name().unwrap()) && tries == 4);

        let mut tries = 0;
        let never = |_: &Path| -> io::Result<()> {
            tries += 1;
            Err(ErrorKind::AlreadyExists.into())
        };
        let failed = temporary_in(Path::new("/s"), never).unwrap_err();
        assert_eq!((failed.doing, tries), (Doing::MakingTemporary, 9));
    }

    #[test]
    fn what_was_not_staged_or_not_placed_says_what_became_of_it() {
        let cause = || io::Error::from(ErrorKind::BrokenPipe);
        let failed = |doing| Failed { doing, path: "t".into(), cause: cause() };
        let unread = NotStaged::Source { cause: cause(), left: None };
        assert_eq!(unread.to_string(), "the source could not be read to its end: broken pipe");
        let left = Some(failed(Doing::Removing));
        let unwritten = NotStaged::Disk { failed: failed(Doing::Writing), left }.to_string();
        let both = r#"writing "t": broken pipe; and half a file is left: removing the temporary file "t": broken pipe"#;
        assert_eq!(unwritten, both);
        let still: NotPlaced<()> = NotPlaced::Still((), failed(Doing::Placing));
        assert_eq!(still.to_string(), r#"giving the name "t": broken pipe; nothing was changed"#);
        let unconfirmed: NotPlaced<()> = NotPlaced::Unconfirmed(failed(Doing::FlushingFolder));
        assert!(unconfirmed.to_string().starts_with("the name is given, but may not outlast"));
    }

    // The same on the disk that the tests run on.

    const SMALL: &[u8] = b"an original\n";

    fn names_in(folder: &Path) -> Vec<OsString> {
        let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name());
        let mut names: Vec<OsString> = names.collect();
        names.sort();
        names
    }

    fn staged_in(folder: &Path, mut bytes: &[u8]) -> Staged {
        stage(folder, &mut bytes).unwrap()
    }

    /// What the disk could not promise of a thing that did get its name.
    fn new<S>(placed: Result<Placed<S>, NotPlaced<S>>) -> Vec<Doubt> {
        match placed {
            Ok(Placed::New(doubts)) => doubts,
            Ok(Placed::Taken(_)) => panic!("the name was taken"),
            Err(not_placed) => panic!("{not_placed}"),
        }
    }

    /// The thing that came back because its name was taken.
    fn taken<S>(placed: Result<Placed<S>, NotPlaced<S>>) -> S {
        match placed {
            Ok(Placed::Taken(staged)) => staged,
            Ok(Placed::New(_)) => panic!("the name was given"),
            Err(not_placed) => panic!("{not_placed}"),
        }
    }

    /// The thing that came back because it could not be given its name, and why.
    fn still<S: Debug>(placed: Result<Placed<S>, NotPlaced<S>>) -> (S, Failed) {
        match placed {
            Err(NotPlaced::Still(staged, failed)) => (staged, failed),
            Err(NotPlaced::Unconfirmed(failed)) => panic!("{failed}"),
            Ok(placed) => panic!("{placed:?}"),
        }
    }

    #[test]
    fn bytes_get_their_name_whole_and_read_only() {
        let scratch = Scratch::new("write");
        let at = scratch.path().join("original");
        let staged = staged_in(scratch.path(), SMALL);
        assert_eq!((staged.hash(), staged.size()), (Hash::of(SMALL), SMALL.len() as u64));
        let before = names_in(scratch.path());
        assert!(before.len() == 1 && before.iter().all(|name| is_temporary(name)), "{before:?}");

        let doubts = new(staged.place(&at));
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
        new(staged_in(scratch.path(), SMALL).place(&at));
        let written = fs::metadata(&at).unwrap().modified().unwrap();

        let staged = taken(staged_in(scratch.path(), OTHER).place(&at));
        assert_eq!(fs::read(&at).unwrap(), SMALL);
        assert_eq!(fs::metadata(&at).unwrap().modified().unwrap(), written);
        // Whoever wants to know what stands there asks for its own bytes, and is told.
        let there = open(&at, &staged.hash()).unwrap_err();
        let ReadError::Changed { found: Found::Bytes { hash, .. }, .. } = there else {
            panic!("{there:?}")
        };
        assert_eq!(hash, Hash::of(SMALL));
        // The bytes that came back are whole under their temporary name, until they are told to go.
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
            taken(staged_in(scratch.path(), SMALL).place(&scratch.path().join(name)))
                .discard()
                .unwrap();
        }
        assert!(!aim.exists(), "the link leads nowhere, as before");
        assert_eq!(names_in(&scratch.path().join("folder")), [] as [&str; 0]);
        assert_eq!(names_in(scratch.path()), ["folder", "link"]);
    }

    #[test]
    fn a_folder_gets_its_name_with_all_in_it_and_never_goes_into_one_that_is_there() {
        let scratch = Scratch::new("write-folder");
        let at = scratch.path().join("arrival");
        let folder = stage_folder(scratch.path()).unwrap();
        new(staged_in(folder.path(), SMALL).place(&folder.path().join("original")));
        assert_eq!(new(folder.place(&at)), []);
        assert_eq!(fs::read(at.join("original")).unwrap(), SMALL);

        // A name is taken by a folder that holds something, and as much by an empty one:
        // that one a plain rename would replace without a word.
        fs::create_dir(scratch.path().join("empty")).unwrap();
        for name in ["arrival", "empty"] {
            let folder = stage_folder(scratch.path()).unwrap();
            new(staged_in(folder.path(), OTHER).place(&folder.path().join("original")));
            let back = taken(folder.place(&scratch.path().join(name)));
            assert_eq!(fs::read(back.path().join("original")).unwrap(), OTHER);
        }
        assert_eq!(fs::read(at.join("original")).unwrap(), SMALL);
        assert_eq!(names_in(&at), ["original"]);
        assert_eq!(names_in(&scratch.path().join("empty")), [] as [&str; 0]);
        assert_eq!(leftovers(scratch.path()).unwrap().len(), 2, "what came back is still there");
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
            (Doing::MakingTemporary, ErrorKind::NotFound)
        );

        let (staged, failed) =
            still(staged_in(scratch.path(), SMALL).place(&below.join("original")));
        assert_eq!((failed.doing, failed.cause.kind()), (Doing::Placing, ErrorKind::NotFound));
        assert!(!below.exists());
        make_folder(&below).unwrap();
        new(staged.place(&below.join("original")));
        assert_eq!(fs::read(below.join("original")).unwrap(), SMALL);
        assert_eq!(names_in(scratch.path()), ["below"]);
    }

    #[test]
    fn nothing_gets_a_reserved_name_or_no_name_for_its_final_one() {
        let scratch = Scratch::new("write-reserved");
        for name in [".~evid-0123456789abcdef", ".~EVID-x", "._.~evid-x", "._original", ".."] {
            let at = scratch.path().join(name);
            let (staged, failed) = still(staged_in(scratch.path(), SMALL).place(&at));
            assert_eq!(
                (failed.doing, failed.cause.kind()),
                (Doing::Placing, ErrorKind::InvalidInput)
            );
            staged.discard().unwrap();
            let failed = make_folder(&at).unwrap_err();
            assert_eq!(failed.cause.kind(), ErrorKind::InvalidInput, "{name}");
        }
        assert_eq!(names_in(scratch.path()), [] as [&str; 0]);
    }

    #[test]
    fn a_source_that_breaks_leaves_nothing_behind() {
        /// Gives so many bytes, and then an error.
        struct Breaks(usize);
        impl Read for Breaks {
            fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
                let now = self.0.min(room.len());
                self.0 -= now;
                if now == 0 { Err(ErrorKind::ConnectionReset.into()) } else { Ok(now) }
            }
        }
        let scratch = Scratch::new("write-breaks");
        let not_staged = stage(scratch.path(), &mut Breaks(1_000_000)).unwrap_err();
        let NotStaged::Source { cause, left: None } = not_staged else { panic!("{not_staged:?}") };
        assert_eq!(cause.kind(), ErrorKind::ConnectionReset);
        assert_eq!(names_in(scratch.path()), [] as [&str; 0]);
    }

    #[test]
    fn nothing_at_all_and_many_megabytes_are_stored_alike() {
        let scratch = Scratch::new("write-sizes");
        let empty = scratch.path().join("empty");
        new(staged_in(scratch.path(), b"").place(&empty));
        assert_eq!(open(&empty, &Hash::of(b"")).unwrap().size(), 0);

        let large: Vec<u8> = (0..5_000_000u32).map(|i| (i % 253) as u8).collect();
        let staged = staged_in(scratch.path(), &large);
        assert_eq!((staged.hash(), staged.size()), (Hash::of(&large), 5_000_000));
        new(staged.place(&scratch.path().join("large")));
        assert!(fs::read(scratch.path().join("large")).unwrap() == large);
    }

    #[test]
    fn a_name_may_hold_a_line_break_and_one_that_the_disk_refuses_is_an_error_and_no_more() {
        let scratch = Scratch::new("write-names");
        let two_lines = scratch.path().join("two\nlines");
        new(staged_in(scratch.path(), SMALL).place(&two_lines));
        assert_eq!(fs::read(&two_lines).unwrap(), SMALL);

        // Not UTF-8: APFS refuses such a name (measured), and ext4 is expected to take it.
        let odd = scratch.path().join(OsStr::from_bytes(b"not\xffutf8"));
        match staged_in(scratch.path(), SMALL).place(&odd) {
            Ok(Placed::New(_)) => assert_eq!(fs::read(&odd).unwrap(), SMALL),
            Ok(Placed::Taken(_)) => panic!("nothing had that name"),
            Err(NotPlaced::Unconfirmed(failed)) => panic!("{failed}"),
            Err(NotPlaced::Still(staged, failed)) => {
                assert_eq!(failed.doing, Doing::Placing);
                assert_eq!(failed.to_string().lines().count(), 1);
                staged.discard().unwrap();
            }
        }
        let (staged, failed) =
            still(staged_in(scratch.path(), SMALL).place(&scratch.path().join("n".repeat(300))));
        assert_eq!(
            (failed.doing, failed.cause.kind()),
            (Doing::Placing, ErrorKind::InvalidFilename)
        );
        staged.discard().unwrap();
        assert!(names_in(scratch.path()).iter().all(|name| !is_temporary(name)));
    }

    #[test]
    fn a_folder_is_made_once_found_after_that_and_never_a_whole_path() {
        let scratch = Scratch::new("write-make");
        let folder = scratch.path().join("folder");
        make_folder(&folder).unwrap();
        make_folder(&folder).unwrap();
        assert!(folder.is_dir());
        let failed = make_folder(&folder.join("a/b")).unwrap_err();
        assert_eq!((failed.doing, failed.cause.kind()), (Doing::MakingFolder, ErrorKind::NotFound));
        assert!(!folder.join("a").exists());

        // A file is no folder, and neither is a link to one.
        fs::write(scratch.path().join("file"), SMALL).unwrap();
        symlink(&folder, scratch.path().join("link")).unwrap();
        for name in ["file", "link"] {
            let failed = make_folder(&scratch.path().join(name)).unwrap_err();
            assert_eq!(
                (failed.doing, failed.cause.kind()),
                (Doing::MakingFolder, ErrorKind::AlreadyExists)
            );
        }
    }

    #[test]
    fn what_is_staged_and_then_forgotten_stays_and_is_found() {
        let scratch = Scratch::new("write-forgotten");
        drop(staged_in(scratch.path(), SMALL));
        drop(stage_folder(scratch.path()).unwrap());
        assert_eq!(leftovers(scratch.path()).unwrap().len(), 2);
        assert_eq!(names_in(scratch.path()).len(), 2);
    }

    #[test]
    fn a_folder_on_the_way_may_be_a_link() {
        let scratch = Scratch::new("write-through");
        let (real, through) = (scratch.path().join("real"), scratch.path().join("through"));
        fs::create_dir(&real).unwrap();
        symlink(&real, &through).unwrap();
        new(staged_in(&through, SMALL).place(&through.join("original")));
        assert_eq!(fs::read(real.join("original")).unwrap(), SMALL);
    }
}
