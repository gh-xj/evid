//! The words of a letter: who, when, about what, its text, and the names of what hung on it.

use std::iter;

use super::{
    HEAD, UNREAD, as_it_seems, attached, calendar, decode, html, is_letter, is_mute, is_utf8,
    is_wide, numbered,
};

/// The lines at the head of a letter that somebody may look for.
const SHOWN: [&str; 9] =
    ["date", "from", "to", "cc", "bcc", "reply-to", "subject", "message-id", "x-gmail-labels"];
/// Letters within letters: deeper than this, nobody reads.
const DEEP: usize = 12;

/// The text of a letter; or of a mailbox with several, each behind a line that says which
/// lines of the mailbox it is: `line` is the number of the first here. `deep` is how deep it lies
/// within others.
pub(super) fn text(raw: &[u8], line: usize, deep: usize) -> String {
    let mut out = String::new();
    // A mark of UTF-8 at the beginning is no part of a line.
    let raw = raw.strip_prefix("\u{feff}".as_bytes()).unwrap_or(raw);
    let ends = memchr::memmem::find_iter(raw, b"\nFrom ").map(|at| at + 1);
    let ends = ends.filter(|at| is_letter(raw) && raw.get(*at..).is_some_and(begins));
    for (lines, mut one) in numbered(raw, ends, line) {
        out.push_str(&lines);
        if is_letter(one) {
            let head = memchr::memchr(b'\n', one).map_or(one.len(), |at| at + 1);
            one = one.get(head..).unwrap_or_default();
        }
        letter(one, deep, &mut out);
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
    let (head, ..) = split(raw);
    for (name, value) in head.iter().filter(|(name, _)| SHOWN.contains(&name.as_str())) {
        out.push_str(&format!("{name}: {}\n", decoded_words(value)));
    }
    out.push('\n');
    part(raw, deep, out);
}

/// Adds the text of one part of a letter. What is not read is named.
fn part(raw: &[u8], deep: usize, out: &mut String) {
    let (head, stray, body) = split(raw);
    out.push_str(&written("", stray));
    let kind = field(&head, "content-type").unwrap_or("text/plain").trim_start();
    let is = |start: &str| kind.to_ascii_lowercase().starts_with(start);
    let place = field(&head, "content-disposition").unwrap_or_default();
    let name = parameter(place, "filename").or(parameter(kind, "name"));
    let name = name.map(|name| decoded_words(&name));
    let way = field(&head, "content-transfer-encoding").unwrap_or_default();
    let border = parameter(kind, "boundary").filter(|_| is("multipart/"));
    let is_letter = is("message/rfc822");
    let words = match () {
        () if is("text/") => Ok(written(kind, &undone(way, body))),
        () if ["image/", "audio/", "video/"].into_iter().any(is) => Err(", no text]"),
        () if deep >= DEEP => Err(UNREAD),
        () if border.is_some() || is_letter => Ok(String::new()),
        () if is("multipart/") => Err(UNREAD),
        () => file(name.as_deref().unwrap_or_default(), way, body, deep).ok_or(UNREAD),
    };
    if let Some(name) = name.or_else(|| words.is_err().then(|| kind.to_owned())) {
        out.push_str(&format!("[attached: {name}{}\n", words.as_ref().err().unwrap_or(&"]")));
    }
    let Ok(words) = words else { return };
    if let Some(border) = border {
        // Of a letter in several forms each is read: one may say what the others leave out.
        let parts = pieces(body, &format!("--{border}")).into_iter();
        parts.for_each(|piece| part(piece, deep + 1, out));
    } else if is_letter {
        letter(&undone(way, body), deep + 1, out);
    } else {
        out.push_str(&words);
        out.push('\n');
    }
}

/// The words of a part that is called a text.
fn written(kind: &str, body: &[u8]) -> String {
    let charset = parameter(kind, "charset").unwrap_or_default().to_ascii_lowercase();
    let calendar = calendar::whole(body);
    let body = calendar.as_deref().unwrap_or(body);
    let (text, doubt) = as_it_seems(body, &charset, body);
    let is_sure = doubt.is_empty();
    let guessed = format!("[a part, read by a guess{UNREAD}\n");
    let guessed = if is_sure { String::new() } else { guessed };
    // `text/html`, and its kin for a phone and a watch.
    let is_page = kind.split(';').next().unwrap_or_default().to_ascii_lowercase().contains("html");
    guessed
        + &match calendar {
            Some(_) => calendar::text(&text),
            None if is_page => html::text(&text),
            None => text.replace("\r\n", "\n"),
        }
}

/// The words of any other file that hangs on a letter, if it is a text: its beginning says so, and
/// of a long one that is none not more is unpacked.
fn file(name: &str, way: &str, body: &[u8], deep: usize) -> Option<String> {
    let head = body.get(..HEAD).unwrap_or(body);
    let end = memchr::memrchr(b'\n', head).map_or(head.len(), |at| at + 1);
    let head = undone(way, head.get(..end)?);
    let head = calendar::whole(&head).unwrap_or(head);
    let is_known = is_utf8(&head) || !html::charset(&head).is_empty();
    let is_text = is_wide(&head) || is_known && !is_mute(&head);
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    is_text.then(|| attached(ext, &undone(way, body), deep + 1)).flatten()
}

/// The fields at the head, each with its name in small letters and its lines made one; and the
/// text below it. An empty line parts them. Where that was lost, the text begins with the first
/// line that is no field; and all is text, if no field is there that somebody looks for. Between
/// the two: what of the head may be notes above it, or the rest of a field. It goes from a line
/// that is no field, or from the top, to the last field below it that somebody looks for. Below
/// notes there may be an empty line too, if the head then tells how the text is packed.
fn split(raw: &[u8]) -> (Vec<(String, String)>, &[u8], &[u8]) {
    let (mut head, mut stray, mut odd) = (Vec::<(String, String)>::new(), 0..0, None);
    let (from, mut next, mut has_known) = (|at: usize| raw.get(at..).unwrap_or_default(), 0, false);
    while let Some(end) = memchr::memchr(b'\n', from(next)) {
        let at = next;
        next += end + 1;
        let line = decode(raw.get(at..next).unwrap_or_default(), "latin1").unwrap_or_default();
        let line = line.trim_end();
        if line.is_empty() && (has_known || odd.is_none() || !is_packed(from(next))) {
            break;
        }
        if line.starts_with([' ', '\t'])
            && let Some((_, value)) = head.last_mut()
        {
            value.push_str(line);
        } else if let Some((name, value)) = field_in(line) {
            if is_known(&name) {
                has_known = true;
                let first = odd.take().map(|odd| if stray.is_empty() { odd } else { stray.start });
                stray = first.map_or(stray, |first| first..next);
            }
            head.push((name, value.to_owned()));
        } else {
            odd = odd.or(Some(if has_known { at } else { 0 }));
        }
    }
    if has_known || head.is_empty() && odd.is_none() {
        (head, raw.get(stray).unwrap_or_default(), from(odd.unwrap_or(next)))
    } else {
        (Vec::new(), &[], raw)
    }
}

/// Whether a head of a letter stands at the beginning, or below empty lines, that tells how the
/// text below it is packed: only in a letter as it was sent there is such a one.
fn is_packed(raw: &[u8]) -> bool {
    let lines = raw.get(..HEAD).unwrap_or(raw).split(|byte| *byte == b'\n');
    let lines = lines.map(|line| String::from_utf8_lossy(line.trim_ascii_end()));
    let head = lines.skip_while(|line| line.is_empty()).take_while(|line| !line.is_empty());
    let mut names = head.map(|line| field_in(&line).map(|(name, _)| name));
    names.next().flatten().is_some_and(|first| {
        iter::once(first).chain(names.flatten()).any(|name| name.starts_with("content-"))
    })
}

/// The name of a field in small letters, and what it says; `None`, if the line is none.
fn field_in(line: &str) -> Option<(String, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim_end();
    let is_name = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_graphic());
    is_name.then(|| (name.to_ascii_lowercase(), value.trim()))
}

/// Whether a letter, or a part of one, has a field of this name.
fn is_known(name: &str) -> bool {
    SHOWN.contains(&name) || name.starts_with("content-")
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
            let plain = || String::from_utf8_lossy(&value);
            let value = decode(&value, &charset.to_ascii_lowercase()).unwrap_or_else(plain);
            return Some(value.into_owned());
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
        // A letter may be cut between two such words: what is whole of it is read.
        let plain = || String::from_utf8_lossy(&bytes);
        out.push_str(&decode(&bytes, &charset.to_ascii_lowercase()).unwrap_or_else(plain));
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
