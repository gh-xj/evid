//! Words against a text: in which of its lines they stand, whether a quote is there letter by
//! letter or only nearly, and which passage comes nearest to one that is not.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::iter;
use std::mem;
use std::str::CharIndices;

use memchr::memmem;
use unicode_normalization::char::{
    canonical_combining_class, decompose_compatible, is_combining_mark,
};

use crate::room::{self, Room};
use crate::text::{CELL, JOINT, Text};

/// So much of a text is read at a time. Lines that end so near to the end of a part come again
/// in the next one, so that a phrase which goes over the border is found.
const PART: usize = 1 << 20;
const AGAIN: usize = 4 << 10;
/// A long line is taken to be as long as this: a letter with what hangs on it.
const LINE: usize = 16 << 20;
/// So much, where it does not matter how a text is parted.
const STEP: usize = 128 << 10;
/// So many bytes a processor compares at once, or nearly.
const BLOCK: usize = 32;
/// So many signs are shown around a quote.
const SHOWN: usize = 300;
/// No number is as long as that.
const NUMBER: usize = 40;
/// It begins a code by which a program colours what it prints.
const ESC: char = '\u{1b}';
/// Why nobody can tell whether a quote is whole.
pub const PARTED: &str = "a hyphen stands beside them there, and they may be only a part of a word: \
                          quote it too, with what is on its other side";

thread_local! {
    /// The memory for a part of a text, and for its folded form, from one text to the next:
    /// to ask for new memory each time takes longer than the search.
    static HELD: Cell<Vec<u8>> = const { Cell::new(Vec::new()) };
    static SMALL: Cell<String> = const { Cell::new(String::new()) };
}

/// A text that is read part by part, each made of whole lines.
pub struct Parts<R> {
    source: R,
    held: Vec<u8>,
    /// So much of that was handed over and does not come again.
    done: usize,
    /// The number of the line that begins there.
    line: usize,
    /// Room for a long line; and what is held in otherwise.
    room: Option<Room>,
    small: Vec<u8>,
}

/// Some lines of a text.
pub struct Part<'t> {
    /// The number of the first; and of the first one that comes again in the next part, with
    /// what follows it there.
    pub first: usize,
    pub again: usize,
    pub lines: &'t [u8],
    /// Those of them that do not come again, with the end of the last.
    pub own: &'t [u8],
}

impl<R: Read> Parts<R> {
    pub fn new(source: R) -> Parts<R> {
        let mut held = HELD.take();
        held.clear();
        Parts { source, held, done: 0, line: 1, room: None, small: Vec::new() }
    }

    pub fn next_part(&mut self) -> io::Result<Option<Part<'_>>> {
        self.held.drain(..self.done);
        self.done = 0;
        if self.room.is_some() {
            let big = mem::replace(&mut self.held, mem::take(&mut self.small));
            self.held.clear();
            self.held.extend_from_slice(&big);
            room::spare(big);
            self.room = None;
        }
        let first = self.line;
        loop {
            // A long line is held whole. How long it is, only its end will tell.
            if self.held.len() > PART && self.room.is_none() {
                self.room = Some(Room::take(LINE as u64));
                let mut big = room::memory(LINE);
                big.extend_from_slice(&self.held);
                self.small = mem::replace(&mut self.held, big);
            }
            // What is held grows to two parts, and is asked for at once.
            let more = (PART * 2 + 1).saturating_sub(self.held.len());
            self.held.reserve_exact(more);
            let source = self.source.by_ref();
            if source.take(PART as u64).read_to_end(&mut self.held)? == 0 {
                self.done = self.held.len();
                let lines = self.held.as_slice();
                let last = Part { first, again: usize::MAX, lines, own: lines };
                return Ok(Some(last).filter(|last| !last.lines.is_empty()));
            }
            let sure = self.held.len().saturating_sub(AGAIN);
            let sure = self.held.get(..sure).unwrap_or_default();
            let Some(end) = memchr::memrchr(b'\n', sure) else { continue };
            self.line += memchr::memchr_iter(b'\n', sure).count();
            self.done = end + 1;
            let whole = memchr::memrchr(b'\n', &self.held).unwrap_or(end);
            let some = |to: usize| self.held.get(..to).unwrap_or_default();
            let (lines, own) = (some(whole), some(end + 1));
            return Ok(Some(Part { first, again: self.line, lines, own }));
        }
    }
}

impl<R> Drop for Parts<R> {
    /// The next text is read into the same memory.
    fn drop(&mut self) {
        let mut held = mem::take(&mut self.held);
        if self.room.is_some() {
            room::spare(mem::replace(&mut held, mem::take(&mut self.small)));
        }
        HELD.set(held);
    }
}

/// Reads a text to its end, part by part: with each come the number of its first line, and of the
/// first one that comes again in the next.
pub fn parts(source: &mut dyn Read, each: &mut dyn FnMut(usize, usize, &str)) -> io::Result<()> {
    let mut parts = Parts::new(source);
    while let Some(part) = parts.next_part()? {
        each(part.first, part.again, &as_text(part.lines));
    }
    Ok(())
}

/// A text of which only some lines matter: of all others little more is handed on than that they
/// end, so that each line has the number that it has in the text.
pub struct Wanted<'w, R> {
    source: R,
    wanted: &'w BTreeSet<usize>,
    line: usize,
    /// So much still goes through of what follows a line that matters.
    behind: usize,
}

impl<'w, R: Read> Wanted<'w, R> {
    pub fn new(source: R, wanted: &'w BTreeSet<usize>) -> Wanted<'w, R> {
        Wanted { source, wanted, line: 1, behind: 0 }
    }

    /// Moves what is handed on of these bytes to their beginning, and gives how much it is.
    fn chosen(&mut self, bytes: &mut [u8]) -> usize {
        let (mut from, mut to) = (0, 0);
        while let Some(rest) = bytes.get(from..).filter(|rest| !rest.is_empty()) {
            let end = memchr::memchr(b'\n', rest).map(|at| at + 1);
            let long = end.unwrap_or(rest.len());
            let is_wanted = self.wanted.contains(&self.line);
            let some = if is_wanted { long } else { self.behind.min(long) };
            self.behind = if is_wanted { AGAIN } else { self.behind - some };
            bytes.copy_within(from..from + some, to);
            to += some;
            if let Some(end) = end {
                self.line += 1;
                if some < end
                    && let Some(last) = bytes.get_mut(to)
                {
                    *last = b'\n';
                    to += 1;
                }
            }
            from += long;
        }
        to
    }
}

impl<R: Read> Read for Wanted<'_, R> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.source.read(room)?;
            let some = self.chosen(room.get_mut(..read).unwrap_or_default());
            if read == 0 || some > 0 {
                return Ok(some);
            }
        }
    }
}

/// Bytes as text, with a mark where they are none. The first way does the same as the second
/// for nearly all, and is several times faster.
fn as_text(bytes: &[u8]) -> Cow<'_, str> {
    str::from_utf8(bytes).map_or_else(|_| String::from_utf8_lossy(bytes), Cow::Borrowed)
}

/// Passes over a code by which a program colours what it prints, from behind its `ESC`: `[`, some
/// signs and a letter; `]` up to its end; or a mark and one sign, as in `(B`. Many a log is cut off
/// within one: what stands behind that is there to be read.
fn pass_colour(signs: &mut CharIndices) {
    let code = signs.as_str();
    let rest = if let Some(title) = code.strip_prefix(']') {
        let end = title.find(['\u{7}', ESC, '\n']).unwrap_or(title.len());
        let rest = title.get(end..).unwrap_or_default();
        rest.strip_prefix('\u{7}').or(rest.strip_prefix("\u{1b}\\")).unwrap_or(title)
    } else {
        let (code, inner) = code.strip_prefix('[').map_or((code, '/'), |code| (code, '?'));
        let rest = code.trim_start_matches(|sign| (' '..=inner).contains(&sign));
        rest.strip_prefix(|sign| ('0'..='~').contains(&sign)).unwrap_or(rest)
    };
    while signs.as_str().len() > rest.len() {
        signs.next();
    }
}

/// The letters of a text, without the codes that colour it.
fn seen(text: &str) -> impl Iterator<Item = char> {
    let mut signs = text.char_indices();
    iter::from_fn(move || {
        loop {
            let (_, sign) = signs.next()?;
            if sign != ESC {
                return Some(sign);
            }
            pass_colour(&mut signs);
        }
    })
}

/// What a folded text is written into, each letter with the place where it stands in the text.
trait Folded {
    fn letter(&mut self, letter: char, at: usize);

    /// The same for signs of ASCII without a blank between them, as they stand there. Nearly
    /// all of a big text comes this way: what can take them at once has to.
    fn run(&mut self, run: &str, at: usize) {
        for (behind, sign) in run.char_indices() {
            self.letter(sign.to_ascii_lowercase(), at + behind);
        }
    }
}

impl Folded for String {
    fn letter(&mut self, letter: char, _: usize) {
        self.push(letter);
    }

    fn run(&mut self, run: &str, _: usize) {
        let from = self.len();
        self.push_str(run);
        self.get_mut(from..).unwrap_or_default().make_ascii_lowercase();
    }
}

/// How many printable signs of ASCII stand at the beginning of a text. After a few it looks at
/// many at once: an address or an encoded picture is one run of thousands.
fn run_of(text: &[u8]) -> usize {
    let is_sign = |byte: &&u8| byte.is_ascii_graphic();
    let few = text.iter().take(BLOCK).take_while(is_sign).count();
    if few < BLOCK {
        return few;
    }
    let is_run = |block: &&[u8]| block.iter().fold(true, |all, byte| all & byte.is_ascii_graphic());
    let many = text.chunks_exact(BLOCK).take_while(is_run).count() * BLOCK;
    many + text.iter().skip(many).take_while(is_sign).count()
}

/// Gives the letters of a text as a search sees them, each with where it stands: without
/// capitals, width and accents, any run of blanks as one, and none beside a Chinese letter.
fn fold(text: &str, out: &mut impl Folded) {
    Folding::default().go_on(text, out);
}

/// What has to be known of a text up to a place in order to go on from there.
#[derive(Default)]
struct Folding {
    /// Whether the letter before is one that takes no blank; none, at the beginning.
    before: Option<bool>,
    /// Where the blanks began that stand behind it.
    blank: Option<usize>,
}

impl Folding {
    fn go_on(&mut self, text: &str, out: &mut impl Folded) {
        let Folding { before, blank } = self;
        let mut next = 0;
        loop {
            let (at, rest) = (next, text.get(next..).unwrap_or_default());
            let run = run_of(rest.as_bytes());
            if run > 0 {
                if let Some(blank) = blank.take()
                    && *before == Some(false)
                {
                    out.letter(' ', blank);
                }
                *before = Some(false);
                out.run(rest.get(..run).unwrap_or_default(), at);
                next += run;
                continue;
            }
            let mut signs = rest.char_indices();
            let Some((_, letter)) = signs.next() else { return };
            if letter == ESC {
                pass_colour(&mut signs);
            }
            next += signs.offset();
            if letter == ESC {
                continue;
            }
            if letter.is_whitespace() {
                *blank = blank.or(Some(at));
                continue;
            }
            let is_tight = is_tight(letter);
            let mut one = |small: char| {
                if let Some(blank) = blank.take()
                    && *before == Some(false)
                    && !is_tight
                {
                    out.letter(' ', blank);
                }
                *before = Some(is_tight);
                out.letter(small, at);
            };
            match letter {
                '\u{200c}' | '\u{200d}' => {}
                unseen if is_unseen(unseen) => {}
                '‘' | '’' | '‚' | '′' => one('\''),
                '“' | '”' | '„' | '″' | '«' | '»' => one('"'),
                '−' | '\u{2010}' | '\u{2011}' => one('-'),
                '\u{4e00}'..='\u{9fff}' => one(letter),
                // Only accents go: in Japan and India such marks make another letter.
                _ => decompose_compatible(letter, |part| {
                    if !matches!(part, '\u{300}'..='\u{36f}') && !part.is_whitespace() {
                        part.to_lowercase().for_each(&mut one);
                    }
                }),
            }
        }
    }
}

pub fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold(text, &mut out);
    out
}

/// A folded text, and the place in the text of each of its bytes.
impl Folded for (String, Vec<usize>) {
    fn letter(&mut self, letter: char, at: usize) {
        self.0.push(letter);
        self.1.extend(iter::repeat_n(at, letter.len_utf8()));
    }
}

fn folded_with_places(text: &str) -> (String, Vec<usize>) {
    let mut both = (String::with_capacity(text.len()), Vec::with_capacity(text.len()));
    fold(text, &mut both);
    both
}

/// Chinese and Japanese letters: their writers set no blanks between words.
fn is_chinese(letter: char) -> bool {
    matches!(letter, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{3ffff}')
}

/// Letters of Thai, Lao, Burmese and Khmer: there no blanks stand between words either.
fn has_no_blanks(letter: char) -> bool {
    matches!(letter, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}')
}

pub fn is_money(sign: char) -> bool {
    matches!(sign, '$' | '＄' | '£' | '¥' | '￥' | '\u{20a0}'..='\u{20cf}')
}

/// Whether there may be more than one word: Chinese sets no blanks between them.
pub fn has_several(text: &str) -> bool {
    text.trim().contains(char::is_whitespace) || !text.is_ascii()
}

/// A letter or a mark of Chinese or Japanese. A blank beside it, or the end of a line, means
/// nothing; but beside a Latin letter or a digit it does, also in their wide form.
fn is_tight(letter: char) -> bool {
    let is_latin = matches!(letter, '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ');
    let is_mark = matches!(letter, '\u{3001}'..='\u{303f}' | '\u{ff01}'..='\u{ffef}');
    is_chinese(letter) || is_mark && !is_latin
}

/// A phrase that is searched for, in its folded form: without quotation marks around it, and
/// of a web address only what names the page.
pub fn phrase(text: &str) -> String {
    let small = folded(text);
    let bare = small.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
    let bare = bare.filter(|bare| !bare.is_empty()).unwrap_or(&small);
    let page = bare.split('#').next().unwrap_or_default().trim_end_matches('/');
    if is_web(bare) { page.to_owned() } else { bare.to_owned() }
}

fn is_web(words: &str) -> bool {
    words.starts_with("http://") || words.starts_with("https://")
}

/// Whether words end within a web address, or with one: nothing behind its beginning closes it, as
/// a blank does, or the second mark or bracket of two.
fn ends_in_web(words: &str) -> bool {
    let from = ["http://", "https://"].iter().filter_map(|begin| words.rfind(begin)).max();
    let Some(address) = from.and_then(|from| words.get(from..)) else { return false };
    let is_end =
        |sign: char| sign.is_whitespace() || is_tight(sign) || "\"'<>`*|]}”’»".contains(sign);
    !address.contains(is_end) && (address.contains('(') || !address.contains(')'))
}

/// Whether a web address goes on there: `/terms-old` is another page than `/terms`, while
/// `/terms/` and `/terms#fees` are not; nor is one that a sentence or a mark ends, as in
/// `/terms? Yes` and `__/terms__`.
fn is_other_page(behind: &str) -> bool {
    let rest = behind.strip_prefix('/').unwrap_or(behind);
    let next = rest.trim_start_matches(|c| "-_/?&=%~+@.,:;(".contains(c));
    !rest.starts_with('(') && next.starts_with(|c: char| c.is_ascii_alphanumeric())
}

/// Whether the words at a place of a text are whole there: neither the first nor the last of
/// them is a part of a longer word, or of a longer number, as `0` is in `10`, `0.5` and `0%`.
/// `borders` are the places, in their order, where a cell begins or ends whatever its signs.
fn is_whole(text: &str, borders: &[usize], at: usize, words: &str) -> bool {
    let Some((before, rest)) = text.split_at_checked(at) else { return false };
    let behind = rest.get(words.len()..).unwrap_or_default();
    let end = at + words.len();
    let is_apart = |at: usize| borders.binary_search(&at).is_ok() || is_in_list(text, at);
    let begins = || (begins_inside(before, words) || is_grouped(text, at)) && !is_apart(at);
    let ends = || (ends_inside(words, behind) || is_grouped(text, end)) && !is_apart(end);
    let is_other = || is_other_page(behind) && ends_in_web(words) && !is_apart(end);
    !(begins() || ends() || is_other())
}

/// The digits around a place of a text, with the signs of this kind between them, if one of these
/// stands right there.
fn digits_around(text: &str, at: usize, sign: char) -> Option<String> {
    let (before, behind) = text.split_at_checked(at)?;
    let is_there = before.ends_with(sign) || behind.starts_with(sign);
    let is_part = |c: &char| c.is_ascii_digit() || *c == sign;
    let head: Vec<char> = before.chars().rev().take(NUMBER).take_while(is_part).collect();
    let tail = behind.chars().take(NUMBER).take_while(is_part);
    is_there.then(|| head.into_iter().rev().chain(tail).collect())
}

/// Whether a number goes on there in groups of three, as `30_000` is written in a program. In a
/// name as `img_001_002` or `2026_001` none does.
fn is_grouped(text: &str, at: usize) -> bool {
    let run = digits_around(text, at, '_').unwrap_or_default();
    let mut groups = run.split('_');
    let first = groups.next().unwrap_or_default();
    (1..=3).contains(&first.len()) && !first.starts_with('0') && groups.all(|more| more.len() == 3)
}

/// Whether a comma of a list as in `1,95,1200` ends or begins at a place of a text: the digits
/// between more than one of them are not those of one number, as in `1,200,000` or `12,00,000`.
fn is_in_list(text: &str, at: usize) -> bool {
    let Some(run) = digits_around(text, at, ',') else { return false };
    let groups: Vec<usize> = run.trim_matches(',').split(',').map(str::len).collect();
    let is_number = |groups: &[usize]| match groups {
        [first, middle @ .., 3] => {
            (1..=3).contains(first) && middle.iter().all(|group| (2..=3).contains(group))
        }
        _ => false,
    };
    groups.len() > 2 && !is_number(&groups) || run.len() > NUMBER
}

/// A sign of a number that goes on only if another digit follows: `0.5`, `1,000`, `1/0`, `5-7`.
fn is_joint(sign: char) -> bool {
    ".,/:-–~'’．：／－～〜٫٬".contains(sign)
}

/// So many times the number before it: `3万` is not 3.
fn is_unit(sign: char) -> bool {
    "万亿億萬兆千百".contains(sign)
}

/// `1，000` is a number; `1，2` are two.
fn is_group(sign: char, behind: &str) -> bool {
    let digits = behind.chars().take_while(char::is_ascii_digit).count();
    sign == '，' && digits == 3
}

/// A letter of a word that ends with a blank.
fn is_letter(c: char) -> bool {
    c.is_alphabetic() && is_joined(c, c)
}

fn is_hyphen(sign: char) -> bool {
    matches!(sign, '-' | '\u{2010}' | '\u{2011}' | '\u{ad}')
}

/// Letters that make one word when they touch.
fn is_joined(a: char, b: char) -> bool {
    let is_part = |c: char| c.is_alphanumeric() && !is_chinese(c) && !has_no_blanks(c);
    is_part(a) && is_part(b)
}

/// Signs that nobody sees: where a long word may be parted, which way it runs; and the bell and the
/// change to other letters, which a terminal is told.
fn is_unseen(sign: char) -> bool {
    matches!(
        sign,
        '\u{7}'
            | '\u{e}'
            | '\u{f}'
            | '\u{ad}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2060}'
            | '\u{feff}'
    )
}

/// Signs that nobody sees, inside a word.
fn is_hidden(sign: char) -> bool {
    matches!(sign, '\u{ad}' | '\u{200c}' | '\u{200d}' | '\u{2060}')
}

/// Words in marks, so that they can be searched for as they stand there: what would end the marks
/// or the line is written out, and what nobody would see, but no sign of a letter.
pub fn named(words: &str) -> String {
    let is_own = |sign| is_combining_mark(sign) || matches!(sign, '\'' | '\u{200c}' | '\u{200d}');
    let mut out = String::from("\"");
    for sign in words.chars() {
        if is_own(sign) { out.push(sign) } else { out.extend(sign.escape_debug()) }
    }
    out + "\""
}

/// The last sign of a text, the one before it, and so on: three.
fn three(mut signs: impl Iterator<Item = char>) -> [char; 3] {
    [0; 3].map(|_| signs.next().unwrap_or(' '))
}

/// Whether a sign is none of those that are a part of the letter before them, as an accent that
/// stands by itself, or the sign that joins two letters in Hindi.
fn stands_alone(sign: &char) -> bool {
    !is_hidden(*sign) && canonical_combining_class(*sign) == 0
}

fn begins_inside(before: &str, words: &str) -> bool {
    let [first, second, _] = three(words.chars());
    let [near, far, third] = three(before.chars().rev());
    let seen = before.chars().rev().find(stands_alone).unwrap_or(' ');
    let is_minus = |sign| matches!(sign, '-' | '−' | '–' | '－' | '\u{2010}' | '\u{2011}');
    // `.05` and `1.5e+22`; but `No.7`, `*.7z` and the dots before the number of a page.
    let is_point = near == '.' && !far.is_alphanumeric() && !".*/\\".contains(far);
    let is_power = near == '+' && matches!(far, 'e' | 'E') && third.is_ascii_digit();
    if is_money(first) && second.is_ascii_digit() {
        return is_minus(near);
    }
    let is_number = is_minus(near)
        || is_point
        || is_power
        || is_money(near) && is_minus(far)
        || far.is_ascii_digit() && (is_joint(near) || is_unit(near) || is_group(near, words));
    is_joined(seen, first) || first.is_ascii_digit() && is_number
}

fn ends_inside(words: &str, behind: &str) -> bool {
    let [last, before, _] = three(words.chars().rev());
    let [near, far, _] = three(behind.chars());
    let seen = behind.chars().find(|sign| !is_hidden(*sign)).unwrap_or(' ');
    let letter = words.chars().rev().find(stands_alone).unwrap_or(' ');
    // Kilograms, kilometres and the like are no thousands.
    let is_kilo = ["千克", "千米", "千瓦", "千卡"].iter().any(|kilo| behind.starts_with(kilo));
    let is_number = matches!(near, '%' | '％' | '‰')
        || is_unit(near) && !is_kilo
        || far.is_ascii_digit() && is_joint(near)
        || is_group(near, behind.strip_prefix('，').unwrap_or_default());
    // `3万` goes on in `3万5000` and in `3万亿`.
    let is_unit_of = is_unit(last) && before.is_ascii_digit();
    is_joined(letter, seen)
        || is_combining_mark(near)
        || last.is_ascii_digit() && is_number
        || is_unit_of && (near.is_ascii_digit() || is_unit(near))
}

/// Whether words that stand at a place of a text are a part of a longer one there by a sign that
/// joins letters: `refundable` in `non-refundable`, `can` in `can't`, `admin` in `not_admin`. Who
/// searches for them sees the line; who quotes them would say something else.
fn is_cut(text: &str, at: usize, words: &str) -> bool {
    let (before, rest) = text.split_at_checked(at).unwrap_or_default();
    let ([first, ..], [last, ..]) = (three(words.chars()), three(words.chars().rev()));
    // `non-**refundable**` is one word too.
    let is_own = |sign: &char| *sign != '*';
    let [near, far, _] = three(before.chars().rev().filter(is_own));
    let behind = rest.get(words.len()..).unwrap_or_default();
    let [next, then, more] = three(behind.chars().filter(is_own));
    let joins = |sign: char, a: char, b: char| match sign {
        '-' | '\u{2010}' | '\u{2011}' => is_letter(a) && is_letter(b),
        '_' => is_joined(a, b),
        _ => false,
    };
    let is_not = matches!(next, '\'' | '’') && matches!(then, 't' | 'T') && !is_joined(then, more);
    // `BBB+`, `C#`, and `12+` months.
    let is_more = (next == '+' || next == '#' && then != '#') && !then.is_alphanumeric();
    joins(near, far, first)
        || joins(next, last, then)
        || is_letter(last) && is_not
        || (is_letter(last) || last.is_ascii_digit()) && is_more
}

/// All places in a text where words stand whole; `borders` as in `is_whole`.
fn wholes<'t>(
    text: &'t str,
    borders: &'t [usize],
    words: &'t str,
) -> impl Iterator<Item = usize> + 't {
    let (finder, mut from) = (memmem::Finder::new(words.as_bytes()), 0);
    iter::from_fn(move || {
        loop {
            let at = from + finder.find(text.as_bytes().get(from..)?)?;
            from = at + 1;
            if words.is_empty() {
                return None;
            }
            if is_whole(text, borders, at, words) {
                return Some(at);
            }
        }
    })
}

/// Which of the words stand in a line, one bit for each: whole, or perhaps only inside longer
/// ones; and over how many more lines one of them goes on that begins there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub whole: u128,
    pub inside: u128,
    pub more: usize,
}

/// A folded text that is made of lines or of letters: where these begin in the text, and in
/// what it became; and where cells begin or end there.
struct Lined<'s> {
    starts: &'s [usize],
    small: String,
    at_small: Vec<usize>,
    borders: Vec<usize>,
}

impl Lined<'_> {
    /// All that begins up to this place of the text begins here.
    fn begin(&mut self, at: usize) {
        while self.starts.get(self.at_small.len()).is_some_and(|start| *start <= at) {
            self.at_small.push(self.small.len());
        }
    }
}

impl Folded for Lined<'_> {
    fn letter(&mut self, letter: char, at: usize) {
        self.begin(at);
        if letter == CELL { self.borders.push(self.small.len()) } else { self.small.push(letter) }
    }

    /// A line begins behind the end of another: never inside a run, which has no blank.
    fn run(&mut self, run: &str, at: usize) {
        self.begin(at);
        self.small.run(run, at);
    }
}

/// Finds words, each a phrase in its folded form, in a text that is made of lines or of
/// letters: `starts` are the places where these begin, the first of them 0.
pub fn find(text: &str, starts: &[usize], words: &[String]) -> BTreeMap<usize, Seen> {
    let mut small = SMALL.take();
    small.clear();
    let mut lined = Lined { starts, small, at_small: Vec::new(), borders: Vec::new() };
    fold(text, &mut lined);
    let Lined { mut small, at_small, borders, .. } = lined;
    let mut found: BTreeMap<usize, Seen> = BTreeMap::new();
    for (number, word) in words.iter().enumerate().filter(|(_, word)| !word.is_empty()) {
        let line = |at: usize| at_small.partition_point(|start| *start <= at).saturating_sub(1);
        for at in memmem::find_iter(small.as_bytes(), word.as_bytes()) {
            let (first, bit) = (line(at), 1 << number);
            let seen = found.entry(first).or_default();
            let is_whole = seen.whole & bit == 0 && is_whole(&small, &borders, at, word);
            if is_whole || seen.inside & bit == 0 {
                seen.more = seen.more.max(line(at + word.len() - 1) - first);
            }
            seen.inside |= bit;
            seen.whole |= if is_whole { bit } else { 0 };
        }
    }
    small.clear();
    small.shrink_to(PART * 2);
    SMALL.set(small);
    found
}

/// Which of the words can stand somewhere in a text, be it inside longer ones: one bit for each;
/// `None` where that is not sure. It asks nothing of lines, so a text goes through it in steps
/// that are small enough to stay near the processor.
pub fn inside(source: &mut dyn Read, words: &[String]) -> io::Result<Option<u128>> {
    let longest = words.iter().map(String::len).max().unwrap_or_default();
    let (mut held, mut small, mut folding) = (HELD.take(), SMALL.take(), Folding::default());
    small.clear();
    held.resize(STEP.max(held.len()), 0);
    let mut lined = Lined { starts: &[], small, at_small: Vec::new(), borders: Vec::new() };
    let (mut seen, mut cut) = (0, 0);
    loop {
        let read = source.read(held.get_mut(cut..).unwrap_or_default())?;
        let bytes = held.get(..cut + read).unwrap_or_default();
        // The last letter may be cut.
        let (text, rest) = match str::from_utf8(bytes) {
            Ok(text) => (text, 0),
            Err(at) => {
                let (whole, rest) = bytes.split_at_checked(at.valid_up_to()).unwrap_or_default();
                (str::from_utf8(whole).unwrap_or_default(), rest.len())
            }
        };
        if rest > 3 || read == 0 && rest > 0 || memchr::memchr(ESC as u8, bytes).is_some() {
            return Ok(None);
        }
        folding.go_on(text, &mut lined);
        for (number, word) in words.iter().enumerate().filter(|(_, word)| !word.is_empty()) {
            let is_there = || memmem::find(lined.small.as_bytes(), word.as_bytes()).is_some();
            seen |= u128::from(seen >> number & 1 == 1 || is_there()) << number;
        }
        if read == 0 {
            break;
        }
        let end = text.len();
        held.copy_within(end..end + rest, 0);
        cut = rest;
        // A word may begin in this step and end in the next.
        let from = lined.small.len().saturating_sub(longest);
        lined.small.drain(..lined.small.floor_char_boundary(from));
        lined.borders.clear();
    }
    HELD.set(held);
    SMALL.set(lined.small);
    Ok(Some(seen))
}

/// The places where the lines of a text begin.
pub fn lines(text: &str) -> Vec<usize> {
    iter::once(0).chain(memchr::memchr_iter(b'\n', text.as_bytes()).map(|at| at + 1)).collect()
}

/// At most so many signs of a text, with the first of these words in it that is there.
pub fn around(text: &str, words: &[String], shown: usize) -> String {
    if text.len() <= shown {
        return text.trim().to_owned();
    }
    let (small, places) = folded_with_places(text);
    let first = words.iter().filter_map(|word| wholes(&small, &[], word).next()).min();
    cut(text, first.and_then(|at| places.get(at)).copied().unwrap_or_default(), shown)
}

/// At most so many signs of a text, with this place in it. What was cut is marked.
fn cut(text: &str, at: usize, shown: usize) -> String {
    let before = text.get(..at).unwrap_or_default().char_indices().rev().nth(shown / 3);
    let from = before.map_or(0, |(from, _)| from);
    let rest = text.get(from..).unwrap_or_default();
    let to = rest.char_indices().nth(shown).map_or(rest.len(), |(to, _)| to);
    let mark = |is_cut| if is_cut { "[...]" } else { "" };
    let words = rest.get(..to).unwrap_or_default().trim();
    format!("{}{words}{}", mark(from > 0), mark(to < rest.len()))
}

/// How a quote stands in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quote {
    /// All of it, letter by letter: the sentences in which it stands.
    There(Vec<String>),
    /// So too, in this sentence; but it may be only a part of a word, for the reason `PARTED`.
    Parted(String),
    /// Only without regard to capitals, width, or the form of quotation marks.
    Nearly(String),
    /// Not in it. This passage comes nearest, if any does.
    Absent(Option<String>),
}

pub fn quote(text: &Text, words: &str) -> Quote {
    let text = visible(&text.marked());
    let apart = Laid::new(&text.replace(JOINT, " "));
    // `''` is how YAML writes `'`, and `\n` a string a line end.
    let single = words.contains("''").then(|| words.replace("''", "'"));
    let string = || format!("\"{}\"", squeezed(words).replace('"', "\\\""));
    let plain = words.contains('\\').then(|| serde_json::from_str::<String>(&string()).ok());
    let forms = [Some(words.to_owned()), single, plain.flatten()].into_iter().flatten();
    let forms: Vec<String> = forms.map(|words| visible(&words.replace(JOINT, " "))).collect();
    let read = |words: &String| Laid::new(&as_quoted(&text, words)?).there(words);
    let stands = forms.iter().filter_map(|words| apart.there(words));
    let mut parted = None;
    for found in stands.chain(forms.iter().filter_map(read)) {
        if matches!(found, Quote::There(_)) {
            return found;
        }
        parted = parted.or(Some(found));
    }
    parted.unwrap_or_else(|| apart.nearest(forms.first().map_or("", String::as_str)))
}

/// The text with each place read as the quote has it that may be read in more than one way: where
/// parts of a page touch, and where a line ends behind a hyphen. `None`, if the signs of the quote
/// stand nowhere in it, whatever is between them.
fn as_quoted(text: &str, words: &str) -> Option<String> {
    let bare = |text| runs(text).map(|(signs, _)| signs).collect::<String>();
    let (all, wanted) = (bare(text), bare(words));
    let mut places = memmem::find_iter(all.as_bytes(), wanted.as_bytes()).peekable();
    places.peek().filter(|_| !wanted.is_empty())?;
    let (mut said, mut at) = (BTreeMap::new(), 0);
    for (signs, gap) in runs(words) {
        at += signs.len();
        said.insert(at, gap);
    }
    let (mut out, mut at, mut place) = (String::with_capacity(text.len()), 0, None);
    for (signs, gap) in runs(text) {
        out.push_str(signs);
        at += signs.len();
        while let Some(next) = places.next_if(|next| *next < at) {
            place = Some(next);
        }
        let inside = place.map(|place| at - place).filter(|inside| *inside < wanted.len());
        let said = inside.map(|inside| said.get(&inside).copied().unwrap_or_default());
        let sides = (signs, all.get(at..).unwrap_or_default());
        out.push_str(said.filter(|said| may_be(gap, said, sides)).unwrap_or(gap));
    }
    Some(out.replace(JOINT, " "))
}

/// A text in turns: signs, and what stands between them that may look otherwise elsewhere.
fn runs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let is_loose = |sign| is_between(sign) || is_dash(sign) || matches!(sign, JOINT | CELL);
    let mut rest = text;
    iter::from_fn(move || {
        let (signs, behind) = rest.split_at_checked(rest.find(is_loose).unwrap_or(rest.len()))?;
        let next = behind.trim_start_matches(is_loose);
        let gap = behind.get(..behind.len() - next.len())?;
        rest = next;
        (!signs.is_empty() || !gap.is_empty()).then_some((signs, gap))
    })
}

/// Whether a reader may see between two signs what a quote has there. Parts of a page that touch
/// have a blank between them or none. Where a line ends behind a dash, in the text or in the quote,
/// there is no blank; and a hyphen that parts a word there may be only for that. But nobody reads on
/// where a cell or a paragraph ends.
fn may_be(gap: &str, said: &str, (before, next): (&str, &str)) -> bool {
    if gap.contains(JOINT) {
        return said.trim().is_empty();
    }
    let Some(own) = dashed(gap).filter(|_| !gap.contains(CELL)) else { return false };
    let is_word = before.ends_with(is_letter) && next.starts_with(is_letter);
    let is_for_that = said.is_empty() && is_word && matches!(own.as_str(), "-" | "\u{2010}");
    let is_over = [gap, said].into_iter().any(|gap| gap.contains(is_line_end));
    is_over && (is_for_that || dashed(said) == Some(own))
}

/// What begins with a dash between two signs, without the blanks and line ends behind it, and
/// without the mark of a quotation that begins the next line.
fn dashed(gap: &str) -> Option<String> {
    let begin = gap.trim_start_matches('*');
    let behind = begin.trim_start_matches(is_dash);
    let (same, next) = gap.split_at(gap.find(char::is_whitespace).unwrap_or(gap.len()));
    let is_mark = |sign: &char| !sign.is_whitespace() && *sign != '>';
    let has_dash = behind.len() < begin.len() && behind.chars().all(is_between);
    has_dash.then(|| same.chars().chain(next.chars().filter(is_mark)).collect())
}

/// A sign behind which a line may end without a blank.
fn is_dash(sign: char) -> bool {
    matches!(sign, '-' | '\u{2010}'..='\u{2015}' | '/')
}

/// What ends a line: in a text, in a string of JSON, and in one that comes from Word.
fn is_line_end(sign: char) -> bool {
    matches!(sign, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What may stand between the halves of a word: blanks, the mark of a quotation, that of bold words.
fn is_between(sign: char) -> bool {
    sign.is_whitespace() || matches!(sign, '>' | '*')
}

/// A text as a quote is compared with it: without what nobody sees, and with one blank for many.
struct Laid {
    text: String,
    /// Where a cell begins or ends, in their order.
    borders: Vec<usize>,
    /// Where a blank behind a dash was left out, as it is beside a Chinese letter; and whether a
    /// cell ends there.
    blanks: Vec<(usize, bool)>,
}

impl Laid {
    /// Any run of blanks and line ends is one blank, and none beside a Chinese letter: where a line
    /// ends there, nobody reads a blank.
    fn new(text: &str) -> Laid {
        let (mut out, mut borders) = (String::with_capacity(text.len()), Vec::new());
        let (mut blanks, mut is_end) = (Vec::new(), false);
        for word in text.split_whitespace() {
            let own = word.trim_start_matches(CELL);
            let is_edge = out.is_empty() || own.is_empty();
            let is_one = is_edge || out.ends_with(is_tight) || own.starts_with(is_tight);
            let is_behind = out.ends_with(|sign| is_dash(sign) || "－～〜".contains(sign));
            if is_one && is_behind && !own.is_empty() {
                blanks.push((out.len(), is_end || own.len() < word.len()));
            }
            is_end = word.ends_with(CELL);
            out.extend((!is_one).then_some(' '));
            // No number goes on over a blank: `版本 0.5.7：` above `1.` is none as `7：15` is, nor is
            // `100` above `－200`.
            let is_wide = |sign: &char| !sign.is_ascii() && (is_joint(*sign) || *sign == '，');
            if let Some(mark) = out.chars().next_back().filter(|sign| is_one && is_wide(sign)) {
                borders.extend([out.len() - mark.len_utf8(), out.len()]);
            }
            borders.extend((is_one && own.starts_with(|c| is_wide(&c))).then_some(out.len()));
            for (number, part) in word.split(CELL).enumerate() {
                borders.extend((number > 0).then_some(out.len()));
                out.push_str(part);
            }
        }
        borders.sort_unstable();
        Laid { text: out, borders, blanks }
    }

    /// How words stand in it, letter by letter; `None`, if they do not.
    fn there(&self, words: &str) -> Option<Quote> {
        let Laid { text: words, blanks, .. } = Laid::new(words);
        let all = wholes(&self.text, &self.borders, &words);
        let all = all.filter(|at| !is_cut(&self.text, *at, &words));
        let all = all.filter(|at| !self.is_read_on(*at, words.len(), &blanks));
        let (parted, whole): (Vec<_>, Vec<_>) = all.partition(|at| self.is_parted(*at, &words));
        let shown = |at: &usize| sentence(&self.text, *at);
        if whole.is_empty() {
            return parted.first().map(shown).map(Quote::Parted);
        }
        Some(Quote::There(whole.iter().map(shown).collect()))
    }

    /// Whether words of this length read on there over the end of a cell, behind a dash: they have
    /// no blank where it ends, as `100－200` has none for `100－` and `200` below it.
    fn is_read_on(&self, at: usize, length: usize, blanks: &[(usize, bool)]) -> bool {
        let from = self.blanks.partition_point(|(place, _)| *place <= at);
        let inner = self.blanks.get(from..).unwrap_or_default().iter();
        let inner = inner.take_while(|(place, _)| *place < at + length);
        let mut ends = inner.filter(|(_, is_end)| *is_end).map(|(place, _)| place - at);
        ends.any(|end| !blanks.iter().any(|(own, _)| *own == end))
    }

    /// Whether nobody can tell if the words that stand there are whole: a hyphen that touches one
    /// word only stands before them, as in `non-` above `refundable`, or behind them, as in `BBB-`.
    fn is_parted(&self, at: usize, words: &str) -> bool {
        let (before, rest) = self.text.split_at_checked(at).unwrap_or_default();
        let near = before.trim_end_matches(is_between);
        // An arrow, as in `NYC->LAX`, is no hyphen; and with a `*` an item of a list begins.
        let gap = before.get(near.len()..).unwrap_or_default().trim_start_matches('*');
        let border = self.borders.partition_point(|border| *border < near.len());
        let is_apart = self.borders.get(border).is_some_and(|border| *border <= at);
        let is_near = gap.starts_with(' ') && !gap.contains(" * ") && !is_apart;
        let above = near.strip_suffix(is_hyphen).filter(|_| is_near);
        let is_word = |word: &str| word.trim_end_matches('*').ends_with(is_letter);
        let behind = rest.get(words.len()..).unwrap_or_default().trim_start_matches('*');
        let next = behind.strip_prefix(is_hyphen).map(|rest| rest.trim_start_matches('*'));
        let is_end = |sign: char| sign.is_whitespace() || ",.;:!?)]}|".contains(sign);
        let is_open = next.is_some_and(|rest| rest.is_empty() || rest.starts_with(is_end));
        words.starts_with(is_letter) && above.is_some_and(is_word)
            || words.ends_with(is_letter) && is_open
    }

    /// The passage that comes nearest to words which are not there.
    fn nearest(&self, words: &str) -> Quote {
        let word = folded(&Laid::new(words).text);
        let (small, places) = folded_with_places(&self.text);
        let nearly = wholes(&small, &[], &word).find(|at| !is_cut(&small, *at, &word));
        match nearly.and_then(|at| places.get(at)) {
            Some(at) => Quote::Nearly(sentence(&self.text, *at)),
            None => Quote::Absent(nearest(&self.text, &word)),
        }
    }
}

/// Any run of blanks and line ends as one blank.
pub fn squeezed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        out.extend((!out.is_empty()).then_some(' '));
        out.push_str(word);
    }
    out
}

/// Without what nobody sees: where a long word may be parted, which way it runs, its colour.
fn visible(text: &str) -> String {
    let codes = || (0..=ESC as u8).filter(|code| *code == ESC as u8 || is_unseen((*code).into()));
    if text.is_ascii() && !codes().any(|code| memchr::memchr(code, text.as_bytes()).is_some()) {
        return text.to_owned();
    }
    let (mut out, mut signs) = (String::with_capacity(text.len()), seen(text).peekable());
    while let Some(sign) = signs.next() {
        // At the end of a line the hyphen is seen that is hidden elsewhere.
        let is_last = sign == '\u{ad}' && matches!(signs.peek(), Some('\n' | '\r'));
        if is_last && out.ends_with(is_letter) {
            out.push('-');
        } else if !is_unseen(sign) {
            out.push(sign);
        }
    }
    out
}

/// The sentence that stands at a place of a text without line ends. No more is looked at than
/// could be shown: the words may stand in ten thousand places of a text without any sentence.
fn sentence(text: &str, at: usize) -> String {
    let near = text.floor_char_boundary(at.saturating_sub(SHOWN * 4));
    let far = text.ceil_char_boundary((at + SHOWN * 8).min(text.len()));
    let (text, at) = (text.get(near..far).unwrap_or_default(), at - near);
    let (before, behind) = text.split_at_checked(at).unwrap_or((text, ""));
    let ends = |c: char| matches!(c, '.' | '!' | '?' | '。' | '！' | '？');
    let from = before.rmatch_indices(ends).find(|(at, end)| {
        *end != "." || before.get(at + 1..).is_some_and(|rest| rest.starts_with(' '))
    });
    let from = from.map_or(0, |(at, end)| at + end.len());
    let to = behind.match_indices(ends).map(|(to, end)| at + to + end.len());
    let to = to.into_iter().find(|to| {
        text.get(*to..).is_none_or(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
    });
    let whole = text.get(from..to.unwrap_or(text.len())).unwrap_or_default();
    cut(whole, at - from, SHOWN)
}

/// The words of a text in their order, each once: what stands between blanks, and Chinese in
/// pairs.
pub fn pieces(folded: &str) -> Vec<String> {
    let mut all = Vec::new();
    for word in folded.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        let letters: Vec<char> = word.chars().collect();
        if letters.iter().copied().any(is_chinese) && letters.len() > 2 {
            all.extend(letters.windows(2).map(|pair| pair.iter().collect::<String>()));
        } else {
            all.push(word.to_owned());
        }
    }
    let mut known = BTreeSet::new();
    all.retain(|word| known.insert(word.clone()));
    all
}

/// The passage that has the most of these words, if it has at least half of them.
fn nearest(text: &str, words: &str) -> Option<String> {
    let (wanted, wide) = (pieces(words), words.len() * 2);
    let (small, places) = folded_with_places(text);
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (number, word) in wanted.iter().enumerate() {
        found.extend(memmem::find_iter(small.as_bytes(), word.as_bytes()).map(|at| (at, number)));
    }
    found.sort_unstable();
    // How often each word stands in the stretch that is looked at, and how many do.
    let (mut best, mut from, mut inside) = ((0, 0), 0, BTreeMap::<usize, usize>::new());
    for (at, number) in &found {
        *inside.entry(*number).or_default() += 1;
        while let Some((_, old)) = found.get(from).filter(|(first, _)| first + wide < *at) {
            let count = inside.remove(old).unwrap_or_default();
            inside.extend((count > 1).then(|| (*old, count - 1)));
            from += 1;
        }
        if inside.len() > best.0 {
            best = (inside.len(), found.get(from).map_or(0, |(at, _)| *at));
        }
    }
    let at = places.get(best.1).copied().unwrap_or_default();
    (best.0 > 0 && best.0 * 2 >= wanted.len()).then(|| cut(text, at, SHOWN))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hands a text out in pieces of so many bytes.
    struct Pieces<'t>(&'t [u8], usize);

    impl Read for Pieces<'_> {
        fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
            let (piece, rest) = self.0.split_at(self.1.min(self.0.len()));
            self.0 = rest;
            (&mut &*piece).read(room)
        }
    }

    #[test]
    fn of_the_lines_that_matter_all_is_handed_on_with_what_follows_them_and_the_numbers_stay() {
        let mut chance = 7_u64;
        let mut below = |most: usize| {
            chance = chance.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040);
            usize::try_from(chance >> 33).unwrap() % most
        };
        for round in 0..300 {
            let longest = [3, 300, AGAIN * 2][round % 3];
            let mut text: Vec<u8> = Vec::new();
            for number in 0..1 + below(30) {
                text.extend(iter::repeat_n(b'a' + (number % 26) as u8, below(longest)));
                text.push(b'\n');
            }
            text.truncate(text.len() - round % 2);
            let lines: Vec<&[u8]> = text.split_inclusive(|sign| *sign == b'\n').collect();
            if lines.is_empty() {
                continue;
            }
            let wanted: BTreeSet<usize> = (0..below(4)).map(|_| 1 + below(lines.len())).collect();
            for size in [1 + below(9), 1 + below(5000), 1 << 20] {
                let (mut out, mut room) = (Vec::new(), vec![0; size]);
                let mut some = Wanted::new(Pieces(&text, 1 + below(size)), &wanted);
                while let read @ 1.. = some.read(&mut room).unwrap() {
                    out.extend_from_slice(&room[..read]);
                }
                let ends = |text: &[u8]| memchr::memchr_iter(b'\n', text).count();
                assert_eq!(ends(&out), ends(&text));
                let told: Vec<&[u8]> = out.split_inclusive(|sign| *sign == b'\n').collect();
                for line in &wanted {
                    let (own, told) = (lines[line - 1..].concat(), told[line - 1..].concat());
                    let sure = own.len().min(lines[line - 1].len() + AGAIN);
                    assert_eq!(own[..sure], told[..sure], "round {round}, line {line}");
                }
                let most: usize = wanted.iter().map(|line| lines[line - 1].len() + AGAIN).sum();
                assert!(out.len() <= most + lines.len(), "round {round}: {}", out.len());
            }
        }
    }

    #[test]
    fn the_quick_look_sees_the_same_words_as_the_search_wherever_a_text_is_parted() {
        let parts = [
            "a",
            "B",
            "1",
            ",",
            " ",
            "\n",
            "\u{a0}",
            "\u{ad}",
            "\u{1e}",
            "\u{1f}",
            "\u{1b}[1m",
            "é",
            "e\u{301}",
            "ﬁ",
            "Ａ",
            "ß",
            "费",
            "，",
            "か\u{3099}",
            "😀",
        ];
        let words = ["ab", "a b", "a a", "1,1", "e", "fi", "ssa", "费", "a费", "费a", "，", "が"];
        let words = words.map(phrase);
        for number in 0..parts.len().pow(3) {
            let part = |at: u32| parts[number / parts.len().pow(at) % parts.len()];
            let text = [part(0), part(1), part(2)].concat();
            let found = find(&text, &lines(&text), &words);
            let there = found.values().fold(0, |all, seen| all | seen.inside);
            for size in [1, 2, 3, 100] {
                let seen = inside(&mut Pieces(text.as_bytes(), size), &words).unwrap();
                // It leaves a text with the codes of a terminal to the search.
                let is_same = seen == Some(there) || seen.is_none() && text.contains(ESC);
                assert!(is_same, "{text:?} in pieces of {size}: {seen:?}, and not {there:b}");
            }
        }
    }
}
