//! The words of an original, for whoever asks: from a copy of its text under `.text-4`, which
//! is made when it is wanted first; or from the original itself, there and then.

use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::bytes::{self, NotRead, Placed, Staged, open_plain, open_proving};
use crate::name::Original;
use crate::room::{self, Room};
use crate::store::{Store, TEXT};
use crate::text::{self, HEAD, NoWords, Rest, Scan, Signs, Text, UNREAD, Units};
use crate::words::{Parts, Quote, has_several, quote};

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
    let mut kept = open_plain(&view).ok();
    let is_message = units == Units::Messages;
    let is_utf8 = || is_all(path, &mut |_| true);
    let is_ready = if is_plain { is_utf8() } else { kept.is_some() || is_message && !hides(path) };
    // The beginning may be UTF-8, and a later line not.
    if !is_ready && text::is_to_guess(units, &head) && !is_utf8() {
        let (mut parts, mut signs) = (Parts::new(plain()?), Signs::default());
        while let Some(part) = parts.next_part().map_err(unread)? {
            signs.take(part.own);
        }
        let guessed = Made::new(plain()?, move |part| Ok(signs.read(part)));
        let text = Box::new(guessed);
        return Ok(Words { text, units, is_page, copy: None, doubt: text::GUESSED });
    }
    if !is_ready && text::is_by_lines(units, &head) {
        kept = keep(&store.root, &view, &mut Made::new(plain()?, unpacked));
    }
    let (mut words, mut doubt) = (None, "");
    if !is_ready && kept.is_none() {
        let _room = room_for(path);
        let text = fresh(path, at, None, Rest::LeftOut)?;
        doubt = text.doubt;
        let (is_made, plain) = (text.is_made, text.plain());
        if is_made {
            kept = keep(&store.root, &view, &mut plain.as_bytes());
        }
        words = (!is_message || !doubt.is_empty()).then_some(plain);
    }
    let (text, copy): (Box<dyn Read>, _) = match (words, kept) {
        (Some(words), _) => (Box::new(Cursor::new(words)), None),
        (None, Some(view)) if !is_plain && !is_message => (Box::new(view), None),
        (None, kept) => (Box::new(Cursor::new(head).chain(whole)), kept.filter(|_| is_message)),
    };
    Ok(Words { text, units, is_page, copy, doubt })
}

/// A text that is made of the lines of another while these are read.
struct Made<R, F> {
    parts: Parts<R>,
    make: F,
    made: Cursor<Vec<u8>>,
}

impl<R: Read, F: FnMut(&[u8]) -> io::Result<String>> Made<R, F> {
    fn new(source: R, make: F) -> Made<R, F> {
        Made { parts: Parts::new(source), make, made: Cursor::default() }
    }
}

/// The words of messages as a view has them. If these are no UTF-8, or have a zero in them, this
/// fails: then all of them say together what they are.
fn unpacked(part: &[u8]) -> io::Result<String> {
    let own = str::from_utf8(part).ok().filter(|own| !own.contains('\0'));
    let own = own.ok_or(io::ErrorKind::InvalidData)?;
    Ok(text::without_cells(text::json::seen(own)))
}

impl<R: Read, F: FnMut(&[u8]) -> io::Result<String>> Read for Made<R, F> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.made.read(room)?;
            if read > 0 || room.is_empty() {
                return Ok(read);
            }
            room::spare(mem::take(&mut self.made).into_inner());
            let Some(part) = self.parts.next_part()? else { return Ok(0) };
            self.made = Cursor::new((self.make)(part.own)?.into_bytes());
        }
    }
}

/// Room for a file that is held whole, and for what is made of it.
fn room_for(path: &Path) -> Room {
    Room::take(fs::metadata(path).map_or(0, |file| file.len()))
}

/// Views that wait for their names, each with the store that it is of; and whether somebody is
/// at it.
struct Waiting {
    views: Vec<(PathBuf, Staged, PathBuf)>,
    is_placing: bool,
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting { views: Vec::new(), is_placing: false });

/// Writes a view, if the disk takes it, and opens it. To give it its name the disk is asked to
/// keep what it has, which takes longer than all else: so whoever is at it takes along what
/// others bring meanwhile, and they go on.
fn keep(root: &Path, view: &Path, words: &mut dyn Read) -> Option<File> {
    let folder = view.parent().unwrap_or(root);
    bytes::make_folder(root, folder).ok()?;
    let staged = bytes::stage_made(folder, words).ok()?;
    let made = staged.open().ok();
    let mut waiting = lock(&WAITING);
    waiting.views.push((root.to_owned(), staged, view.to_owned()));
    if mem::replace(&mut waiting.is_placing, true) {
        return made;
    }
    while let Some((root, ..)) = waiting.views.first() {
        let root = root.clone();
        let all = mem::take(&mut waiting.views).into_iter();
        let (own, others) = all.partition::<Vec<_>, _>(|(of, ..)| *of == root);
        waiting.views = others;
        drop(waiting);
        let own = own.into_iter().map(|(_, staged, view)| (staged, view)).collect();
        for placed in bytes::place_all(&root, own) {
            if let Placed::Taken(staged) | Placed::Not(staged, _) = placed {
                drop(staged.discard());
            }
        }
        waiting = lock(&WAITING);
    }
    waiting.is_placing = false;
    made
}

fn lock<T>(all: &Mutex<T>) -> MutexGuard<'_, T> {
    all.lock().unwrap_or_else(|stopped| stopped.into_inner())
}

/// The path in the store at which the view of an original lies.
fn name(at: &Original) -> String {
    format!("{TEXT}/{at}.txt")
}

/// The view of an original, if its words are not those that the original has. A search looks
/// for words in the view alone. What another program reads is not compared, for the next
/// version of that one may read it in another way.
pub fn changed(store: &Store, path: &Path, at: &Original) -> Option<String> {
    let (view, mut head) = (name(at), Vec::new());
    let kept = || open_plain(&store.root.join(&view)).ok();
    let mut own = kept().and_then(|_| open_proving(path, &at.file.prefix()).ok())?;
    own.by_ref().take(HEAD as u64).read_to_end(&mut head).ok()?;
    if text::is_for_another(&at.file.ext, &head) {
        return None;
    }
    let (units, _) = text::units(&at.file.ext, &head).ok()?;
    if text::is_by_lines(units, &head)
        && let Ok(is_same) = is_same(Made::new(head.chain(own), unpacked), kept()?)
    {
        return (!is_same).then_some(view);
    }
    let _room = room_for(path);
    let own = fresh(path, at, None, Rest::LeftOut).ok()?.plain();
    (!is_same(own.as_bytes(), kept()?).ok()?).then_some(view)
}

/// Whether two sources give the same. The first is read to its end in any case: only there it
/// may say that it is not what it was.
fn is_same(mut one: impl Read, mut other: impl Read) -> io::Result<bool> {
    let [mut some, mut others] = [(); 2].map(|()| vec![0; HEAD * 32]);
    let mut is_same = true;
    loop {
        let read = one.read(&mut some)?;
        let some = some.get(..read).unwrap_or_default();
        if some.is_empty() {
            return Ok(is_same && other.read(&mut others)? == 0);
        }
        let others = others.get_mut(..read).unwrap_or_default();
        is_same = is_same && other.read_exact(others).is_ok() && some == others;
    }
}

/// Whether reading a file of JSON changes its words: it has a backslash, a sign that is no text
/// at all, or a packed string that is read out or cut.
fn hides(path: &Path) -> bool {
    let mut scan = Scan::default();
    !is_all(path, &mut |some| memchr::memchr2(b'\\', 0, some).is_none() && !scan.finds(some))
}

/// Whether a file can be read, all of it is UTF-8, and each part of it is as it should be.
fn is_all(path: &Path, is_so: &mut dyn FnMut(&[u8]) -> bool) -> bool {
    let (mut part, mut cut) = (vec![0; HEAD * 32], 0);
    let Ok(mut file) = open_plain(path) else { return false };
    while let Ok(read) = file.read(part.get_mut(cut..).unwrap_or_default()) {
        let end = cut + read;
        let some = part.get(..end).unwrap_or_default();
        // The last letter may go on in the next part.
        let whole = match str::from_utf8(some) {
            Ok(_) => end,
            Err(at) if at.error_len().is_none() && read > 0 => at.valid_up_to(),
            Err(_) => return false,
        };
        if read == 0 || !is_so(some.get(..whole).unwrap_or_default()) {
            return read == 0;
        }
        part.copy_within(whole..end, 0);
        cut = end - whole;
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
pub fn fresh(
    path: &Path,
    at: &Original,
    lines: Option<(usize, usize)>,
    rest: Rest,
) -> Result<Text, NoWords> {
    let bytes = proven(path, at)?;
    let text = text::of(path, &at.file.ext, &bytes, lines, rest);
    room::spare(bytes);
    text
}

/// The bytes of an original, if they are what they were.
fn proven(path: &Path, at: &Original) -> Result<Vec<u8>, NoWords> {
    let bytes = bytes::read(path, &at.file.prefix());
    bytes.map_err(|why: NotRead| NoWords::Unread(why.to_string()))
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
        Quote::Parted(near) => vec![near],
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_messages_are_the_same_whether_they_are_made_part_by_part_or_all_at_once() {
        let mut chance = 11_u64;
        let mut below = |most: usize| {
            chance = chance.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040);
            usize::try_from(chance >> 33).unwrap() % most
        };
        let long = "TG9yZW0gaXBzdW0gZG9sb3Igc2l0IGFtZXQs".repeat(3000);
        let pieces = [
            "\"a\": ",
            "\"\\u00e9\\n\", ",
            "\"b\\\"c\", ",
            "\"VGhlIHJlZCBsYW1w\", ",
            "\"VGhlIHJl\\nZCBsYW1w\", ",
            "1,2",
            "é",
            "\r",
            "\n",
            "\n\n",
            "\"/9j/4AAQSkZJRg==\"",
        ];
        for round in 0..6 {
            // Some are longer than a part, and so are some of their lines.
            let (size, mut text) = ([20_000, 3 << 20][round % 2], "{".to_owned());
            while text.len() < size {
                match below(400) {
                    0 => text.extend(["\"", long.get(..below(long.len())).unwrap(), "\""]),
                    1 => text.push_str(&"\"x y\", ".repeat(below(size / 4))),
                    other => text.push_str(pieces[other % pieces.len()]),
                }
            }
            let whole = text::of(Path::new(""), ".json", text.as_bytes(), None, Rest::LeftOut);
            let whole = whole.unwrap().plain();
            let mut parts = String::new();
            Made::new(text.as_bytes(), unpacked).read_to_string(&mut parts).unwrap();
            let same = parts.bytes().zip(whole.bytes()).take_while(|(one, other)| one == other);
            let same = same.count();
            let around = |text: &str| {
                let around = text.as_bytes().get(same.saturating_sub(40)..).unwrap();
                String::from_utf8_lossy(around.get(..80).unwrap_or(around)).into_owned()
            };
            assert!(parts == whole, "round {round}: {:?} and {:?}", around(&parts), around(&whole));
        }
    }

    #[test]
    fn messages_with_a_sign_that_is_no_text_are_not_made_part_by_part() {
        for sign in [0, 0xff] {
            let text = [b"{\"a\": \"\\u00e9\"}\n".as_slice(), &[sign]].concat();
            let mut made = Made::new(text.as_slice(), unpacked);
            assert!(made.read_to_end(&mut Vec::new()).is_err());
        }
    }
}
