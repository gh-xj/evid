//! Words against a text: in which of its lines they stand, whether a quote is there letter by
//! letter or only nearly, and which passage comes nearest to one that is not.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::iter;

use memchr::memmem;
use unicode_normalization::char::{decompose_compatible, is_combining_mark};

use crate::text::{CELL, JOINT, Text};

/// So much of a text is read at a time. Lines that end so near to the end of a part come again
/// in the next one, so that a phrase which goes over the border is found.
const PART: usize = 4 << 20;
const AGAIN: usize = 4 << 10;
/// So many signs are shown around a quote.
const SHOWN: usize = 300;
/// No number is as long as that.
const NUMBER: usize = 40;
/// It begins a code by which a program colours what it prints.
const ESC: char = '\u{1b}';

/// Reads a text part by part, each made of whole lines. With it come the number of its first
/// line, and of the first one that comes again in the next part, with what follows it there.
pub fn parts(source: &mut dyn Read, each: &mut dyn FnMut(usize, usize, &str)) -> io::Result<()> {
    let (mut held, mut line) = (Vec::new(), 1);
    loop {
        if source.take(PART as u64).read_to_end(&mut held)? == 0 {
            if !held.is_empty() {
                each(line, usize::MAX, &String::from_utf8_lossy(&held));
            }
            return Ok(());
        }
        let sure = held.get(..held.len().saturating_sub(AGAIN)).unwrap_or_default();
        let Some(end) = memchr::memrchr(b'\n', sure) else { continue };
        let again = line + memchr::memchr_iter(b'\n', sure).count();
        let whole = memchr::memrchr(b'\n', &held).unwrap_or(end);
        each(line, again, &String::from_utf8_lossy(held.get(..whole).unwrap_or_default()));
        held.drain(..=end);
        line = again;
    }
}

/// The letters of a text with their places, without the codes by which a program colours what it
/// prints: `ESC [`, some signs and a letter, or `ESC ]` up to its end.
fn seen(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut signs = text.char_indices();
    iter::from_fn(move || {
        loop {
            let (at, sign) = signs.next()?;
            if sign != ESC {
                return Some((at, sign));
            }
            match signs.next()? {
                (_, '[') => signs.by_ref().find(|(_, sign)| ('@'..='~').contains(sign)),
                (_, ']') => signs.by_ref().find(|(_, sign)| matches!(sign, '\u{7}' | '\\')),
                _ => None,
            };
        }
    })
}

/// Gives the letters of a text as a search sees them, each with where it stands: without
/// capitals, width and accents, any run of blanks as one, and none beside a Chinese letter.
fn fold(text: &str, mut put: impl FnMut(char, usize)) {
    // Whether the letter before is one that takes no blank; none, at the beginning.
    let (mut before, mut blank) = (None, None);
    for (at, letter) in seen(text) {
        if letter.is_whitespace() {
            blank = blank.or(Some(at));
            continue;
        }
        let is_tight = is_tight(letter);
        let mut one = |small: char| {
            if let Some(blank) = blank.take()
                && before == Some(false)
                && !is_tight
            {
                put(' ', blank);
            }
            before = Some(is_tight);
            put(small, at);
        };
        match letter {
            '!'..='~' => one(letter.to_ascii_lowercase()),
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' => {}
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

pub fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    fold(text, |letter, _| out.push(letter));
    out
}

/// The same, with the place in the text of each of its bytes.
fn folded_with_places(text: &str) -> (String, Vec<usize>) {
    let (mut small, mut places) = (String::with_capacity(text.len()), Vec::new());
    fold(text, |letter, at| {
        places.extend(iter::repeat_n(at, letter.len_utf8()));
        small.push(letter);
    });
    (small, places)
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

/// Whether a web address goes on there: `/terms-old` is another page than `/terms`, while
/// `/terms/` and `/terms#fees` are not.
fn is_other_page(behind: &str) -> bool {
    let mut behind = behind.strip_prefix('/').unwrap_or(behind).chars();
    let is_sign = |c: char| c.is_ascii_alphanumeric() || "-_/?&=%~+@".contains(c);
    let next = behind.next();
    let is_joint = next.is_some_and(|c| ".,:;".contains(c));
    next.is_some_and(is_sign) || is_joint && behind.next().is_some_and(is_sign)
}

/// Whether the words at a place of a text are whole there: neither the first nor the last of
/// them is a part of a longer word, or of a longer number, as `0` is in `10`, `0.5` and `0%`.
/// `borders` are the places, in their order, where a cell begins or ends whatever its signs.
fn is_whole(text: &str, borders: &[usize], at: usize, words: &str) -> bool {
    let Some((before, rest)) = text.split_at_checked(at) else { return false };
    let behind = rest.get(words.len()..).unwrap_or_default();
    let end = at + words.len();
    let is_apart = |at: usize| borders.binary_search(&at).is_ok() || is_in_list(text, at);
    let begins = || begins_inside(before, words) && !is_apart(at);
    let ends = || ends_inside(words, behind) && !is_apart(end);
    !(is_web(words) && is_other_page(behind) || begins() || ends())
}

/// Whether a comma of a list as in `1,95,1200` ends or begins at a place of a text: the digits
/// between more than one of them are not those of one number, as in `1,200,000` or `12,00,000`.
fn is_in_list(text: &str, at: usize) -> bool {
    let (before, behind) = text.split_at_checked(at).unwrap_or_default();
    if !before.ends_with(',') && !behind.starts_with(',') {
        return false;
    }
    let is_part = |c: &char| c.is_ascii_digit() || *c == ',';
    let head: Vec<char> = before.chars().rev().take(NUMBER).take_while(is_part).collect();
    let tail = behind.chars().take(NUMBER).take_while(is_part);
    let run: String = head.into_iter().rev().chain(tail).collect();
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
    ".,/:-–~'’．：／～٫٬".contains(sign)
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

/// Letters that make one word when they touch.
fn is_joined(a: char, b: char) -> bool {
    let is_part = |c: char| c.is_alphanumeric() && !is_chinese(c) && !has_no_blanks(c);
    is_part(a) && is_part(b)
}

/// Signs that nobody sees, inside a word.
fn is_hidden(sign: char) -> bool {
    matches!(sign, '\u{ad}' | '\u{200c}' | '\u{200d}' | '\u{2060}')
}

/// The last sign of a text, the one before it, and so on: three.
fn three(mut signs: impl Iterator<Item = char>) -> [char; 3] {
    [0; 3].map(|_| signs.next().unwrap_or(' '))
}

fn begins_inside(before: &str, words: &str) -> bool {
    let [first, second, _] = three(words.chars());
    let [near, far, third] = three(before.chars().rev());
    let seen = before.chars().rev().find(|sign| !is_hidden(*sign)).unwrap_or(' ');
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
    // Kilograms, kilometres and the like are no thousands.
    let is_kilo = ["千克", "千米", "千瓦", "千卡"].iter().any(|kilo| behind.starts_with(kilo));
    let is_number = matches!(near, '%' | '％' | '‰')
        || is_unit(near) && !is_kilo
        || far.is_ascii_digit() && is_joint(near)
        || is_group(near, behind.strip_prefix('，').unwrap_or_default());
    // `3万` goes on in `3万5000` and in `3万亿`.
    let is_unit_of = is_unit(last) && before.is_ascii_digit();
    is_joined(last, seen)
        || is_combining_mark(near)
        || last.is_ascii_digit() && is_number
        || is_unit_of && (near.is_ascii_digit() || is_unit(near))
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
/// ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub whole: u128,
    pub inside: u128,
}

/// Finds words, each a phrase in its folded form, in a text that is made of lines or of
/// letters: `starts` are the places where these begin, the first of them 0.
pub fn find(text: &str, starts: &[usize], words: &[String]) -> BTreeMap<usize, Seen> {
    let (mut small, mut at_small) = (String::with_capacity(text.len()), Vec::new());
    let mut borders = Vec::new();
    fold(text, |letter, at| {
        while starts.get(at_small.len()).is_some_and(|start| *start <= at) {
            at_small.push(small.len());
        }
        if letter == CELL { borders.push(small.len()) } else { small.push(letter) }
    });
    let mut found: BTreeMap<usize, Seen> = BTreeMap::new();
    for (number, word) in words.iter().enumerate().filter(|(_, word)| !word.is_empty()) {
        for at in memmem::find_iter(small.as_bytes(), word.as_bytes()) {
            let line = at_small.partition_point(|start| *start <= at).saturating_sub(1);
            let (seen, bit) = (found.entry(line).or_default(), 1 << number);
            seen.inside |= bit;
            if seen.whole & bit == 0 && is_whole(&small, &borders, at, word) {
                seen.whole |= bit;
            }
        }
    }
    found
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
    /// Only without regard to capitals, width, or the form of quotation marks.
    Nearly(String),
    /// Not in it. This passage comes nearest, if any does.
    Absent(Option<String>),
}

pub fn quote(text: &Text, words: &str) -> Quote {
    let text = text.marked();
    let apart = quote_in(&text.replace(JOINT, " "), &words.replace(JOINT, " "));
    let is_there = |quote: &Quote| matches!(quote, Quote::There(_));
    if is_there(&apart) {
        return apart;
    }
    // What touches may be one word; and `''` is how YAML writes `'`.
    let joined = text.contains(JOINT).then(|| quote_in(&text.replace(JOINT, ""), words));
    let single = words.contains("''").then(|| words.replace("''", "'"));
    let single = single.map(|words| quote_in(&text.replace(JOINT, " "), &words));
    joined.into_iter().chain(single).find(is_there).unwrap_or(apart)
}

/// A text without its marks of cells, and where these stood.
fn unmarked(text: &str) -> (String, Vec<usize>) {
    let (mut out, mut borders) = (String::with_capacity(text.len()), Vec::new());
    for part in text.split_inclusive(CELL) {
        out.push_str(part.trim_end_matches(CELL));
        borders.extend(part.ends_with(CELL).then_some(out.len()));
    }
    (out, borders)
}

fn quote_in(text: &str, words: &str) -> Quote {
    let ((text, borders), words) = (unmarked(&tight(&visible(text))), tight(&visible(words)));
    let there: Vec<String> =
        wholes(&text, &borders, &words).map(|at| sentence(&text, at)).collect();
    if !there.is_empty() {
        return Quote::There(there);
    }
    let (word, (small, places)) = (folded(&words), folded_with_places(&text));
    match wholes(&small, &[], &word).next().and_then(|at| places.get(at)) {
        Some(at) => Quote::Nearly(sentence(&text, *at)),
        None => Quote::Absent(nearest(&text, &word)),
    }
}

/// Any run of blanks and line ends as one blank.
pub fn squeezed(text: &str) -> String {
    joined(text, |_, _| true)
}

/// The same, and none beside a Chinese letter: where a line ends there, nobody reads a blank.
fn tight(text: &str) -> String {
    joined(text, |before, behind| !before.ends_with(is_tight) && !behind.starts_with(is_tight))
}

fn joined(text: &str, has_blank: impl Fn(&str, &str) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() && has_blank(&out, word) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Without what nobody sees: where a long word may be parted, which way it runs, its colour.
fn visible(text: &str) -> String {
    let is_seen = |c: &char| {
        !matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2060}' | '\u{feff}')
    };
    if text.is_ascii() && !text.contains(ESC) {
        return text.to_owned();
    }
    seen(text).map(|(_, sign)| sign).filter(is_seen).collect()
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

/// The words of a phrase: what stands between blanks, and Chinese in pairs.
pub fn pieces(folded: &str) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    for word in folded.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()) {
        let letters: Vec<char> = word.chars().collect();
        if letters.iter().copied().any(is_chinese) && letters.len() > 2 {
            all.extend(letters.windows(2).map(|pair| pair.iter().collect::<String>()));
        } else {
            all.insert(word.to_owned());
        }
    }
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
