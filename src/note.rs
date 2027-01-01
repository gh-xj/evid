//! One line of a notes file: how it is written, and how it is read.

use std::collections::BTreeMap;

use serde_json::value::RawValue;
use serde_json::{Map, Value};

use crate::bytes::Hash;
use crate::day::Moment;

/// Where in a line its id stands, and where the part begins from which the id is worked out.
const ID: std::ops::Range<usize> = 7..23;
const REST: std::ops::RangeFrom<usize> = 25..;

/// The keys that this evid knows. Another one is named by a check.
pub const KEYS: [&str; 20] = [
    "id", "kind", "at", "evid", "by", "file", "sha256", "size", "name", "path", "dated", "ran",
    "exit", "errors", "with", "from", "when", "quote", "line", "why",
];

/// The `exit` of what evid itself could not finish.
pub const CUT: i64 = -1;

/// The kinds of line that there are. Another one is of a newer evid: it is named, and passed over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Came,
    Wrong,
    Unknown,
}

/// A line that fits its id. A store may have a hundred thousand of them: so one is held as its
/// text alone, with the places where the values of its keys stand in that.
#[derive(Debug, Clone)]
pub struct Line {
    pub kind: Kind,
    pub at: Moment,
    /// The line; and behind it each text with an escape in it, as it is meant.
    text: Box<str>,
    /// How long the line is.
    end: usize,
    /// For each of `KEYS`, from where to where its text stands. One that was not given begins at
    /// 0, and what is no text ends there.
    values: [(u32, u32); KEYS.len()],
    size: u64,
    /// How the command ended, if one ran; 0 is well.
    exit: i64,
    /// It has a key that this evid does not know.
    is_strange: bool,
}

impl Line {
    /// A new line with these keys, in their order. What is empty was not given, and is left out.
    pub fn written(kind: Kind, keys: Vec<(&str, Value)>) -> String {
        let kind = if kind == Kind::Wrong { "wrong" } else { "came" };
        let head: [(&str, Value); 4] = [
            ("kind", kind.into()),
            ("at", Moment::now().text().into()),
            ("evid", crate::build().into()),
            ("by", std::env::var("EVID_BY").unwrap_or_default().into()),
        ];
        let given = |(_, value): &(&str, Value)| {
            *value != Value::Null && *value != "" && *value != Value::Array(Vec::new())
        };
        let parts = head.into_iter().chain(keys).filter(given);
        let parts: Vec<String> = parts.map(|(key, value)| format!("\"{key}\":{value}")).collect();
        let rest = format!("{}}}", parts.join(","));
        format!("{{\"id\":\"{}\",{rest}\n", id_of(&rest))
    }

    /// Reads a line. `None`: it does not fit its id, so it is not what was written.
    pub fn read(line: &str) -> Option<Line> {
        line.get(ID).filter(|id| line.get(REST).is_some_and(|rest| id_of(rest) == *id))?;
        let keys: BTreeMap<String, &RawValue> = serde_json::from_str(line).ok()?;
        let (mut text, mut values) = (line.to_owned(), [(0, 0); KEYS.len()]);
        for (key, value) in &keys {
            let value = value.get();
            let from = value.as_ptr().addr().checked_sub(line.as_ptr().addr())?;
            let is_plain = value.starts_with('"') && !value.contains('\\');
            let (from, to) = if is_plain {
                (from + 1, from + value.len() - 1)
            } else if let Value::String(meant) = serde_json::from_str(value).ok()? {
                text.push_str(&meant);
                (text.len() - meant.len(), text.len())
            } else {
                (from, 0)
            };
            let place = KEYS.iter().position(|known| known == key);
            if let Some(place) = place.and_then(|place| values.get_mut(place)) {
                *place = (u32::try_from(from).ok()?, u32::try_from(to).ok()?);
            }
        }
        let number = |key: &str| keys.get(key).map(|value| value.get());
        let size = number("size").and_then(|size| size.parse().ok()).unwrap_or_default();
        let exit = number("exit").map_or(0, |exit| exit.parse().unwrap_or(1));
        let is_strange = keys.keys().any(|key| !KEYS.contains(&key.as_str()));
        let (kind, at, end) = (Kind::Unknown, Moment::FIRST, line.len());
        let text = text.into_boxed_str();
        let mut line = Line { kind, at, text, end, values, size, exit, is_strange };
        line.at = Moment::read(line.get("at"))?;
        line.kind = match line.get("kind") {
            "came" => Kind::Came,
            "wrong" => Kind::Wrong,
            _ => Kind::Unknown,
        };
        let is_kind = keys.get("kind").is_some_and(|kind| kind.get().starts_with('"'));
        is_kind.then_some(line)
    }

    /// The line, as it stands in its file.
    pub fn text(&self) -> &str {
        self.text.get(..self.end).unwrap_or_default()
    }

    pub fn id(&self) -> &str {
        id_in(&self.text)
    }

    /// From where to where the text of a key stands.
    fn place(&self, key: &str) -> (usize, usize) {
        let place = KEYS.iter().position(|known| *known == key);
        let place = place.and_then(|place| self.values.get(place));
        place.map_or((0, 0), |(from, to)| (*from as usize, *to as usize))
    }

    /// Whether it has a key, whatever its value is.
    pub fn has(&self, key: &str) -> bool {
        self.place(key).0 > 0
    }

    /// The text of a key; empty if it was not given.
    pub fn get(&self, key: &str) -> &str {
        let (from, to) = self.place(key);
        self.text.get(from..to).unwrap_or_default()
    }

    /// All that it says, for a program.
    pub fn keys(&self) -> Map<String, Value> {
        serde_json::from_str(self.text()).unwrap_or_default()
    }

    /// The texts of a key that has several.
    pub fn list(&self, key: &str) -> Vec<String> {
        // Hardly a line has one: so the others are not read for it.
        let list = self.has(key).then(|| self.keys().remove(key)).flatten();
        let list = list.as_ref().and_then(Value::as_array).into_iter().flatten();
        list.filter_map(Value::as_str).map(str::to_owned).collect()
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether a command that ended badly printed it, or evid itself was cut short.
    pub fn failed(&self) -> bool {
        self.exit != 0
    }

    /// How that ended.
    pub fn end(&self) -> String {
        if self.exit == CUT {
            return "evid was cut short while it wrote it".to_owned();
        }
        let exit = self.keys().remove("exit").unwrap_or_default();
        format!("the command that printed it ended with {exit}")
    }

    /// The same for a name: `EXIT1`, or `CUT`.
    pub fn mark(&self) -> String {
        if self.exit == CUT { "CUT".to_owned() } else { format!("EXIT{}", self.exit) }
    }

    /// Whether it tells of no look: a command that ended badly printed it, or nothing came on
    /// standard input. Of a file its date is known, and it may be empty.
    pub fn is_no_look(&self) -> bool {
        let is_input = !self.has("exit") && !self.has("dated");
        self.failed() || self.size == 0 && is_input
    }

    /// What this evid does not know in it: its kind, or some keys.
    pub fn strange(&self) -> impl Iterator<Item = String> {
        let keys = if self.is_strange { self.keys() } else { Map::new() };
        let keys = keys.into_iter().map(|(key, _)| key);
        let keys = keys.filter(|key| !KEYS.contains(&key.as_str()));
        let kind = (self.kind == Kind::Unknown).then(|| format!("the kind {}", self.get("kind")));
        keys.map(|key| format!("the key {key}")).chain(kind)
    }
}

/// The id that is written at the beginning of a line, even of one that is damaged.
pub fn id_in(line: &str) -> &str {
    line.get(ID).unwrap_or_default()
}

fn id_of(rest: &str) -> String {
    Hash::of(rest.as_bytes()).short().to_string()
}
