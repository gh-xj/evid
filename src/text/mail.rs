//! The words of a letter: who, when, about what, its text, and the names of what hung on it.

use std::borrow::Cow;

use super::{LETTER, UNREAD, decode, guess, html, is_letter};

/// The lines at the head of a letter that somebody may look for.
const SHOWN: [&str; 9] =
    ["date", "from", "to", "cc", "bcc", "reply-to", "subject", "message-id", "x-gmail-labels"];
/// Letters within letters: deeper than this, nobody reads.
const DEEP: usize = 12;

/// The text of a letter; or of a mailbox with several, each behind a line that says which
/// lines of the mailbox it is.
pub(super) fn text(raw: &[u8]) -> String {
    let mut out = String::new();
    let ends = memchr::memmem::find_iter(raw, b"\nFrom ").map(|at| at + 1);
    let ends = ends.filter(|at| is_letter(raw) && raw.get(*at..).is_some_and(begins));
    let ends: Vec<usize> = ends.chain([raw.len()]).collect();
    let (mut start, mut line) = (0, 1);
    for end in &ends {
        let mut one = raw.get(start..*end).unwrap_or_default();
        let next = line + memchr::memchr_iter(b'\n', one).count();
        if ends.len() > 1 {
            let last = if one.ends_with(b"\n") { next - 1 } else { next };
            out.push_str(&format!("{LETTER}{line}-{last}]\n"));
        }
        if is_letter(one) {
            let head = memchr::memchr(b'\n', one).map_or(one.len(), |at| at + 1);
            one = one.get(head..).unwrap_or_default();
        }
        letter(one, 0, &mut out);
        (start, line) = (*end, next);
    }
    out
}

/// Whether a letter of a mailbox begins there, and not only a line with the word `From`: it
/// tells a time, and the first field of a head is below it.
pub(super) fn begins(raw: &[u8]) -> bool {
    let mut lines = raw.split(|byte| *byte == b'\n');
    let (from, field) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let is_time = |five: &[u8]| {
        let (sign, digits) = (five.get(2), five.iter().filter(|byte| byte.is_ascii_digit()));
        sign == Some(&b':') && digits.count() == 4
    };
    let name = field.iter().position(|byte| *byte == b':').and_then(|at| field.get(..at));
    let is_name = |name: &[u8]| !name.is_empty() && name.iter().all(u8::is_ascii_graphic);
    from.windows(5).any(is_time) && name.is_some_and(is_name)
}

/// Adds the text of one letter: what its head tells, and its parts.
fn letter(raw: &[u8], deep: usize, out: &mut String) {
    for (name, value) in split(raw).0.iter().filter(|(name, _)| SHOWN.contains(&name.as_str())) {
        out.push_str(&format!("{name}: {}\n", decoded_words(value)));
    }
    out.push('\n');
    part(raw, deep, out);
}

/// Adds the text of one part of a letter. What is not read is named.
fn part(raw: &[u8], deep: usize, out: &mut String) {
    let (head, body) = split(raw);
    let kind = field(&head, "content-type").unwrap_or("text/plain");
    let is = |start: &str| kind.trim_start().to_ascii_lowercase().starts_with(start);
    let border = parameter(kind, "boundary").filter(|_| is("multipart/"));
    let mark = match () {
        () if is("text/") => "]",
        () if deep < DEEP && (border.is_some() || is("message/rfc822")) => "]",
        () if ["image/", "audio/", "video/"].into_iter().any(is) => ", no text]",
        () => UNREAD,
    };
    let place = field(&head, "content-disposition").unwrap_or_default();
    let name = parameter(place, "filename").or(parameter(kind, "name"));
    if let Some(name) = name.or_else(|| (mark != "]").then(|| kind.to_owned())) {
        out.push_str(&format!("[attached: {}{mark}\n", decoded_words(&name)));
    }
    if mark != "]" {
        return;
    }
    if let Some(border) = border {
        // Of a letter in several forms each is read: one may say what the others leave out.
        let parts = pieces(body, &format!("--{border}")).into_iter();
        return parts.for_each(|piece| part(piece, deep + 1, out));
    }
    let body = undone(field(&head, "content-transfer-encoding").unwrap_or_default(), body);
    if is("message/rfc822") {
        return letter(&body, deep + 1, out);
    }
    let charset = parameter(kind, "charset").unwrap_or_default().to_ascii_lowercase();
    let text = decode(&body, &charset).unwrap_or_else(|| {
        out.push_str(&format!("[a part, read by a guess{UNREAD}\n"));
        guess(&body).decode(&body).0
    });
    let is_page = is("text/html") || is("text/x-amp-html");
    out.push_str(&if is_page { html::text(&text) } else { text.replace("\r\n", "\n") });
    out.push('\n');
}

/// The fields at the head, each with its name in small letters and its lines made one.
fn split(raw: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let (mut head, mut rest) = (Vec::<(String, String)>::new(), raw);
    while let Some(end) = memchr::memchr(b'\n', rest) {
        let (line, behind) = rest.split_at(end + 1);
        let line = decode(line, "latin1").unwrap_or_default();
        let line = line.trim_end();
        rest = behind;
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t'])
            && let Some((_, value)) = head.last_mut()
        {
            value.push_str(line);
        } else if let Some((name, value)) = line.split_once(':') {
            head.push((name.to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    (head, rest)
}

fn field<'h>(head: &'h [(String, String)], name: &str) -> Option<&'h str> {
    head.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
}

/// `name=value`, `name="value"`, or `name*=utf-8''va%6Cue` behind a `;`.
fn parameter(field: &str, name: &str) -> Option<String> {
    for part in field.split(';').skip(1) {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim().trim_matches('"'));
        if key == name {
            return Some(value.to_owned());
        }
        if key.strip_suffix('*') == Some(name) {
            let (charset, value) = value.split_once('\'').unwrap_or(("", value));
            let value = value.split_once('\'').map_or(value, |(_, value)| value);
            let value = escaped(value.as_bytes(), b'%');
            return decode(&value, &charset.to_ascii_lowercase()).map(Cow::into_owned);
        }
    }
    None
}

fn pieces<'r>(body: &'r [u8], border: &str) -> Vec<&'r [u8]> {
    let ends = memchr::memmem::find_iter(body, border.as_bytes());
    let ends = ends.filter(|at| *at == 0 || body.get(at - 1) == Some(&b'\n'));
    let ends: Vec<usize> = ends.chain([body.len()]).collect();
    let between = ends.windows(2).filter_map(|two| match two {
        [from, to] => body.get(from + border.len()..*to),
        _ => None,
    });
    // Behind the last border stand two more dashes, unless the letter was cut.
    let between = between.filter(|piece| !piece.starts_with(b"--"));
    let line = |piece: &&[u8]| piece.iter().position(|byte| *byte == b'\n').map(|at| at + 1);
    between.filter_map(|piece| piece.get(line(&piece)?..)).collect()
}

/// `=?utf-8?B?...?=` and its kin, wherever they stand in a field.
fn decoded_words(value: &str) -> String {
    let (mut out, mut rest, mut was_word) = (String::new(), value, false);
    while let Some((before, behind)) = rest.split_once("=?") {
        let mut parts = behind.splitn(3, '?');
        let word =
            (parts.next(), parts.next(), parts.next().and_then(|text| text.split_once("?=")));
        let (Some(charset), Some(way), Some((text, after))) = word else { break };
        let bytes = match way {
            "b" | "B" => base64(text.as_bytes()),
            _ => escaped(text.replace('_', " ").as_bytes(), b'='),
        };
        // Blanks between two such words are not part of the text.
        out.push_str(if was_word { before.trim() } else { before });
        out.push_str(&decode(&bytes, &charset.to_ascii_lowercase()).unwrap_or(text.into()));
        (rest, was_word) = (after, true);
    }
    out + rest
}

fn undone(encoding: &str, body: &[u8]) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => base64(body),
        "quoted-printable" => escaped(body, b'='),
        _ => body.to_vec(),
    }
}

fn base64(text: &[u8]) -> Vec<u8> {
    let (mut out, mut bits, mut held) = (Vec::with_capacity(text.len() / 4 * 3), 0_u32, 0);
    for byte in text {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        bits = (bits << 6 | u32::from(value)) & 0xff_ffff;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.extend(u8::try_from(bits >> held & 0xff));
        }
    }
    out
}

/// Reads `=C3` or `%C3`; an `=` at the end of a line joins it with the next.
fn escaped(text: &[u8], sign: u8) -> Vec<u8> {
    let (mut out, mut rest) = (Vec::with_capacity(text.len()), text);
    while let Some(at) = memchr::memchr(sign, rest) {
        let (before, behind) = rest.split_at(at);
        out.extend_from_slice(before);
        let two = behind.get(1..3).and_then(|two| str::from_utf8(two).ok());
        let taken = match (two.and_then(|two| u8::from_str_radix(two, 16).ok()), behind) {
            (Some(byte), _) => {
                out.push(byte);
                3
            }
            (None, [_, b'\r', b'\n', ..]) => 3,
            (None, [_, b'\n', ..]) => 2,
            (None, _) => {
                out.push(sign);
                1
            }
        };
        rest = behind.get(taken..).unwrap_or_default();
    }
    out.extend_from_slice(rest);
    out
}
