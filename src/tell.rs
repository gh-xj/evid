//! What is told of a thing, the same wherever somebody comes upon it: where it came from,
//! whether its bytes are there and are what they were, and what speaks against relying on it
//! without another look. It is worked out each time, it is said, and it decides nothing.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value};

use crate::Exit;
use crate::answer::Row;
use crate::bytes::{self, Checked, NotRead, Prefix, open_plain};
use crate::day::{Moment, is_day};
use crate::name::Original;
use crate::note::Line;
use crate::story::{Lies, Story, Thing};
use crate::text::{NoWords, Text};
use crate::view;
use crate::words::{Quote, folded, quote, squeezed};

/// Programs hand over their output in pieces of this size: one that ends with a whole piece
/// may have been cut there.
const PIECE: u64 = 4096;
/// So many others that came from the same source are named.
const SIBLINGS: usize = 5;

/// How the bytes of a thing are not simply there: what that is for an answer, the word for a
/// program, and a sentence.
#[derive(Debug, Clone)]
pub struct Not {
    pub exit: Exit,
    pub word: &'static str,
    pub why: String,
}

/// What names and notes tell of a thing that is not at its path.
pub fn lies(story: &Story, thing: &Thing) -> Option<Not> {
    told(story, thing, &thing.lies)
}

fn told(story: &Story, thing: &Thing, lies: &Lies) -> Option<Not> {
    let (exit, word, why) = match lies {
        Lies::Here => return None,
        Lies::Moved(path) => {
            let there = story.shelf.store.cite(path);
            let is_named = Original::read(path).is_some();
            let why = if is_named { "its digits lead to" } else { "it lies there now:" };
            (Exit::Yes, "moved", format!("{why} {there}"))
        }
        Lies::TakenOut => (Exit::No, "taken out", "it was taken out".to_owned()),
        Lies::NotHereYet => {
            let why = "another computer stored it, and it has not come here yet";
            (Exit::CouldNot, "not here yet", why.to_owned())
        }
        Lies::Lost => (Exit::No, "lost", "its note is here, and it is not".to_owned()),
        Lies::Unseen => {
            let why = story.shelf.unseen(&thing.at.place).unwrap_or_default();
            (Exit::CouldNot, "could not look", why)
        }
    };
    Some(Not { exit, word, why })
}

/// The bytes of a thing, and the path in the store where they lie.
pub struct Opened {
    pub bytes: Checked,
    pub path: String,
    /// Why they are not read where the thing itself lies, if they are not.
    pub instead: Option<Not>,
}

/// Opens the bytes of a thing. They are compared with its digits first: these decide, and the
/// path only leads. If other bytes lie there, or nobody can look, any original with its digits
/// will do, or a file that lost them.
pub fn opened(story: &Story, thing: &Thing) -> Result<Opened, Not> {
    let open = |path: String| {
        let bytes = bytes::open(&story.shelf.store.root.join(&path), &thing.at.file.prefix())?;
        Ok(Opened { bytes, path, instead: None })
    };
    let other = || {
        let others = story.with_digits(&thing.at.file.digits);
        let mut others = others.filter(|other| other.lies == Lies::Here && other.at != thing.at);
        others.find_map(|other| open(other.at.to_string()).ok())
    };
    if let Some(not) = lies(story, thing).filter(|not| not.exit != Exit::Yes) {
        return other().ok_or(not);
    }
    open(story.lies_at(thing)).or_else(|why| {
        let not = not(why);
        if let Some(other) = other().or_else(|| open(story.renamed(thing)?).ok()) {
            return Ok(Opened { instead: Some(not), ..other });
        }
        let path = story.shelf.store.cite(story.lies_at(thing));
        let nowhere = told(story, thing, &story.nowhere(thing));
        let nowhere = nowhere.filter(|_| not.exit == Exit::No && thing.lies != Lies::Here);
        let lost = |not: Not| Not { why: format!("{}; {path} is damaged", not.why), ..not };
        Err(nowhere.map_or(not, lost))
    })
}

/// What is wrong with a thing where it lies, if anything is.
pub fn harm(story: &Story, thing: &Thing) -> Option<Not> {
    if thing.lies == Lies::Unseen {
        // The same bytes elsewhere say nothing of these.
        return lies(story, thing);
    }
    let one = match opened(story, thing) {
        Ok(one) => one,
        Err(not) => return Some(not),
    };
    let not = one.instead.filter(|_| thing.lies == Lies::Here)?;
    let there = story.shelf.store.cite(one.path);
    // Bytes that nobody could read are not other ones.
    let why = if not.exit == Exit::No { "it holds something else now" } else { &not.why };
    Some(Not { why: format!("{why}; the same bytes are whole at {there}"), ..not })
}

fn not(why: NotRead) -> Not {
    let (exit, word) = match why {
        NotRead::Changed(_) => (Exit::No, "damaged"),
        NotRead::Gone => (Exit::No, "lost"),
        NotRead::Unseen(_) => (Exit::CouldNot, "could not look"),
    };
    Not { exit, word, why: why.to_string() }
}

/// What an original says of bytes that are held elsewhere, if it is what `shasum -a 256`
/// prints: each of its paths, and the hash of the bytes there. Empty lines say nothing.
pub fn hashes(story: &Story, thing: &Thing) -> Vec<(Prefix, String)> {
    let (path, mut head) = (story.path(thing), Vec::new());
    let is_short = thing.size() > 66 && thing.size() < 16 << 20;
    let file = open_plain(&path).ok().filter(|_| is_short);
    drop(file.map(|file| file.take(4096).read_to_end(&mut head)));
    // Hardly anything is such a list. Its first word says so, before all of it is read.
    let head = String::from_utf8_lossy(&head);
    let first = head.trim_start().trim_start_matches('\\').split(' ').next();
    let is_list = first.is_some_and(|first| first.len() == 64 && Prefix::parse(first).is_some());
    let bytes = is_list.then(|| bytes::read(&path, &thing.at.file.prefix()).ok());
    let text = bytes.flatten().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
    let line = |line: &str| {
        // Before a line with a backslash or a line end in its path stands one more.
        let (line, is_plain) = line.strip_prefix('\\').map_or((line, true), |line| (line, false));
        let (hash, path) = line.split_at_checked(64)?;
        let path = path.strip_prefix("  ").or(path.strip_prefix(" *"))?;
        let meant = || path.replace("\\\\", "\0").replace("\\n", "\n").replace("\\r", "\r");
        let path = if is_plain { path.to_owned() } else { meant().replace('\0', "\\") };
        Some((Prefix::parse(hash)?, path))
    };
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines.map(line).collect::<Option<_>>().unwrap_or_default()
}

/// The originals of the store that may have bytes with these hashes, by their names alone: under
/// the digits of each.
pub fn with_hashes<'h>(
    story: &Story,
    hashes: impl Iterator<Item = &'h Prefix>,
) -> BTreeMap<String, Vec<Original>> {
    let digits: BTreeSet<String> = hashes.map(|hash| hash.short().to_owned()).collect();
    let all = if digits.is_empty() { Vec::new() } else { story.shelf.lying(&digits) };
    let mut there = BTreeMap::<String, Vec<Original>>::new();
    for one in all {
        there.entry(one.file.digits.clone()).or_default().push(one);
    }
    there
}

/// Each of these paths, and what is to be said of the bytes that lay there: that they still do,
/// or that the store has them itself; or why not.
pub fn elsewhere(story: &Story, thing: &Thing) -> Vec<(String, Result<String, Not>)> {
    let all = hashes(story, thing);
    // The same list may have come from several folders: it speaks of each that is there.
    let looks = thing.looks.iter().map(|look| look.line).chain(thing.last());
    let known: BTreeSet<(&Path, bool)> = looks.map(starts_at).collect();
    let there = known.iter().filter(|(folder, _)| folder.is_dir()).copied();
    let mut folders: Vec<(&Path, bool)> = there.collect();
    if folders.is_empty() {
        folders.extend(thing.last().map(starts_at));
    }
    let mut seen = Vec::new();
    for (hash, path) in &all {
        let is_whole = Path::new(path).is_absolute();
        for (folder, is_file) in folders.iter().take(if is_whole { 1 } else { usize::MAX }) {
            let there = folder.join(path);
            let is_apart = *is_file && !is_whole && !there.exists();
            let found = if is_apart {
                let why = format!("it is not in {}, and nothing says from where", folder.display());
                Err(Not { exit: Exit::CouldNot, word: "could not look", why })
            } else {
                bytes::open(&there, hash).map(|_| "the same".to_owned()).map_err(not)
            };
            let named = if known.len() > 1 { there.as_path() } else { Path::new(path) };
            let named = named.to_string_lossy().into_owned();
            // A name with a line end in it may not pass for a second line.
            let is_plain = !named.contains(char::is_control);
            seen.push((hash, if is_plain { named } else { format!("{named:?}") }, found));
        }
    }
    // The digits decide, and a path only leads.
    let lacking = seen.iter().filter(|(.., found)| found.is_err()).map(|(hash, ..)| *hash);
    let (own, store) = (with_hashes(story, lacking), &story.shelf.store);
    let own = |hash: &Prefix| {
        let mut own = own.get(hash.short()).into_iter().flatten();
        let one = own.find(|one| bytes::open(&one.path(&store.root), hash).is_ok())?;
        Some(format!("its digits lead to {}", store.cite(one)))
    };
    let seen = seen.into_iter();
    seen.map(|(hash, path, found)| (path, found.or_else(|not| own(hash).ok_or(not)))).collect()
}

/// The folder at which the paths start that a thing speaks of: where the program ran that printed
/// it. Of a list that came as a file, as is said beside it, nobody knows that folder, and mostly
/// it is the one where the list lay.
fn starts_at(line: &Line) -> (&Path, bool) {
    let folder = Path::new(line.get("path"));
    let is_file = !line.get("dated").is_empty();
    (if is_file { folder.parent().unwrap_or(folder) } else { folder }, is_file)
}

/// The last look at some things, and when the last new one of them came; the first moment of
/// all, if there never was one. What a failed command printed is no look, and neither nothing
/// at all is new nor what a command had to say besides.
pub fn last_look<'a, 's: 'a>(
    story: &Story,
    things: impl Iterator<Item = &'a Thing<'s>>,
) -> (Moment, Moment) {
    let (mut look, mut firsts) = (Moment::FIRST, BTreeMap::<&str, Moment>::new());
    for thing in things {
        for one in thing.looks.iter().filter(|one| !one.line.is_no_look()) {
            look = look.max(one.time);
            if one.line.size() > 0 && !story.is_errors(one.line) {
                let first = firsts.entry(&thing.at.file.digits).or_insert(one.time);
                *first = one.time.min(*first);
            }
        }
    }
    (look, firsts.into_values().max().unwrap_or(Moment::FIRST))
}

/// How big something is, in two or three digits.
pub fn size(bytes: u64) -> String {
    let units = [(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "kB")];
    let fits = units.iter().find(|(unit, _)| bytes >= *unit);
    fits.map_or(format!("{bytes} bytes"), |(unit, name)| {
        format!("{}.{} {name}", bytes / unit, bytes % unit * 10 / unit)
    })
}

/// What was told of where something is from, for any eye: of an address not what stands
/// behind `?` or `#`.
pub fn bare(from: &str) -> String {
    let bare = |word: &str| match word.find(['?', '#']).filter(|_| word.contains("://")) {
        Some(at) => format!("{}[...]", word.get(..=at).unwrap_or_default()),
        None => word.to_owned(),
    };
    from.split(' ').map(bare).collect::<Vec<_>>().join(" ")
}

/// Where a thing came from, for any eye: of a command only its program.
pub fn whence(thing: &Thing) -> String {
    let looks = thing.looks.iter().rev().map(|look| look.line).chain(thing.last());
    let known = |line: &&Line| !line.get("from").is_empty() || !line.list("ran").is_empty();
    let Some(line) = looks.into_iter().find(known) else { return String::new() };
    match line.list("ran").first() {
        Some(program) if line.get("from").is_empty() => format!("printed by {program}"),
        _ => format!("from {}", bare(line.get("from"))),
    }
}

/// Something worth knowing of a thing: its key and its value for a program, and the sentence.
/// One of the two may be empty.
pub struct Fact {
    pub key: &'static str,
    pub value: Value,
    pub said: String,
}

impl Fact {
    pub fn new(key: &'static str, value: impl Into<Value>, said: impl Into<String>) -> Fact {
        Fact { key, value: value.into(), said: said.into() }
    }

    /// Whether this speaks against relying on the thing without another look.
    pub fn is_doubt(&self) -> bool {
        matches!(self.key, "wrong" | "exit" | "strange" | "doubt")
    }
}

/// Facts as a program gets them. There may be several doubts.
pub fn keys(facts: &[Fact]) -> Map<String, Value> {
    let known = facts.iter().filter(|fact| !fact.key.is_empty() && fact.key != "doubt");
    let mut keys: Map<_, _> = known.map(|fact| (fact.key.to_owned(), fact.value.clone())).collect();
    let doubts = facts.iter().filter(|fact| fact.key == "doubt").map(|fact| fact.value.clone());
    keys.insert("doubts".to_owned(), doubts.collect());
    keys
}

/// All that is worth knowing of a thing before somebody relies on it, spoken of by this name.
pub fn facts<'s>(story: &Story<'s>, thing: &Thing<'s>, name: &str) -> Vec<Fact> {
    let (mut facts, path) = (Vec::new(), thing.at.to_string());
    let mut tell = |key, value: Value, said: String| facts.push(Fact::new(key, value, said));
    if let Some(not) = lies(story, thing) {
        tell("bytes", not.word.into(), not.why);
    }
    if let Some((line, wrong)) = thing.wrong.last() {
        let (of, on, why) = (line.at.short(), wrong.at.short(), wrong.get("why"));
        // Of a thing that came another time too, only that hand-over is wrong.
        let (key, of) = if thing.is_mistake() {
            ("wrong", "it was".to_owned())
        } else {
            ("", format!("its hand-over of {of} was"))
        };
        tell(key, why.into(), format!("{of} called a mistake on {on}: {why}"));
    }
    if let Some(line) = thing.last() {
        let errors = Original::read(line.get("errors")).map(|at| story.shelf.store.cite(at));
        if let Some(cite) = errors {
            tell(
                "errors",
                cite.as_str().into(),
                format!("the command that printed it wrote errors too: {cite}"),
            );
        }
        if thing.failed() {
            tell("exit", line.keys().remove("exit").unwrap_or_default(), line.end());
        }
    }
    for (_, what) in story.strange.iter().filter(|(line, _)| line.get("file") == path) {
        tell("strange", what.as_str().into(), format!("a newer evid wrote of it {what}"));
    }
    if let Some(newer) = story.newer(thing, name) {
        let (cite, of) = (story.cite(newer), newer.time().short());
        let but = lies(story, newer).map(|not| format!(", but {}", not.why)).unwrap_or_default();
        tell("newer", cite.as_str().into(), format!("the newest version is {cite}, of {of}{but}"));
    }
    let tried = story.failed_last(&thing.at.place, name);
    if let Some(tried) = tried.filter(|tried| tried.at != thing.at && !thing.is_mistake()) {
        let (cite, on) = (story.cite(tried), tried.time().short());
        tell("tried", cite.as_str().into(), format!("tried again on {on}, and not got: {cite}"));
    }
    if thing.last().is_none() {
        let yet = if story.shelf.is_in_work { " yet, and an evid is at work" } else { "" };
        // One that nobody could read may well tell of it.
        let is_read = story.shelf.missed_in(&thing.at.place).is_empty();
        let (word, of) =
            if is_read { ("none", "") } else { ("could not look", " that could be read") };
        tell("note", word.into(), format!("no note{of} tells of it{yet}"));
    }
    for doubt in doubts(story, thing, name) {
        tell("doubt", doubt.as_str().into(), format!("doubt: {doubt}"));
    }
    facts
}

fn doubts(story: &Story, thing: &Thing, name: &str) -> Vec<String> {
    let Some(last) = thing.looks.last() else { return Vec::new() };
    let mut all = Vec::new();
    if thing.size() == 0 {
        all.push("it is empty".to_owned());
    } else if thing.size().is_multiple_of(PIECE) && last.line.get("dated").is_empty() {
        all.push(format!("it ends at a multiple of {PIECE} bytes, as a stream does that was cut"));
    }
    // What is relied on now is what was relied on last.
    let quoted = thing.looks.iter().rev().map(|look| (look.line, look.line.list("quote")));
    let quoted = quoted.into_iter().find(|(_, words)| !words.is_empty());
    if let Some((line, quotes)) = quoted.filter(|_| thing.is_here()) {
        let words = view::open(&story.shelf.store, &story.path(thing), &thing.at);
        let doubt = words.as_ref().map_or("", |words| words.doubt);
        let text = words.and_then(|words| {
            let units = words.units;
            Ok(Text { words: view::all(words)?, units, is_made: false, doubt })
        });
        for words in quotes.iter().map(String::as_str) {
            match text.as_ref().map(|text| quote(text, words)) {
                Ok(Quote::There(..)) => {}
                Ok(_) if view::in_data(&story.path(thing), &thing.at, words).is_some() => {
                    all.push(only_data(words));
                }
                Ok(_) if doubt.is_empty() => {
                    all.push(format!("words relied on are not in it: {words:?}"));
                }
                Ok(_) => all.push(format!("words relied on, {words:?}: {doubt}")),
                Err(why) => all.push(format!("words relied on, {words:?}: {}", why.why())),
            }
            all.extend(echo(line, words));
        }
    }
    let is_day =
        |thing: &Thing| thing.looks.last().is_some_and(|look| is_day(look.line.get("when")));
    let others = story.versions(&thing.at.place, name);
    let is_near = |other: &&&Thing| {
        let is_same_day = other.time().is_same_day(&last.time);
        other.at != thing.at && is_same_day && (is_day(thing) || is_day(other))
    };
    if let Some(other) = others.iter().find(is_near) {
        let which = story.cite(other);
        all.push(format!("which is newer cannot be told, only the day is known: {which}"));
    }
    for twin in story.with_digits(&thing.at.file.digits).filter(|twin| twin.at != thing.at) {
        let cite = story.cite(twin);
        if let Some((_, wrong)) = twin.wrong.last().filter(|_| twin.is_mistake()) {
            all.push(format!("the same bytes are a mistake at {cite}: {}", wrong.get("why")));
        } else if twin.failed() && !thing.failed() && thing.size() > 0 {
            all.push(format!("the same bytes were printed by a command that failed: {cite}"));
        }
    }
    all
}

/// Words that a page carries for its scripts alone.
pub fn only_data(words: &str) -> String {
    format!(
        "words relied on stand only in the data of the page, where a reader may not see them: {words:?}"
    )
}

/// Words that stand in the command itself may be there only because it was asked for them.
pub fn echo(line: &Line, words: &str) -> Option<String> {
    let is_echo = line.list("ran").iter().any(|part| folded(part).contains(&folded(words)));
    is_echo.then(|| format!("words relied on stand in the command itself: {words:?}"))
}

/// What a reader sees first.
pub fn first_words(story: &Story, thing: &Thing) -> String {
    if thing.size() == 0 {
        return "nothing in it".to_owned();
    }
    let words = view::open(&story.shelf.store, &story.path(thing), &thing.at);
    let head = words.and_then(|words| {
        let mut head = Vec::new();
        let read = words.text.take(4096).read_to_end(&mut head);
        read.map_err(|why| NoWords::Unread(why.to_string())).map(|_| head)
    });
    match head {
        Ok(head) => {
            let words = squeezed(&String::from_utf8_lossy(&head));
            format!("beginning with: {}", words.chars().take(80).collect::<String>())
        }
        Err(why) => format!("not read as text: {}", why.why()),
    }
}

/// Other things that came from the same source: the latest of them, each with whether it has
/// the same bytes. Those at the paths in `known` are spoken of already.
pub fn siblings(story: &Story, thing: &Thing, known: &BTreeSet<String>) -> Option<String> {
    let from = thing.last().map(|line| line.get("from")).filter(|from| !from.is_empty())?;
    let is_same = |other: &&Thing| {
        let is_other = (&other.at.place, other.name()) != (&thing.at.place, thing.name());
        let is_new = is_other && !known.contains(&other.at.to_string());
        is_new && other.last().is_some_and(|line| line.get("from") == from)
    };
    let mut all: Vec<&Thing> = story.things.iter().filter(is_same).collect();
    all.sort_by_key(|other| Reverse(other.order()));
    let one = |other: &&Thing| {
        let is_same = other.at.file.digits == thing.at.file.digits;
        let same = if is_same { "the same bytes" } else { "other bytes" };
        format!("{}, {same}", story.cite(other))
    };
    let some = all.iter().take(SIBLINGS).map(one).collect::<Vec<_>>().join("; ");
    (!all.is_empty()).then(|| format!("{} more came {}: {some}", all.len(), whence(thing)))
}

/// A thing in one line: its citation, when it came, how big it is, where it is from, and what
/// is worth knowing of it by this name; but not which one is newer, as that one mostly stands
/// beside it.
pub fn row<'s>(story: &Story<'s>, thing: &Thing<'s>, name: &str) -> Row {
    let (cite, whence) = (story.cite(thing), whence(thing));
    let mut keys = thing.last().map(Line::keys).unwrap_or_default();
    keys.insert("file".to_owned(), thing.at.to_string().into());
    keys.retain(|key, _| key != "from" && key != "ran" && key != "id" && key != "kind");
    keys.insert("cite".to_owned(), cite.as_str().into());
    if let Some((key, value)) = whence.split_once(' ') {
        let key = if key == "from" { key } else { "ran" };
        keys.insert(key.to_owned(), value.trim_start_matches("by ").into());
    }
    let mut said = vec![cite];
    if thing.last().is_some() {
        said.extend([thing.time().short(), size(thing.size()), whence]);
    }
    if let Lies::Moved(path) = &thing.lies {
        let path = story.shelf.store.root.join(path);
        keys.insert("lies".to_owned(), path.to_string_lossy().into());
    }
    let facts = facts(story, thing, name);
    keys.extend(self::keys(&facts));
    said.extend(facts.into_iter().filter(|fact| fact.key != "newer").map(|fact| fact.said));
    said.retain(|some| !some.is_empty());
    Row { text: said.join("  "), keys }
}
