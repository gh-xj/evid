//! The words of a page: its text without tags, scripts and styles, a line for each block.

use std::mem;

use super::{CELL, JOINT, WRAP, json};
use crate::words::{has_several, is_money};

/// Tags that begin a new line, and those that end up beside each other in one.
const BLOCKS: &str = " address article aside blockquote body br button caption center dd details \
    dialog div dl dt fieldset figcaption figure footer form h1 h2 h3 h4 h5 h6 head header hr \
    html li legend main menu nav ol option p pre section select summary table tbody textarea \
    text tfoot thead title tr ul ";
const CELLS: &str = " td th ";
/// What stands in these is no text.
const SILENT: &str = " script style template ";
/// What stands in these is shown as it is written: `<b>` and `<!--` begin nothing in them.
const PLAIN: &str = " textarea title ";
/// What stands in these is set higher or lower: `100` and the `1` of a footnote are not 1001.
const RAISED: &str = " sup sub ";

/// The names of the letters from 160 to 255, in their order.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy \
    reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 \
    frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml \
    Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave \
    Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil \
    egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde \
    ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
const OTHERS: &str = "amp & lt < gt > quot \" apos ' ndash – mdash — lsquo ‘ rsquo ’ sbquo ‚ \
    ldquo “ rdquo ” bdquo „ hellip … bull • euro € trade ™ larr ← uarr ↑ rarr → darr ↓ prime ′ \
    Prime ″ minus − ne ≠ le ≤ ge ≥ asymp ≈ infin ∞ check ✓ star ☆ lsaquo ‹ rsaquo › dagger † \
    permil ‰ OElig Œ oelig œ Scaron Š scaron š Yuml Ÿ fnof ƒ circ ˆ tilde ˜ num # percnt % \
    lpar ( rpar ) lsqb [ rsqb ] comma , period . colon : semi ; excl ! quest ? dollar $ plus + \
    equals = sol / bsol \\ lowbar _ ast * commat @ grave ` vert | NewLine \u{a0} Tab \u{a0} \
    ensp \u{2002} emsp \u{2003} thinsp \u{2009} zwnj \u{200c} zwj \u{200d}";

/// So often data may stand as a string in other data.
const DEEP: usize = 3;

/// What has to come before the next word.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    Nothing,
    Blank,
    /// A line of the source ended: a reader sees a blank.
    Wrap,
    Line,
}

struct Page {
    text: String,
    gap: Gap,
    /// A block or a cell ended or began since the last letter.
    is_apart: bool,
    /// How many `pre` are open: in one, blanks and lines count.
    kept: usize,
    tags: Tags,
}

/// The tags since the last letter: those that ended something, and then one that began it; or
/// among them one that raises or lowers what stands in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tags {
    Nothing,
    Ended,
    Joint,
    Raised,
}

/// Where in a tag something stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Name,
    /// Behind a `=`.
    Value,
    /// In a value without quotes, or in one with them.
    Bare,
    Within(u8),
}

pub(super) fn text(html: &str) -> String {
    let (text, gap, tags) = (String::new(), Gap::Nothing, Tags::Nothing);
    let mut page = Page { text, gap, is_apart: false, kept: 0, tags };
    let mut rest = html;
    while let Some((before, behind)) = rest.split_once('<') {
        page.words(before);
        rest = match behind.chars().next() {
            Some('!') if behind.starts_with("!--") => after_comment(behind),
            Some('!' | '?') => after(behind, ">"),
            Some(sign) if sign == '/' || sign.is_ascii_alphabetic() => page.tag(behind),
            _ => {
                page.words("<");
                behind
            }
        };
    }
    page.words(rest);
    page.text.push('\n');
    page.text
}

/// What a page has besides that: what stands in each of its scripts and in each value of its tags,
/// with the signs that JSON and HTML write in another way as they are meant. Each string of it
/// that ends a pair or an entry ends a line.
pub(super) fn data(html: &str) -> Vec<String> {
    let (mut all, mut rest) = (Vec::new(), html);
    while let Some((_, behind)) = rest.split_once('<') {
        let begin = behind.chars().next();
        if behind.starts_with("!--") {
            rest = after_comment(behind);
        } else if begin.is_some_and(|sign| sign.is_ascii_alphabetic()) {
            let (tag, more) = behind.split_at(tag_end(behind));
            let more = more.get(1..).unwrap_or_default();
            let name = tag.split(|c| !is_name(c)).next().unwrap_or_default().to_ascii_lowercase();
            let (name, closed) = (name.as_str(), closed(&name, tag, more));
            all.extend(values(tag).map(|value| plain(&unescaped(value))));
            let inside = closed.filter(|_| matches!(name, "script" | "template"));
            all.extend(inside.map(|(inside, _)| plain(inside)));
            rest = closed.map_or(more, |(_, rest)| rest);
        } else {
            rest = behind;
        }
    }
    all.retain(|one: &String| has_several(one));
    all
}

/// The values of the attributes of a tag in which more than one word stands.
fn values(tag: &str) -> impl Iterator<Item = &str> {
    let mut rest = tag;
    std::iter::from_fn(move || {
        loop {
            let (_, behind) = rest.split_once('=')?;
            let behind = behind.trim_start();
            let quote = behind.chars().next().filter(|c| matches!(c, '"' | '\''));
            let Some((value, more)) = quote.and_then(|quote| behind.get(1..)?.split_once(quote))
            else {
                rest = behind;
                continue;
            };
            rest = more;
            if has_several(value) {
                return Some(value);
            }
        }
    })
}

/// The same with the letters for which `&amp;` and its kin stand.
fn unescaped(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, behind)) = rest.split_once('&') {
        let (letter, taken) = entity(behind).unwrap_or(('&', 0));
        out.push_str(before);
        out.push(letter);
        rest = behind.get(taken..).unwrap_or_default();
    }
    out + rest
}

/// What data says, line by line: a string may hold a piece of a page, or data once more.
fn plain(data: &str) -> String {
    let (mut data, mut lines) = (data.to_owned(), Vec::new());
    for _ in 0..DEEP {
        if data.contains('\\') {
            data = json::escapes(&data);
        }
    }
    for line in data.split_inclusive("\",").flat_map(str::lines) {
        let line = text(line);
        lines.extend(line.lines().filter(|line| !line.is_empty()).map(str::to_owned));
    }
    lines.join("\n")
}

impl Page {
    /// Takes one tag, from behind its `<`, and gives what follows it.
    fn tag<'h>(&mut self, tag: &'h str) -> &'h str {
        let (name, is_end) = tag.strip_prefix('/').map_or((tag, false), |name| (name, true));
        let end = name.find(|c| !is_name(c)).unwrap_or(name.len());
        let name = format!(" {} ", name.get(..end).unwrap_or_default().to_ascii_lowercase());
        let (inside, rest) = tag.split_at(tag_end(tag));
        let gap = match () {
            () if BLOCKS.contains(&name) => Gap::Line,
            () if CELLS.contains(&name) => Gap::Blank,
            () => Gap::Nothing,
        };
        // A second `<br>` leaves an empty line.
        self.is_apart |= gap != Gap::Nothing && (name != " br " || self.gap == Gap::Line);
        self.gap = self.gap.max(gap);
        self.tags = match (self.tags, is_end) {
            _ if RAISED.contains(&name) => Tags::Raised,
            (Tags::Nothing, true) => Tags::Ended,
            (Tags::Ended, false) => Tags::Joint,
            (tags, _) => tags,
        };
        if name == " pre " {
            self.kept = if is_end { self.kept.saturating_sub(1) } else { self.kept + 1 };
        }
        if name == " img " {
            self.words(attribute(inside, "alt"));
        }
        let rest = rest.get(1..).unwrap_or_default();
        let closed = if is_end { None } else { closed(name.trim(), inside, rest) };
        let Some((within, rest)) = closed else { return rest };
        if PLAIN.contains(&name) {
            self.words(within);
        }
        rest
    }

    fn words(&mut self, text: &str) {
        let mut rest = text;
        while let Some((before, behind)) = rest.split_once('&') {
            before.chars().for_each(|c| self.letter(c));
            let (letter, taken) = entity(behind).unwrap_or(('&', 0));
            self.letter(letter);
            rest = behind.get(taken..).unwrap_or_default();
        }
        rest.chars().for_each(|c| self.letter(c));
    }

    fn letter(&mut self, letter: char) {
        if self.kept > 0 && letter != '\r' && self.gap != Gap::Line {
            // A `\r` may end a line alone.
            let is_end = mem::replace(&mut self.gap, Gap::Nothing) != Gap::Nothing;
            self.text.extend((is_end && letter != '\n').then_some('\n'));
            self.text.push(letter);
        } else if letter.is_whitespace() {
            let is_end = matches!(letter, '\n' | WRAP);
            self.gap = self.gap.max(if is_end { Gap::Wrap } else { Gap::Blank });
        } else {
            let gap = match self.gap {
                Gap::Nothing => None,
                Gap::Blank => Some(' '),
                Gap::Wrap => Some(WRAP),
                Gap::Line => Some('\n'),
            };
            let border = mem::take(&mut self.is_apart).then_some(CELL);
            if !self.text.is_empty() {
                self.text.extend(border.into_iter().chain(gap));
            }
            let mut last = self.text.chars().rev();
            let (last, before) = (last.next().unwrap_or(' '), last.next().unwrap_or(' '));
            match self.tags {
                Tags::Raised if last.is_numeric() && letter.is_numeric() => self.text.push(' '),
                Tags::Joint | Tags::Raised if is_apart(before, last, letter) => {
                    self.text.push(JOINT);
                }
                Tags::Nothing | Tags::Ended | Tags::Joint | Tags::Raised => {}
            }
            (self.gap, self.tags) = (Gap::Nothing, Tags::Nothing);
            self.text.push(letter);
        }
    }
}

/// Whether how two parts look that touch may set them apart: `Annual fee` and `45`, `Fee:` and
/// `$45`. Not `$` and `45`, nor `12.` and `50`, nor what may be one word.
fn is_apart(before: char, last: char, letter: char) -> bool {
    let is_end = |c: char| ")]}”»:;,.!?%".contains(c);
    let is_begin = |c: char| is_money(c) || "([{“«+#".contains(c);
    if last.is_alphanumeric() && letter.is_alphanumeric() {
        return last.is_lowercase() && letter.is_uppercase()
            || last.is_alphabetic() && letter.is_numeric()
            || last.is_numeric() && letter.is_alphabetic();
    }
    let is_number = before.is_numeric() && letter.is_numeric() && ".,:".contains(last)
        || last.is_numeric() && is_money(letter);
    let ends = last.is_alphanumeric() || is_end(last);
    ends && (letter.is_alphanumeric() || is_begin(letter)) && !is_number
}

fn after<'h>(text: &'h str, end: &str) -> &'h str {
    text.split_once(end).map_or("", |(_, rest)| rest)
}

/// What follows a comment, from behind its `<`. It ends with `-->`, for which the two signs that
/// began it will do, or with a `--!>` of its own.
fn after_comment(text: &str) -> &str {
    let is_end = |at: &usize| {
        let inside = text.get(..*at).unwrap_or_default();
        inside.ends_with("--") || inside.get(3..).is_some_and(|own| own.ends_with("--!"))
    };
    let end = memchr::memchr_iter(b'>', text.as_bytes()).find(is_end);
    end.and_then(|at| text.get(at + 1..)).unwrap_or_default()
}

/// Where the `>` of a tag is. One within quotes is not it, and quotes are only what follows a
/// `=`: a page is full of others that stray there.
fn tag_end(tag: &str) -> usize {
    let mut at = Tag::Name;
    let end = tag.bytes().position(|byte| {
        let is_blank = byte.is_ascii_whitespace();
        at = match at {
            Tag::Within(quote) if byte != quote => return false,
            Tag::Name if byte == b'=' => Tag::Value,
            Tag::Value if is_blank => Tag::Value,
            Tag::Value if byte == b'"' || byte == b'\'' => Tag::Within(byte),
            Tag::Value | Tag::Bare if !is_blank => Tag::Bare,
            Tag::Name | Tag::Value | Tag::Bare | Tag::Within(_) => Tag::Name,
        };
        byte == b'>'
    });
    end.or(tag.find('>')).unwrap_or(tag.len())
}

/// What can stand in the name of a tag. `<style-guide>` is another one than `<style>`.
fn is_name(sign: char) -> bool {
    !sign.is_whitespace() && sign != '/' && sign != '>'
}

/// What stands in a tag in which no other begins, and what follows, from its end on. A template is
/// there for a program, unless a browser shows it as the root of a shadow.
fn closed<'h>(name: &str, tag: &str, rest: &'h str) -> Option<(&'h str, &'h str)> {
    let is = |names: &str| names.split(' ').any(|one| one == name && !name.is_empty());
    let is_one = is(PLAIN) || is(SILENT) && !tag.contains("shadowroot");
    if !is_one || tag.ends_with('/') && !is_ended(rest, name) {
        return None;
    }
    rest.split_at_checked(end_of(rest, name))
}

/// Whether the end of a tag comes before the next one of its name. If not, `<style/>` ended
/// itself, as it does in a picture and in a page of XHTML.
fn is_ended(text: &str, name: &str) -> bool {
    let mut tags = memchr::memchr_iter(b'<', text.as_bytes()).filter_map(|at| {
        let is_end = text.as_bytes().get(at + 1) == Some(&b'/');
        is_tag(text, at + 1 + usize::from(is_end), name).then_some(is_end)
    });
    tags.next() == Some(true)
}

/// Whether the name of a tag stands there.
fn is_tag(text: &str, at: usize, name: &str) -> bool {
    let (word, behind) = (text.get(at..at + name.len()), text.get(at + name.len()..));
    word.is_some_and(|word| word.eq_ignore_ascii_case(name))
        && !behind.is_some_and(|behind| behind.starts_with(is_name))
}

/// Where a tag ends that begins before a text. Only a template may hold another.
fn end_of(text: &str, name: &str) -> usize {
    let mut open = 1;
    let end = memchr::memchr_iter(b'<', text.as_bytes()).find(|at| {
        if text.as_bytes().get(at + 1) == Some(&b'/') {
            open -= usize::from(is_tag(text, at + 2, name));
        } else if name == "template" {
            open += usize::from(is_tag(text, at + 1, name));
        }
        open == 0
    });
    end.unwrap_or(text.len())
}

/// What an attribute of a tag says.
fn attribute<'h>(tag: &'h str, name: &str) -> &'h str {
    let is_whole =
        |at: &usize| tag.get(..*at).is_some_and(|all| all.ends_with(char::is_whitespace));
    let mut found = tag.match_indices(name).map(|(at, _)| at).filter(is_whole);
    let behind = found.find_map(|at| tag.get(at + name.len()..)?.trim_start().strip_prefix('='));
    let behind = behind.unwrap_or_default().trim_start();
    match behind.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        Some(quote) => behind.split(quote).nth(1).unwrap_or_default(),
        None => behind.split_whitespace().next().unwrap_or_default(),
    }
}

/// The letter that a name or number behind `&` stands for, and how many signs it takes.
fn entity(text: &str) -> Option<(char, usize)> {
    let end = text.find(|c: char| !c.is_ascii_alphanumeric() && c != '#')?;
    let (word, rest) = text.split_at(end);
    let taken = end + usize::from(rest.starts_with(';'));
    if let Some(number) = word.strip_prefix('#') {
        let hex = number.strip_prefix(['x', 'X']);
        let number = hex.map_or(number.parse(), |hex| u32::from_str_radix(hex, 16)).ok()?;
        // What is written as 128 to 159 is meant as the bytes of windows-1252.
        let old = u8::try_from(number)
            .ok()
            .map(|byte| encoding_rs::WINDOWS_1252.decode(&[byte]).0.into_owned());
        let letter = old.and_then(|old| old.chars().next()).or(char::from_u32(number));
        return Some((letter?, taken));
    }
    if let Some(at) = LATIN.split_whitespace().position(|name| name == word) {
        return Some((char::from(u8::try_from(at + 160).ok()?), taken));
    }
    let mut others = OTHERS.split(' ').filter(|part| !part.is_empty());
    while let (Some(name), Some(letter)) = (others.next(), others.next()) {
        if name == word && rest.starts_with(';') {
            return Some((letter.chars().next()?, taken));
        }
    }
    None
}

/// The encoding that a page names at its head: `<meta charset="gbk">` and its kin; or XML, in
/// `<?xml encoding="gbk"?>`.
pub(super) fn charset(page: &[u8]) -> String {
    let head = String::from_utf8_lossy(page.get(..page.len().min(2048)).unwrap_or_default());
    let xml = head.strip_prefix("<?xml").and_then(|xml| xml.split_once("?>"));
    let xml = xml.and_then(|(xml, _)| xml.split_once("encoding"));
    let told = xml.or(head.split_once("charset=")).map_or("", |(_, behind)| behind);
    let behind = told.trim_start_matches(['"', '\'', '=', ' ']);
    behind.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').take(1).collect()
}
