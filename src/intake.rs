//! Takes things in: finds the files that are meant, stages them, gives each the name that
//! its bytes say, and writes the notes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use memchr::memmem;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::answer::Missed;
use crate::bytes::{
    self, ELSEWHERE, Failed, Placed, Staged, is_placeholder, is_temporary, open_plain,
};
use crate::day::Moment;
use crate::name::{FileName, Original, Place, clean, with};
use crate::note::{CUT, Kind, Line};
use crate::scope::Scope;
use crate::shelf::Shelf;
use crate::store::{FOLDER, NOTES, Store, own_notes, root_of};

/// What the caller says of all that he hands over in one call.
#[derive(Debug, Clone, Default)]
pub struct Told {
    pub from: String,
    pub when: String,
    /// The words relied on.
    pub quotes: Vec<String>,
}

/// A thing that was read whole, and has no name in the store yet.
pub struct Handed {
    pub staged: Staged,
    pub place: Place,
    /// The name that it was given, for the note; and the one from which its own is made, which
    /// also says how a command ended.
    pub name: String,
    pub shown: String,
    /// What else evid saw of it, as it stands in the note.
    pub seen: Vec<(&'static str, Value)>,
}

impl Handed {
    /// Where it will lie: its bytes say so, and the name that it was given.
    pub fn at(&self) -> Original {
        let file = FileName::new(&self.shown, self.staged.hash().short().as_str());
        Original { place: self.place.clone(), file }
    }
}

/// A thing that is there for good.
pub struct Stored {
    pub at: Original,
    /// The name under which it came this time.
    pub name: String,
    pub size: u64,
    /// Nothing lay at its path before.
    pub is_new: bool,
}

/// What came of storing some things.
#[derive(Default)]
pub struct Put {
    pub stored: Vec<Stored>,
    /// Those that got no name, with the reason; their bytes are staged still.
    pub refused: Vec<(Handed, String)>,
    /// Those that lie there, but without a note, or perhaps not for good.
    pub unsure: Vec<Missed>,
}

/// What a look for files brought.
#[derive(Default)]
pub struct Files {
    pub found: Vec<(PathBuf, Place)>,
    pub missed: Vec<Missed>,
    /// What is no plain file, and what it is: it is named and left alone.
    pub passed: Vec<(PathBuf, &'static str)>,
}

impl Files {
    /// Each file once for each place, however it was written.
    pub fn once(&mut self) {
        let mut known = BTreeSet::new();
        let whole = |path: &Path| std::path::absolute(path).unwrap_or(path.to_owned());
        self.found.retain(|(path, place)| known.insert((whole(path), place.clone())));
    }

    /// Finds the files that a path means, each with the place that it goes to: a folder
    /// stands for all files in it, and its folders for places. Below what was named, a link
    /// to a folder is not followed; and neither a store nor a repository is stored.
    pub fn find(&mut self, path: &Path, place: &Place) {
        let from = self.passed.len();
        self.walk(path, place);
        // What was asked for by its own name is not passed over in a side note.
        let named = self.passed.extract_if(from.., |(passed, _)| passed == path);
        let named = named.map(|(path, what)| Missed::new(path.display(), format!("it is {what}")));
        self.missed.extend(named);
    }

    /// Leaves what an evid has not named yet that is at work: it will do that itself.
    pub fn leave_unnamed(&mut self) {
        let is_unnamed = |(path, _): &mut (PathBuf, Place)| {
            cut_in(path).iter().any(|store| bytes::is_at_work(store))
        };
        let why = "an evid is at work and may still be writing it: add it when that one is done";
        let left = self.found.extract_if(.., is_unnamed);
        self.missed.extend(left.map(|(path, _)| Missed::new(path.display(), why)));
    }

    fn walk(&mut self, path: &Path, place: &Place) {
        let is_own = |path: &Path| path.ends_with(FOLDER) || path.ends_with(".git");
        let entries = match fs::metadata(path) {
            Ok(seen) if seen.is_file() => return self.found.push((path.to_owned(), place.clone())),
            Ok(seen) if !seen.is_dir() => {
                return self.passed.push((path.to_owned(), bytes::called(seen.file_type())));
            }
            Ok(_) if is_own(path) => {
                return self.passed.push((path.to_owned(), "a store or a repository"));
            }
            Ok(_) => fs::read_dir(path).and_then(Iterator::collect::<Result<Vec<_>, _>>),
            Err(refused) => Err(refused),
        };
        let mut entries = match entries {
            Ok(entries) => entries,
            Err(refused) => return self.missed.push(Missed::new(path.display(), refused)),
        };
        entries.sort_by_key(fs::DirEntry::file_name);
        for path in entries.iter().map(fs::DirEntry::path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match (path.is_dir(), path.is_symlink()) {
                (true, _) if is_own(&path) => {}
                (true, true) => self.passed.push((path, "a link to a folder")),
                (true, false) => self.walk(&path, &place.join(&clean(&name))),
                (false, _) => self.walk(&path, place),
            }
        }
    }
}

/// The stores in which a storing that was cut short left this file, by its own path and by its real
/// one; none, if it is no such file. What has such a name elsewhere is somebody's own: through `..`,
/// or a link in a store, a path leads out of the store that it names.
fn cut_in(path: &Path) -> Vec<PathBuf> {
    if !path.file_name().is_some_and(is_temporary) {
        return Vec::new();
    }
    let (named, Ok(real)) = (std::path::absolute(path).ok(), fs::canonicalize(path)) else {
        return Vec::new();
    };
    let holds = |store: &&Path| fs::canonicalize(store).is_ok_and(|store| real.starts_with(store));
    let named = named.as_deref().and_then(root_of).filter(holds);
    named.into_iter().chain(root_of(&real)).map(Path::to_owned).collect()
}

/// Opens a file that somebody named, through a link too, if its bytes are on this computer.
pub fn opened(path: &Path) -> Result<(File, Metadata), String> {
    let seen = fs::metadata(path).map_err(|why| why.to_string())?;
    if is_placeholder(&seen) {
        return Err(ELSEWHERE.to_owned());
    }
    Ok((File::open(path).map_err(|why| why.to_string())?, seen))
}

/// Reads a file whole into the folder of its place. What a storing left that was cut short is
/// taken as it lies.
pub fn file(store: &Store, path: &Path, place: &Place, name: &str) -> Result<Handed, String> {
    let why = |refused: io::Error| refused.to_string();
    let (mut source, before) = opened(path)?;
    let own = path.file_name().unwrap_or_default();
    let is_cut = !cut_in(path).is_empty();
    let staged = if is_cut {
        bytes::adopt(path).map_err(why)?
    } else {
        let staged = bytes::stage(&place.folder(&store.root), &mut source);
        staged.map_err(|not| not.to_string())?
    };
    let after = fs::metadata(path).map_err(why)?;
    let look = |seen: &Metadata| (seen.len(), seen.mtime(), seen.mtime_nsec());
    if look(&before) != look(&after) || staged.size() != after.len() {
        let changed = "it changed while it was read".to_owned();
        return Err(if is_cut { changed } else { bytes::discarded(staged, changed) });
    }
    let own: String = own.to_string_lossy().nfc().collect();
    // An original that is handed over again is taken by the name before its digits.
    // A picture that is called by its digits alone is called so: without them it had no name.
    let old = FileName::read(&own).filter(|old| !old.stem.is_empty());
    let old = old.filter(|old| old.prefix().fits(&staged.hash()));
    let own = old.map_or(own, |old| old.given());
    let own = if is_cut { "" } else { own.as_str() };
    let name = if name.is_empty() { own } else { name }.to_owned();
    let shown = if is_cut { with(&name, "CUT") } else { name.clone() };
    let lay = std::path::absolute(path).map_err(why)?.to_string_lossy().into_owned();
    let dated = after.modified().ok().and_then(Moment::of).map(|dated| dated.text());
    let mut seen = vec![("path", lay.into()), ("dated", dated.into())];
    seen.extend(is_cut.then(|| ("exit", CUT.into())));
    Ok(Handed { staged, place: place.clone(), shown, name, seen })
}

/// Stores what was handed over: names for all of it, then the notes. `relied` tells of things that
/// have a name which of the words relied on are noted with each.
pub fn put(
    store: &Store,
    handed: Vec<Handed>,
    told: &Told,
    relied: &mut dyn FnMut(&[Stored]) -> Vec<Vec<String>>,
) -> Put {
    let (mut put, mut staged, mut rest) = (Put::default(), Vec::new(), Vec::new());
    for mut one in handed {
        let folder = one.place.folder(&store.root);
        match in_its_folder(&folder, one.staged) {
            Ok(there) => one.staged = there,
            Err((left, why)) => {
                put.refused.push((Handed { staged: left, ..one }, why));
                continue;
            }
        }
        let (at, hash, size) = (one.at(), one.staged.hash(), one.staged.size());
        staged.push((one.staged, at.path(&store.root)));
        rest.push((at, hash, size, one.name, one.shown, one.seen));
    }
    let (mut noted, mut notes) = (Vec::new(), Vec::new());
    for (placed, one) in bytes::place_all(&store.root, staged).into_iter().zip(rest) {
        let (mut at, hash, size, name, shown, seen) = one;
        let is_new = matches!(placed, Placed::New(_));
        let refused = match placed {
            Placed::New(_) => None,
            Placed::Unconfirmed(failed) => {
                put.unsure.push(Missed::new(store.cite(&at), failed));
                continue;
            }
            Placed::Not(staged, failed) => Some((staged, failed.to_string())),
            Placed::Taken(staged) => match bytes::open(&at.path(&store.root), &hash.whole()) {
                Ok(_) => {
                    // A disk that takes `Anna` for `anna` has it under the name that came first.
                    let there = fs::canonicalize(at.path(&store.root)).ok();
                    let there = there.and_then(|path| Some(path.file_name()?.to_str()?.to_owned()));
                    at.file = there.and_then(|name| FileName::read(&name)).unwrap_or(at.file);
                    let left = staged.discard().err();
                    put.unsure.extend(left.map(|left| Missed::new(store.cite(&at), left)));
                    None
                }
                Err(damaged) => {
                    let there = at.path(&store.root).display().to_string();
                    let why = format!("a file that is damaged has its name, {there}: {damaged}");
                    Some((staged, why))
                }
            },
        };
        if let Some((staged, why)) = refused {
            put.refused.push((Handed { staged, place: at.place, name, shown, seen }, why));
            continue;
        }
        let mut keys = vec![
            ("file", at.to_string().into()),
            ("sha256", hash.to_string().into()),
            ("size", size.into()),
            ("name", name.as_str().into()),
        ];
        keys.extend(seen);
        keys.push(("from", told.from.as_str().into()));
        keys.push(("when", told.when.as_str().into()));
        notes.push(keys);
        noted.push(Stored { at, name, size, is_new });
    }
    let notes = noted.iter().zip(notes).zip(relied(&noted)).map(|((one, mut keys), quotes)| {
        keys.push(("quote", quotes.into()));
        (one.at.place.outermost().to_owned(), Line::written(Kind::Came, keys))
    });
    let lines: Vec<(String, String)> = notes.collect();
    match note(store, &lines) {
        // What stands there only once is mended next, or that is said.
        Ok(_) => put.stored = noted,
        Err(failed) => {
            let why = format!("it lies there, but its note could not be written: {failed}");
            put.unsure.extend(noted.iter().map(|one| Missed::new(store.cite(&one.at), &why)));
        }
    }
    put
}

/// Writes lines into the second copy, and into the notes of the folders that they speak of: one
/// evid after the other, so that no other one finds them in one file only, and mends that. It
/// gives why they stand in the second copy alone, if they do: they count all the same.
pub fn note(store: &Store, lines: &[(String, String)]) -> Result<Option<Failed>, Failed> {
    let (own, mut files) = (own_notes(), BTreeMap::<PathBuf, String>::new());
    for (folder, line) in lines {
        for folder in [folder.as_str(), NOTES] {
            files.entry(store.root.join(folder).join(&own)).or_default().push_str(line);
        }
    }
    let folders: BTreeSet<&str> = lines.iter().map(|(folder, _)| folder.as_str()).collect();
    bytes::in_turn(&store.root.join(NOTES), || {
        // One of these files that is gone gets its old lines back first: they belong above the new.
        if folders.iter().any(|folder| is_gone(store, folder, &own)) {
            let mut lacking = Shelf::read(store, &Scope::default()).lacking;
            lacking.retain(|(path, _)| files.contains_key(path) && !has_notes(path));
            bytes::append_all(&store.root, &lacking).map_err(|(_, failed)| failed)?;
        }
        let second = store.root.join(NOTES).join(&own);
        let mut files: Vec<(PathBuf, String)> = files.into_iter().collect();
        files.sort_by_key(|(path, _)| *path != second);
        match bytes::append_all(&store.root, &files) {
            Ok(()) => Ok(None),
            Err((0, failed)) => Err(failed),
            Err((_, failed)) => Ok(Some(failed)),
        }
    })
}

/// What is said where one of the two files does not take its lines.
pub fn only_once(failed: &Failed) -> String {
    format!("some notes are there only once: {failed}")
}

fn has_notes(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|notes| notes.len() > 0)
}

/// Whether one of the two files with the notes of a folder is gone: others tell of it.
fn is_gone(store: &Store, folder: &str, own: &str) -> bool {
    let is_there = has_notes(&store.root.join(folder).join(own));
    let twin = store.root.join(NOTES).join(own);
    if !has_notes(&twin) {
        // It had the notes of all folders, also if this one is new.
        let folders = fs::read_dir(&store.root).into_iter().flatten().flatten();
        return folders.map(|folder| folder.path().join(own)).any(|notes| has_notes(&notes));
    }
    // Only for a new place, or one whose notes are gone, all of the second copy is read.
    let told = format!("\"file\":\"{folder}/");
    let is_told = |line: &Vec<u8>| memmem::find(line, told.as_bytes()).is_some();
    let lines =
        open_plain(&twin).map(BufReader::new).into_iter().flat_map(|file| file.split(b'\n'));
    !is_there && lines.map_while(Result::ok).any(|line| is_told(&line))
}

/// Gives each of the two notes files the lines that it lacks of the other: all but those that
/// were on their way when they were read, and stand there by now.
pub fn mend(shelf: &Shelf) -> Result<(), Failed> {
    if shelf.lacking.is_empty() {
        return Ok(());
    }
    let root = &shelf.store.root;
    bytes::in_turn(&root.join(NOTES), || {
        let still = |(path, lines): &(PathBuf, String)| {
            let new = shelf.added(path);
            let lines = lines.lines().filter(|line| !new.contains(*line));
            (path.clone(), lines.map(|line| format!("{line}\n")).collect::<String>())
        };
        let mut lacking: Vec<(PathBuf, String)> = shelf.lacking.iter().map(still).collect();
        lacking.retain(|(_, lines)| !lines.is_empty());
        bytes::append_all(root, &lacking).map_err(|(_, failed)| failed)
    })
}

/// A name is given by a move, and nothing moves from one disk to another in one step, or out
/// of a folder that is locked: what was staged elsewhere is copied over first.
fn in_its_folder(folder: &Path, staged: Staged) -> Result<Staged, (Staged, String)> {
    let real = |path: &Path| fs::canonicalize(path).ok();
    if staged.path().parent().and_then(real) == real(folder) {
        return Ok(staged);
    }
    match staged.again_in(folder) {
        // The first copy is of no more use; one that cannot be removed is named by a check.
        Ok(again) => {
            drop(staged.discard());
            Ok(again)
        }
        Err(not) => Err((staged, not.to_string())),
    }
}
