//! Texts that stand in another text and are read by themselves: each string in JSON, and each cell
//! of a table that stands in quotation marks. Nothing is guessed: what is no whole object and no
//! whole list holds no such string, and a mark that no cell ends with begins none.

use std::iter;
use std::ops::Range;

use memchr::{memchr, memchr2};
use serde_json::value::RawValue;

use crate::text::{WRAP, json};

/// What begins as an object or a list may turn out to be none at its end, and what stands in it is
/// then tried by itself. So many times the length of a text is read for nothing at most.
const TRIES: usize = 64;
/// What parts the cells of a table.
const PARTING: [char; 3] = [',', ';', '\t'];

/// One text in another, where it stands there without its marks.
#[derive(Debug, Clone)]
pub enum Inner {
    String(Range<usize>),
    Cell(Range<usize>),
}

impl Inner {
    pub fn place(&self) -> &Range<usize> {
        match self {
            Inner::String(place) | Inner::Cell(place) => place,
        }
    }

    /// What it says: a string writes a mark or a line end with a backslash, and a cell writes each
    /// mark twice.
    pub fn read(&self, text: &str) -> String {
        let raw = text.get(self.place().clone()).unwrap_or_default();
        match self {
            Inner::String(_) => json::unescaped(raw).replace(WRAP, "\n"),
            Inner::Cell(_) => raw.replace("\"\"", "\""),
        }
    }

    /// How many lines below its beginning the line stands that has this number in it. A string is
    /// written in one line.
    pub fn below(&self, line: usize) -> usize {
        match self {
            Inner::String(_) => 0,
            Inner::Cell(_) => line - 1,
        }
    }
}

/// The strings in all objects and lists of JSON that stand in a text.
pub fn strings(text: &str) -> impl Iterator<Item = Inner> {
    // From where on it is looked at, where the value ends in which that is, and how much was read
    // for nothing.
    let (mut from, mut end, mut lost) = (0, 0, 0);
    iter::from_fn(move || {
        loop {
            let rest = text.as_bytes().get(from..)?;
            if from < end {
                let Some(begin) = memchr(b'"', rest).map(|at| from + at + 1).filter(|at| *at < end)
                else {
                    from = end;
                    continue;
                };
                let close = begin + string(text.as_bytes().get(begin..)?)?;
                from = close + 1;
                return Some(Inner::String(begin..close));
            }
            let begin = from + memchr2(b'{', b'[', rest).filter(|_| lost <= text.len() * TRIES)?;
            from = begin + 1;
            match value(text.get(begin..)?) {
                Ok(long) => end = begin + long,
                Err(long) => lost += long,
            }
        }
    })
}

/// How long the value is with which a text begins; or how much of it was read before it was none.
fn value(text: &str) -> Result<usize, usize> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<&RawValue>();
    match values.next() {
        Some(Ok(value)) => Ok(value.get().len()),
        Some(Err(why)) => {
            let lines = text.split_inclusive('\n').take(why.line().saturating_sub(1));
            Err(lines.map(str::len).sum::<usize>() + why.column())
        }
        None => Err(0),
    }
}

/// Where a string ends. What stands behind a backslash ends none.
fn string(text: &[u8]) -> Option<usize> {
    let mut from = 0;
    loop {
        let at = from + memchr2(b'"', b'\\', text.get(from..)?)?;
        if text.get(at) == Some(&b'"') {
            return Some(at);
        }
        from = at + 2;
    }
}

/// The cells of a table that stand in marks.
pub fn cells(table: &str) -> impl Iterator<Item = Inner> {
    let mut from = 0;
    iter::from_fn(move || {
        loop {
            let begin = from + memchr(b'"', table.as_bytes().get(from..)?)? + 1;
            let before = table.get(..begin - 1)?.trim_end_matches(' ');
            let is_begin = before.is_empty() || before.ends_with('\n') || before.ends_with(PARTING);
            let end = cell(table.get(begin..)?).filter(|_| is_begin).map(|end| begin + end);
            from = end.map_or(begin, |end| end + 1);
            if let Some(end) = end {
                return Some(Inner::Cell(begin..end));
            }
        }
    })
}

/// Where a cell ends: at the first mark that is not written twice, if the next cell begins there.
fn cell(text: &str) -> Option<usize> {
    let mut from = 0;
    loop {
        let at = from + memchr(b'"', text.as_bytes().get(from..)?)?;
        let behind = text.get(at + 1..)?;
        if !behind.starts_with('"') {
            let behind = behind.trim_start_matches(' ');
            let is_end = behind.is_empty() || behind.starts_with(['\r', '\n']);
            return (is_end || behind.starts_with(PARTING)).then_some(at);
        }
        from = at + 2;
    }
}
