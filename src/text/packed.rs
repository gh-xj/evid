//! Words that a string of JSON holds packed: base64 or hex of a text, of a list of properties
//! (`bplist00`), or of other bytes with runs of text in them. Whether a string is packed is known
//! at its first sign that no packing has, for JSON can be gigabytes.

use std::borrow::Cow;

use super::{UNREAD, html, is_json, is_letter, json, mail};

/// Packed in packed: deeper than this, nobody reads.
pub const DEEP: usize = 4;
/// So many signs of a long packed string a view shows. The rest is left out.
pub const SHOWN: usize = 40;
/// Up to so many bytes, only a text counts: what else is that short is a hash, a key or an id.
/// More are left out of a view, and are said to be not read if they are no text.
const SHORT: usize = 64;
/// A packing has at least so many signs: `VGhhbmtzIQ` is "Thanks!". Hex takes two for a byte.
const FEWEST: usize = 10;
const FEWEST_HEX: usize = 20;
/// A run of text with fewer signs is noise, unless its length stands before it.
const RUN: usize = 4;
/// Of bytes that are noise to the eye, runs of text take less than a part of this size: of a
/// packing in a packing (gzip), of a key, of what is locked.
const NOISE: usize = 6;
/// The type in `data:TYPE;base64,` is not longer.
const TYPE: usize = 100;
/// So much of a string has to be kept to read a short packing in it, with a `data:` before.
const HEAD: usize = 256;

/// The packings that a sign can belong to, one bit each: hex in small letters or in capitals,
/// base64 with `+/` or with `-_`.
const HEX_SMALL: u8 = 1;
const HEX_CAPITAL: u8 = 2;
const BASE64: u8 = 4;
const URL: u8 = 8;
const HEX: u8 = HEX_SMALL | HEX_CAPITAL;
const ANY_BASE64: u8 = BASE64 | URL;

/// The two ways of packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Hex,
    Base64,
}

/// A string as far as it was read, sign by sign: which packings it can still be.
#[derive(Debug, Clone, Copy)]
struct Signs {
    /// The packings that fit all its signs. None, once a sign fits none.
    ways: u8,
    /// So many signs of the packing, and so many `=` behind them.
    count: usize,
    pad: usize,
    last: u8,
    /// Digits alone are a number.
    has_letter: bool,
    phase: Phase,
}

/// Where a string is: at its beginning, which may be `data:`; in the type of such a one, with its
/// length and its last bytes; or in the packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Begin(usize),
    Type(usize, u64),
    Body,
}

impl Default for Signs {
    fn default() -> Signs {
        let (ways, count, pad, last) = (HEX | ANY_BASE64, 0, 0, 0);
        Signs { ways, count, pad, last, has_letter: false, phase: Phase::Begin(0) }
    }
}

impl Signs {
    /// Takes the next sign of the string. False: it is no packing.
    fn take(&mut self, sign: u8) -> bool {
        match self.phase {
            Phase::Begin(4) if sign == b':' => {
                self.phase = Phase::Type(0, 0);
                return true;
            }
            Phase::Begin(seen) if b"data".get(seen) == Some(&sign) => {
                self.phase = Phase::Begin(seen + 1);
            }
            Phase::Begin(_) => self.phase = Phase::Body,
            Phase::Type(_, last) if sign == b',' => {
                // The 7 bytes before the comma.
                let is_base64 = last & 0xff_ffff_ffff_ffff == u64::from_be_bytes(*b"\0;base64");
                *self = Signs { ways: ANY_BASE64, phase: Phase::Body, ..Signs::default() };
                return is_base64;
            }
            Phase::Type(long, last) => {
                self.phase = Phase::Type(long + 1, last << 8 | u64::from(sign));
                return long < TYPE && (sign.is_ascii_alphanumeric() || b"/+-.;=_".contains(&sign));
            }
            Phase::Body => {}
        }
        if sign == b'=' {
            self.pad += 1;
            self.ways &= ANY_BASE64;
            return self.pad <= 2 && self.ways != 0;
        }
        self.ways &= ways(sign);
        self.has_letter |= sign.is_ascii_alphabetic();
        self.count += 1;
        self.last = sign;
        self.pad == 0 && self.ways != 0
    }

    /// Which packing the string is, if it ends here: one that is whole and as short as it can
    /// be written, and in base64 with the bits after its last byte all zero.
    fn way(&self) -> Option<Way> {
        let is_body = !matches!(self.phase, Phase::Type(..)) && self.has_letter;
        let is_hex = self.ways & HEX != 0 && self.count.is_multiple_of(2);
        let rest = self.count % 4;
        let unused = match rest {
            2 => 0b1111,
            3 => 0b11,
            _ => 0,
        };
        let is_base64 = self.ways & ANY_BASE64 != 0
            && self.count >= FEWEST
            && rest != 1
            && value(self.last).unwrap_or_default() & unused == 0
            && (self.pad == 0 || (self.count + self.pad).is_multiple_of(4));
        match () {
            () if !is_body => None,
            () if is_hex && self.pad == 0 && self.count >= FEWEST_HEX => Some(Way::Hex),
            () if is_base64 => Some(Way::Base64),
            () => None,
        }
    }

    /// How many bytes it holds.
    fn size(&self, way: Way) -> usize {
        match way {
            Way::Hex => self.count / 2,
            Way::Base64 => self.count * 3 / 4,
        }
    }
}

/// The packings that a sign can belong to.
fn ways(sign: u8) -> u8 {
    match sign {
        b'0'..=b'9' => HEX | ANY_BASE64,
        b'a'..=b'f' => HEX_SMALL | ANY_BASE64,
        b'A'..=b'F' => HEX_CAPITAL | ANY_BASE64,
        b'g'..=b'z' | b'G'..=b'Z' => ANY_BASE64,
        b'+' | b'/' => BASE64,
        b'-' | b'_' => URL,
        _ => 0,
    }
}

/// What a sign stands for in base64, of either kind.
fn value(sign: u8) -> Option<u8> {
    match sign {
        b'A'..=b'Z' => Some(sign - b'A'),
        b'a'..=b'z' => Some(sign - b'a' + 26),
        b'0'..=b'9' => Some(sign - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// A string of JSON that is packed.
#[derive(Debug, PartialEq, Eq)]
pub struct Packed {
    /// Where its closing quote stands.
    pub end: usize,
    /// What it holds, as it is said behind its line; empty if that is not worth a word.
    pub said: String,
    /// Whether a view leaves out most of it.
    pub is_cut: bool,
}

/// Whether the string that begins behind a quote is packed, and what it holds. `json` goes up to
/// the end of the line; `deep` is how deep the JSON itself is packed.
pub fn string(json: &[u8], deep: usize) -> Option<Packed> {
    let (mut signs, mut at) = (Signs::default(), 0);
    let end = loop {
        let is_sign = match json.get(at)? {
            b'"' => break at,
            // Broken into lines, and `\/` for `/`.
            b'\\' => match json.get(at + 1)? {
                b'n' | b'r' => true,
                b'/' => signs.take(b'/'),
                _ => false,
            },
            sign => signs.take(*sign),
        };
        if !is_sign {
            return None;
        }
        at += if json.get(at) == Some(&b'\\') { 2 } else { 1 };
    };
    let way = signs.way()?;
    let holds = holds(&bytes(json.get(..end)?, way), deep + 1);
    Some(Packed { end, said: said(&holds), is_cut: signs.size(way) > SHORT })
}

/// The bytes that a packed string holds: `string` as it stands between its quotes.
fn bytes(string: &[u8], way: Way) -> Vec<u8> {
    let start = if string.starts_with(b"data:") {
        memchr::memchr(b',', string).map_or(string.len(), |at| at + 1)
    } else {
        0
    };
    let mut signs = Vec::with_capacity(string.len());
    let mut rest = string.get(start..).unwrap_or_default().iter();
    while let Some(sign) = rest.next() {
        match sign {
            // `\n` and `\r` part lines; `\/` is `/`.
            b'\\' => signs.extend(rest.next().filter(|sign| **sign == b'/')),
            b'=' => {}
            sign => signs.push(*sign),
        }
    }
    match way {
        Way::Hex => {
            let digit =
                |sign: &u8| char::from(*sign).to_digit(16).and_then(|d| u8::try_from(d).ok());
            let pairs = signs.chunks_exact(2);
            pairs
                .filter_map(|pair| Some(digit(pair.first()?)? << 4 | digit(pair.get(1)?)?))
                .collect()
        }
        Way::Base64 => {
            let (mut out, mut bits, mut held) = (Vec::with_capacity(signs.len() / 4 * 3), 0_u32, 0);
            for value in signs.iter().filter_map(|sign| value(*sign)) {
                bits = (bits << 6 | u32::from(value)) & 0xff_ffff;
                held += 6;
                if held >= 8 {
                    held -= 8;
                    out.extend(u8::try_from(bits >> held & 0xff));
                }
            }
            out
        }
    }
}

/// What bytes hold.
#[derive(Debug, PartialEq, Eq)]
enum Holds {
    /// Nothing worth a word: a hash, an id, a picture.
    Nothing,
    Words(String),
    /// So many bytes that are not read, and what was found in them all the same.
    Unread(usize, String),
}

/// What bytes hold that are `deep` within packings.
fn holds(bytes: &[u8], deep: usize) -> Holds {
    let words = |words: &str| {
        let words = one_line(words);
        if words.is_empty() { Holds::Nothing } else { Holds::Words(words) }
    };
    if let Some(text) = text(bytes) {
        return words(&read(&text, deep));
    }
    let list = bytes.starts_with(b"bplist00").then(|| plist(bytes, deep));
    if let Some(Some(list)) = &list {
        return words(list);
    }
    if bytes.len() <= SHORT || is_heard_or_seen(bytes) {
        return Holds::Nothing;
    }
    let (runs, taken) = runs(bytes);
    match bytes.len() {
        all if taken * NOISE < all => Holds::Unread(all, String::new()),
        // A list that lies is not read either.
        all if taken * 3 < all || list.is_some() => Holds::Unread(all, one_line(&runs)),
        _ => words(&runs),
    }
}

/// What is said behind a line of what a packed string holds.
fn said(holds: &Holds) -> String {
    match holds {
        Holds::Nothing => String::new(),
        Holds::Words(words) => format!("[unpacked: {words}]"),
        Holds::Unread(size, words) if words.is_empty() => format!("[packed, {size} bytes{UNREAD}"),
        Holds::Unread(size, words) => format!("[packed, {size} bytes: {words}{UNREAD}"),
    }
}

/// Words in one line: line ends are blanks.
fn one_line(words: &str) -> String {
    let lines = words.split(['\n', '\r']).map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<&str>>().join(" ")
}

/// The text that bytes are, if they are one: UTF-8, or UTF-16 with its mark, and no sign of
/// control in it but tabs and line ends.
fn text(bytes: &[u8]) -> Option<Cow<'_, str>> {
    let text = match encoding_rs::Encoding::for_bom(bytes) {
        Some((encoding, mark)) => {
            encoding.decode_without_bom_handling_and_without_replacement(bytes.get(mark..)?)?
        }
        None => Cow::Borrowed(str::from_utf8(bytes).ok()?),
    };
    text.chars().all(|sign| !is_control(sign)).then_some(text)
}

fn is_control(sign: char) -> bool {
    sign.is_control() && !matches!(sign, '\t' | '\n' | '\r')
}

/// A text as a reader sees it, read by its kind: a letter, a page, JSON, or as it is.
fn read(text: &str, deep: usize) -> String {
    let head = text.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']);
    if is_mail(text) {
        mail::text(text.as_bytes())
    } else if is_page(head) {
        html::text(text)
    } else if is_json(head) {
        json::read(text, deep).0
    } else {
        text.to_owned()
    }
}

/// Whether a text is a letter: its first lines are the fields of a head, with `From` and `Date`
/// among them, and an empty line ends them. Or a mailbox.
fn is_mail(text: &str) -> bool {
    if is_letter(text.as_bytes()) && mail::begins(text.as_bytes()) {
        return true;
    }
    let (mut from, mut date) = (false, false);
    for (number, line) in text.split('\n').map(|line| line.trim_end_matches('\r')).enumerate() {
        if line.is_empty() {
            return from && date;
        }
        if number > 0 && line.starts_with([' ', '\t']) {
            continue;
        }
        let name = line.split_once(':').map_or("", |(name, _)| name);
        if name.is_empty() || !name.bytes().all(|sign| sign.is_ascii_graphic()) {
            return false;
        }
        from |= name.eq_ignore_ascii_case("from");
        date |= name.eq_ignore_ascii_case("date");
    }
    false
}

/// Whether a text is a page, or a part of one: it begins with a tag and ends with one.
fn is_page(head: &str) -> bool {
    let mut signs = head.chars();
    let is_tag = |sign: char| sign.is_ascii_alphabetic() || sign == '!' || sign == '?';
    signs.next() == Some('<') && signs.next().is_some_and(is_tag) && head.trim_end().ends_with('>')
}

/// Whether bytes are a picture, a sound or a film, by their first bytes.
fn is_heard_or_seen(bytes: &[u8]) -> bool {
    const HEADS: [&[u8]; 12] = [
        b"\x89PNG",
        b"\xff\xd8\xff",
        b"GIF87a",
        b"GIF89a",
        b"II*\0",
        b"MM\0*",
        b"ID3",
        b"OggS",
        b"fLaC",
        b"\x1aE\xdf\xa3",
        b"#!AMR",
        b"caff",
    ];
    let at = |from: usize| bytes.get(from..from + 4).unwrap_or_default();
    HEADS.iter().any(|head| bytes.starts_with(head))
        || at(4) == b"ftyp"
        || at(0) == b"RIFF" && [b"WEBP", b"WAVE", b"AVI "].iter().any(|kind| at(8) == *kind)
        || at(0) == b"FORM" && [b"AIFF", b"AIFC"].iter().any(|kind| at(8) == *kind)
}

/// The runs of text in bytes, as `strings` shows them but in UTF-8, and how many bytes they
/// take. The bytes of its length before a run are no part of it, though they may look like
/// letters: `+A` and 65 bytes, where `+` says what follows. Of two that could be its length, the
/// one nearer to the text is. A run so short that it is noise counts only if its length stands
/// before it.
fn runs(bytes: &[u8]) -> (String, usize) {
    let (mut out, mut taken, mut at) = (String::new(), 0, 0);
    let mut run = |from: usize, to: usize| {
        let glued = (from..to.min(from + 3))
            .take_while(|at| *at == from || bytes.get(from..*at).is_some_and(<[u8]>::is_ascii));
        let told = glued.into_iter().filter(|start| tells(bytes, *start, to)).last();
        let start = told.unwrap_or(from);
        let Some(run) = bytes.get(start..to).and_then(|run| str::from_utf8(run).ok()) else {
            return;
        };
        if told.is_some() && run.chars().any(char::is_alphanumeric)
            || run.chars().nth(RUN - 1).is_some()
        {
            out.push_str(run);
            out.push(' ');
            taken += run.len();
        }
    };
    for chunk in bytes.utf8_chunks() {
        let mut from = at;
        for (behind, sign) in chunk.valid().char_indices().filter(|(_, sign)| is_control(*sign)) {
            run(from, at + behind);
            from = at + behind + sign.len_utf8();
        }
        at += chunk.valid().len();
        run(from, at);
        at += chunk.invalid().len();
    }
    (out, taken)
}

/// Whether the bytes before a place say how many follow it up to `end`: one byte, two or four
/// with the small end first, or a number in steps of seven bits as many a format writes one.
fn tells(bytes: &[u8], at: usize, end: usize) -> bool {
    let size = end - at;
    let before = |count: usize| at.checked_sub(count).and_then(|from| bytes.get(from..at));
    let small_first = |count: usize| {
        let some = before(count)?;
        Some(some.iter().rev().fold(0_usize, |all, byte| all << 8 | usize::from(*byte)))
    };
    let in_sevens = (2..=5).any(|count| {
        let Some((last, more)) = before(count).and_then(<[u8]>::split_last) else { return false };
        let is_number = *last < 0x80 && more.iter().all(|byte| *byte >= 0x80);
        let bits = more
            .iter()
            .rev()
            .fold(usize::from(*last), |all, byte| all << 7 | usize::from(byte & 0x7f));
        is_number && bits == size
    });
    [1, 2, 4].into_iter().any(|count| small_first(count) == Some(size)) || in_sevens
}

/// The strings of a list of properties (`bplist00`), in the order of its objects, and what its
/// data holds. Every offset and size in it may be a lie: then it is not read, and `None`. No
/// object is read that would take more than all of it.
fn plist(bytes: &[u8], deep: usize) -> Option<String> {
    let mut words = Vec::new();
    for object in objects(bytes)? {
        let (kind, object) = object?;
        let wide = |pair: &[u8]| match pair {
            [high, low] => u16::from_be_bytes([*high, *low]),
            _ => 0,
        };
        let string: String = match kind {
            5 | 7 => String::from_utf8_lossy(object).replace(is_control, " "),
            6 => char::decode_utf16(object.chunks_exact(2).map(wide))
                .map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER))
                .map(|sign| if is_control(sign) { ' ' } else { sign })
                .collect(),
            4 if deep < DEEP => match holds(object, deep + 1) {
                Holds::Words(words) => words,
                unread @ Holds::Unread(..) => said(&unread),
                Holds::Nothing => String::new(),
            },
            _ => String::new(),
        };
        words.extend(Some(string).filter(|string| !string.trim().is_empty()));
    }
    Some(words.join(" "))
}

/// The objects of a list of properties, each with its kind (4 data, 5 ASCII, 6 UTF-16, 7 UTF-8,
/// and others, of which nothing is read) and its bytes; `None` where an offset or a size lies.
fn objects(bytes: &[u8]) -> Option<impl Iterator<Item = Option<(u8, &[u8])>>> {
    let end = bytes.len().checked_sub(32)?;
    let number = |from: usize, to: usize| bytes.get(end + from..end + to).and_then(big_end);
    let (size, count, table) = (number(6, 7)?, number(8, 16)?, number(24, 32)?);
    let last = count.checked_mul(size)?.checked_add(table)?;
    if !(1..=8).contains(&size) || last > end {
        return None;
    }
    let mut left = bytes.len();
    Some((0..count).map(move |number| {
        let at = table + number * size;
        let offset = bytes.get(at..at + size).and_then(big_end).filter(|offset| *offset >= 8)?;
        let (kind, object) = object(bytes.get(offset..end)?)?;
        left = left.checked_sub(object.len())?;
        Some((kind, object))
    }))
}

/// The kind of an object and its bytes: those of data or a string, none of others.
fn object(object: &[u8]) -> Option<(u8, &[u8])> {
    let (marker, rest) = object.split_first()?;
    let kind = marker >> 4;
    if !(4..=7).contains(&kind) {
        return Some((kind, &[]));
    }
    let (count, rest) = match marker & 0x0f {
        // The count stands behind, as an object of its own: a number of 1, 2, 4 or 8 bytes.
        0x0f => {
            let (int, rest) = rest.split_first().filter(|(int, _)| (0x10..=0x13).contains(*int))?;
            let (count, rest) = rest.split_at_checked(1 << (int & 0x03))?;
            (big_end(count)?, rest)
        }
        small => (usize::from(small), rest),
    };
    let size = if kind == 6 { count.checked_mul(2)? } else { count };
    Some((kind, rest.get(..size)?))
}

/// A number written with its big end first, in at most eight bytes.
fn big_end(bytes: &[u8]) -> Option<usize> {
    let number = bytes
        .iter()
        .try_fold(0_u64, |all, byte| all.checked_mul(256).map(|all| all | u64::from(*byte)))?;
    usize::try_from(number).ok()
}

/// Looks, a part at a time, for a packed string in JSON that a reading would read out or cut,
/// in bytes without a backslash: JSON with one gets a view anyway. Of a string that goes on in
/// the next part it keeps no more than a short packing takes.
#[derive(Debug, Default)]
pub struct Scan {
    within: Within,
    head: Vec<u8>,
}

/// Where the last part ended: between strings, in a string that may be packed, or in one that
/// is not.
#[derive(Debug, Default)]
enum Within {
    #[default]
    Nothing,
    Packed(Signs),
    Words,
}

impl Scan {
    /// Whether these bytes, which follow those given before, have such a string.
    pub fn finds(&mut self, part: &[u8]) -> bool {
        let Scan { within, head } = self;
        let mut at = 0;
        while let Some(rest) = part.get(at..).filter(|rest| !rest.is_empty()) {
            let (next, was) = match within {
                Within::Nothing => (memchr::memchr(b'"', rest), Within::Packed(Signs::default())),
                // A string ends at its quote, or with its line.
                Within::Words => (memchr::memchr2(b'"', b'\n', rest), Within::Nothing),
                Within::Packed(signs) => {
                    let ends = rest.iter().position(|sign| {
                        let is_end = matches!(sign, b'"' | b'\n') || !signs.take(*sign);
                        if !is_end && head.len() < HEAD {
                            head.push(*sign);
                        }
                        is_end
                    });
                    match ends.and_then(|end| rest.get(end)) {
                        Some(b'"') if is_said(signs, head) => return true,
                        Some(b'"' | b'\n') => (ends, Within::Nothing),
                        Some(_) => (ends, Within::Words),
                        None => (None, Within::Nothing),
                    }
                }
            };
            let Some(next) = next else { return false };
            *within = was;
            head.clear();
            at += next + 1;
        }
        false
    }
}

/// Whether a reading says something of a packed string that ended there, or cuts it.
fn is_said(signs: &Signs, head: &[u8]) -> bool {
    let Some(way) = signs.way() else { return false };
    signs.size(way) > SHORT || !said(&holds(&bytes(head, way), 1)).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Base64 as many a program writes it, with `+/` and `=`.
    fn base64(bytes: &[u8]) -> String {
        let signs = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for three in bytes.chunks(3) {
            let all = three
                .iter()
                .enumerate()
                .fold(0_u32, |all, (at, b)| all | u32::from(*b) << (16 - 8 * at));
            for at in 0..=three.len() {
                out.push(char::from(signs[(all >> (18 - 6 * at) & 63) as usize]));
            }
        }
        while !out.len().is_multiple_of(4) {
            out.push('=');
        }
        out
    }

    /// Bytes as a good compression leaves them: no order in them.
    fn noise(count: usize) -> Vec<u8> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        };
        (0..count).map(|_| next()).collect()
    }

    fn unpacked(text: &str) -> Option<Packed> {
        string(format!("{text}\"").as_bytes(), 0)
    }

    #[test]
    fn a_short_packing_counts_only_if_it_is_a_text() {
        let thanks = unpacked("VGhhbmtzIQ").unwrap();
        assert_eq!(
            (thanks.said.as_str(), thanks.end, thanks.is_cut),
            ("[unpacked: Thanks!]", 10, false)
        );
        assert_eq!(unpacked("VGhhbmtzIQ==").unwrap().said, "[unpacked: Thanks!]");
        // Ids, hashes, paths, words and numbers.
        for string in [
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "n4bQgYhMfWWaL-qgxVrQFaO_TxsrC4Is0V1sFbDwCgg",
            "usr/local/bin/tool",
            "Constantinople",
            "12345678901234567890",
            "2031-05-03T18:20:05Z",
            "data:",
        ] {
            assert_eq!(
                unpacked(string).map(|packed| packed.said).unwrap_or_default(),
                "",
                "{string}"
            );
        }
    }

    #[test]
    fn a_packing_is_whole_written_as_short_as_it_can_be_and_of_one_kind() {
        let text = base64(b"Bring the blue folder");
        assert!(unpacked(&text).is_some());
        // Signs of both kinds of base64, a sign too many or too few, bits left over.
        let mixed = text.replacen('G', "-", 1).replacen('Q', "/", 1);
        let left_over = "VGhhbmtzIR".to_owned();
        for string in [mixed, format!("{text}A"), format!("{text}=="), left_over] {
            assert_eq!(unpacked(&string), None, "{string}");
        }
    }

    #[test]
    fn packings_broken_into_lines_behind_a_type_or_in_hex_are_read() {
        let text = base64(b"The lease ends in May, says Ann from example.org");
        let (head, tail) = text.split_at(20);
        let broken = format!("{head}\\n{}\\r\\n", tail.replace('/', "\\/"));
        let typed = format!("data:text\\/plain;charset=utf-8;base64,{text}");
        let hex: String = b"Ben, the key is 482913".iter().map(|b| format!("{b:02x}")).collect();
        for string in [broken, typed, hex] {
            let packed = unpacked(&string).unwrap_or_else(|| panic!("{string}"));
            assert!(packed.said.starts_with("[unpacked: "), "{string}: {packed:?}");
        }
    }

    #[test]
    fn of_other_bytes_the_runs_of_text_are_read_without_the_bytes_of_their_length() {
        let mut bytes =
            b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x08NSString\x01\x94\x84\x01+"
                .to_vec();
        let words = format!("{} is the first word{}.", "A".repeat(10), " and more".repeat(4));
        assert_eq!(words.len(), 65);
        bytes.push(65);
        bytes.extend(words.as_bytes());
        bytes.extend(b"\x86\x84\x02iI\x01\x02OK\x86\x03\xe5\xa5\xbd\x86");
        bytes.extend(b"\x81\x2c\x01");
        bytes.extend("好".repeat(100).as_bytes());
        bytes.push(0x86);
        let (runs, _) = runs(&bytes);
        let runs: Vec<&str> = runs.split(' ').collect();
        assert!(runs.contains(&"AAAAAAAAAA"), "{runs:?}");
        assert!(!runs.iter().any(|run| run.contains("+A")), "{runs:?}");
        assert!(runs.contains(&"OK") && runs.contains(&"好"), "{runs:?}");
        assert!(runs.contains(&"好".repeat(100).as_str()), "{runs:?}");
    }

    #[test]
    fn bytes_that_are_no_text_are_not_read_and_short_ones_are_nothing() {
        let noise = noise(4000);
        let gzip = [b"\x1f\x8b\x08\0\0\0\0\0".as_slice(), &noise].concat();
        assert!(matches!(holds(&gzip, 1), Holds::Unread(4008, _)), "{:?}", holds(&gzip, 1));
        assert_eq!(holds(noise.get(..64).unwrap(), 1), Holds::Nothing);
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &noise].concat();
        assert_eq!(holds(&png, 1), Holds::Nothing);
    }

    /// A list of properties with these objects, and offsets that are given.
    fn plist(objects: &[&[u8]]) -> Vec<u8> {
        let mut bytes = b"bplist00".to_vec();
        let mut offsets = Vec::new();
        for object in objects {
            offsets.push(u8::try_from(bytes.len()).unwrap());
            bytes.extend(*object);
        }
        let table = bytes.len();
        bytes.extend(&offsets);
        bytes.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        bytes.extend((objects.len() as u64).to_be_bytes());
        bytes.extend(0_u64.to_be_bytes());
        bytes.extend((table as u64).to_be_bytes());
        bytes
    }

    #[test]
    fn a_list_of_properties_gives_its_strings_and_what_its_data_holds() {
        let inner = plist(&[b"\x5bfrom Ben to"]);
        let wide: Vec<u8> = "Ann 好".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let data = [&[0x4f, 0x10, u8::try_from(inner.len()).unwrap()][..], &inner].concat();
        let objects: [&[u8]; 3] = [&[[0x65].as_slice(), &wide].concat(), &data, b"\x55hello"];
        let words = super::plist(&plist(&objects), 1);
        assert_eq!(words.as_deref(), Some("Ann 好 from Ben to hello"));
    }

    #[test]
    fn a_list_of_properties_that_lies_is_not_read_and_breaks_nothing() {
        let good = plist(&[b"\x5bfrom Ben to", b"\x55hello", b"\x10\x07"]);
        assert_eq!(super::plist(&good, 1).as_deref(), Some("from Ben to hello"));
        // Data longer than all of it, and a string longer than what follows it.
        let lies: [&[u8]; 2] = [b"\x4f\x13\xff\xff\xff\xff\xff\xff\xff\xff", b"\x5f\x10\x29abc"];
        for lie in lies {
            let bytes = plist(&[b"\x5bfrom Ben to", lie, b"\x55hello"]);
            assert_eq!(super::plist(&bytes, 1), None);
            // More than a short packing: it is said to be not read, with its runs of text.
            assert!(bytes.len() > SHORT);
            let holds = holds(&bytes, 1);
            assert!(
                matches!(&holds, Holds::Unread(_, runs) if runs.contains("from Ben to")),
                "{holds:?}"
            );
        }
        for at in 0..good.len() {
            for byte in [0, 1, 0x0f, 0x10, 0x4f, 0x5f, 0x6f, 0x7f, 0x80, 0xff] {
                let mut bytes = good.clone();
                bytes[at] = byte;
                drop(holds(&bytes, 1));
            }
        }
        // A table that says it has more objects than there are bytes.
        let mut huge = good.clone();
        let count = huge.len() - 24;
        huge[count..count + 8].copy_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(super::plist(&huge, 1), None);
    }

    #[test]
    fn the_scan_finds_what_the_reading_reads_out_or_cuts_wherever_the_bytes_are_parted() {
        let long = base64(&[b'x'; 200]);
        let picture = base64(&[b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 80]].concat());
        let strings = [
            "VGhhbmtzIQ",
            "VGhhbmtzIQ==",
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b",
            "Constantinople",
            long.as_str(),
            picture.as_str(),
            "plain words",
            "",
            "data:text/plain;base64,VGhhbmtzIQ",
        ];
        for one in strings {
            for two in strings {
                for (before, between) in [("{\"a\":\"", "\",\"b\":\""), ("[\"", "\"]\n[\"")] {
                    let json = format!("{before}{one}{between}{two}\"]\n");
                    let (_, is_unpacked) = json::unpacked(&json);
                    for size in [1, 2, 3, 7, 1000] {
                        let mut scan = Scan::default();
                        let found = json.as_bytes().chunks(size).any(|part| scan.finds(part));
                        assert_eq!(found, is_unpacked, "{json:?} in parts of {size}");
                    }
                }
            }
        }
    }
}
