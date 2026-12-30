//! What things are called on the disk: an original `[stem.]digits[.ext]`, a place, and the
//! file of notes of one computer. Nothing in here looks at a disk.

use std::fmt;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::bytes::{Hash, Prefix};

/// How many digits of a hash stand in a name.
pub const DIGITS: usize = 16;
/// How long a stem gets, in characters and in bytes: with digits, ext and the `.txt` of a view
/// it still has to fit in the 255 bytes that a disk gives a name.
const STEM: (usize, usize) = (60, 180);

/// The name of an original. What is empty is not there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileName {
    pub stem: String,
    pub digits: String,
    pub ext: String,
}

impl FileName {
    /// The name under which bytes are stored that came with this name.
    pub fn new(given: &str, digits: &str) -> FileName {
        let (stem, ext) = stem_and_ext(given);
        let mut stem: Vec<char> = clean(stem).chars().collect();
        // A long one loses its middle: what it is stands in front, what it is not, behind.
        if stem.len() > STEM.0 {
            stem.drain(STEM.0 / 2..stem.len() - STEM.0 / 2);
        }
        while stem.iter().map(|c| c.len_utf8()).sum::<usize>() > STEM.1 {
            stem.remove(stem.len() / 2);
        }
        let stem = stem.into_iter().nfc().collect();
        FileName { stem, digits: digits.to_owned(), ext: ext.to_owned() }
    }

    /// Reads the name of a file. `None`: it is not the name of an original.
    pub fn read(name: &str) -> Option<FileName> {
        let whole = |stem: &str, digits: &str, ext: &str| FileName {
            stem: stem.to_owned(),
            digits: digits.to_owned(),
            ext: ext.to_owned(),
        };
        let (rest, last) = name.rsplit_once('.').unwrap_or(("", name));
        if is_digits(last) {
            return Some(whole(rest, last, "")).filter(|_| !name.starts_with('.'));
        }
        let (stem, digits) = rest.rsplit_once('.').unwrap_or(("", rest));
        let is_one = is_digits(digits) && is_ext(last) && !name.starts_with('.');
        is_one.then(|| whole(stem, digits, last))
    }

    /// The name without the digits: what the thing is called.
    pub fn given(&self) -> String {
        join(&[&self.stem, &self.ext])
    }

    pub fn prefix(&self) -> Prefix {
        Prefix::parse(&self.digits).unwrap_or_else(|| Hash::of(b"").short())
    }
}

impl fmt::Display for FileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&join(&[&self.stem, &self.digits, &self.ext]))
    }
}

fn join(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(".")
}

fn stem_and_ext(name: &str) -> (&str, &str) {
    name.rsplit_once('.').filter(|(_, ext)| is_ext(ext)).unwrap_or((name, ""))
}

/// A name with something added to its stem: `orders.txt` is `orders-EXIT1.txt` then.
pub fn with(name: &str, more: &str) -> String {
    let (stem, ext) = stem_and_ext(name);
    let dash = if stem.is_empty() { "" } else { "-" };
    join(&[&format!("{stem}{dash}{more}"), ext])
}

pub fn is_ext(text: &str) -> bool {
    (1..=10).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn is_digits(text: &str) -> bool {
    text.len() == DIGITS && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Letters with their marks and digits of any script stay, and `. _ + @ -`; a run of others is
/// one `_`, and so is a dot at the beginning.
pub fn clean(text: &str) -> String {
    let (mut out, mut in_run) = (String::new(), false);
    let is_letter = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    for c in text.nfc() {
        let stays = match c {
            '.' => !out.is_empty(),
            '_' | '+' | '@' | '-' => true,
            _ if is_combining_mark(c) => out.ends_with(is_letter),
            _ => c.is_alphanumeric(),
        };
        if stays || !in_run {
            out.push(if stays { c } else { '_' });
        }
        in_run = !stays;
    }
    out
}

/// A name without what a disk or an eye may miss: capitals, and the form of an accent.
pub fn folded(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).collect()
}

/// A name without the differences that a hand makes: also hyphens, blanks, underscores.
pub fn loose(text: &str) -> String {
    folded(text).chars().filter(|c| !matches!(c, '-' | '_') && !c.is_whitespace()).collect()
}

/// What things belong to: a path of folders below the store. Empty, it is the store itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(String);

impl Place {
    /// A place as somebody writes it. If it would not lie on the disk so, or if it is the path
    /// of an original, the nearest place that is one is the error.
    pub fn read(text: &str) -> Result<Place, Place> {
        let parts = text.split('/').filter(|part| !matches!(*part, "" | "."));
        let mut parts: Vec<&str> = parts.collect();
        let is_original = parts.pop_if(|last| FileName::read(last).is_some()).is_some();
        let place = Place(parts.iter().map(|part| clean(part)).collect::<Vec<_>>().join("/"));
        let is_same = !is_original && parts.join("/").nfc().eq(place.0.chars());
        if is_same { Ok(place) } else { Err(place) }
    }

    /// A path of folders that are there, as they are called.
    pub fn there(path: &str) -> Place {
        Place(path.to_owned())
    }

    /// The outermost folder of it: there the notes of all that is in it lie.
    pub fn outermost(&self) -> &str {
        self.0.split('/').next().unwrap_or_default()
    }

    pub fn folder(&self, root: &Path) -> PathBuf {
        if self.0.is_empty() { root.to_owned() } else { root.join(&self.0) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join(&self, name: &str) -> Place {
        Place(join_path(&self.0, name))
    }

    /// Whether it is that place or lies below it.
    pub fn is_in(&self, other: &Place) -> bool {
        let rest = self.0.strip_prefix(&other.0);
        other.0.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub fn join_path(folder: &str, name: &str) -> String {
    let slash = if folder.is_empty() || name.is_empty() { "" } else { "/" };
    format!("{folder}{slash}{name}")
}

/// The path of an original in its store: `T-12/fee-table.6aaa0d79836759d5.html`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Original {
    pub place: Place,
    pub file: FileName,
}

impl Original {
    pub fn read(path: &str) -> Option<Original> {
        let (place, file) = path.rsplit_once('/').unwrap_or(("", path));
        Some(Original { place: Place::there(place), file: FileName::read(file)? })
    }

    pub fn path(&self, root: &Path) -> PathBuf {
        self.place.folder(root).join(self.file.to_string())
    }
}

impl fmt::Display for Original {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&join_path(&self.place.0, &self.file.to_string()))
    }
}

/// Whether a file that is no original holds notes.
pub fn is_notes(name: &str) -> bool {
    let middle = name.strip_prefix("notes.").and_then(|name| name.strip_suffix(".jsonl"));
    middle.is_some_and(|middle| middle.contains('@'))
}
