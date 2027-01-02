//! JSON that hides its words: behind escapes, or packed in a string (`packed` says how). One
//! line stays one line, so that the number of a line is the same here and in the original.

use std::borrow::Cow;

use crate::room;

use super::packed::{self, DEEP, SHOWN};
use super::{CELL, LEFT_OUT, WRAP, as_seen, parts_digits};

/// The same text with its escapes read, with `CELL` on both sides of each comma that parts two
/// numbers of a list: it stands between two digits, and in no string. Behind each line stands
/// what its packed strings hold. It need not be JSON that is whole.
pub fn text(json: &str) -> String {
    read(json, 0).0
}

/// The same, and whether a packed string was read out or cut: then it is worth a view.
pub fn unpacked(json: &str, rest: Rest) -> (String, bool) {
    read_with(json, 0, rest)
}

/// The same as a reader sees it, but with `CELL`: of a long packed string only its beginning.
pub fn seen(json: &str) -> String {
    as_seen(read_with(json, 0, Rest::LeftOut).0)
}

/// The same with its escapes read only: for data that is read once more, and once more.
pub fn escapes(json: &str) -> String {
    read(json, DEEP + 1).0
}

/// The same, of JSON that is `deep` within packed strings.
pub(super) fn read(json: &str, deep: usize) -> (String, bool) {
    read_with(json, deep, Rest::Whole)
}

/// What becomes of the rest of a long packed string, of which a view shows the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    /// It stands there: for who compares words.
    Whole,
    LeftOut,
}

fn read_with(json: &str, deep: usize, rest: Rest) -> (String, bool) {
    let mut out = String::from_utf8(room::memory(json.len())).unwrap_or_default();
    let mut is_unpacked = false;
    for line in json.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let (said, is_cut) = one(body, deep, rest, &mut out);
        is_unpacked |= is_cut || !said.is_empty();
        for said in said {
            out.push(' ');
            out.push_str(&said);
        }
        out.push_str(line.get(body.len()..).unwrap_or_default());
    }
    (out, is_unpacked)
}

/// Adds one line with its escapes read. Gives what its packed strings hold, and whether a view
/// leaves out most of one of them.
fn one(json: &str, deep: usize, left: Rest, out: &mut String) -> (Vec<String>, bool) {
    let bytes = json.as_bytes();
    // What is not yet written begins there; and so far the signs that count were looked at.
    let (mut from, mut seen, mut is_string) = (0, 0, false);
    let (mut said, mut is_cut) = (Vec::new(), false);
    let some = |from: usize, to: usize| json.get(from..to).unwrap_or_default();
    while let Some(at) = memchr::memchr3(b'"', b'\\', b',', bytes.get(seen..).unwrap_or_default()) {
        let at = seen + at;
        seen = at + 1;
        match bytes.get(at) {
            Some(b'"') if is_string => is_string = false,
            Some(b'"') => {
                let rest = bytes.get(seen..).unwrap_or_default();
                let Some(packed) = (deep <= DEEP).then(|| packed::string(rest, deep)).flatten()
                else {
                    is_string = true;
                    continue;
                };
                out.push_str(some(from, seen));
                let end = seen + packed.end;
                let shown = if packed.is_cut { SHOWN } else { usize::MAX };
                written(some(seen, end), shown, left, out);
                is_cut |= packed.is_cut;
                said.extend(Some(packed.said).filter(|said| !said.is_empty()));
                // The closing quote is written with what follows it.
                (from, seen) = (end, end + 1);
            }
            Some(b'\\') => {
                let (letter, taken) = escape(json.get(seen..).unwrap_or_default());
                out.push_str(some(from, at));
                out.extend(letter);
                seen += taken;
                from = seen;
            }
            _ if is_string || !parts_digits(bytes, at) => {}
            _ => {
                out.push_str(some(from, at));
                out.extend([CELL, ',', CELL]);
                from = seen;
            }
        }
    }
    out.push_str(some(from, json.len()));
    (said, is_cut)
}

/// Writes a packed string with its escapes read. Behind so many of its signs a view leaves out
/// the rest.
fn written(packed: &str, shown: usize, left: Rest, out: &mut String) {
    // A sign takes six bytes at most, and what no view shows need not be read.
    let some = shown.saturating_mul(6).saturating_add(6);
    let some = packed.get(..some).filter(|_| left == Rest::LeftOut);
    let packed = some.unwrap_or(packed);
    let packed =
        if packed.contains('\\') { unescaped(packed).into() } else { Cow::Borrowed(packed) };
    match packed.get(..shown).filter(|head| left == Rest::LeftOut && head.len() < packed.len()) {
        Some(head) => out.extend([head, LEFT_OUT]),
        None => out.push_str(&packed),
    }
}

/// A string with its escapes read.
pub fn unescaped(string: &str) -> String {
    let (mut out, mut rest) = (String::new(), string);
    while let Some((before, behind)) = rest.split_once('\\') {
        let (letter, taken) = escape(behind);
        out.push_str(before);
        out.extend(letter);
        rest = behind.get(taken..).unwrap_or_default();
    }
    out + rest
}

/// The letter that stands behind a backslash, and how many bytes it takes.
fn escape(behind: &str) -> (Option<char>, usize) {
    match behind.chars().next() {
        Some('u') => {
            let (letter, taken) = letter(behind);
            (Some(letter), taken)
        }
        Some('n') => (Some(WRAP), 1),
        Some('r' | 't' | 'b' | 'f') => (Some(' '), 1),
        other => (other, other.map_or(0, char::len_utf8)),
    }
}

/// The same text with only those letters read that are not ASCII and stand there as `\u5e74`.
pub fn letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, behind)) = rest.split_once("\\u") {
        out.push_str(before);
        let (sign, taken) = letter(text.get(text.len() - behind.len() - 1..).unwrap_or_default());
        let is_letter = !sign.is_ascii() && sign != char::REPLACEMENT_CHARACTER;
        if is_letter {
            out.push(sign)
        } else {
            out.push_str("\\u")
        }
        rest = behind.get(if is_letter { taken - 1 } else { 0 }..).unwrap_or_default();
    }
    out + rest
}

/// The letter that `u5e74`, or a pair of such, stands for, and how many signs it takes.
fn letter(text: &str) -> (char, usize) {
    let unit = |at: usize| u16::from_str_radix(text.get(at + 1..at + 5)?, 16).ok();
    let Some(first) = unit(0) else { return ('u', 1) };
    let second = text.get(5..7).filter(|next| *next == "\\u").and_then(|_| unit(6));
    let pair = [first, second.unwrap_or_default()];
    match char::decode_utf16(pair).next() {
        Some(Ok(letter)) if letter > '\u{ffff}' => (letter, 11),
        Some(Ok(letter)) => (if letter < ' ' && letter != WRAP { ' ' } else { letter }, 5),
        _ => (char::REPLACEMENT_CHARACTER, 5),
    }
}
