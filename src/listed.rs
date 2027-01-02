//! What an original says of bytes that are held elsewhere, if it is what `shasum -a 256` prints:
//! on each line a hash, and the path of the file that had it. That path is looked at, but it only
//! leads: the digits decide, and the store may have the bytes itself.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::bytes::{self, NotRead, Prefix, open_plain};
use crate::name::Original;
use crate::note::Line;
use crate::scope::Scope;
use crate::shelf::Shelf;
use crate::store::{Store, root_of};
use crate::story::{Story, Thing};
use crate::tell::Not;

/// A file that a list names, and what is to be said of its bytes: that they are there still, or
/// that the store has them; or why not.
pub struct Listed {
    pub path: String,
    pub found: Result<String, Not>,
}

/// What came of each file that was looked at, by its path and its hash. Many lists may name it, as
/// the versions of one do, and it is read once.
#[derive(Default)]
pub struct Looked(Mutex<BTreeMap<(OsString, String), Look>>);

/// Whoever comes first looks, and the others wait for that.
type Look = Arc<OnceLock<Result<(), Not>>>;

impl Looked {
    fn look(&self, path: &Path, hash: &Prefix) -> Result<(), Not> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let one = Arc::clone(all.entry((path.into(), hash.to_string())).or_default());
        drop(all);
        let look = || bytes::open_behind(path, hash).map(drop).map_err(Not::from);
        one.get_or_init(look).clone()
    }
}

/// Each path of a list with the hash of the bytes that lay there; of what is no list, none. Empty
/// lines say nothing.
pub fn hashes(story: &Story, thing: &Thing) -> Vec<(Prefix, String)> {
    let (path, mut head) = (story.path(thing), Vec::new());
    let is_short = thing.size() > 66 && thing.size() < 16 << 20;
    let file = open_plain(&path).ok().filter(|_| is_short);
    drop(file.map(|file| file.take(4096).read_to_end(&mut head)));
    // Hardly anything is such a list. Its first word says so, before all of it is read.
    let head = String::from_utf8_lossy(&head);
    let first = head.trim_start().trim_start_matches('\\').split(' ').next();
    let is_list = first.is_some_and(|first| first.len() == 64 && Prefix::parse(first).is_some());
    let bytes = is_list.then(|| bytes::read(&path, &thing.at.file.prefix()).ok());
    let text = bytes.flatten().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
    let line = |line: &str| {
        // Before a line with a backslash or a line end in its path stands one more.
        let (line, is_plain) = line.strip_prefix('\\').map_or((line, true), |line| (line, false));
        let (hash, path) = line.split_at_checked(64)?;
        let path = path.strip_prefix("  ").or(path.strip_prefix(" *"))?;
        let meant = || path.replace("\\\\", "\0").replace("\\n", "\n").replace("\\r", "\r");
        let path = if is_plain { path.to_owned() } else { meant().replace('\0', "\\") };
        Some((Prefix::parse(hash)?, path))
    };
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines.map(line).collect::<Option<_>>().unwrap_or_default()
}

/// The originals of the store that may have bytes with these hashes, by their names alone: under
/// the digits of each.
pub fn in_store<'h>(
    story: &Story,
    hashes: impl Iterator<Item = &'h Prefix>,
) -> BTreeMap<String, Vec<Original>> {
    let digits: BTreeSet<String> = hashes.map(|hash| hash.short().to_owned()).collect();
    let all = if digits.is_empty() { Vec::new() } else { story.shelf.lying(&digits) };
    let mut there = BTreeMap::<String, Vec<Original>>::new();
    for one in all {
        there.entry(one.file.digits.clone()).or_default().push(one);
    }
    there
}

/// The files that a list names, each looked at. One that was called a mistake promises nothing.
pub fn files(story: &Story, thing: &Thing, looked: &Looked) -> Vec<Listed> {
    let all = if thing.is_mistake() { Vec::new() } else { hashes(story, thing) };
    if all.is_empty() {
        return Vec::new();
    }
    // The same list may have come from several folders: it speaks of each that is there.
    let known = starts(thing);
    let there = known.iter().filter(|(folder, _)| folder.is_dir()).cloned();
    let mut folders: Vec<(PathBuf, bool)> = there.collect();
    if folders.is_empty() {
        folders.extend(thing.last().map(starts_at));
    }
    let whole = [(PathBuf::from("/"), false)];
    let unseen = |why: String| Err(Not::from(NotRead::Unseen(why)));
    let mut seen = Vec::new();
    for (hash, path) in &all {
        let from = if Path::new(path).is_absolute() { whole.as_slice() } else { &folders };
        for (folder, is_guess) in from {
            let there = folder.join(path);
            let found = if *is_guess && matches!(there.try_exists(), Ok(false)) {
                let folder = folder.display();
                unseen(format!("it is not in {folder}, and nothing says from where"))
            } else {
                looked.look(&there, hash).map(|()| "the same".to_owned())
            };
            seen.push((hash, if known.len() > 1 { there } else { PathBuf::from(path) }, found));
        }
        if from.is_empty() {
            let why = "no note tells in which folder it lay".to_owned();
            seen.push((hash, PathBuf::from(path), unseen(why)));
        }
    }
    let lacking = seen.iter().filter(|(.., found)| found.is_err()).map(|(hash, ..)| *hash);
    let (own, store) = (in_store(story, lacking), &story.shelf.store);
    let own = |hash: &Prefix| {
        let mut own = own.get(hash.short()).into_iter().flatten();
        let one = own.find(|one| bytes::open(&one.path(&store.root), hash).is_ok())?;
        Some(format!("its digits lead to {}", store.cite(one)))
    };
    let listed = |(hash, path, found): (&Prefix, PathBuf, Result<String, Not>)| {
        // A name with a line end in it may not pass for a second line.
        let path = path.to_string_lossy();
        let is_plain = !path.contains(char::is_control);
        let path = if is_plain { path.into_owned() } else { format!("{path:?}") };
        Listed { path, found: found.or_else(|not| own(hash).ok_or(not)) }
    };
    seen.into_iter().map(listed).collect()
}

/// The folders at which the paths of a list start, and whether that is only a guess. If it was
/// handed over from a store, the notes there tell from where it had come, and so on from store to
/// store: also those of a copy that was called a mistake since.
fn starts(thing: &Thing) -> BTreeSet<(PathBuf, bool)> {
    let digits = &thing.at.file.digits;
    let mut next: Vec<(PathBuf, bool)> =
        thing.looks.iter().map(|look| starts_at(look.line)).collect();
    let (mut all, mut stored, mut stores) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    while let Some((folder, is_guess)) = next.pop() {
        let Some(store) = root_of(&folder).filter(|_| is_guess).map(Path::to_owned) else {
            all.insert((folder, is_guess));
            continue;
        };
        stored.insert((folder, is_guess));
        if stores.insert(store.clone()) {
            let scope = Scope { digits: [digits.clone()].into(), ..Scope::default() };
            let shelf = Shelf::read(&Store::new(store), &scope);
            let story = Story::of(&shelf);
            let looks = story.with_digits(digits).flat_map(|one| &one.looks);
            let wrong = story.with_digits(digits).flat_map(|one| &one.wrong);
            let lines = looks.map(|look| look.line).chain(wrong.map(|(line, _)| *line));
            next.extend(lines.map(starts_at));
        }
    }
    if all.is_empty() { stored } else { all }
}

/// Where the program ran that printed a list, if evid ran it. Of one that came as a file, as is
/// said beside it, or through a pipe nobody knows that folder, and mostly it is the one where the
/// list lay, or where evid ran.
fn starts_at(line: &Line) -> (PathBuf, bool) {
    let folder = Path::new(line.get("path"));
    let is_file = !line.get("dated").is_empty();
    let folder = if is_file { folder.parent().unwrap_or(folder) } else { folder };
    (folder.to_owned(), line.list("ran").is_empty())
}
