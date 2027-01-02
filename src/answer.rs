//! What a command answers: one verdict, sentences, things, and what could not be looked at.
//! The same for a person and for a program; `print` writes it either way.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::{self, Read, Write};
use std::iter::empty;

use serde_json::{Map, Value, json};

use crate::Exit;
use crate::day::Moment;

/// One thing in an answer: its lines for a person, and its keys for a program.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub text: String,
    pub keys: Map<String, Value>,
}

impl Row {
    pub fn new(text: impl Into<String>, keys: Value) -> Row {
        let keys = if let Value::Object(keys) = keys { keys } else { Map::new() };
        Row { text: text.into(), keys }
    }

    /// What only a program gets a row for: a person reads of it in a sentence.
    pub fn unsaid(keys: Value) -> Row {
        Row::new("", keys)
    }
}

/// What could not be looked at, or not be stored, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub what: String,
    pub why: String,
}

impl Missed {
    pub fn new(what: impl ToString, why: impl ToString) -> Missed {
        Missed { what: what.to_string(), why: why.to_string() }
    }
}

pub struct Answer {
    pub exit: Exit,
    /// The sentence that is the whole answer; none, if the things are.
    pub first: Option<String>,
    /// Whether that sentence begins with the word of the verdict.
    pub is_verdict: bool,
    /// Each is made when it is written: a common word stands in millions of lines.
    pub rows: Box<dyn Iterator<Item = Row>>,
    /// What else is worth knowing.
    pub aside: Vec<String>,
    pub missed: Vec<Missed>,
    /// Of a check: how many things have a doubt, a mistake among them.
    pub doubtful: Option<usize>,
    pub store: String,
    /// The bytes that were asked for: they go out before all words.
    pub body: Option<Box<dyn Read>>,
    /// The date of the file that has these bytes and nothing else.
    pub dated: Option<Moment>,
}

impl Answer {
    pub fn new(exit: Exit, first: Option<String>) -> Answer {
        let (rows, aside, missed) = (Box::new(empty()), Vec::new(), Vec::new());
        let (store, doubtful, body, dated) = (String::new(), None, None, None);
        Answer { exit, first, is_verdict: false, rows, aside, missed, doubtful, store, body, dated }
    }

    pub fn yes(first: impl Into<String>) -> Answer {
        Answer::new(Exit::Yes, Some(first.into()))
    }

    /// An answer that has only this to say, beside what was asked for.
    pub fn only(exit: Exit, line: impl Into<String>) -> Answer {
        Answer { aside: vec![line.into()], ..Answer::new(exit, None) }
    }

    /// Nothing was done, because the line was not understood; `line` says what works.
    pub fn refused(line: impl Display) -> Answer {
        let who = format!("by evid {} (what you read may be for another one)", crate::build());
        Answer::only(Exit::NotUnderstood, format!("not understood {who}: {line}"))
    }

    /// It could not be looked at, or not be stored.
    pub fn unseen(line: impl Into<String>) -> Answer {
        Answer::only(Exit::CouldNot, line)
    }

    /// Adds what was missed. It spoils an answer that it could have changed: a yes to one
    /// question, a no to another.
    pub fn missing(mut self, missed: Vec<Missed>, spoils: Exit) -> Answer {
        if !missed.is_empty() && self.exit == spoils {
            self.exit = Exit::CouldNot;
        }
        self.missed.extend(missed);
        self
    }

    /// Adds things behind those that it has.
    pub fn with<Rows: IntoIterator<Item = Row, IntoIter: 'static>>(self, rows: Rows) -> Answer {
        Answer { rows: Box::new(self.rows.chain(rows)), ..self }
    }

    /// Of a command that answers yes or no: its first sentence says which, whatever it is.
    pub fn as_verdict(mut self) -> Answer {
        if self.first.is_none() && !self.aside.is_empty() && self.exit != Exit::NotUnderstood {
            self.first = Some(self.aside.remove(0));
        }
        Answer { is_verdict: true, ..self }
    }

    /// Standard output and standard error, for a person.
    pub fn text(&mut self) -> (String, String) {
        let word = if self.is_verdict { format!("{}: ", self.exit.word()) } else { String::new() };
        let first = self.first.iter().map(|first| format!("{word}{first}\n"));
        let rows = self.rows.by_ref().filter(|row| !row.text.is_empty());
        let out = first.chain(rows.map(|row| format!("{}\n", row.text))).collect();
        let missed = self.missed.iter().map(|missed| (missed.why.clone(), missed.what.clone()));
        let missed = once(missed).into_iter().map(|line| format!("missed: {line}\n"));
        (out, self.aside.iter().map(|line| format!("{line}\n")).chain(missed).collect())
    }

    /// Writes the same for a program.
    pub fn json(self, out: &mut dyn Write) -> io::Result<()> {
        let missed = self.missed.iter().map(|one| json!({"what": one.what, "why": one.why}));
        let mut whole = json!({
            "answer": self.exit.word(),
            "exit": self.exit as u8,
            "evid": crate::build(),
            "store": self.store,
            "say": self.first.iter().chain(&self.aside).collect::<Vec<_>>(),
            "missed": missed.collect::<Vec<_>>(),
        });
        if let (Some(doubtful), Value::Object(keys)) = (self.doubtful, &mut whole) {
            keys.insert("doubtful".to_owned(), doubtful.into());
        }
        let whole = whole.to_string();
        write!(out, "{},\"things\":[", whole.strip_suffix('}').unwrap_or(&whole))?;
        for (number, row) in self.rows.enumerate() {
            write!(out, "{}{}", if number > 0 { "," } else { "" }, Value::Object(row.keys))?;
        }
        out.write_all(b"]}\n")
    }
}

/// A number of things, in words: `1 file`, `2 files`.
pub fn many(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// What holds of several things is said once, and they stand below it, each on its line.
pub fn once(all: impl IntoIterator<Item = (String, String)>) -> Vec<String> {
    let (mut order, mut things) = (Vec::new(), BTreeMap::<String, Vec<String>>::new());
    for (said, thing) in all {
        let of_it = things.entry(said.clone()).or_default();
        if of_it.is_empty() {
            order.push(said);
        }
        of_it.push(thing);
    }
    let line = |said: &String| match things.get(said).map_or(&[][..], Vec::as_slice) {
        [one] => format!("{one}: {said}"),
        of_it => format!("{said}\n    {}", of_it.join("\n    ")),
    };
    order.iter().map(line).collect()
}
