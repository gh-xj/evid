//! Calendars and address cards. Their long lines are folded, be it within a word, or within a letter
//! that takes several bytes; and a backslash stands before a comma that is meant as one.

/// Whether a text is one, by its beginning in small letters: nothing else stands in its first line.
pub(super) fn is_one(beginning: &str) -> bool {
    let first = beginning.lines().next().unwrap_or_default();
    ["begin:vcalendar", "begin:vcard"].contains(&first.trim_end())
}

/// The bytes of one with each line whole, and a letter never in two bytes of the same length. None,
/// if they are something else.
pub(super) fn whole(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = super::is_wide(bytes).then(|| super::decode(bytes, "")).flatten();
    let bytes = text.as_deref().map_or(bytes, str::as_bytes);
    is_one(&super::beginning(bytes)).then(|| unfolded(bytes))
}

/// The same of a file of which somebody asks, or of its lines from this one on. Each of several
/// events or cards stands behind the lines of the file that it is, as a letter in a mailbox does.
pub(super) fn entries(some: &[u8], line: usize) -> Vec<u8> {
    let (mut ends, mut at) = (Vec::new(), 0);
    for line in some.split_inclusive(|byte| *byte == b'\n') {
        ends.extend((at > 0 && is_begin(line)).then_some(at));
        at += line.len();
    }
    let entries = super::numbered(some, ends.into_iter(), line).into_iter();
    entries.flat_map(|(lines, own)| [lines.into_bytes(), unfolded(own)].concat()).collect()
}

/// Whether an event, a card or another entry begins with this line. An alarm hangs on one.
fn is_begin(line: &[u8]) -> bool {
    let line = line.get(..12).unwrap_or(line).to_ascii_lowercase();
    line.starts_with(b"begin:v") && !line.starts_with(b"begin:valarm")
}

/// Some lines, each whole: where one goes on below, that begins with a blank.
fn unfolded(lines: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(lines.len());
    for line in lines.split_inclusive(|byte| *byte == b'\n') {
        let more = line.strip_prefix(b" ").or(line.strip_prefix(b"\t"));
        if more.is_some() {
            let end = [b"\r\n".as_slice(), b"\n"].into_iter().find(|end| out.ends_with(end));
            out.truncate(out.len() - end.map_or(0, <[u8]>::len));
        }
        out.extend_from_slice(more.unwrap_or(line));
    }
    out
}

/// What a reader sees of such lines: `\n` in them is the end of one.
pub(super) fn text(lines: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(lines.len()), lines);
    while let Some((before, behind)) = rest.split_once('\\') {
        out.push_str(before);
        let (meant, taken) = match behind.chars().next() {
            Some('n' | 'N') => ("\n", 1),
            Some(',' | ';' | '\\') => (behind.get(..1).unwrap_or_default(), 1),
            _ => ("\\", 0),
        };
        out.push_str(meant);
        rest = behind.get(taken..).unwrap_or_default();
    }
    (out + rest).replace("\r\n", "\n")
}
