//! It works without the program. `reader.py` was written from docs/format.md alone, by a model
//! that had seen nothing else of evid, and was mended since only where the page became clearer:
//! of 40 histories it read 36 as evid does; a second model, with the page as it became by that,
//! 238 of 240, and the page settles these two now. Here both read the same stores: some hundred
//! histories thrown together by chance, written by a third hand (the few lines below), with
//! two computers, clocks that were set back, mistakes and mistakes about mistakes, files that
//! were moved, renamed, damaged or lost. What the page settles, both have to say alike.
#![cfg(test)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use common::{End, World, run};
use evid::name::Original;
use evid::scope::Scope;
use evid::shelf::Shelf;
use evid::store::Store;
use evid::story::{Story, Thing};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const DAY: u64 = 86_400;

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What may stand behind a citation: words in every kind of marks, and what only looks like them.
const BEHIND: [&str; 103] = [
    " \"one\"",
    "` (\n\"two and three\"",
    " “four”",
    "#2",
    "#1-2 \"three\"",
    "#2,3 \"one\"",
    "#L3 \"two and three\"",
    "#2a",
    "",
    "`)\n> \"五六， 七v2\"",
    " 「v2八」",
    " \"10\"",
    " \"of \\\"8\\\" in C:\\one\"",
    " \"C:one\"",
    "\n\n\"one\"",
    " \" \"",
    " “two and\n“three””",
    "\r\n> \"two and\r\n> three\"",
    " \"two and\n| three\"",
    " \"two and\r\n\r\nthree\"",
    r#" \"two and three\""#,
    r#" \"two \\\"and\\\" three\""#,
    r#" \"two \u0061nd three\""#,
    r#" \"two" and three\""#,
    " \"nine plus ten\"",
    " \"four\" \"nine plus ten\"",
    " \"one\" \"never\"",
    " \"two\"\n\"never\"",
    " \"two\", \".evid/a/x\"",
    " \"two\", \"three\"",
    " “two”“three”",
    " 「v2」、「八」",
    " “five” / “10.5”",
    " \"two\";\r\n\"and\"",
    " \"two\" and \"never\"",
    " \"two\" “never”",
    " \"two\" \"and\n\nthree\"",
    r#" \"two\" \"three\"", "is": "two""#,
    ": \"one\"",
    "：“never”",
    "`: \"never\"",
    ":\\\"\"}",
    "#2: \"two and three\"",
    ":\n> \"never\"",
    " \"two\": \"never\"",
    " “two”：“three”",
    " \"two\"\"never\"",
    " \"two\"\" never\"",
    r#" \"two\"\"never\""#,
    ": \\\"never\\\"\"}",
    ": \", or \".",
    ": \" + never + \".\"",
    " \", or \".",
    " \" one\"",
    ": \"...never\"",
    r#": \", or \"."#,
    " “two”……“never”",
    " \"two\" ... \"never\"",
    " \"two\" …, \"never\"",
    " \"two\"......\"never\"",
    " \"two\". \"never\"",
    " \"two\"...\n\"never\"",
    "#2: \", or \".",
    "`：\"\"\"never\"\"\"",
    ": \"+one+\".\"",
    " \"$10 three\"",
    " \".5 never\"",
    "：\"¥10\"",
    "\"$10 three\"",
    ": \".\"",
    " \").\"",
    r#"#L3\n\"never\""#,
    r#":\r\n\"never\""#,
    r#"\t\"two and three\""#,
    r#" \"two\",\t\"never\""#,
    r#": \"$10 three\""#,
    "#2. \"never\"",
    "#L3. \"never\"",
    "#L3: \"never\"",
    " \"\"two and three\"\"",
    " \"\"$10 three\"\"; \"never\"",
    ": \"\".5 never\"\"; \"\"two\"\"\"",
    "\"\" \"\"$11 three\"\"\", \"more\"",
    "\"\".\",\"never\"",
    " \"\"two\"\"\"\"never\"\"\"",
    ": \"\"",
    r#"\n", "b": "two""#,
    r#"\t", "b": "two""#,
    r#"\n“two and three”"#,
    // Words with marks of their own, and lines that end in several ways.
    " \"of \"8\" in\"",
    ": \"\"8\" in\", \"never\"",
    " “of \"8\" in”, “never”",
    "\r\n\"never\"",
    "\t\"two and three\"",
    " \"two\",\t\"never\"",
    ":\r\n“two and three”",
    "#L3\n\"never\"",
    " \"> never\"",
    " \" never\"",
    ": \"，never\"",
    " \"two and\n> > three\"",
    "\n「two and\nthree」",
    " + \"never\"",
];

/// What may stand before a citation in its line.
const LEADS: [&str; 20] = [
    "",
    "",
    "",
    "> ",
    "+",
    "| ",
    "say(\"",
    "{\"a\": \"",
    "{\"a\":\"",
    "a 2\" ",
    "one.\" (",
    "\"one\" and \"see ",
    "f\"{one} ",
    r#"{"a": "say \"see "#,
    "May,\"",
    "May,\"a 2\"\" wall, \"\"one\"\" in ",
    r#"{"a": "one\n"#,
    r#"{"a":"> "#,
    "one\n> ",
    "the `\"` mark, ",
];

/// The texts of a store that cite what is in it: one of any kind, and a table.
const TEXTS: [&str; 2] = ["text.md", "text.csv"];

/// A text as a string of JSON writes it, in an object.
fn record(text: &str) -> String {
    json!({ "a": ["$5", text], "b": "one" }).to_string()
}

/// A text in a cell of a table.
fn cell(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Numbers by chance, the same each time for the same seed.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    fn one<'t, T>(&mut self, all: &'t [T]) -> &'t T {
        all.get(self.below(all.len() as u64) as usize).unwrap()
    }

    fn is_one_in(&mut self, end: u64) -> bool {
        self.below(end) == 0
    }
}

/// A line of notes as the page says that one is written.
fn line(keys: &[(&str, Value)]) -> (String, String) {
    let parts: Vec<String> = keys.iter().map(|(key, value)| format!("\"{key}\":{value}")).collect();
    let rest = format!("{}}}", parts.join(","));
    let id: String = hash(rest.as_bytes()).chars().take(16).collect();
    (format!("{{\"id\":\"{id}\",{rest}"), id)
}

/// So many seconds after 1970 as a time in UTC, by the days of the calendar.
fn time(seconds: u64) -> String {
    let (mut day, clock) = (seconds / DAY, seconds % DAY);
    let mut year = 1970;
    let is_leap =
        |year: u64| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    while day >= 365 + u64::from(is_leap(year)) {
        day -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let february = 28 + u64::from(is_leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if day < length {
            break;
        }
        (day, month) = (day - length, month + 1);
    }
    let (hour, minute, second) = (clock / 3600, clock / 60 % 60, clock % 60);
    format!("{year}-{month:02}-{:02}T{hour:02}:{minute:02}:{second:02}", day + 1)
}

/// The digits that evid gives this computer.
fn own_digits(world: &World) -> String {
    world.write("tmp/a.txt", b"a\n");
    assert_eq!(run(world.sh("tmp", "mkdir .evid; evid add a.txt")).end, End::Exit(0));
    let names = world.listing("tmp/.evid/.notes");
    names.lines().find_map(|name| name.strip_suffix(".jsonl")?.rsplit('-').next()).unwrap().into()
}

type Keys = Vec<(&'static str, Value)>;

/// A store that comes to be by chance.
struct Writer<'w> {
    world: &'w World,
    /// The digits of this computer.
    own: &'w str,
    chance: Chance,
    now: u64,
    /// What a line may call a mistake: a path, and the id of a line on it.
    known: Vec<(String, String)>,
    /// The originals that were noted, each with its content.
    files: Vec<(String, &'static str)>,
}

impl Writer<'_> {
    /// Things come, somebody renames or copies a folder, and more things come.
    fn write(&mut self) {
        self.write_some();
        if self.chance.is_one_in(3) {
            let how = *self.chance.one(&["mv", "mv", "cp -R"]);
            let moved = *self.chance.one(&["a .evid/d", "c .evid/d", "c .evid/a/c", "d .evid/e"]);
            // Whether there is such a folder is left to chance too.
            run(self.world.sh("work", &format!("{how} .evid/{moved}")));
            self.write_some();
        }
        if self.chance.is_one_in(4) {
            let name = *self.chance.one(&["a", "c", "d"]);
            let line = "mkdir -p ../disk/.evid; test -d .evid/NAME && mv .evid/NAME ../disk/.evid/ \
                && ln -s ../../disk/.evid/NAME .evid/NAME";
            run(self.world.sh("work", &line.replace("NAME", name)));
            if self.chance.is_one_in(2) {
                self.world.take_away("disk");
            }
        }
    }

    /// Notes by chance, then files, then a text that cites what is there and what is not.
    fn write_some(&mut self) {
        for _ in 0..3 + self.chance.below(12) {
            let ages = [0, 60, 60, DAY / 2, 2 * DAY, 2 * DAY + 60, 5 * DAY, 40 * DAY];
            let at = self.now - self.chance.one(&ages) - self.chance.below(3);
            let at = if self.chance.is_one_in(20) { self.now + 3 * DAY } else { at };
            let at = format!("{}.250+00:00", time(at));
            let is_wrong = self.chance.is_one_in(4) && !self.known.is_empty();
            let (place, file, keys) = if is_wrong { self.wrong(&at) } else { self.came(&at) };
            let (text, id) = line(&keys);
            self.known.extend((!file.is_empty()).then(|| (file, id.clone())));
            self.known.extend(self.chance.is_one_in(2).then(|| (format!("{place}/none"), id)));
            self.note(&place, &text);
        }
        for who in ["ben@tower-0bad", &format!("ana@lap-{}", self.own)] {
            for folder in ["a", "c", "d", ".notes"] {
                self.befall(&format!("work/.evid/{folder}/notes.{who}"));
            }
        }
        self.originals_and_a_text();
    }

    /// Some notes files are doubled in themselves, or put together again in another order; or
    /// a sync service makes a second one of them, and each has what the other lacks.
    fn befall(&mut self, path: &str) {
        let file = format!("{path}.jsonl");
        let Ok(text) = fs::read_to_string(self.world.path(&file)) else { return };
        let mut lines: Vec<&str> = text.lines().collect();
        let half = lines.split_off(self.chance.below(lines.len() as u64 + 1) as usize);
        let write = |file: &str, parts: &[&Vec<&str>]| {
            let lines = parts.iter().flat_map(|part| part.iter()).map(|line| format!("{line}\n"));
            self.world.write(file, lines.collect::<String>().as_bytes());
        };
        match self.chance.below(12) {
            0 => write(&file, &[&lines, &half, &lines, &half]),
            1 => write(&file, &[&half, &lines]),
            2 => {
                write(&file, &[&lines]);
                write(&format!("{path} (ana's conflicted copy 2031-05-03).jsonl"), &[&half]);
            }
            _ => {}
        }
    }

    fn wrong(&mut self, at: &str) -> (String, String, Keys) {
        let (file, id) = self.chance.one(&self.known).clone();
        let place = file.split('/').next().unwrap().to_owned();
        let about = match self.chance.below(5) {
            0 => ("file", json!(format!("{place}/"))),
            1 | 2 => ("file", json!(file)),
            _ => ("line", json!(id)),
        };
        let why = ("why", json!("by chance"));
        (place, String::new(), vec![("kind", json!("wrong")), ("at", json!(at)), about, why])
    }

    fn came(&mut self, at: &str) -> (String, String, Keys) {
        let place = *self.chance.one(&["a", "a/b", "c", "d"]);
        let name = *self.chance.one(&["x.txt", "y.html", ""]);
        let contents = [
            "one\n",
            "two and\nthree\n",
            "<p>four</p>\n",
            // No word of the script is one of another content: the same bytes lie as `x.txt` too,
            // and who opens that one sees them all.
            "<p>four</p><script>{\"said\": \"nine plus ten\"}</script>\n",
            "五六，\n七 v2 八\n10.5\n",
            "",
            "of \"8\" in C:\\one\n",
        ];
        let content = *self.chance.one(&contents);
        let is_failed = self.chance.is_one_in(8);
        let (stem, ext) = name.split_once('.').unwrap_or((name, ""));
        let mark = if is_failed { "EXIT1" } else { "" };
        let dash = if stem.is_empty() || mark.is_empty() { "" } else { "-" };
        let digits: String = hash(content.as_bytes()).chars().take(16).collect();
        let file = [format!("{stem}{dash}{mark}"), digits, ext.to_owned()];
        let file: Vec<String> = file.into_iter().filter(|part| !part.is_empty()).collect();
        let file = format!("{place}/{}", file.join("."));
        // One line in some is of a kind that nobody knows, or has a key like that.
        let kind = if self.chance.is_one_in(25) { "seen" } else { "came" };
        let mut keys = vec![("kind", json!(kind)), ("at", json!(at)), ("file", json!(file))];
        keys.push(("sha256", json!(hash(content.as_bytes()))));
        keys.push(("size", json!(content.len())));
        keys.extend((!name.is_empty()).then(|| ("name", json!(name))));
        let from = format!("https://example.org/{}", content.len() % 3);
        keys.extend((!content.len().is_multiple_of(4)).then(|| ("from", json!(from))));
        let dated = time(self.now - 50 * DAY - self.chance.below(2));
        let dated = ("dated", json!(format!("{dated}+00:00")));
        keys.extend(self.chance.is_one_in(2).then_some(dated));
        keys.extend(is_failed.then(|| ("exit", json!(1))));
        // A day, a day with a minute, or with a second.
        let when = time(self.now - self.chance.below(4) * DAY);
        let when: String = when.chars().take(*self.chance.one(&[10, 16, 19])).collect();
        keys.extend((!self.chance.is_one_in(3)).then(|| ("when", json!(when))));
        keys.extend(self.chance.is_one_in(25).then(|| ("mood", json!("good"))));
        self.files.push((file.clone(), content));
        (place.to_owned(), file, keys)
    }

    /// Writes a line down twice, as evid does; or one of the two is damaged or missing.
    fn note(&mut self, place: &str, text: &str) {
        let is_other = self.chance.is_one_in(3);
        let who = if is_other { "ben@tower-0bad" } else { &format!("ana@lap-{}", self.own) };
        let skipped = self.chance.below(12);
        for (number, folder) in [place.split('/').next().unwrap(), ".notes"].iter().enumerate() {
            let damaged = text.replacen("+00:00", "+01:00", 1);
            let text = if self.chance.is_one_in(15) { &damaged } else { text };
            let path = format!("work/.evid/{folder}/notes.{who}.jsonl");
            let before = fs::read_to_string(self.world.path(&path)).unwrap_or_default();
            if skipped != number as u64 {
                self.world.write(&path, format!("{before}{text}\n").as_bytes());
            }
        }
    }

    fn originals_and_a_text(&mut self) {
        let [mut text, mut table] = TEXTS.map(|name| {
            fs::read_to_string(self.world.path(&format!("work/{name}"))).unwrap_or_default()
        });
        for (file, content) in std::mem::take(&mut self.files) {
            let (folder, name) = file.rsplit_once('/').unwrap();
            let digits = name.split('.').find(|part| part.len() == 16).unwrap();
            let (path, bytes) = match self.chance.below(12) {
                0 | 1 => continue,
                2 => (format!("{}/{name}", self.chance.one(&["a", "a/b", "c", "d"])), content),
                3 => (format!("{folder}/renamed"), content),
                4 => (file.clone(), "damaged"),
                _ => (file.clone(), content),
            };
            let words = *self.chance.one(&BEHIND);
            let mark = *self.chance.one(&["", "", "", "_", "'", "\"", "\"", r#"\""#]);
            let lead = *self.chance.one(&LEADS);
            let given = [&file, digits, &file.replace("x.", "z."), &format!("c/{digits}")];
            let given = self.chance.one(&given);
            let close = if self.chance.below(4) == 0 { "" } else { mark };
            // The marks around a path may stand around a line of it too.
            let (line, words) = match words.strip_prefix("#2") {
                Some(rest) if mark != "_" && self.chance.below(2) == 0 => ("#2", rest),
                _ => ("", words),
            };
            let said = format!("{lead}{mark}.evid/{given}{line}{close}{words}");
            match self.chance.below(12) {
                0 | 1 => table.push_str(&format!("1,{}, {};2\n", cell("one\ntwo"), cell(&said))),
                2 => table.push_str(&format!("{}\t\"never\"\n", cell(&record(&said)))),
                3 => table.push_str(&format!("{said}\n")),
                4 => text.push_str(&format!("[x] {}\n", record(&said))),
                5 => text.push_str(&format!("{} \"never\"\n", record(&record(&said)))),
                _ => text.push_str(&format!("{said}\n")),
            }
            let path = format!("work/.evid/{path}");
            if fs::metadata(self.world.path(&path)).is_err() {
                self.world.write(&path, bytes.as_bytes());
            }
        }
        text.push_str(".evid/a/0123456789abcdef.txt\n");
        for (name, text) in TEXTS.iter().zip([text, table]) {
            self.world.write(&format!("work/{name}"), text.as_bytes());
        }
    }
}

/// What the two readers say of one store, and where they differ.
struct Compared<'w> {
    world: &'w World,
    reader: Value,
    differ: Vec<String>,
}

fn things(answer: &Value) -> Vec<Value> {
    answer["things"].as_array().unwrap().clone()
}

impl Compared<'_> {
    fn same(&mut self, what: &str, reader: impl Into<Value>, evid: impl Into<Value>) {
        let (reader, evid) = (reader.into(), evid.into());
        if reader != evid {
            self.differ.push(format!("{what}\n    reader {reader}\n    evid   {evid}"));
        }
    }

    fn evid(&self, words: &[&str]) -> Value {
        let said = run(self.world.evid("work", words.iter().chain(&["--json"])));
        assert_eq!(said.err(), "", "{words:?}: {said:?}");
        said.json()
    }

    /// The digits of the original at this path, by its name or by its bytes: of several with
    /// the same digits any may be the one that is meant.
    fn digits(&self, path: &Value) -> String {
        let path = path.as_str().unwrap_or_default().trim_start_matches(".evid/");
        let name = path.rsplit('/').next().unwrap_or_default();
        let of_bytes = || {
            let bytes = fs::read(self.world.path("work/.evid").join(path)).unwrap_or_default();
            hash(&bytes).chars().take(16).collect()
        };
        name.split('.').find(|part| part.len() == 16).map_or_else(of_bytes, str::to_owned)
    }

    fn files(&mut self) {
        let check = self.evid(&["check"]);
        let lying = |word: &str, key: &str| -> Vec<String> {
            let rows = things(&check).into_iter().filter(|row| row["bytes"] == word);
            let rows = rows.filter(|row| row.get("twin") != Some(&json!(true)));
            let path = |row: Value| Some(row[key].as_str()?.rsplit("/.evid/").next()?.to_owned());
            let mut paths: Vec<String> = rows.filter_map(path).collect();
            paths.sort();
            paths
        };
        let originals = self.reader["originals"].as_object().unwrap().clone();
        let damaged = originals.into_iter().filter(|(_, is)| is == "damaged");
        self.same(
            "damaged",
            damaged.map(|(path, _)| path).collect::<Vec<_>>(),
            lying("damaged", "file"),
        );
        // A file in which an original lies that lost its digits is named with that and is no
        // stranger: of several with the same bytes, one of them. So it is while its place is away.
        let gone = self.reader["gone"].as_object().unwrap().values();
        let moved = gone.filter_map(|is| is.as_str()?.strip_prefix("moved to ").map(Value::from));
        let moved = moved.chain(self.reader["away"].as_array().unwrap().iter().cloned());
        let moved: BTreeSet<String> = moved.map(|path| self.digits(&path)).collect();
        let others = self.reader["others"].as_array().unwrap().iter();
        let others: Vec<String> = others.map(|path| path.as_str().unwrap().to_owned()).collect();
        let [others, strangers] = [others, lying("not evid's", "file")].map(|mut paths| {
            paths.retain(|path| !moved.contains(&self.digits(&json!(path))));
            paths
        });
        self.same("others", others, strangers);
        self.same("lines", self.reader["damaged_lines"].clone(), lying("damaged", "line"));
        for path in self.reader["away"].as_array().unwrap().clone() {
            let path = path.as_str().unwrap();
            let row = things(&self.evid(&["check", &format!(".evid/{path}")])).remove(0);
            // The same bytes may lie in a place that is here.
            let (meant, found) = (self.digits(&json!(path)), self.digits(&row["means"]));
            let is_right = row["bytes"] == "could not look" || meant == found;
            self.same(&format!("away {path}"), true, is_right);
        }
        for (path, how) in self.reader["gone"].as_object().unwrap().clone() {
            let row = things(&self.evid(&["check", &format!(".evid/{path}")])).remove(0);
            let how = how.as_str().unwrap().split(" to ").next().unwrap();
            self.same(&format!("gone {path}"), how, row["bytes"].clone());
        }
    }

    fn versions(&mut self) {
        let all = self.reader["versions"].as_object().unwrap().clone();
        for (name, versions) in &all {
            let digits = |versions: &Value| -> Vec<String> {
                versions.as_array().unwrap().iter().map(|path| self.digits(path)).collect()
            };
            // What failed commands printed is listed too, and is no version.
            let number = |row: &Value| row.get("version").and_then(Value::as_u64);
            let mut rows = things(&self.evid(&["ls", &format!(".evid/{name}")]));
            rows.retain(|row| number(row).is_some());
            rows.sort_by_key(number);
            let rows: Vec<String> = rows.iter().map(|row| self.digits(&row["cite"])).collect();
            // All are gone, and the last one was moved: a newer one is meant where it lies now.
            // The page does not say where that is, if its bytes lie in several places.
            let led = self.reader["leads"].get(name).and_then(Value::as_array);
            let led = led.into_iter().flatten().map(|to| digits(&all[to.as_str().unwrap()]));
            let led: Vec<Vec<String>> = led.collect();
            let own = if led.is_empty() { digits(versions) } else { led[0].clone() };
            let meant = led.into_iter().find(|versions| *versions == rows);
            self.same(&format!("versions of {name}"), meant.unwrap_or(own), rows);
        }
    }

    fn citations(&mut self, text: &str) {
        let rows = things(&self.evid(&["check", text]));
        for cite in self.reader["cites"][text].as_array().unwrap().clone() {
            let at = format!("{text}:{}", cite["line"]);
            let row = rows.iter().find(|row| row["at"] == at.as_str()).unwrap();
            let means = |cite: &Value| cite.get("means").filter(|means| !means.is_null()).cloned();
            let means = [&cite, row].map(|cite| means(cite).map(|path| self.digits(&path)));
            let [reader, evid] = means;
            self.same(&format!("{at} means"), reader, evid);
            let holds = |words: &Value| match words.as_str().unwrap_or_default() {
                "there" => json!(true),
                "absent" | "nearly" if !cite["words"].is_null() => json!(false),
                _ => Value::Null,
            };
            self.same(&format!("{at} holds"), cite["holds"].clone(), holds(&row["words"]));
            if !cite["means"].is_null() {
                let quotes =
                    |list: &Value| list.as_array().cloned().unwrap_or_default().into_iter();
                let reader: Vec<Value> =
                    quotes(&cite["quotes"]).map(|one| one["holds"].clone()).collect();
                let evid: Vec<Value> =
                    quotes(&row["quotes"]).map(|one| holds(&one["words"])).collect();
                self.same(&format!("{at} quotes"), reader, evid);
            }
        }
    }
}

/// All that a story has on an original, as far as an answer tells of it.
fn told(story: &Story, at: &Original) -> String {
    let Some(thing) = story.thing(at) else { return "nothing".to_owned() };
    let path = |thing: &Thing| thing.at.to_string();
    let paths = |things: Vec<&Thing>| things.into_iter().map(path).collect::<Vec<_>>();
    let looks = thing.looks.iter().map(|look| (look.line.id(), look.time)).collect::<Vec<_>>();
    let wrong = thing.wrong.iter().map(|(one, by)| (one.id(), by.id())).collect::<Vec<_>>();
    let mut said = vec![format!("{looks:?}, not {wrong:?}, {:?}, {:?}", thing.lies, thing.told)];
    said.push(format!("{:?} {:?}", story.nowhere(thing), story.renamed(thing)));
    said.push(format!("{:?} {:?}", story.moved_to(thing).map(path), paths(story.twins(thing))));
    for name in thing.names() {
        let place = &thing.at.place;
        let (versions, tries) = (story.versions(place, name), story.tries(place, name));
        let (newer, tried) = (story.newer(thing, name), story.failed_last(place, name));
        said.push(format!("{name}: {:?} {:?}", paths(versions), paths(tries)));
        let is_current = story.is_current(thing, place);
        said.push(format!("{:?} {:?} {is_current}", newer.map(path), tried.map(path)));
    }
    let from = |thing: &Thing| thing.last().map(|line| line.get("from").to_owned());
    let same = story.things.iter().filter(|other| from(other) == from(thing));
    let same = same.filter(|_| from(thing).is_some_and(|from| !from.is_empty()));
    said.push(format!("{:?}", same.map(|other| (path(other), other.time())).collect::<Vec<_>>()));
    said.join("\n")
}

/// Of a big store evid holds only what can matter to a question. What it tells of each thing, of
/// each line and of each place has to be the same as if it held all.
fn in_parts(world: &World) -> Vec<String> {
    let store = Store::new(world.path("work/.evid"));
    let whole = Shelf::read(&store, &Scope::all());
    let all = Story::of(&whole);
    let of_digits = |digits: &str| Scope {
        digits: [digits.to_owned()].into(),
        has_siblings: true,
        ..Scope::default()
    };
    let ids = whole.lines.iter().map(|noted| noted.line.id());
    let digits = all.things.iter().map(|thing| thing.at.file.digits.as_str()).chain(ids);
    let digits: BTreeSet<&str> = digits.collect();
    let places = whole.places.keys().cloned();
    let places = places.map(|place| Scope { place: Some(place), ..of_digits("none") });
    let names: BTreeSet<&str> = all.names().into_iter().map(|(_, name)| name).collect();
    let names = names.into_iter().map(str::to_owned);
    let names = names.map(|name| Scope { name: Some(name), ..of_digits("none") });
    let mut differ = Vec::new();
    for scope in digits.iter().copied().map(of_digits).chain(places).chain(names) {
        let part = Shelf::read(&store, &scope);
        let some = Story::of(&part);
        let of_line = |id: &String| Some(Original::read(whole.noted(id)?.line.get("file"))?.file);
        let named: Vec<_> = scope.digits.iter().filter_map(of_line).collect();
        let is_asked = |thing: &&Thing| {
            let (place, digits) = (&thing.at.place, &thing.at.file.digits);
            let is_named = named.iter().any(|file| file.digits == *digits)
                || scope.name.as_deref().is_some_and(|name| thing.names().contains(&name));
            is_named || scope.has(place) || scope.digits.contains(digits)
        };
        let count = |story: &Story| story.things.iter().filter(is_asked).count();
        for thing in all.things.iter().filter(is_asked) {
            let (full, part) = (told(&all, &thing.at), told(&some, &thing.at));
            if full != part || count(&all) != count(&some) {
                differ.push(format!("{scope:?} {}\n{full}\n  in part\n{part}", thing.at));
            }
        }
    }
    differ
}

/// Both read one store. What they say of it differently comes back.
fn differences(world: &World, own: &str) -> Vec<String> {
    // Another reader can be put to the same test: `EVID_READER=/path/to/reader.py`.
    let ours = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reader.py");
    let script = std::env::var_os("EVID_READER").map_or(ours, PathBuf::from);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let mut texts = TEXTS.to_vec();
    texts.retain(|name| world.path(&format!("work/{name}")).is_file());
    let call =
        format!("'{}' .evid {own} {}+00:00 {}", script.display(), time(now), texts.join(" "));
    let reader = run(world.sh("work", &format!("python3 -I {call}")));
    assert_eq!(reader.end, End::Exit(0), "{reader:?}");
    let mut compared = Compared { world, reader: reader.json(), differ: Vec::new() };
    compared.files();
    compared.versions();
    texts.into_iter().for_each(|text| compared.citations(text));
    compared.differ
}

/// What a release has written is read for good. A folder is kept from some, made by the published
/// program (kept/make.sh), with a text that cites what lies in it: evid says of that text today what
/// it said then, and so does the other reader.
#[test]
fn what_a_release_stored_and_cited_means_the_same_today() {
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/kept");
    let files = fs::read_dir(kept).unwrap().map(|file| file.unwrap().path());
    let files = files.filter(|file| file.extension().is_some_and(|ext| ext == "json"));
    let mut count = 0;
    for file in files {
        let kept: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let world = World::empty();
        for (path, text) in kept["files"].as_object().unwrap() {
            world.write(&format!("work/{path}"), text.as_str().unwrap().as_bytes());
        }
        world.write("work/text.md", kept["text"].as_str().unwrap().as_bytes());
        let before = world.listing("work");
        let said = run(world.evid("work", ["check", "text.md", "--json"])).json();
        let mut says = said["things"].as_array().unwrap().clone();
        says.retain(|row| !row["cite"].is_null());
        for row in &mut says {
            let known = ["at", "cite", "bytes", "words", "means"];
            row.as_object_mut().unwrap().retain(|key, _| known.contains(&key.as_str()));
        }
        assert_eq!(Value::from(says), kept["says"], "{}", file.display());
        let whole = kept["whole"].as_i64().unwrap() as i32;
        assert_eq!(run(world.evid("work", ["check"])).end, End::Exit(whole), "{}", file.display());
        assert_eq!(differences(&world, &own_digits(&world)), Vec::<String>::new());
        assert_eq!(world.listing("work"), before, "{}", file.display());
        count += 1;
    }
    assert!(count > 1, "no folders are kept");
}

#[test]
fn the_reader_that_was_made_from_the_page_says_the_same_as_evid_and_a_part_the_same_as_all() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    // One store, or some: `EVID_SEED=17` or `EVID_SEED=241-2000`.
    let seeds = std::env::var("EVID_SEED").unwrap_or("1-240".to_owned());
    let (from, to) = seeds.split_once('-').unwrap_or((&seeds, &seeds));
    let seeds: Vec<u64> = (from.parse().unwrap()..=to.parse().unwrap()).collect();
    // A world is made on the thread of the test.
    let worlds: Vec<(u64, World)> = seeds.iter().map(|seed| (*seed, World::empty())).collect();
    let one = |(seed, world): &(u64, World)| {
        let own = own_digits(world);
        let chance = Chance(seed * 7919 + 1);
        let (known, files) = (Vec::new(), Vec::new());
        Writer { world, own: &own, chance, now, known, files }.write();
        let differ = [differences(world, &own), in_parts(world)].concat();
        (!differ.is_empty()).then(|| format!("EVID_SEED={seed}\n  {}", differ.join("\n  ")))
    };
    let found: Vec<String> = thread::scope(|scope| {
        let parts = worlds.chunks(worlds.len().div_ceil(8));
        let parts: Vec<_> = parts
            .map(|part| scope.spawn(|| part.iter().filter_map(one).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    assert!(found.is_empty(), "{} of {} stores:\n{}", found.len(), worlds.len(), found.join("\n"));
}
