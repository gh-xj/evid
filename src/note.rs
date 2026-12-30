//! One line of a notes file: how it is written, and how it is read.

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

/// A line that fits its id.
#[derive(Debug, Clone)]
pub struct Line {
    pub id: String,
    pub kind: Kind,
    pub at: Moment,
    pub keys: Map<String, Value>,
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
        let id = line.get(ID).filter(|id| line.get(REST).is_some_and(|rest| id_of(rest) == *id))?;
        let keys: Map<String, Value> = serde_json::from_str(line).ok()?;
        let kind = match keys.get("kind")?.as_str()? {
            "came" => Kind::Came,
            "wrong" => Kind::Wrong,
            _ => Kind::Unknown,
        };
        let at = Moment::read(keys.get("at")?.as_str()?)?;
        Some(Line { id: id.to_owned(), kind, at, keys })
    }

    /// The text of a key; empty if it was not given.
    pub fn get(&self, key: &str) -> &str {
        self.keys.get(key).and_then(Value::as_str).unwrap_or_default()
    }

    /// The texts of a key that has several.
    pub fn list(&self, key: &str) -> Vec<&str> {
        let list = self.keys.get(key).and_then(Value::as_array);
        list.into_iter().flatten().filter_map(Value::as_str).collect()
    }

    pub fn size(&self) -> u64 {
        self.keys.get("size").and_then(Value::as_u64).unwrap_or_default()
    }

    /// Whether a command that ended badly printed it, or evid itself was cut short.
    pub fn failed(&self) -> bool {
        self.keys.get("exit").is_some_and(|exit| *exit != 0)
    }

    /// How that ended.
    pub fn end(&self) -> String {
        match self.keys.get("exit") {
            Some(exit) if *exit == CUT => "evid was cut short while it wrote it".to_owned(),
            exit => {
                format!("the command that printed it ended with {}", exit.unwrap_or(&Value::Null))
            }
        }
    }

    /// Whether it tells of no look: a command that ended badly printed it, or nothing came on
    /// standard input. Of a file its date is known, and it may be empty.
    pub fn is_no_look(&self) -> bool {
        let is_input = !self.keys.contains_key("exit") && !self.keys.contains_key("dated");
        self.failed() || self.size() == 0 && is_input
    }

    /// What this evid does not know in it: its kind, or some keys.
    pub fn strange(&self) -> impl Iterator<Item = String> {
        let keys = self.keys.keys().filter(|key| !KEYS.contains(&key.as_str()));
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
