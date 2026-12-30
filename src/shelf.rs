//! Reads all that a store says of itself: which files lie where, and the lines of notes. It
//! judges nothing (`story` does), opens no original, and says what it could not read.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::answer::Missed;
use crate::bytes::{is_temporary, open_plain};
use crate::day::Moment;
use crate::name::{Original, Place, is_notes, join_path};
use crate::note::{Line, id_in};
use crate::store::{NOTES, Store, TOP, own_notes};

/// A line of notes, and what its file tells of it.
#[derive(Debug)]
pub struct Noted {
    pub line: Line,
    /// This computer wrote it.
    pub is_own: bool,
    /// The earliest time that stands in a line below it: in each file that has it, or else the
    /// clock was not wrong, and somebody put the file together again.
    pub below: Moment,
}

/// Lines that one of the two notes files of this computer lacks: the file, and the lines.
pub type Lacking = Vec<(PathBuf, String)>;

#[derive(Debug)]
pub struct Shelf {
    pub store: Store,
    pub places: BTreeSet<Place>,
    /// The originals that lie there.
    pub files: BTreeSet<Original>,
    /// All lines of all notes files, each once.
    pub lines: Vec<Noted>,
    /// Folders in whose notes a line stands, by its id, though it speaks of another: they were
    /// called like that one, or they are a copy of it.
    along: BTreeMap<String, BTreeSet<String>>,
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
    pub missed: Vec<Missed>,
}

impl Shelf {
    /// Reads it. Where something is lacking and nobody is at work, somebody may have been until
    /// a moment ago: if so, it is read once more.
    pub fn read(store: &Store) -> Shelf {
        let mut shelf = Shelf::read_once(store);
        if !shelf.is_whole() && !shelf.is_in_work && shelf.is_behind() {
            shelf = Shelf::read_once(store);
        }
        shelf.cut.retain(|path| store.root.join(path).exists());
        shelf
    }

    /// Whether notes were written since they were read.
    fn is_behind(&self) -> bool {
        let size = |path: &Path| fs::metadata(path).map_or(0, |seen| seen.len());
        let mut paths = self.sizes.keys().chain(self.lacking.iter().map(|(path, _)| path));
        paths.any(|path| size(path) != self.sizes.get(path).copied().unwrap_or_default())
    }

    /// Whether nothing was cut short, and each line stands in both files, and tells of each
    /// original.
    fn is_whole(&self) -> bool {
        let noted: BTreeSet<&str> = self.lines.iter().map(|noted| noted.line.get("file")).collect();
        let mut files = self.files.iter().map(Original::to_string);
        self.cut.is_empty()
            && self.lacking.is_empty()
            && files.all(|file| noted.contains(file.as_str()))
    }

    fn read_once(store: &Store) -> Shelf {
        let mut shelf = Shelf {
            store: store.clone(),
            places: BTreeSet::new(),
            files: BTreeSet::new(),
            lines: Vec::new(),
            along: BTreeMap::new(),
            sizes: BTreeMap::new(),
            strays: Vec::new(),
            cut: Vec::new(),
            is_in_work: false,
            damaged: Vec::new(),
            lacking: Vec::new(),
            missed: Vec::new(),
        };
        let (mut open, mut notes) = (vec![Place::default()], Vec::new());
        while let Some(place) = open.pop() {
            for (name, is_folder) in shelf.list(&place.folder(&store.root)) {
                let path = join_path(place.as_str(), &name);
                let is_top = place.as_str().is_empty();
                if is_folder && name.starts_with('.') {
                    let is_own = is_top && (name == NOTES || name.starts_with(".text-"));
                    let is_guard = name == ".git" && place.outermost() == place.as_str();
                    shelf.strays.extend((!is_own && !is_guard).then(|| format!("{path}/")));
                } else if is_folder {
                    open.push(Place::there(&path));
                } else if let Some(original) = Original::read(&path) {
                    shelf.files.insert(original);
                } else if is_notes(&name) {
                    notes.push(store.root.join(path));
                } else if is_temporary(name.as_ref()) {
                    // At the top only evid's own files are written.
                    shelf.cut.extend((!is_top).then_some(path));
                } else if !(is_top && TOP.iter().any(|(own, _)| *own == name)) {
                    shelf.strays.push(path);
                }
            }
            if !place.as_str().is_empty() {
                shelf.places.insert(place);
            }
        }
        let twins = store.root.join(NOTES);
        for (name, is_folder) in shelf.list(&twins) {
            if is_notes(&name) {
                notes.push(twins.join(name));
            } else if !is_folder && !is_temporary(name.as_ref()) {
                shelf.strays.push(join_path(NOTES, &name));
            }
        }
        shelf.notes(&notes);
        shelf.look_again();
        shelf.is_in_work = !shelf.is_whole() && store.is_in_work();
        shelf
    }

    /// Something may have been stored after the folders were read, and before the notes were:
    /// where a file seems to be gone, its folder is read once more.
    fn look_again(&mut self) {
        let noted = self.lines.iter().filter_map(|noted| Original::read(noted.line.get("file")));
        let gone = noted.filter(|at| !self.files.contains(at)).map(|at| at.place);
        let gone: BTreeSet<Place> = gone.filter(|_| self.missed.is_empty()).collect();
        for place in gone {
            for (name, _) in self.list(&place.folder(&self.store.root)) {
                self.files.extend(Original::read(&join_path(place.as_str(), &name)));
            }
        }
    }

    /// The names in a folder, each with whether it is a folder. A link is none: neither git
    /// nor rg would follow it. What macOS writes beside a file on a disk that has no room for
    /// all it knows of it (`._NAME` beside `NAME`) belongs to that file, and is left out.
    fn list(&mut self, folder: &Path) -> Vec<(String, bool)> {
        let entries = match fs::read_dir(folder).and_then(Iterator::collect::<Result<Vec<_>, _>>) {
            Ok(entries) => entries,
            Err(none) if none.kind() == ErrorKind::NotFound => return Vec::new(),
            Err(refused) => {
                self.missed.push(Missed::new(folder.display(), refused));
                return Vec::new();
            }
        };
        // Some disks and programs write `é` as two signs. Where the disk also knows the name with
        // one, that is what it is called.
        let name = |entry: &fs::DirEntry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let one: String = name.nfc().collect();
            if one != name && folder.join(&one).exists() { one } else { name }
        };
        let is_folder = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_dir());
        let mut names: Vec<_> =
            entries.iter().map(|entry| (name(entry), is_folder(entry))).collect();
        names.sort();
        let is_there =
            |name: &str| names.binary_search_by(|(one, _)| one.as_str().cmp(name)).is_ok();
        let is_beside = |name: &str| name.strip_prefix("._").is_some_and(is_there);
        let own = names.iter().filter(|(name, _)| !is_beside(name));
        own.cloned().collect()
    }

    /// Reads the lines of these files, each once, and finds what twins lack of each other.
    fn notes(&mut self, paths: &[PathBuf]) {
        let own = own_notes();
        let mut known: HashMap<String, usize> = HashMap::new();
        let mut damaged = Vec::new();
        // The lines of this computer in the places, and in the second copy: in their order,
        // because so they are numbered.
        let mut has = [BTreeMap::new(), BTreeMap::new()];
        for path in paths {
            let mut read = Vec::new();
            let why = match open_plain(path) {
                Ok(mut file) => file.read_to_end(&mut read).err().map(|why| why.to_string()),
                Err(why) => Some(why.to_string()),
            };
            self.missed.extend(why.map(|why| Missed::new(path.display(), why)));
            self.sizes.insert(path.clone(), read.len() as u64);
            let text = String::from_utf8_lossy(&read).into_owned();
            let is_own = is_of(path, &own);
            // A line that stands in a file twice counts where it stands first.
            let (mut lines, mut once) = (Vec::new(), BTreeSet::new());
            for (number, text) in text.lines().enumerate().filter(|(_, text)| !text.is_empty()) {
                if !known.contains_key(text) {
                    let Some(line) = Line::read(text) else {
                        let at = format!("{}:{}", path.display(), number + 1);
                        damaged.push((id_in(text).to_owned(), at));
                        continue;
                    };
                    known.insert(text.to_owned(), self.lines.len());
                    self.lines.push(Noted { line, is_own, below: Moment::FIRST });
                }
                let at = known.get(text).copied().unwrap_or_default();
                lines.extend(once.insert(at).then(|| (at, text.to_owned())));
            }
            let mut below = Moment::LAST;
            for (at, _) in lines.iter().rev() {
                let Some(noted) = self.lines.get_mut(*at) else { continue };
                noted.is_own |= is_own;
                noted.below = noted.below.max(below);
                below = below.min(noted.line.at);
            }
            let is_twin = path.parent().is_some_and(|folder| folder.ends_with(NOTES));
            if !is_twin {
                self.came_along(path, lines.iter().map(|(at, _)| *at));
            }
            if let Some(has) = has.get_mut(usize::from(is_twin)).filter(|_| is_own) {
                has.extend(lines);
            }
        }
        let whole: BTreeSet<&str> = self.lines.iter().map(|noted| noted.line.id.as_str()).collect();
        let damaged = damaged.into_iter().map(|(id, at)| (at, whole.contains(id.as_str())));
        self.damaged = damaged.collect();
        self.lacking = self.lacking(&own, has);
    }

    /// Looks which of the lines of a notes file speak of another folder than the one it lies in.
    fn came_along(&mut self, path: &Path, lines: impl Iterator<Item = usize>) {
        let folder = path.parent().and_then(|folder| folder.strip_prefix(&self.store.root).ok());
        let folder = folder.unwrap_or(Path::new("")).to_string_lossy().into_owned();
        for line in lines.filter_map(|at| self.lines.get(at)).map(|noted| &noted.line) {
            let named = line.get("file").split('/').next().unwrap_or_default();
            if !named.is_empty() && named != folder {
                self.along.entry(line.id.clone()).or_default().insert(folder.clone());
            }
        }
    }

    /// The other originals that a line tells of: those at the same path below the folders that
    /// brought it along.
    pub fn also<'s>(&'s self, line: &'s Line) -> impl Iterator<Item = Original> + 's {
        let rest = line.get("file").split_once('/').map_or("", |(_, rest)| rest);
        let folders = self.along.get(&line.id).into_iter().flatten();
        let paths = folders.filter_map(move |folder| Original::read(&join_path(folder, rest)));
        paths.filter(|at| self.files.contains(at))
    }

    /// What the notes of this computer in the places have and their second copy lacks, and the
    /// other way round: the lines for each file.
    fn lacking(&self, own: &str, [places, twins]: [BTreeMap<usize, String>; 2]) -> Lacking {
        let mut lacking: BTreeMap<PathBuf, String> = BTreeMap::new();
        let gone = places.iter().filter(|(at, _)| !twins.contains_key(*at));
        let mut gone: Vec<(&usize, &String)> = gone.collect();
        // They come from the files of several places: by their times, and in their order.
        let time = |at: usize| self.lines.get(at).map(|noted| noted.below.min(noted.line.at));
        gone.sort_by_key(|(at, _)| time(**at));
        for (_, text) in gone {
            let path = self.store.root.join(NOTES).join(own);
            lacking.entry(path).or_default().push_str(&format!("{text}\n"));
        }
        for (at, text) in twins.iter().filter(|(at, _)| !places.contains_key(*at)) {
            let file = self.lines.get(*at).map(|noted| self.file_of(Some(&noted.line)));
            let folder = file.unwrap_or_default().split('/').next().unwrap_or_default();
            let folder = self.store.root.join(folder);
            if !folder.ends_with(&self.store.root) && folder.is_dir() {
                lacking.entry(folder.join(own)).or_default().push_str(&format!("{text}\n"));
            }
        }
        lacking.into_iter().collect()
    }

    /// The lines of which nobody knows any more what they told: neither a name nor a time that
    /// is asked for can be relied on fully then.
    pub fn torn(&self) -> Vec<Missed> {
        let torn = self.damaged.iter().filter(|(_, has_twin)| !has_twin);
        torn.map(|(at, _)| Missed::new(at, "this line of the notes is damaged")).collect()
    }

    /// The line with these digits.
    pub fn line(&self, id: &str) -> Option<&Line> {
        self.lines.iter().map(|noted| &noted.line).find(|line| line.id == id)
    }

    /// The path of which a line speaks; if it calls another line wrong, the path of which that
    /// one speaks. Empty: there is none.
    pub fn file_of<'s>(&'s self, mut line: Option<&'s Line>) -> &'s str {
        while let Some(one) = line.filter(|line| line.get("file").is_empty()) {
            line = self.line(one.get("line"));
        }
        line.map(|line| line.get("file")).unwrap_or_default()
    }
}

/// Whether a notes file is of the computer whose own is called like that. It is known by its
/// four digits, whatever its name was, and whatever a sync service wrote behind them.
fn is_of(path: &Path, own: &str) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let digits = own.rfind('-').and_then(|at| own.get(at..)?.split('.').next());
    let mut behind = digits.into_iter().flat_map(|digits| name.split(digits).skip(1));
    behind.any(|behind| !behind.starts_with(char::is_alphanumeric))
}
