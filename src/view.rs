//! The words of an original, for whoever asks: from a copy of its text under `.text-2`, which
//! is made when it is wanted first; or from the original itself, there and then.

use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::bytes::{self, NotRead, open_plain, open_proving};
use crate::name::Original;
use crate::store::{Store, TEXT, put_all};
use crate::text::{self, HEAD, NoWords, Scan, Text, UNREAD, Units};
use crate::words::{Quote, has_several, quote};

/// The words of an original, to be read from the beginning. Those of messages may still have
/// their escapes, as the original has them. If the bytes are not what they were, the read
/// that reaches the end says so: nothing of it counts then.
pub struct Words {
    pub text: Box<dyn Read>,
    pub units: Units,
    /// Whether it is a page of the web.
    pub is_page: bool,
    /// The copy of messages in which their escapes are read, if there is one: it has the same
    /// words, line by line.
    pub copy: Option<File>,
    /// Why what is not found in them may be there all the same, as `Text` has it.
    pub doubt: &'static str,
}

/// Opens the words of an original that lies at this path, from the view if there is one. Of
/// those that hide their words a view is made, unless the disk takes none: then the words are
/// worked out each time.
pub fn open(store: &Store, path: &Path, at: &Original) -> Result<Words, NoWords> {
    let unread = |refused: io::Error| NoWords::Unread(refused.to_string());
    let plain = || {
        let plain = open_proving(path, &at.file.prefix());
        plain.map_err(|why| NoWords::Unread(why.to_string()))
    };
    let (mut whole, mut head) = (plain()?, Vec::new());
    whole.by_ref().take(HEAD as u64).read_to_end(&mut head).map_err(unread)?;
    let (units, is_plain) = text::units(&at.file.ext, &head)?;
    let is_page = text::is_page(&at.file.ext, &head);
    let view = store.root.join(name(at));
    let kept = open_plain(&view).ok();
    let is_message = units == Units::Messages;
    let is_ready = is_plain || kept.is_some() || is_message && !hides(path);
    let (mut words, mut doubt) = (None, "");
    if !is_ready {
        let text = fresh(path, at, None)?;
        doubt = text.doubt;
        if text.is_made {
            let made = bytes::make_folder(&store.root, view.parent().unwrap_or(&store.root));
            drop(made.and_then(|_| put_all(&store.root, vec![(view, &text.plain())])));
        }
        words = Some(text.plain());
    }
    let (text, copy): (Box<dyn Read>, _) = match (words, kept) {
        (Some(words), _) if !is_message => (Box::new(Cursor::new(words)), None),
        (None, Some(view)) if !is_plain && !is_message => (Box::new(view), None),
        (Some(_) | None, kept) => {
            (Box::new(Cursor::new(head).chain(whole)), kept.filter(|_| is_message))
        }
    };
    Ok(Words { text, units, is_page, copy, doubt })
}

/// The path in the store at which the view of an original lies.
fn name(at: &Original) -> String {
    format!("{TEXT}/{at}.txt")
}

/// The view of an original, if its words are not those that the original has. A search looks
/// for words in the view alone. What another program reads is not compared, for the next
/// version of that one may read it in another way.
pub fn changed(store: &Store, path: &Path, at: &Original) -> Option<String> {
    let (view, mut kept, mut head) = (name(at), Vec::new(), Vec::new());
    open_plain(&store.root.join(&view)).ok()?.read_to_end(&mut kept).ok()?;
    open_plain(path).ok()?.take(HEAD as u64).read_to_end(&mut head).ok()?;
    if text::is_for_another(&at.file.ext, &head) {
        return None;
    }
    let own = fresh(path, at, None).ok()?;
    (own.plain().as_bytes() != kept).then_some(view)
}

/// Whether reading a file of JSON changes its words: it has a backslash, a sign that is no text
/// at all, or a packed string that is read out or cut.
fn hides(path: &Path) -> bool {
    let (mut part, mut scan) = (vec![0; HEAD * 32], Scan::default());
    let Ok(mut file) = open_plain(path) else { return true };
    while let Ok(read) = file.read(&mut part)
        && read > 0
    {
        let some = part.get(..read).unwrap_or_default();
        if memchr::memchr2(b'\\', 0, some).is_some() || scan.finds(some) {
            return true;
        }
    }
    false
}

/// How many parts a view says were not read.
pub fn unread(mut view: &File) -> usize {
    let (mut count, mut held, mut part) = (0, Vec::new(), vec![0; HEAD * 32]);
    if view.seek(SeekFrom::Start(0)).is_err() {
        return 0;
    }
    while let Ok(read) = view.read(&mut part)
        && read > 0
    {
        held.extend_from_slice(part.get(..read).unwrap_or_default());
        count += memchr::memmem::find_iter(&held, UNREAD).count();
        // A mark that goes on in the next part.
        held.drain(..held.len().saturating_sub(UNREAD.len() - 1));
    }
    count
}

/// The folders of views that an older evid made: they are read no more.
pub fn old(store: &Store) -> Vec<String> {
    let number = |name: &str| name.strip_prefix(".text-")?.parse::<u32>().ok();
    let folders = fs::read_dir(&store.root).into_iter().flatten().flatten();
    let folders = folders.filter(|folder| folder.file_type().is_ok_and(|kind| kind.is_dir()));
    let names = folders.filter_map(|folder| folder.file_name().into_string().ok());
    let is_old = |name: &String| number(name).is_some_and(|older| Some(older) < number(TEXT));
    let mut old: Vec<String> = names.filter(is_old).collect();
    old.sort();
    old
}

/// The words as the original has them now, after its bytes were compared; of some of its
/// lines only, if these are named.
pub fn fresh(path: &Path, at: &Original, lines: Option<(usize, usize)>) -> Result<Text, NoWords> {
    let bytes = bytes::read(path, &at.file.prefix());
    let bytes = bytes.map_err(|why: NotRead| NoWords::Unread(why.to_string()))?;
    text::of(path, &at.file.ext, &bytes, lines)
}

/// What a page carries besides what a reader sees, piece by piece, if it is a page.
pub fn data(path: &Path, at: &Original) -> Option<Vec<Text>> {
    let mut head = Vec::new();
    open_plain(path).ok()?.take(HEAD as u64).read_to_end(&mut head).ok()?;
    if !text::is_page(&at.file.ext, &head) {
        return None;
    }
    Some(text::data(&bytes::read(path, &at.file.prefix()).ok()?))
}

/// The places where words stand in that, with what is around them. One word alone proves
/// nothing there: data is full of names and numbers.
pub fn in_data(path: &Path, at: &Original, words: &str) -> Option<Vec<String>> {
    if !has_several(words) {
        return None;
    }
    let there = |one: &Text| match quote(one, words) {
        Quote::There(shown) => shown,
        Quote::Nearly(_) | Quote::Absent(_) => Vec::new(),
    };
    let there: Vec<String> = data(path, at)?.iter().flat_map(there).collect();
    (!there.is_empty()).then_some(there)
}

/// All of it at once.
pub fn all(mut words: Words) -> Result<String, NoWords> {
    let mut bytes = Vec::new();
    let read = words.text.read_to_end(&mut bytes);
    read.map_err(|refused| NoWords::Unread(refused.to_string()))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(if words.units == Units::Messages { text::json::text(&text) } else { text })
}
