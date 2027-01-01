//! Reads what a store says of itself: which files lie where, and the lines of notes. Of these it
//! holds what can matter to a question. It judges nothing (`story` does), opens no original, and
//! says what it could not read.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Seek, SeekFrom};
use std::mem;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::answer::Missed;
use crate::bytes::{is_temporary, open_plain};
use crate::each;
use crate::name::{FileName, Original, Place, is_notes, join_path};
use crate::notes::{Files, Noted, Notes};
use crate::scope::{Closed, Scope};
use crate::store::{Lead, NOTES, Store, TOP, away};

/// Lines that one of the two notes files of this computer lacks: the file, and the lines.
pub type Lacking = Vec<(PathBuf, String)>;

#[derive(Debug)]
pub struct Shelf {
    pub store: Store,
    /// What was asked.
    scope: Scope,
    /// All places, each with how many originals lie right in it.
    pub places: BTreeMap<Place, usize>,
    /// The places that lie in another store, behind a link, and where.
    pub links: BTreeMap<String, PathBuf>,
    /// Those of them that are not there now.
    away: BTreeSet<String>,
    /// The originals that lie there, and all lines of all notes files, each once: those that can
    /// matter to what was asked.
    pub files: BTreeSet<Original>,
    pub lines: Vec<Noted>,
    /// The folders with notes in them.
    folders: Vec<String>,
    /// How big the notes files were when they were read.
    sizes: BTreeMap<PathBuf, u64>,
    /// Files that are not evid's, by their paths in the store.
    pub strays: Vec<String>,
    /// What a storing left that was cut short.
    pub cut: Vec<String>,
    /// Another evid stores something now: names and lines that are not there may be on their way.
    pub is_in_work: bool,
    /// Lines that do not fit their id: where they stand, and whether a twin of one is whole.
    pub damaged: Vec<(String, bool)>,
    pub lacking: Lacking,
    /// Those of the web addresses that were asked about from which something came.
    pub web: BTreeSet<String>,
    pub missed: Vec<Missed>,
}

impl Shelf {
    /// Reads what matters to a question. Where something is lacking and nobody is at work, somebody
    /// may have been until a moment ago: if so, it is read once more.
    pub fn read(store: &Store, scope: &Scope) -> Shelf {
        let (mut shelf, is_whole) = Shelf::read_once(store, scope);
        if !is_whole && !shelf.is_in_work && shelf.is_behind() {
            (shelf, _) = Shelf::read_once(store, scope);
        }
        shelf.cut.retain(|path| store.root.join(path).exists());
        shelf
    }

    fn empty(store: &Store) -> Shelf {
        Shelf {
            store: store.clone(),
            scope: Scope::default(),
            places: BTreeMap::new(),
            links: BTreeMap::new(),
            away: BTreeSet::new(),
            files: BTreeSet::new(),
            lines: Vec::new(),
            folders: Vec::new(),
            sizes: BTreeMap::new(),
            strays: Vec::new(),
            cut: Vec::new(),
            is_in_work: false,
            damaged: Vec::new(),
            lacking: Vec::new(),
            web: BTreeSet::new(),
            missed: Vec::new(),
        }
    }

    /// The originals with these digits, by their names alone.
    pub fn with_digits(store: &Store, digits: &BTreeSet<String>) -> Vec<Original> {
        let (files, _) = Shelf::empty(store).walk();
        let there = files.iter().flat_map(|(place, names)| {
            let names = names.split_terminator('/').filter_map(FileName::read);
            let names = names.filter(|file| digits.contains(&file.digits));
            names.map(|file| Original { place: place.clone(), file })
        });
        there.collect()
    }

    /// The originals of this store with these digits, by their names alone: also those that
    /// cannot matter to what was asked, and are not held.
    pub fn lying(&self, digits: &BTreeSet<String>) -> Vec<Original> {
        if !self.scope.is_all() {
            return Shelf::with_digits(&self.store, digits);
        }
        self.files.iter().filter(|one| digits.contains(&one.file.digits)).cloned().collect()
    }

    /// Whether notes were written since they were read.
    fn is_behind(&self) -> bool {
        let size = |path: &Path| fs::metadata(path).map_or(0, |seen| seen.len());
        let mut paths = self.sizes.keys().chain(self.lacking.iter().map(|(path, _)| path));
        paths.any(|path| size(path) != self.sizes.get(path).copied().unwrap_or_default())
    }

    /// The lines that were added to a notes file since it was read.
    pub fn added(&self, path: &Path) -> BTreeSet<String> {
        let seen = self.sizes.get(path).copied().unwrap_or_default();
        let Ok(mut file) = open_plain(path) else { return BTreeSet::new() };
        let is_there = file.seek(SeekFrom::Start(seen)).is_ok();
        let lines = BufReader::new(file).lines().take_while(|_| is_there);
        lines.map_while(Result::ok).collect()
    }

    /// Reads it, and says whether it is whole: nothing was cut short, and each line stands in
    /// both files, and one names each original.
    fn read_once(store: &Store, scope: &Scope) -> (Shelf, bool) {
        let mut shelf = Shelf::empty(store);
        let (mut files, paths) = shelf.walk();
        let mut notes = Notes::read(store, paths, scope);
        shelf.missed.append(&mut notes.missed);
        shelf.look_again(&notes, &mut files);
        shelf.lacking = notes.lacking();
        let is_whole = shelf.cut.is_empty() && shelf.lacking.is_empty() && notes.names(&files);
        shelf.is_in_work = !is_whole && store.is_in_work(shelf.links.values());
        shelf.hold(&mut notes, &files, scope);
        shelf.missed.append(&mut notes.missed);
        let Notes { folders, sizes, damaged, web, .. } = notes;
        let scope = scope.clone();
        (Shelf { scope, folders, sizes, damaged, web, ..shelf }, is_whole)
    }

    /// Holds what matters to a question.
    fn hold(&mut self, notes: &mut Notes, files: &Files, scope: &Scope) {
        // A file that is not evid's may be what became of anything.
        let is_stray = |path: &String| {
            let folder =
                path.trim_end_matches('/').rsplit_once('/').map_or("", |(folder, _)| folder);
            scope.has(&Place::there(folder))
        };
        let is_all = scope.is_all() || self.strays.iter().any(is_stray);
        let closed = (!is_all).then(|| Closed::of(notes, files, scope));
        let is_held = |place: &Place, file: &FileName| {
            closed.as_ref().is_none_or(|closed| scope.has(place) || closed.has(file))
        };
        for (place, names) in files {
            if let Some(count) = self.places.get_mut(place) {
                *count = names.matches('/').count();
            }
            let names = names.split_terminator('/').filter_map(FileName::read);
            let names = names.filter(|file| is_held(place, file));
            self.files.extend(names.map(|file| Original { place: place.clone(), file }));
        }
        let lines =
            closed.map_or_else(|| (0..notes.sights.len() as u32).collect(), |closed| closed.lines);
        self.lines = notes.hold(&lines);
    }

    /// Looks into all folders, those of one depth at once, and gives the originals and the files
    /// of notes in them.
    fn walk(&mut self) -> (Files, Vec<PathBuf>) {
        let root = self.store.root.clone();
        let (mut open, mut files, mut notes) = (vec![Place::default()], Files::new(), Vec::new());
        while !open.is_empty() {
            let mut listed = each(&open, |place| Names::of(&place.folder(&root)));
            for (place, names) in mem::take(&mut open).into_iter().zip(&mut listed) {
                self.missed.extend(names.missed.take());
                let is_top = place.as_str().is_empty();
                for (name, is_folder) in names.others.drain(..) {
                    let path = join_path(place.as_str(), &name);
                    if is_top && !is_folder && self.follows(&name) {
                        open.push(Place::there(&name));
                    } else if is_folder && name.starts_with('.') {
                        let is_own = is_top && (name == NOTES || name.starts_with(".text-"));
                        let is_guard = name == ".git" && place.outermost() == place.as_str();
                        self.strays.extend((!is_own && !is_guard).then(|| format!("{path}/")));
                    } else if is_folder {
                        open.push(Place::there(&path));
                    } else if is_notes(&name) {
                        notes.push(root.join(path));
                    } else if is_temporary(name.as_ref()) {
                        // At the top only evid's own files are written.
                        self.cut.extend((!is_top).then_some(path));
                    } else if !(is_top && TOP.iter().any(|(own, _)| *own == name)) {
                        self.strays.push(path);
                    }
                }
                self.places.extend((!is_top).then(|| (place.clone(), 0)));
                files.insert(place, mem::take(&mut names.originals));
            }
        }
        notes.sort();
        let twins = Names::of(&root.join(NOTES));
        self.missed.extend(twins.missed);
        for (name, is_folder) in twins.others {
            if is_notes(&name) {
                notes.push(root.join(NOTES).join(name));
            } else if !is_folder && !is_temporary(name.as_ref()) {
                self.strays.push(join_path(NOTES, &name));
            }
        }
        (files, notes)
    }

    /// How many originals lie in a place, and below it.
    pub fn count(&self, place: &Place) -> usize {
        let there = self.places.iter().filter(|(one, _)| one.is_in(place));
        there.map(|(_, count)| count).sum()
    }

    /// Whether a place lies on a disk that is away. That is said once, and of the place.
    pub fn is_away(&self, place: &Place) -> bool {
        self.away.contains(place.outermost())
    }

    /// What nobody could look into, as far as it can matter to a place: a disk that is away
    /// matters only to what lies on it.
    pub fn missed_in(&self, place: &Place) -> Vec<Missed> {
        let is_apart = |missed: &&Missed| {
            let mut away = self.away.iter().filter(|name| **name != place.outermost());
            away.any(|name| missed.what == join_path(&self.store.shown, name))
        };
        let is_all = place.as_str().is_empty();
        self.missed.iter().filter(|missed| is_all || !is_apart(missed)).cloned().collect()
    }

    /// Why nobody can say that something of this place is nowhere, if that is so.
    pub fn unseen(&self, place: &Place) -> Option<String> {
        let own = self.missed_in(place);
        let missed = if own.is_empty() { &self.missed } else { &own };
        let missed = missed.iter().take(3).map(|one| format!("{}: {}", one.what, one.why));
        let missed = missed.collect::<Vec<_>>().join("; ");
        (!missed.is_empty()).then(|| format!("nobody could look everywhere for it; {missed}"))
    }

    /// Whether a name right in the store is a link to a place of another one, to which no other
    /// link led before. If that is not there now, nobody could look into it.
    fn follows(&mut self, name: &str) -> bool {
        match self.store.lead(name) {
            Some(Lead::Place(real)) if self.links.values().all(|one| *one != real) => {
                self.links.insert(name.to_owned(), real);
                true
            }
            Some(Lead::Away(to)) => {
                self.missed.push(Missed::new(join_path(&self.store.shown, name), away(&to)));
                self.links.insert(name.to_owned(), to);
                self.away.insert(name.to_owned());
                true
            }
            Some(Lead::Place(_) | Lead::Astray) | None => false,
        }
    }

    /// Something may have been stored after the folders were read, and before the notes were:
    /// where a file seems to be gone, its folder is read once more.
    fn look_again(&mut self, notes: &Notes, files: &mut Files) {
        let gone = if self.missed.is_empty() { notes.gone(files) } else { BTreeSet::new() };
        for place in gone {
            let names = Names::of(&place.folder(&self.store.root));
            self.missed.extend(names.missed);
            if !names.originals.is_empty() {
                files.insert(place, names.originals);
            }
        }
    }

    /// Of what a line tells in each folder in whose notes it stands: of the path that it names,
    /// or of the same one below that folder, if it was renamed or copied. A line that only the
    /// second copy has stands in the folder that it names.
    pub fn told<'s>(&'s self, noted: &'s Noted) -> Vec<(&'s str, String)> {
        let file = noted.line.get("file");
        let (named, rest) = file.split_once('/').unwrap_or((file, ""));
        let folders = noted.folders.iter().filter_map(|number| self.folders.get(*number));
        let mut told: Vec<(&str, String)> = Vec::new();
        for folder in folders {
            let is_named = folder == named;
            let path = if is_named { file.to_owned() } else { format!("{folder}/{rest}") };
            told.push((folder, path));
        }
        if told.is_empty() { vec![(named, file.to_owned())] } else { told }
    }

    /// The lines of which nobody knows any more what they told: neither a name nor a time that
    /// is asked for can be relied on fully then.
    pub fn torn(&self) -> Vec<Missed> {
        let torn = self.damaged.iter().filter(|(_, has_twin)| !has_twin);
        torn.map(|(at, _)| Missed::new(at, "this line of the notes is damaged")).collect()
    }

    /// The line with these digits.
    pub fn noted(&self, id: &str) -> Option<&Noted> {
        self.lines.iter().find(|noted| noted.line.id() == id)
    }
}

/// What a folder has in it: originals, other names, each with whether it is a folder, and why
/// nobody could look, if so.
#[derive(Default)]
struct Names {
    /// As `Files` has them.
    originals: String,
    others: Vec<(String, bool)>,
    missed: Option<Missed>,
}

impl Names {
    /// A link is no folder. What macOS writes beside a file on a disk that has no room for all
    /// it knows of it (`._NAME` beside `NAME`) belongs to that file, and is left out.
    fn of(folder: &Path) -> Names {
        // Some disks and programs write `é` as two signs. Where the disk also knows the name with
        // one, that is what it is called.
        let name = |entry: &fs::DirEntry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let one: String = name.nfc().collect();
            if one != name && folder.join(&one).exists() { one } else { name }
        };
        let is_folder = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_dir());
        // An entry has room for the longest name there may be: of each only this is kept.
        let entry =
            |entry: io::Result<fs::DirEntry>| entry.map(|one| (name(&one), is_folder(&one)));
        let names = fs::read_dir(folder).and_then(|all| all.map(entry).collect::<Result<_, _>>());
        let mut names: Vec<(String, bool)> = match names {
            Ok(names) => names,
            Err(none) if none.kind() == ErrorKind::NotFound => return Names::default(),
            Err(refused) => {
                let missed = Some(Missed::new(folder.display(), refused));
                return Names { missed, ..Names::default() };
            }
        };
        names.sort_unstable();
        let is_there =
            |name: &str| names.binary_search_by(|(one, _)| one.as_str().cmp(name)).is_ok();
        let is_beside = |name: &str| name.strip_prefix("._").is_some_and(is_there);
        let mut all = Names::default();
        for (name, is_folder) in names.iter().filter(|(name, _)| !is_beside(name)) {
            if !is_folder && FileName::read(name).is_some() {
                all.originals.push_str(name);
                all.originals.push('/');
            } else {
                all.others.push((name.clone(), *is_folder));
            }
        }
        all
    }
}
