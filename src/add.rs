//! `evid add`: hands things over, and says of each what is worth knowing right then.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::{env, mem, slice};

use serde_json::{Value, json};

use crate::answer::{Answer, Missed, Row, many, once};
use crate::args::Asked;
use crate::bytes::{self, hash_stream};
use crate::cite::{quoted, quoted_path};
use crate::cited::{Held, Shown, held};
use crate::command::{self, Kept};
use crate::day::Moment;
use crate::intake::{self, Files, Handed, Stored, Told};
use crate::name::{FileName, Original, Place, with};
use crate::note::Line;
use crate::scope::Scope;
use crate::shelf::Shelf;
use crate::store::{FOLDER, Made, Store};
use crate::story::{Look, Story, Thing};
use crate::surface::{DRY_RUN, FROM, IN, NAME, QUOTE, WHEN, WRONG};
use crate::tell::{facts, first_words, row, siblings, size};
use crate::text::Units;
use crate::what::{self, alike, shell, shell_path};
use crate::{Exit, listed, store, view, wrong};

/// Where things go when nobody says what they belong to.
const INBOX: &str = "inbox";
/// So many files are stored in one go: a cut loses at most the work on these.
const AT_ONCE: usize = 1000;
/// Of so many things that were handed over each is spoken of.
const EACH: usize = 20;
/// Of longer texts nobody counts the new lines.
const COUNTED: u64 = 64 << 20;

pub fn run(asked: &Asked<'_>) -> Answer {
    if asked.has(&WRONG) {
        return wrong::run(asked);
    }
    match Ask::understood(asked) {
        Ok(ask) if asked.has(&DRY_RUN) => ask.dry_run(),
        Ok(ask) => ask.store(),
        Err(answer) => answer,
    }
}

/// A hand-over that was understood, and what has come of it so far.
struct Ask<'a> {
    asked: &'a Asked<'a>,
    store: Store,
    place: Place,
    files: Files,
    told: Told,
    /// Those of the words relied on that something has which is stored by now.
    found: BTreeSet<String>,
    /// So many files were handed over with a command or a stream, which has to have them itself.
    given: usize,
    /// So many things were handed over, or meant to be.
    meant: usize,
    stored: Vec<(Store, Stored)>,
    missed: Vec<Missed>,
    said: Vec<String>,
}

/// An original that is handed over again, and that a command printed which failed, or that evid
/// did not finish. It stays that, whatever its place or its name is now.
struct Failure {
    file: FileName,
    name: String,
    /// How it ended, as a name says it.
    mark: String,
    seen: Vec<(&'static str, Value)>,
}

impl Failure {
    /// Those among some files, by their paths: the notes of their own stores tell.
    fn among(files: &[(PathBuf, Place)]) -> BTreeMap<&Path, Failure> {
        let mut stores: BTreeMap<PathBuf, Vec<(&Path, Original)>> = BTreeMap::new();
        for (path, _) in files {
            let real = fs::canonicalize(path).unwrap_or_default();
            let root = real.ancestors().find(|folder| folder.ends_with(FOLDER));
            let at = root.and_then(|root| real.strip_prefix(root).ok()?.to_str());
            if let Some((root, at)) = root.zip(at.and_then(Original::read)) {
                stores.entry(root.to_owned()).or_default().push((path, at));
            }
        }
        let mut all = BTreeMap::new();
        for (root, some) in stores {
            let digits = some.iter().map(|(_, at)| at.file.digits.clone()).collect();
            let shelf = Shelf::read(&Store::new(root), &Scope { digits, ..Scope::default() });
            let story = Story::of(&shelf);
            for (path, at) in some {
                let last = story.thing(&at).and_then(Thing::last).filter(|line| line.failed());
                all.extend(last.map(|line| {
                    let (mut keys, name) = (line.keys(), line.get("name").to_owned());
                    let seen = ["ran", "exit"].map(|key| (key, keys.remove(key).into()));
                    (path, Failure { file: at.file, name, mark: line.mark(), seen: seen.into() })
                }));
            }
        }
        all
    }

    /// The same once more, by the name that is told, if one is.
    fn again(&self, one: Handed, told: &str) -> Handed {
        let (name, shown) = if told.is_empty() {
            (self.name.clone(), self.file.given())
        } else {
            (told.to_owned(), with(told, &self.mark))
        };
        let seen = one.seen.into_iter().chain(self.seen.clone()).collect();
        Handed { name, shown, seen, ..one }
    }
}

impl<'a> Ask<'a> {
    fn understood(asked: &'a Asked<'a>) -> Result<Ask<'a>, Answer> {
        let refused = |line: &str| Err(Answer::refused(line));
        if asked.behind.as_ref().map_or(asked.words.is_empty(), Vec::is_empty) {
            return refused("nothing to add: write evid add FILE, or evid add -- COMMAND");
        }
        let is_place = |word: &String| word.split('=').next() == Some(IN.name);
        if !asked.has(&IN) && asked.behind.iter().flatten().any(is_place) {
            let why = "what stands behind -- goes to the command, and so would the --in there";
            return refused(&format!("{why}: write evid add --in PLACE -- COMMAND ARGS"));
        }
        let now = Moment::now();
        let when = Some(asked.value(&WHEN)).filter(|when| *when != "now").map(str::to_owned);
        let when = when.unwrap_or_else(|| now.text());
        let first = now.told(&when).map(|(first, _)| first);
        if first.is_none() && !when.is_empty() {
            return refused(
                "--when is a day, perhaps with a time, or now: write --when 2031-05-03",
            );
        }
        if first.is_some_and(|first| first > now) {
            return refused("--when lies ahead: write when it was read");
        }
        let place = Some(asked.value(&IN)).filter(|place| !place.is_empty()).unwrap_or(INBOX);
        let spot = what::spot(place)?;
        if spot.place.as_str().is_empty() {
            return refused("this names no place in the store: write --in .evid/PLACE");
        }
        if asked.words.iter().filter(|word| *word == "-").count() > 1 {
            return refused("standard input is there once: write - once");
        }
        let mut files = Files::default();
        for path in asked.words.iter().filter(|word| *word != "-") {
            files.find(Path::new(path), &spot.place);
        }
        files.once();
        files.leave_unnamed();
        let places = files.found.iter().map(|(_, place)| place);
        let link = places.chain([&spot.place]).find_map(|place| spot.store.link(place));
        if let Some((link, to)) = link {
            let why = format!("{link} is a link, and only one right in .evid is followed");
            let is_stored = Path::new(&to).ancestors().any(|folder| folder.ends_with(FOLDER));
            return refused(&if is_stored {
                format!("{why}, to a place right in another .evid: write --in {}", quoted_path(&to))
            } else {
                format!("{why}, to a place right in another .evid, and {to} is none")
            });
        }
        let streams = usize::from(is_input(asked)) + usize::from(asked.behind.is_some());
        let named = if streams == 0 { files.found.len() } else { streams };
        if asked.has(&NAME) && named > 1 {
            return refused("--name is of one thing, and here are several: write them one by one");
        }
        let told = Told {
            from: asked.value(&FROM).to_owned(),
            when,
            quotes: asked.values(&QUOTE).map(str::to_owned).collect(),
        };
        let (store, place, said) = (spot.store, spot.place, spot.said);
        let (found, given, meant) = (BTreeSet::new(), 0, 0);
        let (stored, missed) = (Vec::new(), Vec::new());
        Ok(Ask { asked, store, place, files, told, found, given, meant, stored, missed, said })
    }

    fn has_streams(&self) -> bool {
        is_input(self.asked) || self.asked.behind.is_some()
    }

    /// The name that was told for a file: where there is a stream too, that one has it.
    fn file_name(&self) -> &str {
        if self.has_streams() { "" } else { self.asked.value(&NAME) }
    }

    fn dry_run(mut self) -> Answer {
        let (mut answer, mut rows) = (Answer::new(Exit::Yes, None), Vec::new());
        let mut relied = BTreeMap::<&String, Vec<Exit>>::new();
        let hash = |(mut file, _)| hash_stream(&mut file).map_err(|why| why.to_string());
        let hash = |(path, _): &(PathBuf, Place)| intake::opened(path).and_then(hash);
        let hashes: Vec<_> = self.files.found.iter().map(hash).collect();
        let digits = hashes.iter().flatten().map(|(hash, _)| hash.short().to_string()).collect();
        let shelf = Shelf::read(&self.store, &Scope { digits, ..Scope::default() });
        let story = Story::of(&shelf);
        for ((path, place), hash) in self.files.found.iter().zip(hashes) {
            let own = path.file_name().unwrap_or_default().to_string_lossy();
            let name = Some(self.file_name()).filter(|name| !name.is_empty()).unwrap_or(&own);
            match hash {
                Ok((hash, _)) => {
                    let file = FileName::new(name, hash.short().as_str());
                    let at = Original { place: place.clone(), file };
                    let real = fs::canonicalize(path).unwrap_or(path.clone());
                    for words in &self.told.quotes {
                        let held = held(&real, &at, None, words);
                        relied.entry(words).or_default().push(held.exit);
                        answer.aside.push(format!("{words:?}: {}", held.text(Shown::Yes)));
                    }
                    let same = story.with_digits(&at.file.digits).filter(|same| same.is_here());
                    let same: Vec<String> = same.map(|same| story.cite(same)).collect();
                    let here = if same.is_empty() { "" } else { "; its bytes lie here already: " };
                    let (cite, here) = (self.store.cite(at), format!("{here}{}", same.join("  ")));
                    answer.aside.push(format!("{} would be {cite}{here}", path.display()));
                    rows.push(Row::unsaid(json!({"path": path, "cite": cite, "same": same})));
                }
                Err(why) => self.missed.push(Missed::new(path.display(), why)),
            }
        }
        if self.has_streams() {
            let place = self.store.cite(&self.place);
            answer.aside.push(format!("what is read or printed now would go to {place}: not run"));
        }
        answer.aside.extend(passed(&self.files));
        answer.aside.push("nothing was stored: this only says what would be".to_owned());
        // What a command would print, nobody knows yet.
        let relied = relied.values().filter(|_| !self.has_streams());
        let exits = relied.map(|exits| of_all(exits.iter().copied()));
        answer.exit = exits.max().unwrap_or(Exit::Yes);
        self.missed.extend(self.files.missed);
        let spoils = answer.exit;
        answer.with(rows).missing(self.missed, spoils)
    }

    fn store(mut self) -> Answer {
        let files = mem::take(&mut self.files);
        self.meant = files.found.len() + files.missed.len() + files.passed.len();
        self.said.extend(passed(&files));
        self.missed.extend(files.missed);
        let places: BTreeSet<Place> = files.found.iter().map(|(_, place)| place.clone()).collect();
        let own = self.has_streams().then(|| self.place.clone());
        let places: Vec<Place> = places.into_iter().chain(own).collect();
        let made = if places.is_empty() { Ok(Made::default()) } else { self.store.make(&places) };
        let (made, refused) = match made {
            Ok(made) => (made, None),
            Err(failed) => (Made::default(), Some(failed.to_string())),
        };
        let mended = "what keeps git out of the store was gone, and is back";
        self.said.extend(made.is_mended.then(|| mended.to_owned()));
        let (mut count, failures) = (0, Failure::among(&files.found));
        let mut rest = files.found.len() + usize::from(self.has_streams());
        for some in files.found.chunks(AT_ONCE) {
            rest -= some.len();
            let mut handed = Vec::new();
            for (path, place) in some {
                let (told, old) = (self.file_name(), failures.get(path.as_path()));
                match intake::file(&self.store, path, place, told) {
                    Ok(one) => handed.push(match old {
                        Some(old) => old.again(one, told),
                        None => one,
                    }),
                    Err(why) => {
                        count += 1;
                        let why = refused.clone().unwrap_or(why);
                        self.missed.push(Missed::new(path.display(), why));
                    }
                }
            }
            let store = self.store.clone();
            for (one, why) in self.put(&store, handed, rest) {
                self.missed.push(Missed::new(one.name, bytes::discarded(one.staged, why)));
            }
        }
        if self.has_streams() {
            self.streams();
        } else if let Some(why) = refused.filter(|_| count == 0) {
            self.missed.push(Missed::new(&self.store.shown, why));
        }
        self.answer(&made.new)
    }

    /// Stores some things, and gives back those that got no name. Of several that come in one call
    /// each is noted with those of the words relied on that it has. What none has stays with the
    /// last of them, and is in doubt: behind these come `rest` more.
    fn put(&mut self, store: &Store, all: Vec<Handed>, rest: usize) -> Vec<(Handed, String)> {
        let is_last = rest == 0 && self.stored.len() == self.given;
        let (found, quotes) = (&mut self.found, &self.told.quotes);
        let mut relied = |new: &[Stored]| {
            let (mut own, is_one) = (vec![Vec::new(); new.len()], is_last && new.len() == 1);
            for words in quotes {
                let has = |one: &Stored| {
                    !is_one
                        && held(&one.at.path(&store.root), &one.at, None, words).exit == Exit::Yes
                };
                let has: Vec<bool> = new.iter().map(has).collect();
                if has.contains(&true) {
                    found.insert(words.clone());
                }
                let is_nowhere = rest == 0 && !found.contains(words);
                let noted = own.iter_mut().zip(has).filter(|(_, has)| *has || is_nowhere);
                noted.for_each(|(own, _)| own.push(words.clone()));
            }
            own
        };
        let put = intake::put(store, all, &self.told, &mut relied);
        self.stored.extend(put.stored.into_iter().map(|one| (store.clone(), one)));
        self.missed.extend(put.unsure);
        put.refused
    }

    /// Reads standard input, and runs the command: what they give exists only once. So first
    /// it has to be sure that it can be kept: beside its place, or else at home. What the
    /// store does not take, the one at home does; and what neither takes stays where it lies.
    fn streams(&mut self) {
        let place = self.place.clone();
        self.given = self.stored.len();
        self.found.clear();
        let folder = |store: &Store| -> Result<PathBuf, String> {
            store.make(slice::from_ref(&place)).map_err(|failed| failed.to_string())?;
            let folder = place.folder(&store.root);
            let empty = bytes::stage(&folder, &mut io::empty()).map_err(|not| not.to_string())?;
            empty.discard().map_err(|failed| failed.to_string())?;
            Ok(folder)
        };
        let home = Store::home().filter(|home| home.root != self.store.root);
        let at_home = || home.as_ref().and_then(|home| folder(home).ok());
        let first = match folder(&self.store) {
            Ok(first) => first,
            Err(why) => {
                self.missed.push(Missed::new(self.store.cite(&place), why));
                let Some(other) = at_home() else {
                    let why = "nothing was read or run";
                    return self.missed.push(Missed::new("standard input, or the command", why));
                };
                let kept = "it exists only once, so it is kept at home instead";
                self.said.push(kept.to_owned());
                other
            }
        };
        let mut left = self.handed(&|source| bytes::stage_once(&first, &at_home, source));
        for store in [Some(self.store.clone()), home.clone()].into_iter().flatten() {
            let is_own = store.root == self.store.root;
            let is_other = |one: &Handed| is_own && !one.staged.path().starts_with(&store.root);
            let (others, own): (Vec<_>, Vec<_>) = left.into_iter().partition(is_other);
            left = others;
            if !is_own && !own.is_empty() {
                let refused = folder(&store).err();
                self.missed.extend(refused.map(|why| Missed::new(store.cite(&place), why)));
            }
            for (one, why) in self.put(&store, own, 0) {
                self.missed.push(Missed::new(store.cite(&one.place), why));
                left.push(one);
            }
        }
        for one in left {
            let lies = format!("it is whole, and lies in {:?}", one.staged.path());
            self.missed.push(Missed::new(lies, "no store took it"));
        }
    }

    /// What standard input and the command give, staged. What else came of them is said.
    fn handed(
        &mut self,
        keep: &(dyn Fn(&mut dyn Read) -> Result<Kept, String> + Sync),
    ) -> Vec<Handed> {
        let (name, mut all) = (self.asked.value(&NAME), Vec::new());
        let folder: Value = env::current_dir().unwrap_or_default().to_string_lossy().into();
        if is_input(self.asked) {
            let kept = keep(&mut io::stdin().lock());
            if kept.as_ref().is_ok_and(|(staged, _)| staged.size() == 0) {
                let why = "nothing came, so what writes into it may have failed";
                self.missed.push(Missed::new("standard input", why));
            }
            all.extend(self.one(kept, name, "", vec![("path", folder.clone())]));
        }
        let Some(words) = &self.asked.behind else { return all };
        let ran = match command::run(words, keep) {
            Ok(ran) => ran,
            Err(why) => {
                self.missed.push(Missed::new("the command", why));
                return all;
            }
        };
        if ran.exit != 0 {
            let why = format!("it ended with {}, so this may be no answer", ran.exit);
            self.missed.push(Missed::new(words.first().map_or("", String::as_str), why));
        }
        let given = self.stored.iter().map(|(_, one)| one.at.to_string().into());
        let mut seen: Vec<(&'static str, Value)> = vec![
            ("path", folder),
            ("ran", words.clone().into()),
            ("exit", ran.exit.into()),
            ("with", given.collect::<Vec<Value>>().into()),
        ];
        let errors = match ran.err {
            Ok((none, _)) if none.size() == 0 => {
                let left = none.discard().err();
                self.missed.extend(left.map(|left| Missed::new("an empty file", left)));
                None
            }
            err if name.is_empty() => {
                let mark = format!("STDERR-{}", ran.mark);
                self.one(err, name, mark.trim_end_matches('-'), seen.clone())
            }
            err => self.one(err, &with(name, "STDERR"), &ran.mark, seen.clone()),
        };
        seen.extend(errors.iter().map(|errors| ("errors", errors.at().to_string().into())));
        all.extend(self.one(ran.out, name, &ran.mark, seen));
        all.extend(errors);
        all
    }

    /// One stream, if it was kept: with its name, and what that says of the command's end.
    fn one(
        &mut self,
        kept: Result<Kept, String>,
        name: &str,
        mark: &str,
        seen: Vec<(&'static str, Value)>,
    ) -> Option<Handed> {
        let (place, name) = (self.place.clone(), name.to_owned());
        let shown = if mark.is_empty() { name.clone() } else { with(&name, mark) };
        self.meant += 1;
        match kept {
            Ok((staged, why)) => {
                self.missed.extend(why.map(|why| Missed::new(self.store.cite(&place), why)));
                Some(Handed { staged, place, name, shown, seen })
            }
            Err(why) => {
                self.missed.push(Missed::new("what was read or printed", why));
                None
            }
        }
    }

    fn relied(&self) -> Vec<Relied> {
        let relied = |words: &String| {
            let held = |(store, one): &(Store, Stored)| {
                held(&one.at.path(&store.root), &one.at, None, words)
            };
            let held: Vec<Held> = self.stored.iter().map(held).collect();
            let exit = of_all(held.iter().skip(self.given).map(|held| held.exit));
            Relied { words: words.clone(), held, given: self.given, exit }
        };
        self.told.quotes.iter().map(relied).collect()
    }

    fn answer(mut self, new: &[Place]) -> Answer {
        let (mut answer, mut rows) = (Answer::new(Exit::Yes, None), Vec::new());
        answer.store.clone_from(&self.store.shown);
        answer.aside = mem::take(&mut self.said);
        if self.store.shown != FOLDER && !self.asked.value(&IN).contains(FOLDER) {
            answer.aside.push(own_store(&self.place));
        }
        let own = self.stored.iter().filter(|(store, _)| *store == self.store);
        let digits = own.map(|(_, one)| one.at.file.digits.clone()).collect();
        let has_siblings = self.stored.len() <= EACH;
        let shelf = Shelf::read(&self.store, &Scope { digits, has_siblings, ..Scope::default() });
        if let Err(failed) = intake::mend(&shelf) {
            answer.aside.push(intake::only_once(&failed));
        }
        let story = Story::of(&shelf);
        for place in new {
            let alike = alike(&shelf, place.as_str());
            let alike = if alike.is_empty() { alike } else { format!(", and there is {alike}") };
            let is_used = self.stored.iter().any(|(_, one)| one.at.place.is_in(place));
            let empty = if is_used { "" } else { ", and nothing is in it" };
            answer.aside.push(format!("new place: {place}{empty}{alike}"));
        }
        let (mut said, relied) = (Vec::new(), self.relied());
        let known = self.stored.iter().map(|(_, one)| one.at.to_string()).collect();
        for (number, (store, one)) in self.stored.iter().enumerate() {
            let thing = story.thing(&one.at).filter(|_| *store == self.store);
            let row = thing.map(|thing| row(&story, thing, &one.name));
            let mut row = row.unwrap_or_default();
            let cite = store.cite(&one.at);
            row.text.clone_from(&cite);
            if let Some(thing) = thing.filter(|_| self.stored.len() <= EACH) {
                said.extend(
                    news(&story, thing, one, &known).into_iter().map(|line| (line, cite.clone())),
                );
            }
            if let Some(relied) = relied.iter().find(|relied| relied.is_in(number)) {
                row.text.push_str(&format!(" {}", quoted(&relied.words)));
            }
            said.extend(relied.iter().filter_map(|all| Some((all.of(number)?, cite.clone()))));
            row.keys.insert("cite".to_owned(), cite.into());
            row.keys.entry("bytes").or_insert("good".into());
            rows.push(row);
        }
        if let [_] = self.stored.as_slice() {
            answer.aside.extend(said.into_iter().map(|(line, _)| line));
        } else {
            let is_new = self.stored.iter().filter(|(_, one)| one.is_new).count();
            let big = size(self.stored.iter().map(|(_, one)| one.size).sum());
            let count = self.stored.len();
            let not = self.meant.saturating_sub(count);
            let (all, known) = (many(count, "thing"), count - is_new);
            let all = format!("{all}, {big}: {is_new} new, {known} already here");
            answer.aside.push(format!("{all}, {not} not stored"));
            answer.aside.extend(once(said));
        }
        answer.aside.extend(relied.iter().filter_map(Relied::some));
        answer.exit = relied.iter().map(|relied| relied.exit).max().unwrap_or(Exit::Yes);
        answer.aside.extend(copies(&story, &self.stored));
        if self.told.from.is_empty() && self.asked.behind.is_none() {
            answer.aside.push("nothing says where it is from (--from)".to_owned());
        }
        let spoils = answer.exit;
        // What cannot be looked into may have the same bytes, or a newer version: it is said,
        // and the thing is stored all the same.
        let more = shelf.missed.iter().filter(|one| !self.missed.contains(one)).cloned().collect();
        answer.with(rows).missing(self.missed, spoils).missing(more, Exit::NotUnderstood)
    }
}

/// What came of some words relied on in each thing that was stored.
struct Relied {
    words: String,
    held: Vec<Held>,
    /// So many of the things, the first, need not have them.
    given: usize,
    exit: Exit,
}

impl Relied {
    fn is_in(&self, number: usize) -> bool {
        self.held.get(number).is_some_and(|held| held.exit == Exit::Yes)
    }

    /// What to say of one of the things. That others have the words and it does not is no news.
    fn of(&self, number: usize) -> Option<String> {
        let is_due = number >= self.given && self.exit != Exit::Yes;
        let held = self.held.get(number).filter(|_| is_due || self.is_in(number))?;
        Some(format!("{:?}: {}", self.words, held.text(Shown::Yes)))
    }

    /// How many of the things have them, if not all do.
    fn some(&self) -> Option<String> {
        let (all, count) = (self.given..self.held.len(), |number: &usize| self.is_in(*number));
        let (all, count) = (all.len(), all.filter(count).count());
        (0 < count && count < all).then(|| format!("{:?}: in {count} of {all} things", self.words))
    }
}

/// What came of words relied on in several things: one that has them is enough.
fn of_all(exits: impl Iterator<Item = Exit> + Clone) -> Exit {
    let is_there = exits.clone().any(|exit| exit == Exit::Yes);
    exits.max().filter(|_| !is_there).unwrap_or(Exit::Yes)
}

fn is_input(asked: &Asked<'_>) -> bool {
    asked.words.iter().any(|word| word == "-")
}

/// What to say of a store that is only the one at home: how a project gets its own.
fn own_store(place: &Place) -> String {
    let above = env::current_dir().map(|folder| store::up(&folder)).unwrap_or_default();
    let only = "it lies in ~/.evid, on this computer only";
    let top = above.iter().find(|above| above.join(".git").exists()).or(above.first());
    let Some(top) = top else { return only.to_owned() };
    // A work tree and a submodule are thrown away whole, with all that git does not know.
    let git = fs::read_to_string(top.join(".git")).unwrap_or_default();
    let main = git.strip_prefix("gitdir: ").and_then(|git| git.split_once("/.git/"));
    match main {
        Some((main, _)) => {
            let store = shell_path(&place.folder(&Path::new(main).join(FOLDER)));
            format!("{only}; git throws this folder away whole, so name the main one: --in {store}")
        }
        None => {
            let store = shell_path(&top.join(FOLDER));
            format!("{only}; this project gets a store of its own by: mkdir {store}")
        }
    }
}

/// All that is worth knowing of a thing that was stored a moment ago, by the name that it has
/// from there.
fn news<'s>(
    story: &Story<'s>,
    thing: &Thing<'s>,
    stored: &Stored,
    known: &BTreeSet<String>,
) -> Vec<String> {
    let mut said = vec![format!("{}, {}", size(thing.size()), first_words(story, thing))];
    let name = stored.name.as_str();
    let versions = story.versions(&thing.at.place, name);
    let at = versions.iter().position(|version| version.at == thing.at);
    let before = at.and_then(|at| versions.get(at.checked_sub(1)?).copied());
    let mut own = thing.looks.iter().rev().filter(|look| look.line.get("name") == name);
    let (last, old) = (own.next().map(|look| look.line), own.next());
    if let Some(before) = before.filter(|before| old.is_some_and(|old| old.time < before.time())) {
        let line = last.map(Line::id).unwrap_or_default();
        let line = shell_path(&story.shelf.store.root.join(line));
        let after = format!("it is the newest version again, after {}", story.cite(before));
        said.push(format!("{after}; if it is an old copy: evid add {line} --wrong 'old copy'"));
    }
    if let Some(before) = before.filter(|_| stored.is_new) {
        let path = before.last().map(|line| line.get("path")).unwrap_or_default();
        let folder = Path::new(path).parent().unwrap_or(Path::new("")).display();
        let (when, big) = (before.time().short(), size(before.size()));
        let lines = new_lines(story, before, thing).unwrap_or_default();
        said.push(format!("the version before: {big}, of {when}, from {folder}{lines}"));
    }
    let now = Moment::now().short();
    for fact in facts(story, thing, name) {
        let now = again(story, (thing, name), now.get(..16).unwrap_or_default());
        let is_newer = fact.key == "newer" && !thing.failed();
        said.push(if is_newer {
            format!("{}; if this one is: {now}", fact.said)
        } else {
            fact.said
        });
    }
    if let Some(first) = thing.looks.first().filter(|_| !stored.is_new && thing.size() > 0) {
        let (first, count) = (first.time.short(), thing.looks.len());
        said.push(format!("already here since {first}; this is look {count}"));
    }
    let last = last.filter(|line| line.get("when").is_empty());
    let dated = last.and_then(|line| Moment::read(line.get("dated")).zip(Some(line.at)));
    if let Some((dated, _)) = dated.filter(|(dated, at)| dated.age(at).as_secs() > 86_400) {
        let day = again(story, (thing, name), dated.short().get(..10).unwrap_or_default());
        said.push(format!("the file is older than a day; if it was read then: {day}"));
    }
    let twins = story.twins(thing).into_iter();
    said.extend(twins.map(|twin| format!("the same bytes lie also at {}", story.cite(twin))));
    said.extend(siblings(story, thing, known));
    let hashes = listed::hashes(story, thing);
    let own = listed::in_store(story, hashes.iter().map(|(hash, _)| hash));
    let hashes = hashes.iter().filter(|(hash, _)| !own.contains_key(hash.short()));
    let not = "it holds only the hash of this file, not the file; --name FILE.sha256 shows that";
    said.extend(hashes.map(|(_, path)| format!("{not}: {path}")));
    said
}

/// A file that comes again as it was is an old copy, unless somebody says when it was read: a
/// job that looks each day has to.
fn copies(story: &Story, stored: &[(Store, Stored)]) -> Option<String> {
    let looks = stored.iter().filter_map(|(_, one)| story.thing(&one.at)?.looks.last());
    let is_copy = |look: &&Look| {
        look.line.get("when").is_empty() && look.time.age(&look.line.at).as_secs() > 60
    };
    let times: Vec<Moment> = looks.filter(is_copy).map(|look| look.time).collect();
    let (first, last, now) = (times.iter().min()?, times.iter().max()?, Moment::now().short());
    let or_later = if first == last { "" } else { " or later" };
    let (all, now) = (many(times.len(), "thing"), shell(now.get(..16).unwrap_or_default()));
    let then = format!("{}{or_later}", first.short());
    Some(format!("{all} came again unchanged: counted as of {then}; read there now? --when {now}"))
}

/// The command that hands a thing over once more by this name, with another time.
fn again(story: &Story, (thing, name): (&Thing, &str), when: &str) -> String {
    let root = &story.shelf.store.root;
    let (file, place) =
        (shell_path(&thing.at.path(root)), shell_path(&thing.at.place.folder(root)));
    let is_given = name == thing.at.file.given();
    let name = if is_given { String::new() } else { format!(" --name {}", shell(name)) };
    format!("evid add {file} --in {place}{name} --when {}", shell(when))
}

/// What is no plain file is named, and left where it is.
fn passed(files: &Files) -> Vec<String> {
    let said = |(path, what): &(PathBuf, &str)| {
        (format!("not stored, it is {what}"), path.display().to_string())
    };
    once(files.passed.iter().map(said))
}

/// Of something that is made of lines, as a table is: how many are new.
fn new_lines(story: &Story, before: &Thing, thing: &Thing) -> Option<String> {
    let lines = |thing: &Thing| -> Option<Vec<String>> {
        let words = view::open(&story.shelf.store, &story.path(thing), &thing.at).ok()?;
        let is_lines = matches!(words.units, Units::Lines | Units::Cells(_) | Units::Messages);
        let words = Some(words).filter(|_| is_lines && thing.size() < COUNTED);
        Some(view::all(words?).ok()?.lines().map(str::to_owned).collect())
    };
    let (old, new) = (lines(before)?, lines(thing)?);
    let old: BTreeSet<&String> = old.iter().collect();
    let count = new.iter().filter(|line| !old.contains(line)).count();
    (new.len() > 1).then(|| format!("; {count} of {} lines are new", new.len()))
}
