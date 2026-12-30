//! Reads the notes of a store. There may be a hundred thousand lines, each of them in two files,
//! while a question is mostly about one thing. So all lines are looked at, a few at a time; what
//! is kept of each is of what it speaks and where it stands; and only those that matter to the
//! question are held whole.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hasher;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::iter;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use crate::answer::Missed;
use crate::bytes::open_plain;
use crate::day::Moment;
use crate::each;
use crate::name::{Original, Place};
use crate::note::{Kind, Line, id_in};
use crate::scope::{Scope, bare};
use crate::store::{NOTES, Store, own_notes};

/// So much of a notes file is one piece of work, and so much of it is read at a time.
const PART: usize = 256 << 10;
const ROOM: usize = 64 << 10;
/// So many parts are seen before their lines are taken in: or else all would be held twice.
const PARTS: usize = 64;
/// So many lines are read whole in one piece of work.
const LINES: usize = 1000;

/// A line of notes, and what its files tell of it.
#[derive(Debug)]
pub struct Noted {
    pub line: Line,
    /// This computer wrote it.
    pub is_own: bool,
    /// The earliest time that stands in a line below it: in each file that has it, or else the
    /// clock was not wrong, and somebody put the file together again.
    pub below: Moment,
    /// The folders in whose notes it stands, by their numbers. None: only the second copy of
    /// the notes has it.
    pub folders: Vec<usize>,
}

/// The names of the originals in each place, each with a `/` behind it: so they take the least
/// memory.
pub type Files = BTreeMap<Place, String>;

/// What is known of a line that is not held. Of names only hashes are kept: if two were the same
/// by chance, more would be held than has to be.
#[derive(Debug)]
pub struct Sight {
    pub id: u64,
    at: Moment,
    /// The digits of the original that it names, or 0; that one's own name; and its place, by its
    /// number.
    pub digits: u64,
    pub file: u64,
    pub place: u32,
    /// The name that was given; and what was told of where it is from. 0: nothing.
    pub name: u64,
    pub from: u64,
    /// It is held whatever is asked: a mistake, a line that names the errors of a command, one
    /// that is ahead of now, or one of a newer evid.
    pub is_odd: bool,
    /// Where it stands first: the notes file by its number, the first byte there, how many.
    path: u32,
    start: u64,
    len: u32,
}

/// A part of a notes file: all lines that begin in it.
struct Part<'p> {
    path: &'p Path,
    number: u32,
    from: u64,
    to: u64,
}

/// What was seen in a part.
#[derive(Default)]
struct Seen {
    whole: Vec<Sight>,
    /// Lines that do not fit their id: that one, and the number of the line in this part.
    damaged: Vec<(String, usize)>,
    /// How many lines there are, also empty ones.
    count: usize,
    places: Vec<String>,
    web: BTreeSet<String>,
    why: Option<String>,
}

/// Texts by their numbers.
#[derive(Debug, Default)]
pub struct Numbered {
    pub texts: Vec<String>,
    numbers: HashMap<String, u32>,
}

impl Numbered {
    pub fn number(&mut self, text: &str) -> u32 {
        if let Some(number) = self.numbers.get(text) {
            return *number;
        }
        let number = self.texts.len() as u32;
        self.texts.push(text.to_owned());
        self.numbers.insert(text.to_owned(), number);
        number
    }

    fn text(&self, number: u32) -> &str {
        self.texts.get(number as usize).map(String::as_str).unwrap_or_default()
    }
}

/// What the files tell of a line: `below` and `is_own` as `Noted` has them, and the last file in
/// which it was, by its number.
#[derive(Debug)]
struct Known {
    below: Moment,
    is_own: bool,
    path: u32,
}

/// All lines of all notes files, each once, in the order in which the files have them. A line is
/// known by its number there.
#[derive(Debug, Default)]
pub struct Notes {
    paths: Vec<PathBuf>,
    pub sights: Vec<Sight>,
    known: Vec<Known>,
    /// The number of each line, by its id.
    numbers: HashMap<u64, u32>,
    /// Each line with a folder in whose notes it stands, and the place there of which it tells;
    /// and where those of each line begin among these.
    stands: Vec<(u32, u32, u32)>,
    begins: Vec<usize>,
    /// The folders with notes in them.
    pub folders: Vec<String>,
    pub places: Numbered,
    /// How big the files were when they were read.
    pub sizes: BTreeMap<PathBuf, u64>,
    /// Lines that do not fit their id: where they stand, and whether a twin of one is whole.
    pub damaged: Vec<(String, bool)>,
    /// What one of the two notes files of this computer lacks of the other: the file, the lines.
    lacking: BTreeMap<PathBuf, Vec<u32>>,
    /// Those of the addresses that were asked about from which something came.
    pub web: BTreeSet<String>,
    pub missed: Vec<Missed>,
}

impl Notes {
    /// Looks at all lines of these files.
    pub fn read(store: &Store, paths: Vec<PathBuf>, scope: &Scope) -> Notes {
        let mut notes = Notes::default();
        let size = |path: &PathBuf| {
            let seen = open_plain(path).ok().and_then(|file| file.metadata().ok());
            seen.map_or(0, |seen| seen.len())
        };
        let mut parts = Vec::new();
        for ((path, size), number) in paths.iter().zip(each(&paths, size)).zip(0..) {
            // One that cannot be read, or has nothing in it, is one part too: there it is said.
            let from = (0..size.max(1)).step_by(PART);
            let part = |from| Part { path, number, from, to: size.min(from + PART as u64) };
            parts.extend(from.map(part));
            notes.sizes.insert(path.clone(), size);
        }
        let seen = parts.chunks(PARTS).flat_map(|some| {
            let seen = each(some, |part| see(part, &scope.web));
            some.iter().map(|part| part.number).zip(seen)
        });
        let mut seen = seen.peekable();
        let (own, mut damaged) = (own_notes(), Vec::new());
        // The lines of this computer in the places, and in the second copy.
        let mut has = [Vec::new(), Vec::new()];
        for (path, number) in paths.iter().zip(0..) {
            let parts = iter::from_fn(|| seen.next_if(|(part, _)| *part == number));
            let parts = parts.map(|(_, seen)| seen);
            let lines = notes.take(path, number, parts, &mut damaged);
            let is_own = is_of(path, &own);
            let mut below = Moment::LAST;
            for line in lines.iter().rev() {
                let (Some(sight), Some(known)) =
                    (notes.sights.get(*line as usize), notes.known.get_mut(*line as usize))
                else {
                    continue;
                };
                known.below = known.below.max(below);
                known.is_own |= is_own;
                below = below.min(sight.at);
            }
            let is_twin = path.parent().is_some_and(|folder| folder.ends_with(NOTES));
            if !is_twin {
                notes.stand(store, path, &lines);
            }
            if let Some(has) = has.get_mut(usize::from(is_twin)).filter(|_| is_own) {
                has.extend(lines);
            }
        }
        notes.stands.sort_unstable();
        notes.stands.dedup();
        let mut begin = 0;
        for line in 0..=notes.sights.len() as u32 {
            let rest = notes.stands.get(begin..).unwrap_or_default().iter();
            begin += rest.take_while(|(one, ..)| *one < line).count();
            notes.begins.push(begin);
        }
        let is_whole = |id: &str| notes.numbers.contains_key(&digits(id));
        notes.damaged = damaged.into_iter().map(|(id, at)| (at, is_whole(&id))).collect();
        notes.paths = paths;
        has.iter_mut().for_each(|lines| lines.sort_unstable());
        notes.lack(store, &own, &has);
        notes
    }

    /// Takes in what was seen of one file, and gives its lines: each where it stands first.
    fn take(
        &mut self,
        path: &Path,
        number: u32,
        parts: impl Iterator<Item = Seen>,
        damaged: &mut Vec<(String, String)>,
    ) -> Vec<u32> {
        let (mut lines, mut above, mut why) = (Vec::new(), 0, None);
        for part in parts {
            let places: Vec<u32> = part.places.iter().map(|one| self.places.number(one)).collect();
            for sight in part.whole {
                let next = self.sights.len() as u32;
                let line = *self.numbers.entry(sight.id).or_insert(next);
                if line == next {
                    let place = places.get(sight.place as usize).copied().unwrap_or_default();
                    self.sights.push(Sight { place, ..sight });
                    self.known.push(Known { below: Moment::FIRST, is_own: false, path: number });
                } else if let Some(known) = self.known.get_mut(line as usize) {
                    if known.path == number {
                        continue;
                    }
                    known.path = number;
                }
                lines.push(line);
            }
            let at = |number: usize| format!("{}:{}", path.display(), above + number);
            damaged.extend(part.damaged.into_iter().map(|(id, number)| (id, at(number))));
            above += part.count;
            self.web.extend(part.web);
            why = why.or(part.why);
        }
        self.missed.extend(why.map(|why| Missed::new(path.display(), why)));
        lines
    }

    /// Notes in which folder these lines stand, and of which places they tell there: of the one
    /// that a line names, or of the same one below that folder, if it was renamed or copied.
    fn stand(&mut self, store: &Store, path: &Path, lines: &[u32]) {
        let folder = path.parent().and_then(|folder| folder.strip_prefix(&store.root).ok());
        let folder = folder.unwrap_or(Path::new("")).to_string_lossy().into_owned();
        let known = self.folders.iter().position(|one| *one == folder);
        let number = known.unwrap_or(self.folders.len()) as u32;
        let mut told: HashMap<u32, u32> = HashMap::new();
        for line in lines {
            let Some(named) = self.sight(*line).map(|sight| sight.place) else { continue };
            let place = *told.entry(named).or_insert_with(|| {
                let place = self.places.text(named);
                let (first, rest) = place.split_once('/').unwrap_or((place, ""));
                let slash = if rest.is_empty() { "" } else { "/" };
                let there = format!("{folder}{slash}{rest}");
                if first == folder { named } else { self.places.number(&there) }
            });
            self.stands.push((*line, number, place));
        }
        if known.is_none() {
            self.folders.push(folder);
        }
    }

    /// Finds what the notes of this computer in the places have and their second copy lacks, and
    /// the other way round.
    fn lack(&mut self, store: &Store, own: &str, [places, twins]: &[Vec<u32>; 2]) {
        let lacks = |one: &[u32], all: &[u32]| -> Vec<u32> {
            let mut gone: Vec<u32> = one.to_vec();
            gone.retain(|line| all.binary_search(line).is_err());
            gone.dedup();
            gone
        };
        let mut gone = lacks(places, twins);
        // They come from the files of several places: by their times, and in their order.
        let time =
            |line: &u32| Some(self.known.get(*line as usize)?.below.min(self.sight(*line)?.at));
        gone.sort_by_key(time);
        if !gone.is_empty() {
            self.lacking.insert(store.root.join(NOTES).join(own), gone);
        }
        for line in lacks(twins, places) {
            let place = self.sight(line).map(|sight| self.places.text(sight.place));
            let folder = place.and_then(|place| place.split('/').next()).unwrap_or_default();
            let there = store.root.join(folder);
            if !folder.is_empty() && there.is_dir() {
                self.lacking.entry(there.join(own)).or_default().push(line);
            }
        }
    }

    /// The lines that each file lacks, as they have to be added there.
    pub fn lacking(&self) -> Vec<(PathBuf, String)> {
        let texts = |lines: &Vec<u32>| {
            let lines = lines.chunks(LINES * 10).flat_map(|some| self.lines(some)).flatten();
            lines.map(|line| format!("{}\n", line.text())).collect()
        };
        self.lacking.iter().map(|(path, lines)| (path.clone(), texts(lines))).collect()
    }

    /// Reads some lines whole. One that is nothing was changed since it was seen.
    fn lines(&self, lines: &[u32]) -> Vec<Option<Line>> {
        let path = |line: &u32| self.sight(*line).map(|sight| sight.path as usize);
        let parts = lines.chunk_by(|a, b| path(a) == path(b));
        let parts: Vec<&[u32]> = parts.flat_map(|part| part.chunks(LINES)).collect();
        let read = |part: &&[u32]| -> Vec<Option<Line>> {
            let path = part.first().and_then(path).and_then(|path| self.paths.get(path));
            let file = path.and_then(|path| open_plain(path).ok());
            let read = |line: &u32| {
                let (sight, file) = (self.sight(*line)?, file.as_ref()?);
                let mut bytes = vec![0; sight.len as usize];
                file.read_exact_at(&mut bytes, sight.start).ok()?;
                let line = Line::read(str::from_utf8(&bytes).ok()?)?;
                Some(line).filter(|line| digits(line.id()) == sight.id)
            };
            part.iter().map(read).collect()
        };
        each(&parts, read).into_iter().flatten().collect()
    }

    /// Holds some lines whole, and says so if one of them was changed since it was seen.
    pub fn hold(&mut self, lines: &[u32]) -> Vec<Noted> {
        let (mut held, mut changed) = (Vec::with_capacity(lines.len()), BTreeSet::new());
        for (number, line) in lines.iter().zip(self.lines(lines)) {
            let Some(known) = self.known.get(*number as usize) else { continue };
            let folders = self.standing(*number).iter().map(|(_, folder, _)| *folder as usize);
            let (is_own, below, folders) = (known.is_own, known.below, folders.collect());
            match line {
                Some(line) => held.push(Noted { line, is_own, below, folders }),
                None => changed.extend(self.sight(*number).map(|sight| sight.path)),
            }
        }
        let changed = changed.into_iter().filter_map(|path| self.paths.get(path as usize));
        let why = "it was changed while it was read";
        self.missed.extend(changed.map(|path| Missed::new(path.display(), why)));
        held
    }

    pub fn sight(&self, line: u32) -> Option<&Sight> {
        self.sights.get(line as usize)
    }

    /// Where a line stands.
    fn standing(&self, line: u32) -> &[(u32, u32, u32)] {
        let begin = |line: usize| self.begins.get(line).copied().unwrap_or_default();
        let line = line as usize;
        self.stands.get(begin(line)..begin(line + 1)).unwrap_or_default()
    }

    /// The places of which a line tells, by their numbers: in the folders where it stands, or
    /// else the one that it names.
    pub fn told(&self, line: u32) -> impl Iterator<Item = u32> {
        let told = self.standing(line);
        let named = self.sight(line).filter(|_| told.is_empty()).map(|sight| sight.place);
        told.iter().map(|(.., place)| *place).chain(named)
    }

    /// Whether a line names each of these files.
    pub fn names(&self, files: &Files) -> bool {
        let named = self.sights.iter().map(|sight| (self.places.text(sight.place), sight.file));
        let named: HashSet<(&str, u64)> = named.collect();
        files.iter().all(|(place, names)| {
            let mut names = names.split_terminator('/');
            names.all(|name| named.contains(&(place.as_str(), hash(name))))
        })
    }

    /// The places of what lines name, and is not among these files.
    pub fn gone(&self, files: &Files) -> BTreeSet<Place> {
        let there = files.iter().flat_map(|(place, names)| {
            names.split_terminator('/').map(|name| (place.as_str(), hash(name)))
        });
        let there: HashSet<(&str, u64)> = there.collect();
        let place = |sight: &Sight| (self.places.text(sight.place), sight.file);
        let gone = self.sights.iter().filter(|sight| sight.digits != 0);
        gone.map(place).filter(|at| !there.contains(at)).map(|(at, _)| Place::there(at)).collect()
    }
}

/// Looks at the lines that begin in a part of a notes file.
fn see(part: &Part, web: &BTreeSet<String>) -> Seen {
    let (mut seen, mut places) = (Seen::default(), Numbered::default());
    let now = Moment::now();
    let read = each_line(part, &mut |start, text| {
        seen.count += 1;
        if text.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(text);
        let Some(line) = Line::read(&text) else {
            return seen.damaged.push((id_in(&text).to_owned(), seen.count));
        };
        let named = line.get("file");
        let (digits_of, file, place) = match Original::read(named) {
            Some(at) => {
                let own = named.rsplit('/').next().unwrap_or_default();
                (hash(&at.file.digits), hash(own), at.place)
            }
            None => (0, 0, Place::there(named.trim_end_matches('/'))),
        };
        let from = line.get("from");
        if !web.is_empty() {
            seen.web.extend(from.split_whitespace().map(bare).filter(|one| web.contains(one)));
        }
        let is_known = line.kind == Kind::Came && line.strange().next().is_none();
        seen.whole.push(Sight {
            id: digits(line.id()),
            at: line.at,
            digits: digits_of,
            file,
            place: places.number(place.as_str()),
            name: hash(line.get("name")),
            from: hash(from),
            is_odd: !is_known || line.at > now || line.has("errors"),
            path: part.number,
            start,
            len: text.len() as u32,
        });
    });
    seen.places = places.texts;
    seen.why = read.err();
    seen
}

/// Gives the lines that begin in a part, each with its first byte in the file, and without its
/// end.
fn each_line(part: &Part, each: &mut dyn FnMut(u64, &[u8])) -> Result<(), String> {
    let mut file = open_plain(part.path).map_err(|why| why.to_string())?;
    let told = |why: io::Error| why.to_string();
    // The line that goes over the border belongs to the part before.
    let mut start = part.from.saturating_sub(1);
    file.seek(SeekFrom::Start(start)).map_err(told)?;
    let (mut file, mut line) = (BufReader::with_capacity(ROOM, file), Vec::new());
    if part.from > 0 {
        start += file.skip_until(b'\n').map_err(told)? as u64;
    }
    while start < part.to {
        line.clear();
        let read = file.read_until(b'\n', &mut line).map_err(told)?;
        if read == 0 {
            break;
        }
        let text = line.strip_suffix(b"\n").map(|text| text.strip_suffix(b"\r").unwrap_or(text));
        each(start, text.unwrap_or(&line));
        start += read as u64;
    }
    Ok(())
}

/// A number for a text, the same for the same one; 0 for none.
pub fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(text.as_bytes());
    if text.is_empty() { 0 } else { hasher.finish() }
}

/// The number that 16 digits are.
pub fn digits(text: &str) -> u64 {
    u64::from_str_radix(text, 16).unwrap_or_default()
}

/// Whether a notes file is of the computer whose own is called like that. It is known by its
/// four digits, whatever its name was, and whatever a sync service wrote behind them.
fn is_of(path: &Path, own: &str) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let digits = own.rfind('-').and_then(|at| own.get(at..)?.split('.').next());
    let mut behind = digits.into_iter().flat_map(|digits| name.split(digits).skip(1));
    behind.any(|behind| !behind.starts_with(char::is_alphanumeric))
}
