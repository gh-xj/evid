//! A citation in a text: the path of an original, perhaps a line of it, and the words relied
//! on. Here one is read, and all in a text are found. Nothing in here looks at a disk.

use std::iter::Peekable;

use memchr::memmem;
use unicode_normalization::char::is_combining_mark;

use crate::inner::{self, Inner};
use crate::name::{DIGITS, FileName, is_digits, is_ext, is_notes, join_path};
use crate::words::squeezed;

/// A citation as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cite {
    /// The path of the store, up to and with `.evid`; empty, if only the digits stand there.
    pub store: String,
    /// The folders below it.
    pub place: String,
    pub file: FileName,
    /// The lines meant, from and to.
    pub lines: Option<(usize, usize)>,
}

impl Cite {
    /// The path as it is written, without the line and the words.
    pub fn path(&self) -> String {
        join_path(&self.store, &join_path(&self.place, &self.file.to_string()))
    }
}

/// What a text has where a citation could stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Cite(Cite),
    /// A path into a store that names no original.
    Other(String),
}

/// What stands behind a citation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Words {
    None,
    /// One quote, or several.
    Some(Vec<String>),
    /// Quotation marks that open and never close.
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The line of the text, counted from 1.
    pub line: usize,
    pub kind: Kind,
    pub words: Words,
    /// What stands behind the path as a line of it does, and names none: `#fees`, `#L88`.
    pub odd: String,
}

pub const STORE: &str = ".evid/";
/// The marks between which words stand.
const QUOTES: [(char, char); 3] = [('"', '"'), ('“', '”'), ('「', '」')];
/// Those of them that open.
const OPENING: [char; 3] = ['"', '“', '「'];
/// The marks in which a path may stand, or a path and a line of it.
const AROUND: [(char, char); 4] = [QUOTES[0], QUOTES[1], QUOTES[2], ('\'', '\'')];
/// The mark for words in a text that stands in such marks itself, as in YAML and in a program.
const WITHIN: &str = "\\\"";
/// What a view has behind the name of its original.
const VIEW: &str = ".txt";
/// So many digits in a row are some of an original's.
const CUT: usize = 8;
/// So much of a line before `.evid/` may belong to its path.
const PATH: usize = 1024;
/// How `'` is written in a path that stands in `'...'`, as a shell has it.
const MARK: &str = "'\\''";
/// These may stand between two quotes, and the dots for what was left out.
const PARTS: &str = ",;:/…、，；：";
const DOTS: &str = "...";
/// What says that the words of a citation follow; but not behind one that stands in marks itself:
/// there it is a name in a record, and its value follows.
const COLON: &str = ":：";
/// With these a line of a block quote, a comment, a list or a diff begins.
const LEAD: [char; 9] = ['>', '#', '*', '+', '-', '/', ';', '%', '|'];
/// With these a comment may begin behind code.
const COMMENT: [&str; 6] = ["//", "#", "--", ";", "%", "/*"];
/// One of these behind the marks of a comment makes it one of a manual, as in `//!`.
const MANUAL: [char; 6] = ['!', '\'', ':', '|', '<', '^'];
const BLANKS: [char; 2] = [' ', '\t'];
/// What may stand between a citation and its words, besides blanks: what closes code, bold words
/// or a link, and signs that nobody sees.
const BETWEEN: &str = "`)]*_>）】》\u{200b}\u{200e}\u{200f}\u{2060}\u{feff}";
/// What may stand between two numbers of lines.
const RANGE: &str = ".,;:/-–—~、～〜－\u{2010}\u{2011}\u{2012}\u{2015}−";
/// So far are marks looked for from the beginning of a line, and back from a citation in it; and so
/// long is what names no line.
const NEAR: usize = 200;
/// What goes on for longer was never closed. To look for its end to the end of a text takes too
/// long where many citations have one behind them.
const LONG: usize = 10_000;
/// Where a blank, a line end or one of these stands right behind a mark, no word begins there.
const CLOSING: &str = ",;:.!?)]}>|，。、；：！？）】》」”";

/// All citations in a text, in their order; also paths without `.evid/` and single words that
/// have the digits of an original, if anything has them.
pub fn find(text: &str) -> Vec<Found> {
    find_with(text, |_| None)
}

/// The same in a table, where each cell may hold a text.
pub fn find_in_table(table: &str) -> Vec<Found> {
    let mut cells = inner::cells(table).peekable();
    find_with(table, |at| holding(&mut cells, at))
}

/// The one of these texts in which a place lies. They are asked in their order.
fn holding(all: &mut Peekable<impl Iterator<Item = Inner>>, at: usize) -> Option<Inner> {
    while all.next_if(|one| one.place().end <= at).is_some() {}
    all.peek().filter(|one| one.place().contains(&at)).cloned()
}

/// The same, where `cell` says in which cell a place lies, if it does. What stands in one, or in a
/// string of JSON, is found there, as if that were all.
fn find_with(text: &str, mut cell: impl FnMut(usize) -> Option<Inner>) -> Vec<Found> {
    let (mut found, mut from, mut line) = (Vec::new(), 0, Line::new(text));
    let mut strings = inner::strings(text).peekable();
    let finder = memmem::Finder::new(STORE);
    // Where the next one stands: it is not looked for again for all digits before it.
    let mut ahead = finder.find(text.as_bytes());
    let mut next = |from: usize| {
        if ahead.is_some_and(|at| at < from) {
            let rest = text.get(from..).unwrap_or_default();
            ahead = finder.find(rest.as_bytes()).map(|at| from + at);
        }
        let path = ahead.map(|at| (at, true));
        let end = path.map_or(text.len(), |(at, _)| at);
        // Digits in the path of a store belong to that path.
        let is_apart = |at: &usize| {
            path.is_none() || !text.get(*at..end).unwrap_or_default().chars().all(is_path_sign)
        };
        digits(text, from, end).filter(is_apart).map(|at| (at, false)).or(path)
    };
    while let Some((at, is_path)) = next(from) {
        let (before, behind) = text.split_at(at);
        let end = behind.find(|c| !is_path_sign(c)).unwrap_or(behind.len());
        let (start, (kind, rest)) = if is_path {
            let (start, store) = store(before);
            let path = behind.get(STORE.len()..).unwrap_or_default();
            (start, one(Some(&store), path, end.saturating_sub(STORE.len())))
        } else {
            let start = before.rfind(|c| !is_path_sign(c)).map_or(0, |at| at + 1).max(from);
            let start = text.ceil_char_boundary(start);
            (start, one(None, text.get(start..).unwrap_or_default(), at + end - start))
        };
        let odd = odd(rest);
        let rest = rest.get(odd.len()..).unwrap_or_default();
        // One that is all of a string stands in marks as a path may anywhere.
        let inner = cell(at).or_else(|| holding(&mut strings, at));
        if let Some(inner) = inner.filter(|one| *one.place() != (start..text.len() - rest.len())) {
            line.go_on(text, inner.place().start);
            let own = find(&inner.read(text)).into_iter();
            found.extend(own.map(|one| Found { line: line.number + inner.below(one.line), ..one }));
            from = inner.place().end;
            continue;
        }
        line.go_on(text, at);
        let is_in_marks = before.get(..start).is_some_and(|head| head.ends_with('\''))
            && behind.get(end..).unwrap_or_default().starts_with('\'');
        let head = before.get(line.begins..start).unwrap_or_default();
        let words = || line.words(head, rest, if is_in_marks { "" } else { COLON });
        let odd = odd.to_owned();
        found.extend(kind.map(|kind| Found { line: line.number, kind, words: words(), odd }));
        from = at + end;
    }
    found
}

/// A place in a text, and what is known of the line in which it is.
struct Line {
    at: usize,
    number: usize,
    begins: usize,
    /// Whether it is one of a comment in which each begins with `*`, as an item of a list may.
    is_starred: bool,
    open: Marks,
}

impl Line {
    fn new(text: &str) -> Line {
        let is_starred = has_open_comment(text.split('\n').next().unwrap_or_default());
        Line { at: 0, number: 1, begins: 0, is_starred, open: Marks::default() }
    }

    fn go_on(&mut self, text: &str, to: usize) {
        let (passed, next) = (text.get(self.at..to), text.get(to..));
        let passed = passed.unwrap_or_default();
        self.open.pass(passed, next.unwrap_or_default());
        self.begins = passed.rfind('\n').map_or(self.begins, |end| self.at + end + 1);
        for begun in passed.split('\n').skip(1) {
            self.number += 1;
            let is_next = self.is_starred && begun.trim_start().starts_with('*');
            self.is_starred = is_next || has_open_comment(begun);
        }
        self.at = to;
    }

    /// The words behind a path in it. `head` is what it has before the path, and `rest` follows it;
    /// a `colon` may stand before the words.
    fn words(&self, head: &str, rest: &str, colon: &str) -> Words {
        // Quotation marks around the path open no words behind it.
        let around = AROUND.iter().find(|(open, _)| head.ends_with(*open));
        let closed = around.and_then(|(_, close)| {
            if head.ends_with(WITHIN) {
                rest.strip_prefix(WITHIN)
            } else {
                rest.strip_prefix(*close)
            }
        });
        let colon = if closed.is_some() { "" } else { colon };
        let head = head.trim_start_matches(BLANKS);
        let star = self.is_starred.then(|| head.trim_start_matches('/').trim_start_matches('*'));
        let lead = star.map(|_| "*").into_iter().chain(marks(star.unwrap_or(head)));
        // In a string a line begins behind `\n`, or behind the mark of the string.
        let near = tail(head);
        let string = near.rsplit("\\n").next().and_then(|line| line.rsplit('"').next());
        let string = string.filter(|line| line.len() < near.len()).unwrap_or_default();
        let lead: Vec<&str> = lead.chain(marks(string.trim_start_matches(BLANKS))).collect();
        words(closed.unwrap_or(rest), &lead, colon, self.open)
    }
}

/// How many quotation marks of a line open words or close them so far, with a backslash before them
/// and without.
#[derive(Debug, Clone, Copy, Default)]
struct Marks {
    within: usize,
    bare: usize,
}

impl Marks {
    /// Goes on over a text that `next` follows: only its last line counts.
    fn pass(&mut self, text: &str, next: &str) {
        let line = text.rsplit_once('\n').map(|(_, line)| line);
        *self = if line.is_some() { Marks::default() } else { *self };
        let line = line.unwrap_or(text);
        for (at, _) in line.match_indices('"') {
            let (before, behind) = line.split_at(at);
            if before.ends_with('\\') {
                self.within += 1;
                continue;
            }
            let behind = Some(behind.trim_start_matches('"')).filter(|behind| !behind.is_empty());
            let is_open = self.bare % 2 == 1;
            let is_one = is_open || !is_behind_words(before, behind.unwrap_or(next));
            self.bare += usize::from(is_one);
        }
    }
}

/// Whether a mark between these two cannot open words: that of inches, as in `12" pipe`, and one
/// that closes what was opened in a line above. In `"key":"> value"` it opens the value.
fn is_behind_words(before: &str, behind: &str) -> bool {
    let last = before.chars().next_back().filter(|_| !before.ends_with("\":"));
    last.is_some_and(|last| {
        last.is_numeric() || (last.is_alphabetic() || CLOSING.contains(last)) && is_end_of(behind)
    })
}

/// Whether no words begin there. Some begin with the dots for what was left out, and some with
/// one, as `.env` and `.5`.
fn is_end_of(text: &str) -> bool {
    let is_end = |c: char| c.is_whitespace() || c == '"' || CLOSING.contains(c);
    let behind = text.trim_start_matches('.');
    behind.chars().next().is_none_or(is_end) && !text.starts_with(DOTS)
}

/// The end of a text, as far as it is near.
fn tail(text: &str) -> &str {
    text.get(text.ceil_char_boundary(text.len().saturating_sub(NEAR))..).unwrap_or_default()
}

/// What stands before `.evid/` of its path, and where that begins: a run of signs that a path
/// has; or any signs, if the path stands in `'...'`, as one with a blank in it is written.
fn store(before: &str) -> (usize, String) {
    let near = before.char_indices().rev().take(PATH).last().map_or(0, |(at, _)| at);
    let line = before.get(near..).and_then(|near| near.rsplit('\n').next()).unwrap_or_default();
    let head = |at: usize| line.get(..at).unwrap_or_default();
    let opens = |(at, _): &(usize, &str)| !head(*at).ends_with("'\\'");
    let marks = ["'/", "'~/"].iter().flat_map(|mark| line.match_indices(mark)).filter(opens);
    let quoted = marks.map(|(at, _)| at + 1).max();
    let quoted = quoted.and_then(|at| Some((at, line.get(at..)?.replace(MARK, "\0"))));
    // The mark in `it's` closes nothing.
    let goes_on = |rest: &str| rest.starts_with(char::is_alphanumeric);
    let quoted = quoted.filter(|(_, path)| path.split('\'').skip(1).all(goes_on));
    let quoted = quoted.map(|(at, path)| (at, path.replace('\0', "'")));
    let (at, store) = quoted.unwrap_or_else(|| {
        let run = line.rsplit(|c| !is_path_sign(c)).next().unwrap_or_default();
        // In a diff the sign of an added or a removed line stands right before the path.
        let own = run.strip_prefix(['+', '-']).filter(|_| run == line);
        let is_path = |own: &&str| ["/", "~/", "./", "../"].iter().any(|to| own.starts_with(to));
        let run = own.filter(is_path).unwrap_or(run);
        (line.len() - run.len(), run.to_owned())
    });
    let is_store = store.ends_with('/');
    let start = if is_store { before.len() - line.len() + at } else { before.len() };
    (start, if is_store { store } else { String::new() })
}

/// The next digits as those in `6aaa0d79836759d5`, which no other letter touches.
fn digits(text: &str, from: usize, end: usize) -> Option<usize> {
    let mut at = from;
    while at + DIGITS <= end {
        let rest = text.as_bytes().get(at..end)?;
        let run = rest.iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        if run == DIGITS && text.get(at..at + DIGITS).is_some_and(is_digits) {
            return Some(at);
        }
        at += run.max(1);
    }
    None
}

/// A word of a command line as it would stand in a text: a whole path may have blanks in it.
pub fn standing(word: &str) -> String {
    let is_whole = word.starts_with('/') || word.starts_with("~/");
    match word.split_once(STORE).filter(|_| is_whole) {
        Some((store, rest)) => format!("'{}{STORE}{rest}", store.replace('\'', MARK)),
        None => word.to_owned(),
    }
}

/// A path in the marks that one with a blank in it needs.
pub fn quoted_path(path: &str) -> String {
    format!("'{}'", path.replace('\'', MARK))
}

/// Reads one citation that stands alone, with or without words behind it. A line of it that no
/// thing can have is the error.
pub fn read(text: &str) -> Result<Option<Cite>, String> {
    let text = standing(text.trim());
    let all = find(&text);
    let [Found { kind: Kind::Cite(cite), odd, .. }] = all.as_slice() else { return Ok(None) };
    // In a text `#1, 3` may be a line and then a number; here nothing else can be meant by it.
    let tight = find(&text.split_whitespace().collect::<String>());
    let odd = tight.first().map_or(odd, |one| &one.odd);
    let behind = behind(&text, cite);
    let more = line_numbers(behind).1.trim_start();
    match cite.lines {
        _ if !odd.is_empty() => Err(odd.clone()),
        Some((from, to)) if from == 0 || to < from => Err(format!("#{from}-{to}")),
        Some(_) if !more.is_empty() && !more.starts_with(OPENING) => Err(behind.to_owned()),
        _ => Ok(Some(cite.clone())),
    }
}

/// Whether more than a line and words stands behind a citation: then all of it may be a name that
/// only begins as one does.
pub fn goes_on(text: &str, cite: &Cite) -> bool {
    let behind = behind(text, cite);
    !behind.is_empty() && !behind.starts_with('#') && !behind.starts_with(OPENING)
}

/// What stands behind the path of a citation that is all of a text.
fn behind<'t>(text: &'t str, cite: &Cite) -> &'t str {
    let behind = text.rsplit_once(&cite.file.to_string()).map_or("", |(_, behind)| behind);
    behind.trim_start_matches('\'').trim()
}

/// What may stand in the path of a citation. A name that evid gives has nothing else in it.
pub fn is_path_sign(c: char) -> bool {
    c.is_alphanumeric()
        || is_combining_mark(c)
        || matches!(c, '.' | '_' | '+' | '@' | '-' | '/' | '~')
}

/// The citation at the beginning of a text, in the signs of a path up to `end`, and what
/// follows it. `store` is what stands before its `.evid/`, if there is one.
fn one<'t>(store: Option<&str>, text: &'t str, end: usize) -> (Option<Kind>, &'t str) {
    let (path, after) = text.split_at_checked(end).unwrap_or((text, ""));
    let (place, file) = path.rsplit_once('/').unwrap_or(("", path));
    let Some((name, left)) = file_name(file) else {
        let is_some = !path.trim_end_matches(['.', '/']).is_empty();
        let said = path.trim_end_matches('.');
        let path = store.filter(|_| is_some).map(|store| format!("{store}{STORE}{said}"));
        return (path.map(Kind::Other), after);
    };
    // Letters right behind the name are the text going on, as Chinese does without a blank.
    let after = text.get(end - left.len()..).unwrap_or_default();
    // The view of an original has one more ending, and lines of its own.
    let is_view = place.starts_with('.');
    let after = after.strip_prefix(VIEW).filter(|_| is_view).unwrap_or(after);
    let after = after.strip_prefix('\'').unwrap_or(after);
    let (lines, after) = if is_view { (None, after) } else { line_numbers(after) };
    let store = store.map(|store| format!("{store}{}", STORE.trim_end_matches('/')));
    let store = store.unwrap_or_default();
    (Some(Kind::Cite(Cite { store, place: place.to_owned(), file: name, lines })), after)
}

/// Whether the last name in a path has some digits like those of an original: too few or too many,
/// or some between which something else came. A day has no letter among them; and of notes they
/// are the name of a computer.
pub fn has_cut_digits(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let mut runs = name.split(|c: char| !c.is_ascii_hexdigit()).filter(|run| run.len() >= CUT);
    let is_mixed = |run: &str| run.contains(char::is_numeric) && run.contains(char::is_alphabetic);
    !is_notes(name) && runs.any(is_mixed)
}

/// Whether the last name in a path ends as that of a file does.
pub fn has_ending(path: &str) -> bool {
    let ending = path.rsplit('/').next().and_then(|name| Some(name.rsplit_once('.')?.1));
    ending.is_some_and(|ending| {
        is_ext(ending) && ending.starts_with(|c: char| c.is_ascii_alphabetic())
    })
}

/// Whether a path in a store is that of a file of evid's own: notes, or what lies in a folder that
/// begins with a dot.
pub fn is_own(path: &str) -> bool {
    let below = path.split_once(STORE).map_or(path, |(_, below)| below);
    is_notes(below.rsplit('/').next().unwrap_or_default())
        || below.starts_with('.')
        || below.contains("/.")
}

/// The longest name of an original at the beginning of a text, and what follows it.
fn file_name(text: &str) -> Option<(FileName, &str)> {
    let starts = std::iter::once(0).chain(text.match_indices('.').map(|(at, _)| at + 1));
    let mut starts = starts.filter(|at| {
        let next = text.get(*at + DIGITS..).and_then(|rest| rest.chars().next());
        text.get(*at..*at + DIGITS).is_some_and(is_digits)
            && next.is_none_or(|c| !c.is_ascii_alphanumeric())
    });
    let (stem, rest) = text.split_at_checked(starts.next_back()?)?;
    let (digits, mut rest) = rest.split_at_checked(DIGITS)?;
    let mut ext = "";
    if let Some(behind) = rest.strip_prefix('.') {
        let end = behind.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(behind.len());
        let (word, more) = behind.split_at(end);
        (ext, rest) = if is_ext(word) { (word, more) } else { (ext, rest) };
    }
    let own = |text: &str| text.to_owned();
    let stem = own(stem.trim_end_matches('.'));
    Some((FileName { stem, digits: own(digits), ext: own(ext) }, rest))
}

/// `#88` or `#120-134`, and nothing that would name more, as `#88,90` and `#88–90` do.
fn line_numbers(text: &str) -> (Option<(usize, usize)>, &str) {
    let number = |text: &str| -> Option<(usize, usize)> {
        let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
        Some((text.get(..end)?.parse().ok()?, end))
    };
    let Some(behind) = text.strip_prefix('#') else { return (None, text) };
    let Some((from, end)) = number(behind) else { return (None, text) };
    let rest = behind.get(end..).unwrap_or_default();
    let (to, rest) = match rest.strip_prefix('-').and_then(|more| Some((number(more)?, more))) {
        Some(((to, end), more)) => (to, more.get(end..).unwrap_or_default()),
        None => (from, rest),
    };
    let more = rest.trim_start_matches(|c| RANGE.contains(c));
    // Behind such a mark a number goes on with what is meant, and a word with the sentence.
    let is_number = more.trim_start_matches('L').starts_with(|c: char| c.is_ascii_digit());
    let is_more = rest.starts_with(|c: char| c == '-' || c.is_ascii_alphanumeric()) || is_number;
    if is_more { (None, text) } else { (Some((from, to)), rest) }
}

/// What begins with `#` right behind a path, where `line_numbers` found no line.
fn odd(rest: &str) -> &str {
    let is_end = |c: char| c.is_whitespace() || "\"“”「」'`<>()[]{}|\\，。；：）】》".contains(c);
    let is_in = |c: char| ".,:;!?、".contains(c);
    let goes_on = |behind: &str| behind.starts_with(|c: char| c.is_ascii_alphanumeric());
    let is_end = |(at, c): &(usize, char)| {
        is_end(*c) || is_in(*c) && !rest.get(at + c.len_utf8()..).is_some_and(goes_on)
    };
    let near = rest.get(..rest.floor_char_boundary(NEAR)).unwrap_or_default();
    let end = near.char_indices().find(is_end).map_or(near.len(), |(at, _)| at);
    near.get(..end).filter(|odd| odd.starts_with(['#', '＃'])).unwrap_or_default()
}

/// What stands before every line of a block quote, a comment or a diff, as it begins the line of a
/// citation: mark by mark, each with the blank behind it. What begins only the first line, of an
/// item or of bold words, is not among them: `- ` is such a one, and `-` alone is of a diff.
fn marks(head: &str) -> Vec<&str> {
    let begin = head.get(..head.floor_char_boundary(NEAR)).unwrap_or_default();
    let (mut marks, mut rest) = (Vec::new(), begin);
    while let Some(sign) = rest.chars().next().filter(|sign| LEAD.contains(sign)) {
        let run = if sign == '>' { 1 } else { rest.len() - rest.trim_start_matches(sign).len() };
        let more = rest.get(run..).and_then(|behind| behind.strip_prefix(MANUAL));
        let run = run + usize::from(more.is_some_and(|more| more.starts_with(BLANKS)));
        let behind = rest.get(run..).unwrap_or_default();
        let bare = behind.trim_start_matches(BLANKS);
        let is_apart = bare.len() < behind.len();
        let is_mark = match sign {
            '*' => false,
            '/' => run > 1,
            '-' | '+' => run > 1 || !is_apart,
            _ => true,
        };
        let blank = usize::from(is_apart && !matches!(sign, '>' | '/'));
        marks.extend(rest.get(..run + blank).filter(|_| is_mark));
        rest = bare;
    }
    // A comment that begins behind code goes on below it with the same marks.
    let rest = head.get(begin.len() - rest.len()..).unwrap_or_default();
    for word in tail(rest).split_inclusive(BLANKS) {
        let word = word.get(comment(word).unwrap_or_default()..).unwrap_or_default();
        let is_comment = COMMENT.iter().any(|mark| word.starts_with(mark));
        if is_comment && !word.contains(char::is_alphanumeric) {
            marks.extend(if word.starts_with("/*") { vec!["*"] } else { self::marks(word) });
        }
    }
    marks
}

/// Where a comment begins in a word, also right behind code: in `{/*` and `f();//`, and not in the
/// path `src/*`.
fn comment(word: &str) -> Option<usize> {
    let begins = |at: &usize| !word.get(..*at).unwrap_or_default().ends_with(is_glob);
    ["/*", "//"].iter().filter_map(|mark| word.find(mark)).filter(begins).min()
}

/// Whether a comment goes on behind a line that begins with `/*` in it.
fn has_open_comment(line: &str) -> bool {
    let last = line.rfind("/*").and_then(|at| line.split_at_checked(at));
    last.is_some_and(|(code, own)| !code.ends_with(is_glob) && !own.contains("*/"))
}

/// A sign of a path, or of a pattern for many, as `**/*`.
fn is_glob(sign: char) -> bool {
    is_path_sign(sign) || sign == '*'
}

/// A text less what stands before all lines where it begins. A mark that has a blank behind it
/// has one on each line: `#5` and `-5` are words.
fn own<'t>(text: &'t str, lead: &[&str]) -> &'t str {
    lead.iter().fold(text, |text, mark| {
        let sign = mark.trim_end_matches(BLANKS);
        let is_apart = |own: &&str| sign == *mark || !own.starts_with(|c: char| !c.is_whitespace());
        let own = text.trim_start_matches(BLANKS).strip_prefix(sign);
        own.filter(is_apart).unwrap_or(text)
    })
}

/// What stands below the line end with which a text begins, if it does, less what stands before
/// all lines there. In a string of JSON that is `\n`, and a bare mark behind it ends the string.
/// Nothing, if it is the next item of a list: that is not said of the one before it.
fn below<'t>(text: &'t str, lead: &[&str]) -> &'t str {
    let in_string = text.strip_prefix("\\n").filter(|line| !line.trim_start().starts_with('"'));
    let line = text.strip_prefix('\n').or(in_string).map(|line| own(line, lead));
    let item = line.and_then(|line| line.trim_start_matches(BLANKS).strip_prefix('*'));
    if item.is_some_and(|rest| rest.starts_with(BLANKS)) { "" } else { line.unwrap_or(text) }
}

/// Whether the mark with which a text begins, `gap` behind a citation, closes what was opened before
/// it and opens no words. One that touches the citation does, if none begin behind it. And so does
/// one behind a colon, if one is `open` in the line: in code any sign may follow it, as in
/// `"see PATH: "+more`, but no letter.
fn is_closing(text: &str, gap: &str, open: Marks) -> bool {
    let (behind, open) = match text.strip_prefix(WITHIN) {
        Some(behind) => (behind, open.within),
        None if text.starts_with('"') => (text.trim_start_matches('"'), open.bare),
        None => return false,
    };
    let is_touching = !gap.ends_with(char::is_whitespace);
    let is_open = open % 2 == 1 && gap.contains(|c| COLON.contains(c));
    let is_word = behind.starts_with(char::is_alphanumeric) || behind.starts_with(DOTS);
    is_open && !is_word || is_touching && (is_end_of(behind) || behind.starts_with("\\n"))
}

/// The words in quotation marks that begin right behind a citation, with only blanks, one
/// line end, a colon if it may stand there, and the signs between that close code or a link.
/// More in the same marks may follow, behind a blank or some of `PARTS`, but a path in such marks
/// is the next citation. `lead`, the marks before each line there, is none of the words; `open`
/// are the quotation marks before the citation.
fn words(text: &str, lead: &[&str], colon: &str, open: Marks) -> Words {
    let between = |c: char| is_blank(c) || BETWEEN.contains(c) || colon.contains(c);
    let begin = text.trim_start_matches(between);
    let gap = text.get(..text.len() - begin.len()).unwrap_or_default();
    if is_closing(begin, gap, open) {
        return Words::None;
    }
    let mut begin = below(begin, lead).trim_start_matches(between);
    let (mark, mut all) = (begin.chars().next(), Vec::new());
    let is_next = |quote: &str| {
        let bare = quote.trim_start_matches(['\\', '"', '“', '「']);
        let path = bare.split(|c| !is_path_sign(c)).next().and_then(|run| run.split_once(STORE));
        let names = path.map(|(_, path)| one(None, path, path.len()).0);
        matches!(names, Some(Some(Kind::Cite(_))))
    };
    while begin.chars().next() == mark && !is_next(begin) {
        match one_quote(begin, lead) {
            Ok((_, rest)) if is_unclear(begin, rest) => return Words::Open,
            Ok((words, rest)) => {
                all.extend((!words.trim().is_empty()).then_some(words));
                begin = more(rest, lead);
            }
            Err(Words::Open) => return Words::Open,
            Err(Words::None | Words::Some(_)) => break,
        }
    }
    if all.is_empty() { Words::None } else { Words::Some(all) }
}

/// Whether nobody can tell where a quote ends. Marks that look the same either way part it from what
/// follows; where a letter touches the one that seems to close it, and there are more before the next
/// citation, it may be one in the words, as in `"all "gold"cards"`.
fn is_unclear(quote: &str, rest: &str) -> bool {
    let mark = [WITHIN, "\""].into_iter().find(|mark| quote.starts_with(mark));
    let is_touching = |c: char| c.is_alphanumeric() || "$#@%￥¥€£《".contains(c);
    let Some(mark) = mark.filter(|_| rest.starts_with(is_touching)) else { return false };
    let near = rest.get(..rest.floor_char_boundary(LONG)).unwrap_or_default();
    let lines = near.split_inclusive('\n').take_while(|line| !line.trim().is_empty());
    let mut long = lines.map(str::len).sum::<usize>();
    // A string ends at a mark without a backslash.
    let bare = near.match_indices('"').find(|(at, _)| !near.get(..*at).is_some_and(ends_escaped));
    long = long.min(bare.filter(|_| mark == WITHIN).map_or(long, |(at, _)| at));
    long = long.min(near.find(STORE).unwrap_or(long));
    long = long.min(digits(near, 0, long).unwrap_or(long));
    near.get(..long).is_some_and(|near| near.contains(mark))
}

fn ends_escaped(text: &str) -> bool {
    text.ends_with('\\')
}

/// Where the next quote may begin behind one; nowhere, if something else follows.
fn more<'t>(rest: &'t str, lead: &[&str]) -> &'t str {
    let bare = rest.trim_start_matches(is_blank);
    let parts = |text: &'t str| text.trim_start_matches(|c| is_blank(c) || PARTS.contains(c));
    let mut behind = parts(bare);
    while let Some(next) = behind.strip_prefix(DOTS) {
        behind = parts(next);
    }
    if behind.len() < bare.len() {
        return below(behind, lead).trim_start_matches(is_blank);
    }
    // Two of these marks that touch cannot be taken for the end of what stands around them, nor can
    // one that a word touches behind it.
    let begun = bare.strip_prefix(WITHIN).or(bare.strip_prefix('"'));
    let is_begun = begun.is_some_and(|words| words.starts_with(char::is_alphanumeric));
    let is_apart = bare.len() < rest.len() || bare.starts_with(['“', '「']) || is_begun;
    if is_apart { bare } else { "" }
}

/// A blank of any width, but no line end.
fn is_blank(sign: char) -> bool {
    sign != '\n' && sign.is_whitespace()
}

/// One quote at the beginning of a text, and what follows it; or that there is none, or that it
/// never closes. In it `\"` is such a mark, and others in pairs are a part of it. Between two
/// `\"` each sign stands as JSON writes it.
fn one_quote<'t>(text: &'t str, lead: &[&str]) -> Result<(String, &'t str), Words> {
    if let Some(rest) = text.strip_prefix(WITHIN) {
        return within(rest, lead);
    }
    let first = text.chars().next();
    let marks = QUOTES.into_iter().find(|(open, _)| Some(*open) == first);
    let marks = marks.ok_or(Words::None)?;
    let rest = text.get(marks.0.len_utf8()..).unwrap_or_default();
    if marks.0 != marks.1 {
        return up_to(rest, marks, lead, &|_, _| true);
    }
    match up_to(rest, marks, lead, &opens) {
        // Some have no other, as in `12" pipe`: then the first one ends the words.
        Err(Words::Open) => up_to(rest, marks, lead, &|_, _| false),
        // A table of cells writes each mark twice.
        Ok((words, more)) if rest.starts_with(marks.0) => {
            let own = words.strip_prefix(marks.0).and_then(|own| own.strip_suffix(marks.1));
            let own = own.filter(|own| !own.contains(marks.0)).map(str::to_owned);
            Ok((own.unwrap_or(words), more))
        }
        quote => quote,
    }
}

/// Whether a mark opens something, and does not close it, if it looks the same either way: by
/// what stands before it and behind.
fn opens(before: &str, behind: &str) -> bool {
    let is_begin = |c: char| c.is_whitespace() || "([{<=/:-–—".contains(c);
    before.chars().next_back().is_none_or(is_begin) && !is_end_of(behind)
}

/// The words from behind the mark that opens them up to the one that closes them, and what
/// follows. Another one in them that `opens` something has its own end.
fn up_to<'t>(
    mut rest: &'t str,
    (open, close): (char, char),
    lead: &[&str],
    opens: &dyn Fn(&str, &str) -> bool,
) -> Result<(String, &'t str), Words> {
    let (mut words, mut inner) = (String::new(), 0_usize);
    while let Some(sign) = rest.chars().next().filter(|_| words.len() < LONG) {
        rest = rest.get(sign.len_utf8()..).unwrap_or_default();
        let is_empty = |words: &str| words.rsplit('\n').next().is_some_and(|w| w.trim().is_empty());
        match sign {
            '\\' if rest.starts_with('"') => {
                words.push('"');
                rest = rest.get(1..).unwrap_or_default();
            }
            // In a string a line ends so, and the next one begins with the marks of all.
            '\\' if rest.starts_with('n') => {
                words.push_str("\\n");
                rest = own(rest.get(1..).unwrap_or_default(), lead);
            }
            // An empty line ends the paragraph, and with it the hope that they close.
            '\n' if words.contains('\n') && is_empty(&words) => return Err(Words::Open),
            '\n' => {
                words.push(sign);
                rest = own(rest, lead);
            }
            _ if sign == open && opens(&words, rest) => {
                inner += 1;
                words.push(sign);
            }
            _ if sign == close && inner > 0 => {
                inner -= 1;
                words.push(sign);
            }
            _ if sign == close => return Ok((words, rest)),
            _ => words.push(sign),
        }
    }
    Err(Words::Open)
}

/// The words up to the next `\"`, in a text that stands in quotation marks itself: there they are
/// written as JSON writes them, and a mark in them is `\\\"`.
fn within<'t>(text: &'t str, lead: &[&str]) -> Result<(String, &'t str), Words> {
    let is_end = |(at, _): &(usize, &str)| !text.get(..*at).unwrap_or_default().ends_with("\\\\");
    let end = text.match_indices(WITHIN).find(is_end).map(|(at, _)| at);
    let (own, rest) = end.and_then(|end| text.split_at_checked(end)).ok_or(Words::Open)?;
    let lines: Vec<&str> = own.split('\n').map(str::trim).collect();
    if own.replace(WITHIN, "").contains('"') || lines.contains(&"") {
        return Err(if own.trim().is_empty() { Words::None } else { Words::Open });
    }
    let plain = lines.join(" ");
    let plain = serde_json::from_str(&format!("\"{plain}\"")).unwrap_or(plain);
    let mut lines = plain.split('\n');
    let first = lines.next().unwrap_or_default();
    let lines = lines.map(|line| format!("\n{}", self::own(line, lead)));
    let plain = first.to_owned() + &lines.collect::<String>();
    Ok((plain.replace(WITHIN, "\""), rest.strip_prefix(WITHIN).unwrap_or(rest)))
}

/// Words as they are written behind a citation: on one line, for an empty one would end them.
/// A backslash at their end would take the mark that closes them, so a blank stands between,
/// which counts for nothing.
pub fn quoted(words: &str) -> String {
    let words = if words.contains(['\n', '\r']) { squeezed(words) } else { words.to_owned() };
    let apart = if words.ends_with('\\') { " " } else { "" };
    format!("\"{}{apart}\"", words.replace('"', "\\\""))
}
