//! JSON that hides its words behind escapes. One line stays one line, so that the number of a
//! line is the same here and in the original.

use super::{CELL, parts_digits};

/// The same text with its escapes read, and with `CELL` on both sides of each comma that parts
/// two numbers of a list: it stands between two digits, and in no string. It need not be JSON
/// that is whole.
pub fn text(json: &str) -> String {
    let (mut out, bytes) = (String::with_capacity(json.len()), json.as_bytes());
    // What is not yet written begins there; and so far the signs that count were looked at.
    let (mut from, mut seen, mut is_string) = (0, 0, false);
    let some = |from: usize, to: usize| json.get(from..to).unwrap_or_default();
    while let Some(at) = memchr::memchr3(b'"', b'\\', b',', bytes.get(seen..).unwrap_or_default()) {
        let at = seen + at;
        // No string goes over the end of a line: there it was cut.
        is_string &= !some(seen, at).contains('\n');
        seen = at + 1;
        match bytes.get(at) {
            Some(b'"') => is_string = !is_string,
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
    out + json.get(from..).unwrap_or_default()
}

/// The letter that stands behind a backslash, and how many bytes it takes.
fn escape(behind: &str) -> (Option<char>, usize) {
    match behind.chars().next() {
        Some('u') => {
            let (letter, taken) = letter(behind);
            (Some(letter), taken)
        }
        Some('n' | 'r' | 't' | 'b' | 'f') => (Some(' '), 1),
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
        Some(Ok(letter)) => (if letter < ' ' { ' ' } else { letter }, 5),
        _ => (char::REPLACEMENT_CHARACTER, 5),
    }
}
