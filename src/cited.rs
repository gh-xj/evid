//! `evid check TEXT...`: follows the citations in texts. Does each of them open, and do the
//! words that stand behind it stand in it? What else is worth knowing is said beside.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::answer::{Answer, Missed, Row, many, once};
use crate::args::Asked;
use crate::bytes::{self, is_placeholder};
use crate::cite::{self, Cite, Found, Kind, Words, quoted};
use crate::intake::Files;
use crate::name::{Original, Place};
use crate::shelf::Shelf;
use crate::store::{FOLDER, Store};
use crate::story::{Story, Thing};
use crate::surface::TEXT;
use crate::tell::{Fact, echo, elsewhere, facts, keys, opened};
use crate::text::{UNREAD, Units, some_lines, written};
use crate::words::{Quote, quote};
use crate::{Exit, each, view, what};

/// So many citations without words are named to a person; more are only counted.
const NAMED: usize = 20;
/// A file that is longer is not read as a text.
const LONG: u64 = 512 << 20;

/// A text that was read, and what in it could be a citation.
struct Text {
    name: String,
    /// The folder where it really lies: there its citations start.
    folder: PathBuf,
    found: Vec<Found>,
    web: Vec<String>,
}

/// What came of one citation: of its bytes, and of its words.
struct Followed {
    exit: Exit,
    bytes: &'static str,
    words: Held,
    facts: Vec<Fact>,
}

/// Whether words stand in an original. `why` says why not, and nothing of what the original
/// says: that is `shown`, for whoever asks for it.
pub struct Held {
    pub exit: Exit,
    word: &'static str,
    why: String,
    shown: Vec<String>,
}

impl Held {
    fn new(exit: Exit, word: &'static str, why: impl Into<String>) -> Held {
        Held { exit, word, why: why.into(), shown: Vec::new() }
    }

    /// The same in words; with what the original says, if that is asked for.
    pub fn text(&self, is_asked: Shown) -> String {
        let places = if self.word == "there" { self.shown.len() } else { 0 };
        let places = if places > 1 { format!(", in {places} places") } else { String::new() };
        let why = if self.why.is_empty() { String::new() } else { format!(": {}", self.why) };
        let shown = self.shown.iter().filter(|_| is_asked == Shown::Yes);
        let shown: String = shown.map(|text| format!("\n    {text}")).collect();
        format!("words {}{places}{why}{shown}", self.word)
    }
}

/// Whether what an original says is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Yes,
    No,
}

type Stories<'a, 's> = BTreeMap<&'a Path, Story<'s>>;

pub fn run(asked: &Asked<'_>) -> Answer {
    let (mut texts, files) = match understood(&asked.all()) {
        Ok(understood) => understood,
        Err(answer) => return answer,
    };
    let (mut missed, mut said, mut mute) = (files.missed, Vec::new(), 0);
    let mut rows = Vec::new();
    for (path, what) in files.passed {
        said.push((format!("not read, it is {what}"), path.display().to_string()));
    }
    // Each file once, however many of the paths lead to it.
    let real = files.found.into_iter().map(|(path, _)| (fs::canonicalize(&path), path));
    let real: BTreeMap<PathBuf, PathBuf> =
        real.map(|(real, path)| (real.unwrap_or(path.clone()), path)).collect();
    let real: Vec<(PathBuf, PathBuf)> = real.into_iter().collect();
    for ((_, path), text) in real.iter().zip(each(&real, |(real, path)| of_file(real, path))) {
        match text {
            Ok(Some(text)) => texts.push(text),
            Ok(None) => mute += 1,
            Err(why) => missed.push(Missed::new(path.display(), why)),
        }
    }
    texts.sort_by(|a, b| a.name.cmp(&b.name));
    let shelves = shelves(&texts);
    let stories = shelves.iter().map(|(at, shelf)| (at.as_path(), Story::of(shelf))).collect();
    let mut cites = Vec::new();
    for text in &texts {
        for one in &text.found {
            let at = format!("{}:{}", text.name, one.line);
            match &one.kind {
                Kind::NotWhole(path) => {
                    let why = "not checked: it names no original, which has 16 digits";
                    said.push((why.to_owned(), format!("{at} {path}")));
                    rows.push(json!({"at": at, "cite": null, "path": path}));
                }
                // Sixteen zeros are an example.
                Kind::Cite(cite) if cite.file.digits.bytes().all(|digit| digit == b'0') => {}
                Kind::Cite(cite) => cites.push((at, text, cite, &one.words)),
            }
        }
        if !text.found.iter().any(|one| matches!(one.kind, Kind::Cite(_))) {
            said.push(("no citation is in it".to_owned(), text.name.clone()));
            rows.push(json!({"at": text.name, "cite": null}));
        }
    }
    let follow = |(at, text, cite, words): &(String, &Text, &Cite, &Words)| {
        let one = follow(&stories, &text.folder, cite, words)?;
        Some((at.clone(), cite.path(), one))
    };
    // Digits alone that nothing here has are no citation: of these nothing came.
    let followed = each(&cites, follow).into_iter().flatten().collect();
    let mut answer = verdict(asked, texts.len(), followed, said);
    answer.aside.extend((mute > 0).then(|| format!("no text: {}", many(mute, "file"))));
    let web = web(&texts, &stories);
    let none =
        web.iter().map(|(web, _)| ("nothing stored came from it".to_owned(), web.to_string()));
    answer.aside.extend(once(none));
    let web = web.into_iter().map(|(web, at)| json!({"at": at, "cite": null, "from": web}));
    answer.also(rows.into_iter().chain(web));
    answer.missing(missed, Exit::Yes)
}

/// Counts what came of all citations, and gives a line to each that does not hold.
fn verdict(
    asked: &Asked<'_>,
    files: usize,
    followed: Vec<(String, String, Followed)>,
    mut said: Vec<(String, String)>,
) -> Answer {
    let count =
        |is: &dyn Fn(&Followed) -> bool| followed.iter().filter(|(.., one)| is(one)).count();
    let (all, bad) = (followed.len(), count(&|one| one.exit == Exit::No));
    let held = |word: &str| count(&|one| one.words.word == word);
    let is_asked = if asked.has(&TEXT) { Shown::Yes } else { Shown::No };
    let open = count(&|one| matches!(one.bytes, "good" | "moved"));
    let (names, files) = (asked.all(), many(files, "file"));
    let names = if names.len() > 3 { many(names.len(), "text") } else { names.join(", ") };
    let (exit, first) = if all == 0 {
        (Exit::CouldNot, format!("nothing to check: no citation in {names}, {files}"))
    } else {
        let (there, none) = (held("there"), held("none given"));
        let words = format!("words there: {there}, no words given: {none}");
        let doubtful = count(&|one| one.facts.iter().any(Fact::is_doubt));
        let doubt =
            if doubtful > 0 { format!(", with a doubt: {doubtful}") } else { String::new() };
        let all = many(all, "citation");
        let first = format!("{names}, {files}: {all}; open: {open}, {words}{doubt}");
        (if bad > 0 { Exit::No } else { Exit::Yes }, first)
    };
    let mute = followed.iter().filter(|(.., one)| one.words.word == "none given");
    let mute: Vec<&String> = mute.map(|(at, ..)| at).collect();
    if mute.len() <= NAMED {
        said.extend(mute.into_iter().map(|at| ("no words stand behind it".to_owned(), at.clone())));
    } else {
        said.push((
            "no words stand behind them (--json names each)".to_owned(),
            many(mute.len(), "citation"),
        ));
    }
    let (mut rows, mut missed) = (Vec::new(), Vec::new());
    for (at, cite, one) in followed {
        let facts = one.facts.iter().filter(|fact| !fact.said.is_empty());
        said.extend(facts.map(|fact| (fact.said.clone(), at.clone())));
        let Held { word, why, shown, .. } = &one.words;
        let what = match one.bytes {
            "good" | "moved" => one.words.text(is_asked),
            bytes => format!("{bytes}: {why}"),
        };
        let is_told = one.exit == Exit::No || is_asked == Shown::Yes && !shown.is_empty();
        let line = if is_told { format!("{at}  {cite}  {what}") } else { String::new() };
        if one.exit == Exit::CouldNot {
            missed.push(Missed::new(format!("{at}  {cite}"), why));
        }
        let mut row = Row::new(line, keys(&one.facts).into());
        let places = if *word == "there" { shown.len() } else { 0 };
        let shown = if is_asked == Shown::Yes { shown.as_slice() } else { &[] };
        for (key, value) in [
            ("at", at.into()),
            ("cite", cite.into()),
            ("bytes", one.bytes.into()),
            ("words", Value::from(*word)),
            ("why", why.as_str().into()),
            ("places", places.into()),
            ("text", shown.into()),
        ] {
            let is_empty = value == "" || value == 0 || value == json!([]);
            row.keys.extend((!is_empty).then(|| (key.to_owned(), value)));
        }
        rows.push(row);
    }
    let answer = Answer { rows, aside: once(said), ..Answer::new(exit, Some(first)) };
    answer.missing(missed, Exit::Yes)
}

/// Finds out what the words of the command line mean: files, a text from standard input, or
/// a citation that is itself the text, perhaps with its words as the next one.
fn understood(words: &[&str]) -> Result<(Vec<Text>, Files), Answer> {
    let folder = what::here()?;
    let (mut texts, mut files) = (Vec::new(), Files::default());
    let mut words = words.iter().copied().peekable();
    while let Some(word) = words.next() {
        let (path, text) = (Path::new(word), cite::standing(word));
        let found = cite::find(&text);
        let is_cite = matches!(found.as_slice(), [Found { kind: Kind::Cite(_), .. }]);
        let is_inside = path.components().any(|part| part.as_os_str() == FOLDER);
        let place = || {
            Some(what::spot(word).ok()?).filter(|spot| {
                (is_inside || !path.exists()) && spot.place.folder(&spot.store.root).is_dir()
            })
        };
        if word == "-" {
            let mut text = Vec::new();
            let read = io::stdin().lock().read_to_end(&mut text);
            read.map_err(|why| Answer::unseen(format!("standard input: {why}")))?;
            let text = written(&text).unwrap_or_default();
            texts.push(Text::new("standard input", &folder, &text));
        } else if is_cite && (is_inside || !path.exists()) {
            // A shell takes the marks off words that stand alone.
            let is_bare = found.iter().all(|one| one.words == Words::None);
            let is_said = |next: &&str| {
                is_bare && *next != "-" && !Path::new(next).exists() && cite::read(next).is_none()
            };
            let said = words.next_if(is_said).map(|said| format!(" {}", quoted(said)));
            let text = format!("{text}{}", said.unwrap_or_default());
            texts.push(Text::new("the command line", &folder, &text));
        } else if let Some(spot) = place() {
            let place = what::shell_path(&spot.place.folder(&spot.store.root));
            return Err(Answer::refused(format!("this is a place: write evid check --in {place}")));
        } else {
            files.find(path, &Place::default());
        }
    }
    Ok((texts, files))
}

impl Text {
    fn new(name: impl ToString, folder: &Path, text: &str) -> Text {
        let is_end = |c: char| c.is_whitespace() || "<>\"'`()[]{}|\\^，。、；」”）".contains(c);
        let starts = text.match_indices("http").filter_map(|(at, _)| text.get(at..));
        let web = starts.filter(|web| web.starts_with("http://") || web.starts_with("https://"));
        let web = web.filter_map(|web| web.split(is_end).next());
        let web =
            web.map(|web| web.trim_end_matches(['.', ',', ';', ':', '!', '?', '*']).to_owned());
        let (name, folder, found) = (name.to_string(), folder.to_owned(), cite::find(text));
        Text { name, folder, found, web: web.collect() }
    }
}

/// Reads one file. `None`: it is no text.
fn of_file(real: &Path, path: &Path) -> Result<Option<Text>, String> {
    let seen = fs::metadata(real).map_err(|why| why.to_string())?;
    if is_placeholder(&seen) {
        return Err(bytes::ELSEWHERE.to_owned());
    }
    if seen.len() > LONG {
        return Err("it is too long to be read as a text".to_owned());
    }
    let bytes = fs::read(real).map_err(|why| why.to_string())?;
    let folder = real.parent().unwrap_or(Path::new(""));
    Ok(written(&bytes).map(|text| Text::new(path.display(), folder, &text)))
}

/// The stores that a citation in this folder may mean, the nearest first. Digits that stand
/// alone may be of any above it, or of the one at home.
fn stores(cite: &str, folder: &Path) -> Vec<Store> {
    let mut stores = Store::at(if cite.is_empty() { FOLDER } else { cite }, folder);
    stores.extend(Store::home().filter(|_| cite.is_empty()));
    stores
}

/// Reads all stores that the texts may mean.
fn shelves(texts: &[Text]) -> BTreeMap<PathBuf, Shelf> {
    let mut ways: BTreeSet<(&Path, &str)> = BTreeSet::new();
    for text in texts {
        let cites = text.found.iter().filter_map(|one| match &one.kind {
            Kind::Cite(cite) => Some(cite.store.as_str()),
            Kind::NotWhole(_) => None,
        });
        ways.extend(cites.chain([""]).map(|store| (text.folder.as_path(), store)));
    }
    let mut shelves = BTreeMap::new();
    for store in ways.into_iter().flat_map(|(folder, cite)| stores(cite, folder)) {
        if store.root.is_dir() {
            shelves.entry(store.root.clone()).or_insert_with(|| Shelf::read(&store));
        }
    }
    shelves
}

/// Follows one citation from this folder. `None`: digits that nothing here has.
fn follow(stories: &Stories, folder: &Path, cite: &Cite, words: &Words) -> Option<Followed> {
    let original = Original { place: Place::there(&cite.place), file: cite.file.clone() };
    let stores = stores(&cite.store, folder);
    let ways = stores.iter().filter_map(|store| stories.get(store.root.as_path()));
    let ways: Vec<&Story> = ways.collect();
    let not = |exit, bytes, why: &str, facts| {
        let word = if *words == Words::None { "none given" } else { "could not look" };
        Some(Followed { exit, bytes, words: Held::new(exit, word, why), facts })
    };
    let found = ways.iter().find_map(|story| Some((*story, story.meant_by(&original)?)));
    let Some((story, thing)) = found else {
        let is_unseen = ways.iter().any(|story| !story.shelf.missed.is_empty());
        let why = match (ways.is_empty(), is_unseen) {
            // Digits alone are a citation only if something here has them.
            _ if cite.store.is_empty() => return None,
            (true, _) if cite.store == FOLDER => "no .evid is above this text",
            (true, _) => "there is no such store",
            (_, true) => "a part of the store could not be read",
            (false, false) => {
                let why = "no original there has these digits";
                return not(Exit::No, "never stored", why, Vec::new());
            }
        };
        return not(Exit::CouldNot, "could not look", why, Vec::new());
    };
    // Whether its bytes are there is the answer itself, and no fact beside it.
    let mut facts = facts(story, thing, story.name_as(thing, ""));
    facts.retain(|fact| fact.key != "bytes");
    if let Some(newer) = facts.iter_mut().find(|fact| fact.key == "newer") {
        let still = still(story, thing, cite, words);
        newer.said.push_str(still.map_or("", |(said, _)| said));
        let is_gone = still.is_some_and(|(_, stands)| !stands);
        let gone = "what is relied on is not in the newest version";
        facts.extend(is_gone.then(|| Fact::new("doubt", gone, "")));
    }
    let there = match opened(story, thing) {
        Ok(one) => one.path,
        Err(gone) => return not(gone.exit, gone.word, &gone.why, facts),
    };
    let (means, way) = way(story, &original, &there);
    facts.push(Fact::new("means", story.shelf.store.cite(&there), means));
    match words {
        Words::None => {}
        Words::Some(words) => {
            let echo = thing.last().and_then(|line| echo(line, words));
            let echo = echo.map(|echo| Fact::new("doubt", echo.as_str(), format!("doubt: {echo}")));
            facts.extend(echo);
        }
        Words::Open => {}
    }
    let words = relied(&story.shelf.store.root.join(there), &thing.at, cite.lines, words);
    let mut exit = words.exit;
    for (path, not) in elsewhere(story, thing) {
        let (ends, why) = not.map_or((Exit::Yes, "the same".to_owned()), |not| (not.exit, not.why));
        facts.push(Fact::new("", Value::Null, format!("it speaks of {path}: {why}")));
        exit = if exit == Exit::Yes { ends } else { exit };
    }
    Some(Followed { exit, bytes: way, words, facts })
}

/// How a citation leads to the path where the bytes lie: in words, and in one for a program.
fn way(story: &Story, original: &Original, there: &str) -> (String, &'static str) {
    let (path, cite) = (original.to_string(), story.shelf.store.cite(there));
    if path == there {
        (String::new(), "good")
    } else if path == original.file.digits {
        (format!("in full {cite}"), "good")
    } else {
        let is_harmed = story.shelf.files.contains(original);
        let what = if is_harmed { "other bytes lie" } else { "nothing lies" };
        (format!("{what} at that path; its digits lead to {cite}"), "moved")
    }
}

/// Whether what stands behind a citation holds: its lines, and its words.
fn relied(path: &Path, at: &Original, lines: Option<(usize, usize)>, words: &Words) -> Held {
    let has_lines = |lines| {
        let bytes = bytes::read(path, &at.file.prefix()).unwrap_or_default();
        let (some, count) = some_lines(&bytes, lines);
        !some.is_empty() && lines.1 <= count
    };
    match words {
        _ if !lines.is_none_or(has_lines) => Held::new(Exit::No, "absent", "it has no such line"),
        Words::None => Held::new(Exit::Yes, "none given", ""),
        Words::Open => {
            let why = "the quotation marks behind it never close";
            Held::new(Exit::CouldNot, "could not look", why)
        }
        Words::Some(words) => held(path, at, lines, words),
    }
}

/// Whether words stand in the original at this path, in those of its lines that are named.
pub fn held(path: &Path, at: &Original, lines: Option<(usize, usize)>, words: &str) -> Held {
    let text = |lines| view::fresh(path, at, lines);
    let there = match text(lines) {
        Err(why) => return Held::new(Exit::CouldNot, "could not look", why.why()),
        Ok(text) => text,
    };
    let is_there = |text: &_, words: &str| matches!(quote(text, words), Quote::There(_));
    let not = |word, why: String, shown| Held { shown, ..Held::new(Exit::No, word, why) };
    match quote(&there, words) {
        Quote::There(shown) => Held { shown, ..Held::new(Exit::Yes, "there", "") },
        Quote::Nearly(near) => {
            let why = "capitals, width or marks differ (--text shows it)";
            not("nearly", why.to_owned(), vec![near])
        }
        Quote::Absent(near) => {
            // They may stand in what nothing here reads.
            let unread = there.words.lines().find(|line| line.ends_with(UNREAD));
            let unread = unread.filter(|_| there.units == Units::Letters).unwrap_or(there.doubt);
            if !unread.is_empty() {
                return Held::new(Exit::CouldNot, "could not look", unread);
            }
            let some = words.lines().map(str::trim).filter(|line| !line.is_empty());
            let gone: Vec<&str> = some.clone().filter(|line| !is_there(&there, line)).collect();
            let all = lines.and_then(|_| text(None).ok());
            let why = if all.is_some_and(|all| is_there(&all, words)) {
                "they stand in it, but not in that line".to_owned()
            } else if gone.is_empty() {
                "each line of them is in it, but not one behind the other".to_owned()
            } else if some.count() > 1 {
                format!("not in it: {gone:?}")
            } else if near.is_some() {
                "--text shows what is nearest".to_owned()
            } else {
                "nothing in it is like them".to_owned()
            };
            not("absent", why, near.into_iter().collect())
        }
    }
}

/// Whether what a citation relies on still stands in the newest version: in words, and as a yes
/// or no.
fn still<'s>(
    story: &Story<'s>,
    thing: &Thing<'s>,
    cite: &Cite,
    words: &Words,
) -> Option<(&'static str, bool)> {
    let of = |thing: &Thing, lines| view::fresh(&story.path(thing), &thing.at, lines).ok();
    let newer = story.newer(thing, story.name_as(thing, ""))?;
    let (new, old) = (of(newer, None)?, of(thing, None)?.words);
    let relied = match (words, cite.lines) {
        (Words::Some(words), _) => words.clone(),
        (Words::None | Words::Open, Some(lines)) => of(thing, Some(lines))?.words,
        (Words::None | Words::Open, None) => old.clone(),
    };
    Some(match quote(&new, &relied) {
        _ if new.words == old => (", and a reader sees the same in it", true),
        Quote::There(..) => (", and what is relied on still stands in it", true),
        Quote::Nearly(_) | Quote::Absent(_) => {
            (", and what is relied on no longer stands in it", false)
        }
    })
}

/// The web addresses in the texts from which nothing came that is stored, each once, with the
/// first text that has it.
fn web<'t>(texts: &'t [Text], stories: &Stories) -> Vec<(&'t str, &'t str)> {
    let bare = |web: &str| {
        let web = web.split('#').next().unwrap_or_default().trim_end_matches('/');
        web.split_once("://").map_or(web, |(_, rest)| rest).to_owned()
    };
    let lines = stories.values().flat_map(|story| &story.shelf.lines);
    let known: BTreeSet<String> =
        lines.flat_map(|noted| noted.line.get("from").split_whitespace().map(bare)).collect();
    let mut all: BTreeMap<&str, &str> = BTreeMap::new();
    for (text, web) in texts.iter().flat_map(|text| text.web.iter().map(move |web| (text, web))) {
        all.entry(web).or_insert(&text.name);
    }
    all.into_iter().filter(|(web, _)| !known.contains(&bare(web))).collect()
}
