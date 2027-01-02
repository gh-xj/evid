//! Where a store is, how a place in it comes to be, and what keeps git out of it. A store is
//! a folder named `.evid`: the nearest one above, or the one at home.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use crate::bytes::{self, Failed, Hash, NotStaged, Placed};
use crate::cite::{is_path_sign, quoted_path};
use crate::name::{FileName, Place, clean, folded, join_path};

pub const FOLDER: &str = ".evid";
pub const NOTES: &str = ".notes";
/// The words of originals that hide theirs. A new way to work them out gets the next number.
pub const TEXT: &str = ".text-4";

/// What keeps git out of a folder, even when it is forced: a repository that no git can read.
const GUARD: [(&str, &str); 4] = [
    ("HEAD", "ref: refs/heads/none\n"),
    (
        "config",
        "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tevid-keeps-originals-here = true\n",
    ),
    ("objects/keep", ""),
    ("refs/keep", ""),
];
/// What lies in the store itself: git takes nothing in, and rg reads originals and views.
pub const TOP: [(&str, &str); 2] =
    [(".gitignore", "*\n"), (".ignore", "!*\n.git\n/.notes/\n.~evid-*\n")];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    pub root: PathBuf,
    /// How a citation of something in it begins: `.evid`, `~/.evid`, or the whole path.
    pub shown: String,
}

/// What came of making places.
#[derive(Default)]
pub struct Made {
    pub new: Vec<Place>,
    /// What keeps git out had been taken away, and is back.
    pub is_mended: bool,
}

impl Store {
    /// A store as it is called from elsewhere: `~/.evid`, or by its whole path.
    pub fn new(root: PathBuf) -> Store {
        let home = Store::home().filter(|home| home.root == root);
        home.unwrap_or_else(|| Store { shown: root.display().to_string(), root })
    }

    /// The stores in this folder and above it, the nearest first, short of the home folder.
    /// Whatever has the name is taken for one: what cannot be looked into is not passed over.
    pub fn above(folder: &Path) -> Vec<Store> {
        let roots = up(folder).into_iter().map(|above| above.join(FOLDER));
        let there = roots.filter(|root| fs::symlink_metadata(root).is_ok());
        there.map(|root| Store { root, shown: FOLDER.to_owned() }).collect()
    }

    /// The store at home, whether or not it is there yet.
    pub fn home() -> Option<Store> {
        let home = std::env::home_dir().filter(|home| home.is_absolute())?;
        Some(Store { root: home.join(FOLDER), shown: format!("~/{FOLDER}") })
    }

    /// The stores that a path may name, up to and with `.evid`; it is taken from `folder` on.
    pub fn at(path: &str, folder: &Path) -> Vec<Store> {
        match path.strip_prefix("~/") {
            _ if path == FOLDER => Store::above(folder),
            Some(rest) => {
                let home = Store::home().map(|home| home.root.with_file_name(""));
                home.map(|home| Store::new(home.join(rest))).into_iter().collect()
            }
            None => {
                // The nearest one is that also by its whole path.
                let (root, real) = (folder.join(path), |root: &Path| fs::canonicalize(root).ok());
                let near = Store::above(folder).into_iter().next();
                let near =
                    near.filter(|near| real(&near.root).is_some_and(|it| Some(it) == real(&root)));
                vec![near.unwrap_or_else(|| Store::new(root))]
            }
        }
    }

    /// The line to cite something in this store by. A path with a blank in it stands in `'`.
    pub fn cite(&self, path: impl ToString) -> String {
        let path = join_path(&self.shown, &path.to_string());
        if self.shown.chars().all(is_path_sign) { path } else { quoted_path(&path) }
    }

    /// The place as it is called on the disk, if only capitals or the form of an accent differ.
    pub fn as_there(&self, place: &Place) -> Place {
        let mut there = String::new();
        for part in place.as_str().split('/') {
            let folder = Place::there(&there).folder(&self.root);
            let names = fs::read_dir(folder).into_iter().flatten().flatten();
            let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
            let mut same: Vec<String> = names.filter(|name| folded(name) == folded(part)).collect();
            same.sort_by_key(|name| name != part);
            there = join_path(&there, same.first().map_or(part, String::as_str));
        }
        Place::there(&there)
    }

    /// Where a link leads that stands right in the store; nowhere, if none has this name.
    pub fn lead(&self, name: &str) -> Option<Lead> {
        let link = self.root.join(name);
        let to = self.root.join(fs::read_link(&link).ok()?);
        let to = to.components().fold(PathBuf::new(), |to, part| {
            let is_up = part == Component::ParentDir;
            if is_up { to.parent().unwrap_or(&to).to_owned() } else { to.join(part) }
        });
        let real = fs::canonicalize(&link).ok();
        let store = real.as_ref().unwrap_or(&to).parent().filter(|store| store.ends_with(FOLDER));
        let is_other = store
            .is_some_and(|store| fs::canonicalize(&self.root).ok().is_none_or(|own| own != *store));
        Some(match real {
            Some(real) if is_other && real.is_dir() => Lead::Place(real),
            None if is_other => Lead::Away(to),
            _ => Lead::Astray,
        })
    }

    /// The first folder on the way to a place that is a link, and where it leads: only one right
    /// in the store is followed, and only to a place of another store, which has its own notes.
    pub fn link(&self, place: &Place) -> Option<(String, String)> {
        let mut folders: Vec<PathBuf> =
            place.folder(&self.root).ancestors().map(Path::to_owned).collect();
        folders.retain(|folder| folder.starts_with(&self.root) && *folder != self.root);
        let is_followed = |folder: &PathBuf| {
            let lead = folder.strip_prefix(&self.root).ok().and_then(Path::to_str);
            let lead = lead.filter(|name| !name.contains('/')).and_then(|name| self.lead(name));
            matches!(lead, Some(Lead::Place(_) | Lead::Away(_)))
        };
        let links = folders.into_iter().rev().filter(|folder| folder.is_symlink());
        let link = links.into_iter().find(|link| !is_followed(link))?;
        let to = fs::canonicalize(&link).unwrap_or(link.clone());
        let shown = link.strip_prefix(&self.root).unwrap_or(&link).to_string_lossy().into_owned();
        Some((shown, to.to_string_lossy().into_owned()))
    }

    /// Makes these places, and what a store needs beside them.
    pub fn make(&self, places: &[Place]) -> Result<Made, Failed> {
        let was_used = self.root.join(NOTES).is_dir() || has_original(&self.root);
        for place in places {
            match self.lead(place.outermost()) {
                // The store there is at work too.
                Some(Lead::Place(real)) => bytes::begin_work(real.parent().unwrap_or(&real)),
                Some(Lead::Away(path)) => return Err(away(&path)),
                Some(Lead::Astray) | None => {}
            }
        }
        bytes::make_folder(self.root.parent().unwrap_or(&self.root), &self.root)?;
        bytes::begin_work(&self.root);
        for folder in [NOTES, TEXT] {
            bytes::make_folder(&self.root, &self.root.join(folder))?;
        }
        let mut new = Vec::new();
        // A search may have made the folder for views, or an older evid had another one.
        let mut fresh = vec![self.root.join(TEXT)];
        for place in places {
            let outermost = self.root.join(place.outermost());
            if !outermost.is_dir() {
                fresh.push(outermost);
            }
            if bytes::make_folder(&self.root, &place.folder(&self.root))? {
                new.push(place.clone());
            }
        }
        let missing = self.missing();
        let is_mended = was_used
            && missing.iter().any(|(path, _)| !fresh.iter().any(|new| path.starts_with(new)));
        for (path, _) in &missing {
            bytes::make_folder(&self.root, path.parent().unwrap_or(&self.root))?;
        }
        put_all(&self.root, missing)?;
        Ok(Made { new, is_mended })
    }

    /// Whether another evid stores something in it now, or in the stores where these places lie.
    pub fn is_in_work<'p>(&self, places: impl Iterator<Item = &'p PathBuf>) -> bool {
        let stores = places.filter_map(|place| place.parent()).chain([self.root.as_path()]);
        stores.collect::<BTreeSet<_>>().into_iter().any(bytes::is_at_work)
    }

    /// What is not there of all that keeps git out: in the store, and in each folder of it.
    fn missing(&self) -> Vec<(PathBuf, &'static str)> {
        let top = TOP.iter().map(|(name, text)| (self.root.join(name), *text));
        let mut missing: Vec<(PathBuf, &str)> = top.collect();
        for folder in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            if folder.file_type().is_ok_and(|kind| kind.is_dir()) {
                let guard = folder.path().join(".git");
                missing.extend(GUARD.iter().map(|(name, text)| (guard.join(name), *text)));
            }
        }
        let is_gone = |why: io::Error| why.kind() == ErrorKind::NotFound;
        missing.retain(|(path, _)| fs::symlink_metadata(path).is_err_and(is_gone));
        missing
    }
}

/// Whether an original lies in a folder, or in one below it.
fn has_original(folder: &Path) -> bool {
    let mut entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let is_own = name.starts_with('.');
        !is_own && (FileName::read(&name).is_some() || is_folder && has_original(&entry.path()))
    })
}

/// Where a link leads that stands for a place.
pub enum Lead {
    /// To a place of another store, as one on a larger disk.
    Place(PathBuf),
    /// To such a one, and it is not there now: the disk may be away.
    Away(PathBuf),
    /// To something else, or back into the same store.
    Astray,
}

/// What is said of a place on a disk that is away.
pub fn away(to: &Path) -> Failed {
    let (doing, cause) = ("following the link to", io::Error::other("it is not there now"));
    Failed { doing, path: to.to_owned(), cause }
}

/// The store in which a path lies, by the names in it; none, if it lies in none.
pub fn root_of(path: &Path) -> Option<&Path> {
    path.ancestors().find(|folder| folder.ends_with(FOLDER))
}

/// This folder and those above it, the nearest first, short of the home folder.
pub fn up(folder: &Path) -> Vec<PathBuf> {
    let Ok(folder) = fs::canonicalize(folder) else { return Vec::new() };
    let home = std::env::home_dir().and_then(|home| fs::canonicalize(home).ok());
    let above = folder.ancestors().take_while(|above| Some(*above) != home.as_deref());
    above.map(Path::to_owned).collect()
}

/// Puts small texts of evid's own in place. A name that is there by now is as good.
pub fn put_all(root: &Path, texts: Vec<(PathBuf, &str)>) -> Result<(), Failed> {
    if texts.is_empty() {
        return Ok(());
    }
    let mut staged = Vec::new();
    for (path, text) in texts {
        let folder = path.parent().unwrap_or(root);
        let one = bytes::stage(folder, &mut text.as_bytes()).map_err(|not| match not {
            NotStaged::Disk { failed, .. } => failed,
            NotStaged::Source { cause, .. } => {
                Failed { doing: "writing", path: path.clone(), cause }
            }
        })?;
        staged.push((one, path));
    }
    for placed in bytes::place_all(root, staged) {
        match placed {
            Placed::New(_) => {}
            Placed::Taken(staged) => staged.discard()?,
            Placed::Not(staged, failed) => return staged.discard().and(Err(failed)),
            Placed::Unconfirmed(failed) => return Err(failed),
        }
    }
    Ok(())
}

/// The name of the notes file of this computer: `notes.USER@COMPUTER-xxxx.jsonl`. The four
/// digits come from the moment when the home folder was made: they stay when the computer
/// gets another name, and two computers hardly have the same.
pub fn own_notes() -> String {
    let user = ["USER", "LOGNAME"].iter().find_map(|name| std::env::var(name).ok());
    let user = user.filter(|user| !user.is_empty());
    let user = user.unwrap_or_else(|| rustix::process::getuid().as_raw().to_string());
    let system = rustix::system::uname();
    let computer = system.nodename().to_string_lossy();
    let computer = computer.split('.').next().unwrap_or_default();
    let made = std::env::home_dir().and_then(|home| fs::metadata(home).ok());
    let made = made.map(|made| (made.ino(), made.created().ok()));
    let digits = Hash::of(format!("{made:?}").as_bytes()).to_string();
    let digits = digits.get(..4).unwrap_or_default();
    format!("notes.{}@{}-{digits}.jsonl", clean(&user), clean(computer))
}
