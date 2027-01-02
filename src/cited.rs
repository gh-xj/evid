//! `evid check TEXT...`: follows the citations in texts. Does each of them open, and do the
//! words that stand behind it stand in it? What else is worth knowing is said beside.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt::Display;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::answer::{Answer, Missed, Row, many, once};
use crate::args::Asked;
use crate::bytes::{self, is_placeholder};
use crate::cite::{self, Cite, Found, Kind, STORE, Words, quoted};
use crate::intake::Files;
use crate::listed::{self, Listed, Looked};
use crate::name::{Original, Place, is_digits};
use crate::scope::{Scope, bare};
use crate::shelf::Shelf;
use crate::store::{FOLDER, Lead, Store, root_of, up};
use crate::story::{Story, Thing};
use crate::surface::TEXT;
use crate::tell::{Fact, Not, echo, facts, keys, only_data, opened};
use crate::text::{Rest, some_lines, unread, written};
use crate::words::{PARTED, Quote, named, quote};
use crate::{Exit, each, view, what};

/// So many citations without words are named to a person; more are only counted.
const NAMED: usize = 20;
/// Texts with such a name are tables.
const TABLES: [&str; 2] = ["csv", "tsv"];
/// How a text is called that stands in the command line, and how long one is that is not repeated.
const LINE: &str = "the command line";
const NAME: usize = 200;
/// What is said of words that no reader may ever have seen.
const DATA: &str = ", only in the data of the page, where a reader may not see them";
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
    /// The store that has it, if one does.
    store: String,
    bytes: &'static str,
    words: Relied,
    facts: Vec<Fact>,
}

/// What came of all words that stand behind a citation: of the worst of them, and of each.
struct Relied {
    exit: Exit,
    word: &'static str,
    why: String,
    each: Vec<(String, Held)>,
}

impl Relied {
    /// One answer for all.
    fn new(exit: Exit, word: &'static str, why: &str) -> Relied {
        Relied { exit, word, why: why.to_owned(), each: Vec::new() }
    }

    fn of(each: Vec<(String, Held)>) -> Relied {
        // One that does not hold is a no, whatever could not be looked at; and one that is not there
        // is worse than one that nearly is.
        let rank = |held: &Held| (held.exit == Exit::No, held.exit, held.word == "absent");
        let worst = each.iter().max_by_key(|(_, held)| rank(held));
        let (exit, word) =
            worst.map_or((Exit::Yes, "none given"), |(_, held)| (held.exit, held.word));
        let not = each.iter().filter(|(_, held)| !held.why.is_empty());
        let why = |(words, held): &(String, Held)| {
            if each.len() > 1 {
                format!("{}: {}", named(words), held.why)
            } else {
                held.why.clone()
            }
        };
        let why = not.map(why).collect::<Vec<_>>().join("; ");
        Relied { exit, word, why, each }
    }

    /// The same in words: of several quotes a line for each, but of those that hold only if what
    /// the original says is asked for.
    fn text(&self, is_asked: Shown) -> String {
        match self.each.as_slice() {
            [] if self.why.is_empty() => format!("words {}", self.word),
            [] => format!("words {}: {}", self.word, self.why),
            [(_, held)] => held.text(is_asked),
            each => {
                let told =
                    |(_, held): &&(String, Held)| held.exit != Exit::Yes || is_asked == Shown::Yes;
                let line = |(words, held): &(String, Held)| {
                    format!("\n  {}: {}", quoted(words), held.text(is_asked))
                };
                let lines: String = each.iter().filter(told).map(line).collect();
                format!("words {}{lines}", self.word)
            }
        }
    }

    /// Each quote for a program.
    fn quotes(&self, is_asked: Shown) -> Value {
        let one = |(words, held): &(String, Held)| {
            let mut keys = json!({"quote": words, "words": held.word});
            let shown = if is_asked == Shown::Yes { held.shown.as_slice() } else { &[] };
            if let Value::Object(keys) = &mut keys {
                keys.extend((held.places() > 0).then(|| ("places".into(), held.places().into())));
                keys.extend(
                    (!held.why.is_empty()).then(|| ("why".into(), held.why.as_str().into())),
                );
                keys.extend((!shown.is_empty()).then(|| ("text".into(), shown.into())));
            }
            keys
        };
        self.each.iter().map(one).collect()
    }
}

/// Whether words stand in an original. `why` says why not, and nothing of what the original
/// says: that is `shown`, for whoever asks for it.
pub struct Held {
    pub exit: Exit,
    word: &'static str,
    why: String,
    shown: Vec<String>,
    /// They stand only in what a page carries for its scripts.
    is_data: bool,
}

impl Held {
    fn new(exit: Exit, word: &'static str, why: impl Into<String>) -> Held {
        Held { exit, word, why: why.into(), shown: Vec::new(), is_data: false }
    }

    /// In how many places they stand.
    fn places(&self) -> usize {
        if self.word == "there" { self.shown.len() } else { 0 }
    }

    /// The same in words; with what the original says, if that is asked for.
    pub fn text(&self, is_asked: Shown) -> String {
        let places = self.places();
        let mut places = if places > 1 { format!(", in {places} places") } else { String::new() };
        places.push_str(if self.is_data { DATA } else { "" });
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
    let (mut missed, mut mute, mut sorted) = (files.missed, 0, Sorted::default());
    for (path, what) in files.passed {
        sorted.say(&format!("not read, it is {what}"), path.display());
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
    for text in &texts {
        sorted.sort(text);
    }
    let looked = Looked::default();
    let follow = |(at, text, cite, words): &(String, &Text, &Cite, &Words)| {
        let one = follow((&stories, &looked), &text.folder, cite, words)?;
        Some((at.clone(), cite.path(), one))
    };
    // Digits alone that nothing here has are no citation: of these nothing came.
    let followed = each(&sorted.cites, follow).into_iter().flatten().collect();
    let mut answer = verdict(asked, (texts.len(), sorted.cut.len()), followed, sorted.said);
    answer.aside.extend((mute > 0).then(|| format!("no text: {}", many(mute, "file"))));
    let web = web(&texts, &stories);
    let none =
        web.iter().map(|(web, _)| ("nothing stored came from it".to_owned(), web.to_string()));
    answer.aside.extend(once(none));
    let web = web.into_iter().map(|(web, at)| json!({"at": at, "cite": null, "from": web}));
    let rows: Vec<Row> = sorted.rows.into_iter().chain(web).map(Row::unsaid).collect();
    missed.extend(sorted.cut);
    answer.with(rows).missing(missed, Exit::Yes)
}

/// What stands in the texts: citations to follow, those that are not whole, and what is said of
/// all else.
#[derive(Default)]
struct Sorted<'t> {
    cites: Vec<(String, &'t Text, &'t Cite, &'t Words)>,
    cut: Vec<Missed>,
    rows: Vec<Value>,
    said: Vec<(String, String)>,
}

impl<'t> Sorted<'t> {
    fn say(&mut self, what: &str, of: impl Display) {
        self.said.push((what.to_owned(), of.to_string()));
    }

    fn sort(&mut self, text: &'t Text) {
        let mut known = BTreeMap::new();
        for one in &text.found {
            let at = format!("{}:{}", text.name, one.line);
            match &one.kind {
                Kind::Other(path) if is_cut(text, one, path, &mut known) => {
                    let why = "a citation that is not whole: an original has 16 digits";
                    self.cut.push(Missed::new(format!("{at} {path}"), why));
                    self.rows.push(json!({"at": at, "cite": null, "path": path, "why": why}));
                }
                Kind::Other(path) => {
                    let what = "no citation, only a place, or a file of evid's own";
                    self.say(what, format!("{at} {path}"));
                    self.rows.push(json!({"at": at, "cite": null, "place": path}));
                }
                Kind::Cite(cite) if cite.file.digits.bytes().all(|digit| digit == b'0') => {
                    let (path, why) = (cite.path(), "not checked: sixteen zeros are an example");
                    self.say(why, format!("{at} {path}"));
                    self.rows.push(json!({"at": at, "cite": null, "path": path, "why": why}));
                }
                Kind::Cite(cite) => {
                    if !one.odd.is_empty() {
                        let why =
                            "names no line of an original, as #88 does: the whole of it was meant";
                        self.say(why, format!("{at} {}", one.odd));
                    }
                    self.cites.push((at, text, cite, &one.words));
                }
            }
        }
        if !text.found.iter().any(|one| matches!(one.kind, Kind::Cite(_))) {
            self.say("no citation is in it", &text.name);
            self.rows.push(json!({"at": text.name, "cite": null}));
        }
    }
}

/// Counts what came of all citations, for the first sentence and for a gate.
fn counted(
    asked: &Asked<'_>,
    (files, cut): (usize, usize),
    followed: &[(String, String, Followed)],
) -> Answer {
    let count =
        |is: &dyn Fn(&Followed) -> bool| followed.iter().filter(|(.., one)| is(one)).count();
    let (all, bad) = (followed.len(), count(&|one| one.exit == Exit::No));
    let held = |word: &str| count(&|one| one.words.word == word);
    let doubtful = count(&|one| one.facts.iter().any(Fact::is_doubt));
    let open = count(&|one| matches!(one.bytes, "good" | "moved"));
    let stores: BTreeSet<&str> = followed.iter().map(|(.., one)| one.store.as_str()).collect();
    let stores: Vec<&str> = stores.into_iter().filter(|store| !store.is_empty()).collect();
    let store = if let [store] = stores.as_slice() { (*store).to_owned() } else { String::new() };
    let (names, files) = (asked.all(), many(files, "file"));
    // A text may itself stand there.
    let is_long =
        |name: &str| name.contains('\n') || name.len() > NAME && !Path::new(name).exists();
    let brief = names.iter().map(|name| if is_long(name) { LINE } else { *name });
    let names = match names.len() {
        0..=3 => brief.collect::<Vec<_>>().join(", "),
        count => many(count, "text"),
    };
    let (exit, first) = if all == 0 {
        (Exit::CouldNot, format!("nothing to check: no citation in {names}, {files}"))
    } else {
        let (there, none) = (held("there"), held("none given"));
        let words = format!("words there: {there}, no words given: {none}");
        let some = [(doubtful, "with a doubt"), (cut, "not whole")];
        let some = some.iter().filter(|(count, _)| *count > 0);
        let some: String = some.map(|(count, what)| format!(", {what}: {count}")).collect();
        let all = many(all, "citation");
        let of = match stores.len() {
            0 => String::new(),
            1 => format!(" of {store}"),
            count => format!(" of {count} stores"),
        };
        let first = format!("{names}, {files}: {all}{of}; open: {open}, {words}{some}");
        (if bad > 0 { Exit::No } else { Exit::Yes }, first)
    };
    Answer { doubtful: Some(doubtful), store, ..Answer::new(exit, Some(first)) }
}

/// What came of all citations, with a line for each that does not hold.
fn verdict(
    asked: &Asked<'_>,
    read: (usize, usize),
    followed: Vec<(String, String, Followed)>,
    mut said: Vec<(String, String)>,
) -> Answer {
    let answer = counted(asked, read, &followed);
    let is_asked = if asked.has(&TEXT) { Shown::Yes } else { Shown::No };
    let mute = followed.iter().filter(|(.., one)| one.words.word == "none given");
    let mute: Vec<&String> = mute.map(|(at, ..)| at).collect();
    if mute.len() <= NAMED {
        let why = "no words right behind it, so none were compared";
        said.extend(mute.into_iter().map(|at| (why.to_owned(), at.clone())));
    } else {
        let why = "no words right behind them, so none were compared (--json names each)";
        said.push((why.to_owned(), many(mute.len(), "citation")));
    }
    let (mut rows, mut missed) = (Vec::new(), Vec::new());
    for (at, cite, one) in followed {
        let facts = one.facts.iter().filter(|fact| !fact.said.is_empty());
        said.extend(facts.map(|fact| (fact.said.clone(), at.clone())));
        let Relied { word, why, each, .. } = &one.words;
        let what = match one.bytes {
            "good" | "moved" if one.words.exit == Exit::Yes && one.exit == Exit::No => why.clone(),
            "good" | "moved" => one.words.text(is_asked),
            bytes => format!("{bytes}: {why}"),
        };
        if let [(_, first), more @ ..] = each.as_slice()
            && first.exit == Exit::Yes
            && more.iter().any(|(_, held)| held.exit == Exit::No)
        {
            let how = "not all of them its words? let a word without marks part those from them";
            said.push((how.to_owned(), at.clone()));
        }
        let is_shown = each.iter().any(|(_, held)| !held.shown.is_empty());
        let is_told = one.exit == Exit::No || is_asked == Shown::Yes && is_shown;
        let line = if is_told { format!("{at}  {cite}  {what}") } else { String::new() };
        if one.exit == Exit::CouldNot {
            missed.push(Missed::new(format!("{at}  {cite}"), why));
        }
        let mut row = Row::new(line, keys(&one.facts).into());
        let places = if let [(_, held)] = each.as_slice() { held.places() } else { 0 };
        let shown = each.iter().filter(|_| is_asked == Shown::Yes);
        let shown: Vec<&String> = shown.flat_map(|(_, held)| &held.shown).collect();
        for (key, value) in [
            ("at", at.into()),
            ("cite", cite.into()),
            ("bytes", one.bytes.into()),
            ("words", Value::from(*word)),
            ("why", why.as_str().into()),
            ("places", places.into()),
            ("text", json!(shown)),
            ("quotes", one.words.quotes(is_asked)),
        ] {
            let is_empty = value == "" || value == 0 || value == json!([]);
            row.keys.extend((!is_empty).then(|| (key.to_owned(), value)));
        }
        rows.push(row);
    }
    Answer { aside: once(said), ..answer }.with(rows).missing(missed, Exit::Yes)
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
        let real = fs::canonicalize(path).unwrap_or(path.to_owned());
        let is_inside = root_of(path).or(root_of(&real)).is_some();
        let is_there = path.exists();
        let place = || {
            let spot =
                what::spot(word).ok().or_else(|| what::spot(&real.to_string_lossy()).ok())?;
            let is_place = spot.place.folder(&spot.store.root).is_dir();
            Some(spot).filter(|_| (is_inside || !is_there) && is_place)
        };
        if word == "-" {
            let mut text = Vec::new();
            let read = io::stdin().lock().read_to_end(&mut text);
            read.map_err(|why| Answer::unseen(format!("standard input: {why}")))?;
            let text = written(&text).unwrap_or_default();
            texts.push(Text::new("standard input", &folder, &text, cite::find(&text)));
        } else if is_cite && (is_inside || !is_there) {
            // A shell takes the marks off words that stand alone.
            let is_bare = found.iter().all(|one| one.words == Words::None);
            let is_said = |next: &&str| {
                let is_words = || matches!(cite::read(next), Ok(None));
                is_bare && *next != "-" && !Path::new(next).exists() && is_words()
            };
            let said = words.next_if(is_said).map(|said| format!(" {}", quoted(said)));
            let text = format!("{text}{}", said.unwrap_or_default());
            texts.push(Text::new(LINE, &folder, &text, cite::find(&text)));
        } else if let Some(spot) = place() {
            let place = what::shell_path(&spot.place.folder(&spot.store.root));
            return Err(Answer::refused(format!("this is a place: write evid check --in {place}")));
        } else if !is_there && cite::find(word).iter().any(|one| matches!(one.kind, Kind::Cite(_)))
        {
            texts.push(Text::new(LINE, &folder, word, cite::find(word)));
        } else {
            files.find(path, &Place::default());
        }
    }
    Ok((texts, files))
}

impl Text {
    fn new(name: impl ToString, folder: &Path, text: &str, found: Vec<Found>) -> Text {
        let is_end = |c: char| c.is_whitespace() || "<>\"'`()[]{}|\\^，。、；」”）".contains(c);
        let starts = text.match_indices("http").filter_map(|(at, _)| text.get(at..));
        let web = starts.filter(|web| web.starts_with("http://") || web.starts_with("https://"));
        let web = web.filter_map(|web| web.split(is_end).next());
        let web =
            web.map(|web| web.trim_end_matches(['.', ',', ';', ':', '!', '?', '*']).to_owned());
        Text { name: name.to_string(), folder: folder.to_owned(), found, web: web.collect() }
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
    let is_table = |ext: &OsStr| TABLES.iter().any(|table| ext.eq_ignore_ascii_case(table));
    let find =
        if real.extension().is_some_and(is_table) { cite::find_in_table } else { cite::find };
    Ok(written(&bytes).map(|text| Text::new(path.display(), folder, &text, find(&text))))
}

/// Whether a path in a text that names no original was to name one: a line or words stand behind
/// it; or no folder there is called so, and some of the digits are in it, or it ends as a file does.
/// A file of evid's own may have a line behind it, and any ending. The stores that are there are
/// `known` once a path of the text has named them: a list of files may name one a thousand times,
/// and to ask for what lies on another computer takes long.
fn is_cut<'t>(
    text: &Text,
    one: &Found,
    path: &'t str,
    known: &mut BTreeMap<&'t str, Vec<Store>>,
) -> bool {
    let is_own = cite::is_own(path);
    let has_more = !is_own && (one.words != Words::None || !one.odd.is_empty());
    let (store, place) = path.split_once(STORE).unwrap_or_default();
    // Chinese goes on behind a path without a blank.
    let bare = place.trim_end_matches(|c: char| !c.is_ascii());
    let is_away = |store: &Store, one: &str| {
        matches!(store.lead(one.split('/').next().unwrap_or_default()), Some(Lead::Away(_)))
    };
    let is_folder = |store: &Store| {
        [place, bare].iter().any(|one| store.root.join(one).is_dir() || is_away(store, one))
    };
    let meant = || {
        let meant = stores(&format!("{store}{FOLDER}"), &text.folder).into_iter();
        meant.filter(|store| store.root.is_dir()).collect()
    };
    let mut is_place = || known.entry(store).or_insert_with(meant).iter().any(is_folder);
    let has_ending = !is_own && cite::has_ending(path);
    has_more || (cite::has_cut_digits(path) || has_ending) && !is_place()
}

/// The stores that a citation in this folder may mean, the nearest first. Digits that stand
/// alone may be of any above it, or of the one at home. A path starts at this folder or at one
/// above it: the texts of a repository name what lies in it from its top.
fn stores(cite: &str, folder: &Path) -> Vec<Store> {
    let mut stores = Store::at(if cite.is_empty() { FOLDER } else { cite }, folder);
    if !cite.is_empty() && cite != FOLDER && !cite.starts_with(['/', '~']) {
        let above = up(folder).into_iter().skip(1);
        let above = above.flat_map(|above| Store::at(cite, &above));
        stores.extend(above.filter(|store| store.root.is_dir()));
    }
    stores.extend(Store::home().filter(|_| cite.is_empty()));
    stores
}

/// Reads all stores that the texts may mean, and of each what they speak of.
fn shelves(texts: &[Text]) -> BTreeMap<PathBuf, Shelf> {
    let (mut ways, mut scope) = (BTreeSet::<(&Path, &str)>::new(), Scope::default());
    for text in texts {
        scope.web.extend(text.web.iter().map(|web| bare(web)));
        for one in &text.found {
            let digits = match &one.kind {
                Kind::Cite(cite) => Some(&cite.file.digits),
                Kind::Other(_) => None,
            };
            // In a list, what stands behind a citation may be another one, by its digits alone.
            let words = if let Words::Some(words) = &one.words { words.as_slice() } else { &[] };
            let words = words.iter().filter(|word| is_digits(word));
            scope.digits.extend(digits.into_iter().chain(words).cloned());
        }
        let cites = text.found.iter().filter_map(|one| match &one.kind {
            Kind::Cite(cite) => Some(cite.store.as_str()),
            Kind::Other(_) => None,
        });
        ways.extend(cites.chain([""]).map(|store| (text.folder.as_path(), store)));
    }
    let mut shelves = BTreeMap::new();
    for store in ways.into_iter().flat_map(|(folder, cite)| stores(cite, folder)) {
        if store.root.is_dir() {
            shelves.entry(store.root.clone()).or_insert_with(|| Shelf::read(&store, &scope));
        }
    }
    shelves
}

/// Follows one citation from this folder. `None`: digits that nothing here has.
fn follow(
    (stories, looked): (&Stories, &Looked),
    folder: &Path,
    cite: &Cite,
    words: &Words,
) -> Option<Followed> {
    let original = Original { place: Place::there(&cite.place), file: cite.file.clone() };
    let stores = stores(&cite.store, folder);
    let ways = stores.iter().filter_map(|store| stories.get(store.root.as_path()));
    let ways: Vec<&Story> = ways.collect();
    let not = |exit, bytes, why: &str, facts| {
        let word = if *words == Words::None { "none given" } else { "could not look" };
        let (words, store) = (Relied::new(exit, word, why), String::new());
        Some(Followed { exit, store, bytes, words, facts })
    };
    let found = ways.iter().find_map(|story| Some((*story, story.meant_by(&original)?)));
    let Some((story, thing)) = found else {
        let unseen = ways.iter().find_map(|story| story.shelf.unseen(&original.place));
        let why = match (ways.is_empty(), &unseen) {
            // Digits alone are a citation only if something here has them.
            _ if cite.store.is_empty() => return None,
            (true, _) if cite.store == FOLDER => "no .evid is above this text",
            (true, _) => "there is no such store",
            (_, Some(why)) => why,
            (false, None) => {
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
    let (there, instead) = match opened(story, thing) {
        Ok(one) => (one.path, one.instead),
        Err(gone) => return not(gone.exit, gone.word, &gone.why, facts),
    };
    let (means, way) = way(story, &original, &there, instead.as_ref());
    facts.push(Fact::new("means", story.shelf.store.cite(&there), means));
    let path = story.shelf.store.root.join(there);
    let mut words = relied(&path, &thing.at, cite.lines, &own(&ways, words));
    for (quote, held) in &words.each {
        let echo = thing.last().and_then(|line| echo(line, quote));
        let hidden = held.is_data.then(|| only_data(quote));
        for doubt in echo.into_iter().chain(hidden) {
            // The words given when it was stored may be the same.
            let said = format!("doubt: {doubt}");
            let is_new = !facts.iter().any(|fact| fact.said == said);
            facts.extend(is_new.then(|| Fact::new("doubt", doubt, said)));
        }
    }
    let mut exit = words.exit;
    for Listed { path, found } in listed::files(story, thing, looked) {
        let (ends, why) = found.map_or_else(|not| (not.exit, not.why), |said| (Exit::Yes, said));
        facts.push(Fact::new("", Value::Null, format!("it speaks of {path}: {why}")));
        exit = if exit == Exit::Yes || ends == Exit::No { ends } else { exit };
    }
    if exit != words.exit && words.why.is_empty() {
        let is_seen = exit == Exit::No;
        let ends = if is_seen { "is the same" } else { "could be looked at" };
        words.why = format!("not all that it speaks of {ends}");
    }
    let store = story.shelf.store.shown.clone();
    Some(Followed { exit, store, bytes: way, words, facts })
}

/// The words up to the next citation: in a list it may be digits alone, in marks as they are.
fn own(ways: &[&Story], words: &Words) -> Words {
    let Words::Some(all) = words else { return words.clone() };
    let is_cite = |quote: &&String| {
        is_digits(quote) && ways.iter().any(|story| story.with_digits(quote).next().is_some())
    };
    let own: Vec<String> = all.iter().take_while(|one| !is_cite(one)).cloned().collect();
    if own.is_empty() { Words::None } else { Words::Some(own) }
}

/// How a citation leads to the path where the bytes lie: in words, and in one for a program.
/// `instead` tells why they are not read where the thing itself lies, if they are not.
pub fn way(
    story: &Story,
    original: &Original,
    there: &str,
    instead: Option<&Not>,
) -> (String, &'static str) {
    let (path, cite) = (original.to_string(), story.shelf.store.cite(there));
    if path == there {
        (String::new(), "good")
    } else if path == original.file.digits {
        (format!("in full {cite}"), "good")
    } else {
        let is_harmed = story.shelf.files.contains(original);
        let is_unseen = instead.is_some_and(|not| not.exit == Exit::CouldNot);
        let what = match () {
            () if story.shelf.is_away(&original.place) => "nobody can look now",
            () if is_harmed && is_unseen => "nobody can look now",
            () if is_harmed => "other bytes lie",
            () => "nothing lies",
        };
        (format!("{what} at that path; its digits lead to {cite}"), "moved")
    }
}

/// Whether what stands behind a citation holds: its lines, and its words.
fn relied(path: &Path, at: &Original, lines: Option<(usize, usize)>, words: &Words) -> Relied {
    let has_lines = |lines| {
        let bytes = bytes::read(path, &at.file.prefix()).unwrap_or_default();
        let (some, count) = some_lines(&bytes, lines);
        !some.is_empty() && lines.1 <= count
    };
    let none = (!lines.is_none_or(has_lines)).then_some("it has no such line");
    match (words, none) {
        (Words::Some(all), _) => {
            let judged = |one: &String| {
                let gone = none.map(|why| Held::new(Exit::No, "absent", why));
                (one.clone(), gone.unwrap_or_else(|| held(path, at, lines, one)))
            };
            Relied::of(all.iter().map(judged).collect())
        }
        (Words::None | Words::Open, Some(why)) => Relied::new(Exit::No, "absent", why),
        (Words::None, None) => Relied::new(Exit::Yes, "none given", ""),
        (Words::Open, None) => {
            let why = "where the words behind it end is not clear, as their marks never close or \
                       touch a letter: write them between “ and ”";
            Relied::new(Exit::CouldNot, "could not look", why)
        }
    }
}

/// Whether words stand in the original at this path, in those of its lines that are named.
pub fn held(path: &Path, at: &Original, lines: Option<(usize, usize)>, words: &str) -> Held {
    let text = |lines| view::fresh(path, at, lines, Rest::Whole);
    let there = match text(lines) {
        Err(why) => return Held::new(Exit::CouldNot, "could not look", why.why()),
        Ok(text) => text,
    };
    let is_there =
        |text: &_, words: &str| matches!(quote(text, words), Quote::There(_) | Quote::Parted(_));
    let not = |word, why: String, shown| Held { shown, ..Held::new(Exit::No, word, why) };
    let is_seen = is_there(&there, words);
    let data = lines.is_none().then(|| view::in_data(path, at, words)).filter(|_| !is_seen);
    if let Some(shown) = data.flatten() {
        return Held { shown, is_data: true, ..Held::new(Exit::Yes, "there", "") };
    }
    match quote(&there, words) {
        Quote::There(shown) => Held { shown, ..Held::new(Exit::Yes, "there", "") },
        Quote::Parted(near) => {
            Held { shown: vec![near], ..Held::new(Exit::CouldNot, "could not look", PARTED) }
        }
        Quote::Nearly(near) => {
            let why = "capitals, width or marks differ (--text shows it)";
            not("nearly", why.to_owned(), vec![near])
        }
        Quote::Absent(near) => {
            // They may stand in what nothing here reads.
            let unread = there.words.lines().find_map(unread).filter(|_| there.is_made);
            let unread = unread.unwrap_or(there.doubt);
            if !unread.is_empty() {
                return Held::new(Exit::CouldNot, "could not look", unread);
            }
            let some = words.lines().map(str::trim).filter(|line| !line.is_empty());
            let gone: Vec<String> =
                some.clone().filter(|line| !is_there(&there, line)).map(named).collect();
            let all = lines.and_then(|_| text(None).ok());
            let why = if all.is_some_and(|all| is_there(&all, words)) {
                "they stand in it, but not in that line".to_owned()
            } else if gone.is_empty() {
                "each line of them is in it, but not one behind the other".to_owned()
            } else if some.count() > 1 {
                format!("not in it: {}", gone.join(", "))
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
    let of =
        |thing: &Thing, lines| view::fresh(&story.path(thing), &thing.at, lines, Rest::Whole).ok();
    let newer = story.newer(thing, story.name_as(thing, ""))?;
    let (new, old) = (of(newer, None)?, of(thing, None)?.words);
    let relied = match (words, cite.lines) {
        (Words::Some(words), _) => words.clone(),
        (Words::None | Words::Open, Some(lines)) => vec![of(thing, Some(lines))?.words],
        (Words::None | Words::Open, None) => vec![old.clone()],
    };
    let stands = |words: &String| {
        matches!(quote(&new, words), Quote::There(_) | Quote::Parted(_))
            || view::in_data(&story.path(newer), &newer.at, words).is_some()
    };
    Some(if new.words == old {
        (", and a reader sees the same in it", true)
    } else if relied.iter().all(stands) {
        (", and what is relied on still stands in it", true)
    } else {
        (", and what is relied on no longer stands in it", false)
    })
}

/// The web addresses in the texts from which nothing came that is stored, each once, with the
/// first text that has it.
fn web<'t>(texts: &'t [Text], stories: &Stories) -> Vec<(&'t str, &'t str)> {
    let is_known = |web: &str| {
        let web = bare(web);
        stories.values().any(|story| story.shelf.web.contains(&web))
    };
    let mut all: BTreeMap<&str, &str> = BTreeMap::new();
    for (text, web) in texts.iter().flat_map(|text| text.web.iter().map(move |web| (text, web))) {
        all.entry(web).or_insert(&text.name);
    }
    all.into_iter().filter(|(web, _)| !is_known(web)).collect()
}
