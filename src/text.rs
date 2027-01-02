//! What a reader sees of an original: the words of a page, a letter, a table, without what
//! only a machine reads. One way for all who ask: search, check, cat and the doubts.

mod calendar;
mod html;
pub mod json;
mod mail;
mod packed;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::mem;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::value::RawValue;

use crate::words::squeezed;

pub use json::Rest;
pub use packed::Scan;

/// What stands before each letter of a mailbox, with the lines of the original that it is.
pub const LETTER: &str = "[lines ";
/// What ends the line that names a part of a letter which nothing here reads, or not surely.
pub const UNREAD: &str = ", not read]";
/// Stands where two parts of a page touch, and nobody can tell whether a reader sees a blank
/// between them.
pub const JOINT: char = '\u{1f}';
/// Stands where a cell, a row, a block or a paragraph ends, or begins: nobody reads on there. Of a
/// comma it says that it parts two cells, and not the digits of a number.
pub const CELL: char = '\u{1e}';
/// Stands for a line end where a reader sees a blank: in a string of JSON, and in a page.
pub const WRAP: char = '\u{b}';
/// Stands for what a view leaves out of a long packed string.
const LEFT_OUT: &str = "[...]";
/// A text with this in it says something only to who has the key.
const LOCKED: &str = "-----BEGIN PGP MESSAGE-----";
/// So much of an original is looked at to see what it is.
pub const HEAD: usize = 8 << 10;

/// How the words are divided, and whether a citation can name one part of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Units {
    /// Lines, the same as those of the original.
    Lines,
    /// The same, those of a table: its cells are parted by this sign.
    Cells(u8),
    /// The same, but each is JSON, and may hide its words behind escapes, or packed in a string:
    /// what that holds stands behind its line.
    Messages,
    /// Letters, or the entries of a calendar. Where there are several, `LETTER` stands before each.
    Letters,
    /// Lines that the original does not have.
    Paragraphs,
}

/// The words of an original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub words: String,
    pub units: Units,
    /// They were worked out, and are worth keeping as a view.
    pub is_made: bool,
    /// Why what is not found in them may be there all the same. Empty: it may not.
    pub doubt: &'static str,
}

impl Text {
    /// Its words as they are compared: with `CELL` where nobody reads on, and without the lines
    /// that evid itself put between them.
    pub fn marked(&self) -> String {
        match self.units {
            Units::Cells(sign) => with_ends(&cells(&self.words, sign)),
            Units::Letters | Units::Paragraphs => with_ends(&without_own(&self.words)),
            Units::Lines | Units::Messages => with_ends(&self.words),
        }
    }

    /// Its words for somebody who reads them: of a long packed string only its beginning.
    pub fn plain(self) -> String {
        without_cells(as_seen(self.words))
    }
}

/// Why there are no words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoWords {
    /// It is a picture, a film, or something else that nothing here reads as text.
    Mute,
    /// It should have some, and gave none, for this reason.
    Unread(String),
}

impl NoWords {
    pub fn why(&self) -> &str {
        match self {
            NoWords::Mute => {
                "nothing here reads it as text: store what you see in it as NAME-RETOLD.txt, \
                 --from its citation"
            }
            NoWords::Unread(why) => why,
        }
    }
}

/// What kind of thing hides its words, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hides {
    Html,
    Mail,
    Json,
    Calendar,
    /// Another program knows how to read it.
    For(&'static str, &'static [&'static str]),
}

pub const GUESSED: &str =
    "it is not UTF-8 and does not say rightly what it is, so it was read by a guess";
const BROKEN: &str = "some of its signs are broken, so what stands there was read by a guess";

const PDF: Hides = Hides::For("pdftotext", &["-q", "-enc", "UTF-8", "FILE", "-"]);
const OFFICE: Hides = Hides::For("textutil", &["-convert", "txt", "-stdout", "FILE"]);
/// The first one reads the columns of a page one after the other. As they lie there, the cells
/// of a table are beside each other: such lines stand behind this one once more.
const LAID_OUT: &[&str] = &["-q", "-layout", "-enc", "UTF-8", "FILE", "-"];
const ROWS: &str = "[the rows as they lie on the page]";

/// The words of these bytes, or of some of their lines. `path` is where they lie, for a
/// program that has to open them, and `ext` how their name ends.
pub fn of(
    path: &Path,
    ext: &str,
    bytes: &[u8],
    lines: Option<(usize, usize)>,
    rest: Rest,
) -> Result<Text, NoWords> {
    let made = |words, units| Text { words, units, is_made: true, doubt: "" };
    let mut hides = hides(ext, bytes);
    let some = match lines {
        None => bytes,
        Some(_) if matches!(hides, Some(Hides::For(..))) || is_wide(bytes) => {
            return Err(NoWords::Unread("it has no lines that could be named".to_owned()));
        }
        // What stands before some lines of a page tells how to read them.
        Some(_) if hides == Some(Hides::Html) => bytes,
        Some(lines) => some_lines(bytes, lines).0,
    };
    let first = lines.map_or(1, |(first, _)| first);
    // Lines out of the middle of a letter have no head that could be read.
    hides = hides.filter(|hides| *hides != Hides::Mail || lines.is_none() || is_letter(some));
    match hides {
        Some(Hides::For(program, words)) => {
            let mut words = asked(program, words, path)?;
            if hides == Some(PDF) {
                words.push_str(&rows(&asked(program, LAID_OUT, path)?));
            }
            return Ok(made(words, Units::Paragraphs));
        }
        // Once it is UTF-8 it is read as such, but the lines are not those of the original.
        _ if is_wide(bytes) => {
            let (text, doubt) = as_it_seems(bytes, "", bytes);
            let words = attached(ext, text.as_bytes(), 0).unwrap_or_else(|| text.into_owned());
            let text = made(words, Units::Paragraphs);
            return Ok(Text { is_made: doubt.is_empty(), doubt, ..text });
        }
        Some(Hides::Mail) => return Ok(made(mail::text(some, first, 0), Units::Letters)),
        // What is a text at its beginning is one, whatever a log has further down.
        _ if is_mute(bytes.get(..HEAD).unwrap_or(bytes)) => return Err(NoWords::Mute),
        Some(Hides::Html | Hides::Json | Hides::Calendar) | None => {}
    }
    let whole = (hides == Some(Hides::Calendar)).then(|| calendar::entries(some, first));
    let some = whole.as_deref().unwrap_or(some);
    let (text, doubt) = as_it_seems(some, &html::charset(bytes), bytes);
    let text = match hides {
        Some(Hides::Html) => made(page(&text, lines), Units::Paragraphs),
        Some(Hides::Calendar) => made(calendar::text(&text), Units::Letters),
        Some(Hides::Json) => {
            let (words, is_unpacked) = json::unpacked(&text, rest);
            Text { is_made: is_unpacked || text.contains('\\'), ..made(words, Units::Messages) }
        }
        // In another encoding the words are others than the bytes: `rg` needs them in this one.
        _ => Text {
            is_made: matches!(text, Cow::Owned(_)),
            ..made(text.into_owned(), plain(ext, bytes))
        },
    };
    Ok(Text { is_made: text.is_made && doubt.is_empty(), doubt, ..text })
}

/// The parts of a file, or of some lines of it from this one on, that end at these places and at its
/// end. Before each of several stands which lines of the file it is.
fn numbered(
    some: &[u8],
    ends: impl Iterator<Item = usize>,
    mut line: usize,
) -> Vec<(String, &[u8])> {
    let (mut all, mut start) = (Vec::new(), 0);
    for end in ends.chain([some.len()]) {
        let part = some.get(start..end).unwrap_or_default();
        let next = line + memchr::memchr_iter(b'\n', part).count();
        let last = if part.ends_with(b"\n") { next - 1 } else { next };
        all.push((format!("{LETTER}{line}-{last}]\n"), part));
        (start, line) = (end, next);
    }
    if let [(lines, _)] = all.as_mut_slice() {
        lines.clear();
    }
    all
}

/// The words of a file that hangs on a letter `deep` within others, as they are when it lies by
/// itself. None, if it is no text, or one that another program has to read, or that is locked.
fn attached(ext: &str, bytes: &[u8], deep: usize) -> Option<String> {
    let whole = calendar::whole(bytes);
    let text = decode(whole.as_deref().unwrap_or(bytes), "")?;
    match hides(ext, text.as_bytes()) {
        _ if text.contains(LOCKED) => None,
        Some(Hides::For(..)) => None,
        Some(Hides::Calendar) => Some(calendar::text(&text)),
        Some(Hides::Mail) => Some(mail::text(text.as_bytes(), 1, deep)),
        Some(Hides::Html) => Some(html::text(&text)),
        Some(Hides::Json) => Some(json::read(&text, deep.min(packed::DEEP)).0),
        None => Some(text.replace("\r\n", "\n")),
    }
}

/// Whether messages can be read as they stand, line by line, as far as their beginning tells: no
/// mark says that two bytes are one letter in them, nor is there one to be left out.
pub fn is_by_lines(units: Units, head: &[u8]) -> bool {
    units == Units::Messages && by_mark(head).is_none()
}

/// Whether another program reads the words of this.
pub fn is_for_another(ext: &str, head: &[u8]) -> bool {
    matches!(hides(ext, head), Some(Hides::For(..)))
}

pub fn is_page(ext: &str, head: &[u8]) -> bool {
    hides(ext, head) == Some(Hides::Html)
}

/// What a page carries besides what a reader sees: the data of its scripts and of its tags, each by
/// itself. Many a page has only there what a script shows later.
pub fn data(page: &[u8]) -> Vec<Text> {
    let (text, _) = as_it_seems(page, "", page);
    let one = |words| Text { words, units: Units::Paragraphs, is_made: false, doubt: "" };
    html::data(&text).into_iter().map(one).collect()
}

/// The lines in which something stands apart, as the cells of a table do.
fn rows(laid_out: &str) -> String {
    let lines = laid_out.lines().map(|line| line.trim_matches([' ', '\u{c}']));
    let rows: Vec<String> = lines.filter(|line| line.contains("  ")).map(squeezed).collect();
    let rows = rows.join(&format!("{CELL}\n"));
    if rows.is_empty() { rows } else { format!("\n{ROWS}\n{rows}\n") }
}

/// Lines, or those of a table, as its name says. Its cells are parted by the sign that more of its
/// first rows have as often as each other: a title may stand before, and a sign with a blank
/// behind it is one of a sentence.
fn plain(ext: &str, bytes: &[u8]) -> Units {
    if ext.eq_ignore_ascii_case("tsv") {
        return Units::Cells(b'\t');
    } else if !ext.eq_ignore_ascii_case("csv") {
        return Units::Lines;
    }
    let mut quoted = Quoted::new(*b",;\t");
    let head = bytes.get(..HEAD).unwrap_or(bytes);
    let open = head.iter().enumerate().filter(|(at, _)| !quoted.goes_on(head, *at));
    let open: Vec<u8> = open.map(|(_, byte)| *byte).collect();
    let alike = |sign: u8| {
        let mut rows: BTreeMap<usize, usize> = BTreeMap::new();
        for row in open.split(|byte| *byte == b'\n') {
            let parts = |at: &usize| row.get(at + 1) != Some(&b' ');
            *rows.entry(memchr::memchr_iter(sign, row).filter(parts).count()).or_default() += 1;
        }
        rows.into_iter().filter(|(signs, _)| *signs > 0).map(|(_, rows)| rows).max()
    };
    let sign = *b",;\t";
    sign.into_iter().max_by_key(|sign| alike(*sign)).map_or(Units::Lines, Units::Cells)
}

/// Whether one is within the quotation marks of a cell. They begin where it does, there may be
/// line ends in them, and two of them there are one that is meant.
struct Quoted {
    /// What can stand before a cell, besides a line end.
    signs: [u8; 3],
    is_within: bool,
    /// The second one of two.
    passed: Option<usize>,
}

impl Quoted {
    fn new(signs: [u8; 3]) -> Quoted {
        Quoted { signs, is_within: false, passed: None }
    }

    /// Whether what stands at a place of a table is within them. All places have to be asked in
    /// their order, or at least those where one stands.
    fn goes_on(&mut self, table: &[u8], at: usize) -> bool {
        if table.get(at) == Some(&b'"') && self.passed != Some(at) {
            let before = table.get(..at).unwrap_or_default().iter().rev();
            let before = before.copied().find(|sign| *sign != b' ');
            let begins = before.is_none_or(|sign| sign == b'\n' || self.signs.contains(&sign));
            let is_double = self.is_within && table.get(at + 1) == Some(&b'"');
            self.passed = is_double.then_some(at + 1);
            self.is_within = is_double || !self.is_within && begins;
        }
        self.is_within
    }
}

/// Marks what parts the cells of a table, where it is not within quotation marks: the end of a
/// row, a tab, and a comma between two digits or behind a web address.
pub fn cells(table: &str, sign: u8) -> String {
    let (bytes, mut quoted, mut from) = (table.as_bytes(), Quoted::new([sign; 3]), 0);
    let web = memchr::memmem::Finder::new("://");
    let is_blank = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_whitespace);
    let places = memchr::memchr3_iter(sign, b'\n', b'"', bytes);
    let places = places.filter(|at| !quoted.goes_on(bytes, *at)).filter(|at| {
        let cell = bytes.get(mem::replace(&mut from, *at)..*at).unwrap_or_default();
        is_blank(*at) || parts_digits(bytes, *at) || web.find(cell).is_some()
    });
    with_cells(table, places)
}

/// Marks where nobody reads on from the line above: each empty line, also one of a quotation, for
/// there a paragraph ends; the line below a heading of Markdown; and a field of a letter's head.
fn with_ends(text: &str) -> String {
    let (mut out, mut is_below) = (String::with_capacity(text.len()), false);
    for line in text.split_inclusive(['\n', WRAP]) {
        let own = line.trim_start_matches(|sign: char| sign.is_whitespace() || sign == '>');
        out.extend((own.is_empty() || is_below || mail::is_field(own)).then_some(CELL));
        out.push_str(line);
        is_below = own.starts_with('#') && own.trim_start_matches('#').starts_with(' ');
    }
    out
}

/// Marks each comma between two digits, also one of a number or in a string: for a look that may
/// see too much, but must miss nothing.
pub fn all_cells(text: &str) -> Cow<'_, str> {
    let places = memchr::memchr_iter(b',', text.as_bytes());
    let mut places = places.filter(|at| parts_digits(text.as_bytes(), *at)).peekable();
    if places.peek().is_none() { text.into() } else { with_cells(text, places).into() }
}

fn with_cells(text: &str, places: impl Iterator<Item = usize>) -> String {
    let (mut out, mut from) = (String::with_capacity(text.len()), 0);
    for at in places {
        let (before, sign) = (text.get(from..at), text.get(at..at + 1));
        out.push_str(before.unwrap_or_default());
        out.push(CELL);
        out.push_str(sign.unwrap_or_default());
        out.push(CELL);
        from = at + 1;
    }
    out + text.get(from..).unwrap_or_default()
}

/// Takes the marks of cells out: they are for who compares, not for who reads.
pub fn without_cells(mut text: String) -> String {
    if text.contains(CELL) {
        text.retain(|sign| sign != CELL);
    }
    text
}

/// The numbers of the lines, from 0, with which the rows of a table begin that has this sign
/// between its cells: one within quotation marks may go over some. One that is never closed goes
/// over none.
pub fn rows_of(table: &str, sign: u8) -> Vec<usize> {
    let (mut rows, mut line, mut quoted) = (vec![0], 0, Quoted::new([sign; 3]));
    for at in memchr::memchr2_iter(b'\n', b'"', table.as_bytes()) {
        let is_within = quoted.goes_on(table.as_bytes(), at);
        if table.as_bytes().get(at) == Some(&b'\n') {
            line += 1;
            rows.extend((!is_within).then_some(line));
        }
    }
    if quoted.is_within {
        rows.extend(rows.last().map_or(0, |last| last + 1)..=line);
    }
    rows
}

/// Whether a comma stands there, between two digits.
fn parts_digits(bytes: &[u8], at: usize) -> bool {
    let near = at.checked_sub(1).and_then(|before| bytes.get(before..at + 2));
    matches!(near, Some([before, b',', behind]) if before.is_ascii_digit() && behind.is_ascii_digit())
}

/// A text as a reader sees it: a blank where two parts touch, and for a line end in a string.
pub fn as_seen(text: String) -> String {
    let marks = [JOINT, WRAP];
    if text.contains(marks) { text.replace(marks, " ") } else { text }
}

/// Where a line of words that evid worked out says that a part was not read: the part in
/// brackets that ends so.
pub fn unread(line: &str) -> Option<&str> {
    let end = line.find(UNREAD)? + UNREAD.len();
    let start = line.get(..end)?.rfind('[')?;
    line.get(start..end)
}

/// The same text with blanks where evid says what stands between its parts: which lines of the
/// original a letter is, and that the rows of a page come once more.
pub fn without_own(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        if bare == ROWS || bare.starts_with(LETTER) && bare.ends_with(']') {
            out.extend(line.chars().map(|sign| if sign == '\n' { sign } else { ' ' }));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// What a reader sees of a page, or of some of its lines: what stands before these may hide
/// them, as `<!--` does.
fn page(text: &str, lines: Option<(usize, usize)>) -> String {
    let Some((from, to)) = lines else { return html::text(text) };
    let until = |line: usize| {
        let some = if line == 0 { &[] } else { some_lines(text.as_bytes(), (1, line)).0 };
        html::text(&String::from_utf8_lossy(some))
    };
    let (before, all) = (until(from.saturating_sub(1)), until(to));
    let both = before.trim_end().char_indices().zip(all.chars());
    let same = both.take_while(|((_, a), b)| a == b).last();
    let own = same.map_or(0, |((at, last), _)| at + last.len_utf8());
    let own = all.get(own..).unwrap_or_default();
    own.trim_start_matches(|sign: char| sign.is_whitespace() || sign == CELL).to_owned()
}

/// What tells how to read a text that says nothing true of it: its lines that are not ASCII. They
/// may come part by part.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signs {
    /// So many signs are UTF-8 and not ASCII, and so many are broken.
    whole: usize,
    broken: usize,
    /// So many stretches have an even number of bytes, and so many have not.
    pairs: usize,
    others: usize,
    /// So many lines are not in the encoding of China.
    foreign: usize,
}

impl Signs {
    /// Looks at some more lines.
    pub fn take(&mut self, lines: &[u8]) {
        let lines = lines.split(|byte| *byte == b'\n').filter(|line| !line.is_ascii());
        for line in lines {
            for chunk in line.utf8_chunks() {
                self.whole += chunk.valid().chars().filter(|sign| !sign.is_ascii()).count();
                self.broken += usize::from(!chunk.invalid().is_empty());
            }
            let runs = line.split(u8::is_ascii).filter(|run| !run.is_empty());
            let (pairs, others): (Vec<_>, Vec<_>) = runs.partition(|run| run.len() % 2 == 0);
            (self.pairs, self.others) = (self.pairs + pairs.len(), self.others + others.len());
            let is_broken = encoding_rs::GB18030.decode_without_bom_handling(line).1;
            self.foreign += usize::from(is_broken);
        }
    }

    /// The encoding of it all: UTF-8, if fewer signs are broken than are not; that of China, where
    /// what is not ASCII stands in pairs; else the one that browsers take.
    fn encoding(self) -> &'static encoding_rs::Encoding {
        if self.whole > self.broken {
            encoding_rs::UTF_8
        } else if self.foreign == 0 && self.pairs > self.others {
            encoding_rs::GB18030
        } else {
            encoding_rs::WINDOWS_1252
        }
    }

    /// Some of its lines as a text.
    pub fn read(self, lines: &[u8]) -> String {
        self.encoding().decode_without_bom_handling(lines).0.into_owned()
    }
}

fn guess(bytes: &[u8]) -> &'static encoding_rs::Encoding {
    let mut signs = Signs::default();
    signs.take(bytes);
    signs.encoding()
}

/// Whether what is no UTF-8 in such a text can only be guessed: each line is read as it stands
/// there, and neither a mark nor a name tells of an encoding.
pub fn is_to_guess(units: Units, head: &[u8]) -> bool {
    let is_by_itself = matches!(units, Units::Lines | Units::Cells(_) | Units::Messages);
    is_by_itself && by_mark(head).is_none() && told(&html::charset(head)).is_none()
}

/// The encoding of this name. Of what is no UTF-8 that name is false, and so is one that asks for
/// two bytes for a letter.
fn told(charset: &str) -> Option<&'static encoding_rs::Encoding> {
    let told = encoding_rs::Encoding::for_label(charset.as_bytes());
    told.filter(|told| told.output_encoding() != encoding_rs::UTF_8)
}

/// Some lines of a file, and how many it has.
pub fn some_lines(bytes: &[u8], (from, to): (usize, usize)) -> (&[u8], usize) {
    let mut ends: Vec<usize> = memchr::memchr_iter(b'\n', bytes).map(|at| at + 1).collect();
    ends.extend((ends.last() != Some(&bytes.len()) && !bytes.is_empty()).then_some(bytes.len()));
    let start =
        if from == 1 { Some(0) } else { from.checked_sub(2).and_then(|n| ends.get(n).copied()) };
    let end = ends.get(to.min(ends.len()).saturating_sub(1)).copied().unwrap_or_default();
    (start.and_then(|start| bytes.get(start..end)).unwrap_or_default(), ends.len())
}

/// Whether a letter of a mailbox begins there.
fn is_letter(bytes: &[u8]) -> bool {
    bytes.starts_with(b"From ")
}

/// How the words of a thing are divided, as far as its name and its beginning tell; and
/// whether they stand in its bytes as they are.
pub fn units(ext: &str, head: &[u8]) -> Result<(Units, bool), NoWords> {
    match hides(ext, head) {
        Some(Hides::Html | Hides::For(..)) => Ok((Units::Paragraphs, false)),
        _ if is_wide(head) => Ok((Units::Paragraphs, false)),
        Some(Hides::Mail | Hides::Calendar) => Ok((Units::Letters, false)),
        Some(Hides::Json) => Ok((Units::Messages, false)),
        None if is_mute(head) => Err(NoWords::Mute),
        None => Ok((plain(ext, head), is_utf8(head) && !is_told_another(head))),
    }
}

/// Whether XML tells of another encoding than UTF-8, of which its beginning may show nothing yet.
fn is_told_another(head: &[u8]) -> bool {
    let told = encoding_rs::Encoding::for_label(html::charset(head).as_bytes());
    head.starts_with(b"<?xml") && told.is_some_and(|told| told != encoding_rs::UTF_8)
}

/// Whether bytes are UTF-8. The last letter may be cut.
fn is_utf8(bytes: &[u8]) -> bool {
    str::from_utf8(bytes).map_or_else(|at| at.error_len().is_none(), |_| true)
}

/// Whether bytes are no text: zeros are among them, and more than a few, or in what is not
/// UTF-8. A log can have some.
fn is_mute(bytes: &[u8]) -> bool {
    let zeros = memchr::memchr_iter(0, bytes).count();
    zeros > 0 && (zeros * 4 >= bytes.len() || !is_utf8(bytes))
}

/// The encoding of which a mark at the beginning tells. With four bytes for a letter it begins as
/// with two; nothing here reads that.
fn by_mark(bytes: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    let told = encoding_rs::Encoding::for_bom(bytes).map(|(encoding, _)| encoding);
    told.filter(|_| !bytes.starts_with(b"\xff\xfe\0\0"))
}

/// Whether two bytes are one letter in it.
fn is_wide(bytes: &[u8]) -> bool {
    by_mark(bytes).is_some_and(|told| told != encoding_rs::UTF_8)
}

/// The beginning of a text in small letters, by the mark of its encoding if it has one.
fn beginning(bytes: &[u8]) -> String {
    let head = encoding_rs::UTF_8.decode(bytes.get(..1024).unwrap_or(bytes)).0;
    head.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']).to_ascii_lowercase()
}

fn hides(ext: &str, bytes: &[u8]) -> Option<Hides> {
    let head = beginning(bytes);
    let head = head.as_str();
    match ext.to_ascii_lowercase().as_str() {
        _ if head.starts_with("%pdf-") => Some(PDF),
        _ if head.starts_with("{\\rtf") => Some(OFFICE),
        _ if is_letter(bytes) && mail::begins(bytes) => Some(Hides::Mail),
        _ if calendar::is_one(head) => Some(Hides::Calendar),
        "doc" | "docx" | "odt" => Some(OFFICE),
        "eml" | "mbox" => Some(Hides::Mail),
        "html" | "htm" | "xhtml" => Some(Hides::Html),
        _ if head.starts_with("<!doctype html") || head.starts_with("<html") => Some(Hides::Html),
        "json" | "jsonl" | "ndjson" | "har" => Some(Hides::Json),
        _ if is_json(head) => Some(Hides::Json),
        // A table may begin with a title in quotation marks, or have but one column.
        "csv" | "tsv" => None,
        _ if has_values(head) => Some(Hides::Json),
        _ => None,
    }
}

/// Whether a text begins as JSON does: a table, or a list of tables, lists or strings.
fn is_json(head: &str) -> bool {
    let next = |sign| head.strip_prefix(sign).and_then(|rest| rest.trim_start().chars().next());
    matches!(next('{'), Some('"' | '}')) || matches!(next('['), Some('{' | '[' | '"' | ']'))
}

/// Whether a text begins with other lists of JSON, or with strings, and with nothing else: each
/// ends with its line. `"No," she said` and `[1] Done` are none.
fn has_values(head: &str) -> bool {
    let mut values = serde_json::Deserializer::from_str(head).into_iter::<&RawValue>();
    let mut is_one = head.starts_with(['[', '"']);
    while is_one {
        match values.next() {
            Some(Ok(_)) => {
                let behind = head.get(values.byte_offset()..).unwrap_or_default();
                let behind = behind.trim_start_matches([' ', '\t', '\r']);
                is_one = behind.is_empty() || behind.starts_with('\n');
            }
            Some(Err(wrong)) => return wrong.is_eof(),
            None => return true,
        }
    }
    false
}

/// Turns bytes into text: by their mark at the beginning, as UTF-8, or by the name of their
/// encoding, which a page or a letter tells. `None`: no text, or nothing true tells how to read it.
fn decode<'b>(bytes: &'b [u8], charset: &str) -> Option<Cow<'b, str>> {
    if let Some(encoding) = by_mark(bytes) {
        return Some(encoding.decode(bytes).0);
    }
    if is_mute(bytes) {
        return None;
    }
    let encoding =
        told(&if charset.is_empty() { html::charset(bytes) } else { charset.to_owned() });
    // This one writes Japanese in the signs of ASCII: only its name tells.
    let is_hidden = encoding == Some(encoding_rs::ISO_2022_JP) && bytes.is_ascii();
    match str::from_utf8(bytes) {
        Ok(text) if !is_hidden => Some(Cow::Borrowed(text)),
        Ok(_) | Err(_) => Some(encoding?.decode(bytes).0),
    }
}

/// The same, or else by a guess from all bytes of the file; and why what is not found in it may be
/// there all the same.
fn as_it_seems<'b>(some: &'b [u8], charset: &str, all: &[u8]) -> (Cow<'b, str>, &'static str) {
    match decode(some, charset) {
        // Who adds a line to a text with two bytes for a letter may write it with one.
        Some(Cow::Owned(text))
            if text.contains(char::REPLACEMENT_CHARACTER)
                || is_wide(some) && memchr::memmem::find(some, b"\r\n").is_some() =>
        {
            (text.into(), BROKEN)
        }
        Some(text) => (text, ""),
        None => (guess(all).decode(some).0, GUESSED),
    }
}

/// What somebody wrote, as far as it can be read: by the mark at its beginning, or as UTF-8;
/// `\u5e74` as the letter that it stands for, as many a program writes it. `None`: with a zero
/// in it, it is no text.
pub fn written(bytes: &[u8]) -> Option<String> {
    let text = match by_mark(bytes) {
        Some(encoding) => encoding.decode(bytes).0.into_owned(),
        None if bytes.contains(&0) => return None,
        None => String::from_utf8_lossy(bytes).into_owned(),
    };
    Some(if text.contains("\\u") { json::letters(&text) } else { text })
}

fn asked(program: &str, words: &[&str], path: &Path) -> Result<String, NoWords> {
    let mut command = Command::new(program);
    for word in words {
        if *word == "FILE" {
            command.arg(path)
        } else {
            command.arg(word)
        };
    }
    let unread = |why: String| Err(NoWords::Unread(why));
    match command.stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(said) if !said.status.success() => {
            unread(format!("{program} could not read it (a password?)"))
        }
        Ok(said) if said.stdout.trim_ascii().is_empty() => {
            unread(format!("{program} found no text in it (a scan?)"))
        }
        Ok(said) => Ok(String::from_utf8_lossy(&said.stdout).into_owned()),
        Err(_) => unread(format!("it takes {program}, which is not on this computer")),
    }
}
