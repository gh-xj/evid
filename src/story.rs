//! What follows from the lines and the files of a store, worked out each time as
//! docs/format.md says: which originals there are, where their bytes lie, which hand-overs
//! count and at what time, and which is the newest of a name.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::Duration;

use crate::bytes::{self, Prefix};
use crate::day::Moment;
use crate::each;
use crate::name::{Original, Place};
use crate::note::{Kind, Line};
use crate::notes::Noted;
use crate::shelf::Shelf;
use crate::words::folded;

const DAY: Duration = Duration::from_secs(86_400);
/// So many lines are judged at a time.
const SOME: usize = 4096;

/// Where the bytes of an original are, as far as names and notes tell. They are not read here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lies {
    Here,
    /// At this path in the store.
    Moved(String),
    TakenOut,
    /// Another computer stored it, and the sync service has not brought it.
    NotHereYet,
    Lost,
    /// Some folder could not be read, so nobody can say.
    Unseen,
}

/// A hand-over that counts, and the time that it tells.
#[derive(Debug, Clone, Copy)]
pub struct Look<'s> {
    pub line: &'s Line,
    pub time: Moment,
}

/// What puts hand-overs in order: the time that one tells, when it was written down, its id.
pub type Order<'s> = (Moment, Moment, &'s str);

impl<'s> Look<'s> {
    fn order(&self) -> Order<'s> {
        (self.time, self.line.at, self.line.id())
    }
}

/// An original, as files and lines tell of it.
#[derive(Debug)]
pub struct Thing<'s> {
    pub at: Original,
    /// The hand-overs of it that count, the latest last.
    pub looks: Vec<Look<'s>>,
    /// Those that were a mistake, each with the line that says so.
    pub wrong: Vec<(&'s Line, &'s Line)>,
    /// Only other computers wrote the lines that count, all of them in the last three days.
    is_news: bool,
    pub lies: Lies,
    pub told: Told,
    /// How big it is there, if no line tells.
    on_disk: u64,
}

/// Which lines tell of an original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    Beside,
    /// None in its folder: those of the one that was moved or copied there by hand.
    Elsewhere,
}

impl<'s> Thing<'s> {
    /// The line that tells of it: of its last look, or of the last mistake.
    pub fn last(&self) -> Option<&'s Line> {
        self.looks.last().map(|look| look.line).or(self.wrong.last().map(|(line, _)| *line))
    }

    pub fn order(&self) -> Order<'s> {
        let wrong = || self.wrong.last().map(|(line, _)| (line.at, line.at, line.id()));
        let none = (Moment::FIRST, Moment::FIRST, "");
        self.looks.last().map(Look::order).or_else(wrong).unwrap_or(none)
    }

    pub fn time(&self) -> Moment {
        self.order().0
    }

    /// The name that it was given last. Empty: it has none.
    pub fn name(&self) -> &'s str {
        self.last().map(|line| line.get("name")).unwrap_or_default()
    }

    /// All names that it was given, the last first. Two that are written alike on the disk, as
    /// `a b.txt` and `a_b.txt`, have one original together if their bytes are the same.
    pub fn names(&self) -> Vec<&'s str> {
        let looks = self.looks.iter().rev().map(|look| look.line);
        let lines = looks.chain(self.wrong.iter().rev().map(|(line, _)| *line));
        let mut names = Vec::new();
        for name in lines.map(|line| line.get("name")).filter(|name| !name.is_empty()) {
            names.extend((!names.contains(&name)).then_some(name));
        }
        names
    }

    pub fn size(&self) -> u64 {
        self.last().map_or(self.on_disk, Line::size)
    }

    /// Every hand-over of it was called a mistake.
    pub fn is_mistake(&self) -> bool {
        self.looks.is_empty() && !self.wrong.is_empty()
    }

    pub fn failed(&self) -> bool {
        self.last().is_some_and(Line::failed)
    }

    pub fn is_here(&self) -> bool {
        matches!(self.lies, Lies::Here | Lies::Moved(_))
    }

    /// Whether the last line on another thing tells of this one too.
    fn knows(&self, other: &Thing) -> bool {
        let wrong = self.wrong.iter().map(|(line, _)| *line);
        let mut lines = self.looks.iter().map(|look| look.line).chain(wrong);
        other.last().is_some_and(|last| lines.any(|line| line.id() == last.id()))
    }

    /// Whether it was moved by hand and is that other thing now, which has its lines.
    fn became(&self, other: &Thing) -> bool {
        self.lies == Lies::Moved(other.at.to_string()) && other.knows(self)
    }
}

/// The things of one name in a place, by their numbers, each with what puts them in order.
type Named<'s> = BTreeMap<(Place, &'s str), Vec<(Order<'s>, usize)>>;

pub struct Story<'s> {
    pub shelf: &'s Shelf,
    /// In the order of their paths.
    pub things: Vec<Thing<'s>>,
    by_digits: HashMap<String, Vec<usize>>,
    /// The versions of each name, the newest last; and what failed commands printed for it.
    versions: Named<'s>,
    tries: Named<'s>,
    /// Lines whose time is yet to come.
    pub ahead: Vec<&'s Line>,
    /// Lines of a newer evid, each with what this one does not know in it.
    pub strange: Vec<(&'s Line, String)>,
    void: Void<'s>,
    marks: Marks<'s>,
    /// The paths of what commands wrote as their errors.
    errors: BTreeSet<&'s str>,
}

/// Lines that others call a mistake by their ids, each in a folder where both stand, with the
/// one that does.
type Void<'s> = BTreeMap<(&'s str, &'s str), &'s Line>;

/// The paths that lines call a mistake, and places with all below them, each with the line.
type Marks<'s> = Vec<(String, &'s Line)>;

/// What files and lines have of one original, before it is put together.
#[derive(Default)]
struct Part<'s> {
    looks: Vec<Look<'s>>,
    wrong: Vec<(&'s Line, &'s Line)>,
    is_news: bool,
}

impl<'s> Story<'s> {
    pub fn of(shelf: &'s Shelf) -> Story<'s> {
        let (now, mut ahead) = (Moment::now(), Vec::new());
        let mut parts: BTreeMap<Original, Part> = BTreeMap::new();
        let void = void(shelf);
        let marks = marks(shelf, &void);
        let came = shelf.lines.iter().filter(|noted| noted.line.kind == Kind::Came);
        let came: Vec<&Noted> = came.collect();
        // Some at a time: what is judged of all of them at once is as big as all of the notes.
        let told = came.chunks(SOME).flat_map(|some| {
            each(some, |noted| (time(noted), judged(shelf, noted, &void, &marks)))
        });
        for (noted, (time, told)) in came.iter().zip(told) {
            let line = &noted.line;
            let is_ahead = now.age(&time) > DAY;
            ahead.extend(is_ahead.then_some(line));
            for (at, wrong) in told {
                let part = parts.entry(at).or_insert(Part { is_news: true, ..Part::default() });
                match wrong {
                    Some(wrong) => part.wrong.push((line, wrong)),
                    None => {
                        part.is_news &= !noted.is_own && line.at.age(&now) < 3 * DAY;
                        let time = if is_ahead { Moment::FIRST } else { time };
                        part.looks.push(Look { line, time });
                    }
                }
            }
        }
        parts.values_mut().for_each(Part::settle);
        for file in &shelf.files {
            if !parts.contains_key(file) {
                parts.insert(file.clone(), Part::default());
            }
        }
        let mut things: Vec<Thing> = Vec::new();
        for (at, part) in parts {
            let (Part { looks, wrong, is_news }, lies, told) = (part, Lies::Here, Told::Beside);
            things.push(Thing { at, looks, wrong, is_news, lies, told, on_disk: 0 });
        }
        let mut by_digits = HashMap::new();
        for (number, thing) in things.iter().enumerate() {
            by_digits.entry(thing.at.file.digits.clone()).or_insert_with(Vec::new).push(number);
        }
        let lines = shelf.lines.iter().map(|noted| &noted.line);
        let strange = lines.flat_map(|line| line.strange().map(move |what| (line, what)));
        let mut story = Story {
            strange: strange.collect(),
            shelf,
            things,
            by_digits,
            versions: BTreeMap::new(),
            tries: BTreeMap::new(),
            ahead,
            void,
            marks,
            errors: shelf.lines.iter().map(|noted| noted.line.get("errors")).collect(),
        };
        story.find_the_gone();
        story.pass_on();
        story.follow();
        story.name_them();
        story
    }

    /// Whether somebody moved a thing or took it away: a disk that is away takes nothing out.
    fn is_gone(&self, thing: &Thing) -> bool {
        !self.shelf.files.contains(&thing.at) && !self.shelf.is_away(&thing.at.place)
    }

    /// What lies there, by its digits. The same bytes can be gone from thousands of places.
    fn there(&self) -> HashMap<&str, Vec<&Thing<'s>>> {
        let mut there: HashMap<&str, Vec<&Thing>> = HashMap::new();
        for thing in self.things.iter().filter(|thing| self.shelf.files.contains(&thing.at)) {
            there.entry(&thing.at.file.digits).or_default().push(thing);
        }
        there
    }

    /// Says of each original that is not at its path where it is, as far as names tell: first in
    /// a folder that brought its notes along, then where no line speaks of what lies there.
    fn find_the_gone(&mut self) {
        let there = self.there();
        let is_there = |thing: &Thing| self.shelf.files.contains(&thing.at);
        let gone = self.things.iter().enumerate().filter(|(_, thing)| !is_there(thing));
        let lies = gone.map(|(number, gone)| {
            let same = there.get(gone.at.file.digits.as_str()).filter(|_| self.is_gone(gone));
            let same = same.into_iter().flatten();
            let to = same.min_by_key(|to| (!to.knows(gone), to.last().is_some(), &to.at));
            let to = to.map(|to| to.at.to_string()).or_else(|| self.renamed(gone));
            (number, to.map_or_else(|| self.nowhere(gone), Lies::Moved))
        });
        let lies: Vec<(usize, Lies)> = lies.collect();
        for (number, lies) in lies {
            if let Some(gone) = self.things.get_mut(number) {
                gone.lies = lies;
            }
        }
    }

    /// What became of a thing whose bytes are nowhere in the store. It may have been moved to
    /// where nobody could look, or its place got another name there.
    pub fn nowhere(&self, thing: &Thing) -> Lies {
        if !self.shelf.missed_in(&thing.at.place).is_empty() {
            Lies::Unseen
        } else if thing.looks.is_empty() {
            Lies::TakenOut
        } else if thing.is_news {
            Lies::NotHereYet
        } else if !self.shelf.missed.is_empty() {
            Lies::Unseen
        } else {
            Lies::Lost
        }
    }

    /// An original of which no line tells was moved there by hand, or copied. It has the lines
    /// of those that are gone and have its digits, or else of its copies; they keep them too, so
    /// that the old name leads to it.
    fn pass_on(&mut self) {
        let is_there = |thing: &Thing| self.shelf.files.contains(&thing.at);
        let bare = self.things.iter().enumerate();
        let bare = bare.filter(|(_, thing)| is_there(thing) && thing.last().is_none());
        let of_others = |(number, thing): (usize, &Thing<'s>)| {
            let told = self.with_digits(&thing.at.file.digits).filter(|one| one.last().is_some());
            let (gone, there): (Vec<&Thing>, Vec<&Thing>) = told.partition(|one| self.is_gone(one));
            let copies = there.into_iter().filter(|one| one.at.file == thing.at.file).collect();
            let (mut part, path) = (Part::default(), thing.at.to_string());
            for one in if gone.is_empty() { copies } else { gone } {
                part.wrong.extend(&one.wrong);
                for look in &one.looks {
                    match mark(&self.marks, &path, look.line) {
                        Some(wrong) => part.wrong.push((look.line, wrong)),
                        None => part.looks.push(*look),
                    }
                }
            }
            part.sort();
            // Two copies may have the same line.
            let mut seen = BTreeSet::new();
            part.looks =
                part.looks.into_iter().rev().filter(|l| seen.insert(l.line.id())).collect();
            part.looks.reverse();
            part.wrong.retain(|(line, _)| seen.insert(line.id()));
            (number, part)
        };
        let passed: Vec<(usize, Part)> = bare.map(of_others).collect();
        for (number, part) in passed {
            if let Some(thing) = self.things.get_mut(number) {
                let seen = std::fs::metadata(thing.at.path(&self.shelf.store.root));
                thing.on_disk = seen.map_or(0, |seen| seen.len());
                (thing.looks, thing.wrong, thing.told) = (part.looks, part.wrong, Told::Elsewhere);
            }
        }
    }

    /// The original as which a thing that was moved by hand lies there now.
    pub fn moved_to(&self, thing: &Thing) -> Option<&Thing<'s>> {
        let Lies::Moved(path) = &thing.lies else { return None };
        self.thing(&Original::read(path)?)
    }

    /// What was moved by hand is a mistake where every place in which it lies now says so.
    fn follow(&mut self) {
        let there = self.there();
        let mut moved: Vec<(usize, Part)> = Vec::new();
        for (number, gone) in self.things.iter().enumerate().filter(|(_, one)| self.is_gone(one)) {
            let now = || there.get(gone.at.file.digits.as_str()).into_iter().flatten();
            let is_look = |id: &str| now().any(|one| one.looks.iter().any(|l| l.line.id() == id));
            let wrong_of = |id: &str| now().flat_map(|one| &one.wrong).find(|w| w.0.id() == id);
            let mut part = Part { wrong: gone.wrong.clone(), ..Part::default() };
            for look in &gone.looks {
                match wrong_of(look.line.id()).filter(|_| !is_look(look.line.id())) {
                    Some(wrong) => part.wrong.push(*wrong),
                    None => part.looks.push(*look),
                }
            }
            part.sort();
            moved.extend((part.wrong.len() > gone.wrong.len()).then_some((number, part)));
        }
        for (number, part) in moved {
            if let Some(thing) = self.things.get_mut(number) {
                (thing.looks, thing.wrong) = (part.looks, part.wrong);
            }
        }
    }

    /// A file whose name lost its digits, found by its bytes: one that is not evid's by its
    /// name, and has the size of what is gone.
    pub fn renamed(&self, gone: &Thing) -> Option<String> {
        let hash = Prefix::parse(gone.last()?.get("sha256"))?;
        let is_it = |path: &&String| {
            let path = self.shelf.store.root.join(path);
            std::fs::metadata(&path).is_ok_and(|seen| seen.len() == gone.size())
                && bytes::open(&path, &hash).is_ok()
        };
        self.shelf.strays.iter().find(is_it).cloned()
    }

    fn name_them(&mut self) {
        for (number, thing) in self.things.iter().enumerate() {
            let mut last: BTreeMap<(&str, bool), Order> = BTreeMap::new();
            for look in thing.looks.iter().filter(|look| !look.line.get("name").is_empty()) {
                last.insert((look.line.get("name"), look.line.failed()), look.order());
            }
            for ((name, failed), order) in last {
                let named = if failed { &mut self.tries } else { &mut self.versions };
                let key = (thing.at.place.clone(), name);
                named.entry(key).or_default().push((order, number));
            }
        }
        let all = self.versions.values_mut().chain(self.tries.values_mut());
        for all in all.filter(|all| all.len() > 1) {
            all.sort();
            // What was moved within its folder stands there twice: under its old path, which is
            // empty, and under its new one.
            let mut best: BTreeMap<&str, (bool, usize)> = BTreeMap::new();
            for (at, thing) in all.iter().enumerate() {
                let Some(thing) = self.things.get(thing.1) else { continue };
                let best = best.entry(&thing.at.file.digits).or_default();
                *best = (*best).max((thing.lies == Lies::Here, at));
            }
            let best: BTreeSet<usize> = best.into_values().map(|(_, at)| at).collect();
            let mut at = 0..;
            all.retain(|_| at.next().is_some_and(|at| best.contains(&at)));
        }
    }

    pub fn thing(&self, at: &Original) -> Option<&Thing<'s>> {
        let number = self.things.binary_search_by(|thing| thing.at.cmp(at)).ok()?;
        self.things.get(number)
    }

    /// Whether anything lies in a place, or ever came there.
    pub fn knows(&self, place: &Place) -> bool {
        self.shelf.places.contains_key(place)
            || self.things.iter().any(|thing| thing.at.place.is_in(place))
    }

    fn named(&self, all: &Named, place: &Place, name: &str) -> Vec<&Thing<'s>> {
        let all = all.get(&(place.clone(), name)).into_iter().flatten();
        all.filter_map(|(_, number)| self.things.get(*number)).collect()
    }

    /// The versions of a name in a place, the newest last.
    pub fn versions(&self, place: &Place, name: &str) -> Vec<&Thing<'s>> {
        self.named(&self.versions, place, name)
    }

    /// What failed commands printed for a name in a place, the latest last.
    pub fn tries(&self, place: &Place, name: &str) -> Vec<&Thing<'s>> {
        self.named(&self.tries, place, name)
    }

    /// The last try for a name, if it failed: no version came since. What a command wrote as its
    /// errors is no try of its own.
    pub fn failed_last(&self, place: &Place, name: &str) -> Option<&Thing<'s>> {
        let last = |all: &Named<'s>| all.get(&(place.clone(), name))?.last().copied();
        let (newest, tried) = (last(&self.versions), last(&self.tries)?);
        let tried = Some(tried).filter(|tried| newest.is_none_or(|newest| newest.0 < tried.0));
        let tried = self.things.get(tried?.1)?;
        (!self.errors.contains(tried.at.to_string().as_str())).then_some(tried)
    }

    /// Whether a line tells of what a command wrote as its errors.
    pub fn is_errors(&self, line: &Line) -> bool {
        self.errors.contains(line.get("file"))
    }

    /// All names in the store that have versions or tries, each with its place.
    pub fn names(&self) -> BTreeSet<(&Place, &'s str)> {
        self.versions.keys().chain(self.tries.keys()).map(|(place, name)| (place, *name)).collect()
    }

    pub fn with_digits(&self, digits: &str) -> impl Iterator<Item = &Thing<'s>> {
        let numbers = self.by_digits.get(digits).into_iter().flatten();
        numbers.filter_map(|number| self.things.get(*number))
    }

    /// The thing at this path; or another with its digits, which decide: one that is there
    /// before one that is gone, then one in the same place, then the latest. The digits may
    /// also be those of a line: then it is the thing of which that one speaks.
    pub fn meant_by(&self, at: &Original) -> Option<&Thing<'s>> {
        let exact = |at: &Original| {
            let number = self.things.binary_search_by(|thing| thing.at.cmp(at)).ok()?;
            self.things.get(number)
        };
        let order =
            |thing: &&Thing<'s>| (thing.is_here(), thing.at.place == at.place, thing.order());
        let line = || self.shelf.noted(&at.file.digits).map(|noted| &noted.line);
        let of_line = || exact(&Original::read(line()?.get("file"))?);
        exact(at).or_else(|| self.with_digits(&at.file.digits).max_by_key(order)).or_else(of_line)
    }

    /// The same bytes elsewhere in the store. Nothing at all is not the same document twice.
    pub fn twins(&self, thing: &Thing) -> Vec<&Thing<'s>> {
        let own = self.lies_at(thing);
        let same = self.with_digits(&thing.at.file.digits);
        let same = same.filter(|twin| twin.at != thing.at && twin.at.to_string() != own);
        let gone = |twin: &&Thing| matches!(twin.lies, Lies::Here);
        if thing.size() == 0 { Vec::new() } else { same.filter(gone).collect() }
    }

    /// The newest version of a name, if that is another thing than this one. What was moved by
    /// hand has versions where it lay before, and where it lies now.
    pub fn newer(&self, thing: &Thing, name: &str) -> Option<&Thing<'s>> {
        let is_self = |one: &&Thing| {
            let lies_there = thing.lies == Lies::Moved(one.at.to_string());
            // A folder that was renamed tells of its own; what was put aside alone stays old.
            let was_there = thing.told == Told::Elsewhere && one.became(thing);
            one.at == thing.at || lies_there || was_there
        };
        let selves = self.with_digits(&thing.at.file.digits).filter(is_self);
        // By the hand-overs that gave it this name: it may have come under others since.
        let last = |one: &Thing| self.versions.get(&(one.at.place.clone(), name))?.last().copied();
        let newest = self.things.get(selves.filter_map(last).max()?.1);
        newest.filter(|newest| newest.at.file.digits != thing.at.file.digits)
    }

    /// What is meant by a name in a place: its newest version, or else its last try. Where none
    /// of them lies any more, and the last was moved by hand, what came there since counts.
    pub fn newest(&self, place: &Place, name: &str) -> Option<&Thing<'s>> {
        let versions = self.versions(place, name);
        let Some(last) = versions.last().copied() else { return self.tries(place, name).pop() };
        let is_moved = matches!(last.lies, Lies::Moved(_));
        let is_left = is_moved && versions.iter().all(|thing| thing.lies != Lies::Here);
        self.newer(last, name).filter(|_| is_left).or(Some(last))
    }

    /// The name by which a thing is spoken of: the one by which somebody asks, if it has that;
    /// or one of which it is the newest version; or else its last.
    pub fn name_as(&self, thing: &Thing<'s>, asked: &str) -> &'s str {
        let names = thing.names();
        let first = |is: &dyn Fn(&str) -> bool| names.iter().copied().find(|name| is(name));
        first(&|name| name == asked)
            .or_else(|| first(&|name| folded(name) == folded(asked)))
            .or_else(|| first(&|name| self.newer(thing, name).is_none()))
            .unwrap_or(thing.name())
    }

    /// Whether a thing is meant when somebody asks in a place and names no version: the newest
    /// there of a name that it has, or one without a name; and no mistake.
    pub fn is_current(&self, thing: &Thing<'s>, place: &Place) -> bool {
        let newer = || self.newer(thing, self.name_as(thing, ""));
        let is_newest = || newer().is_none_or(|newer| !newer.at.place.is_in(place));
        !thing.is_mistake() && (thing.failed() || is_newest())
    }

    /// Some things, none of them twice: what somebody moved by hand counts where it lies now,
    /// if that is one of them.
    pub fn once<'t>(&self, some: Vec<&'t Thing<'s>>) -> Vec<&'t Thing<'s>> {
        let is_moved = |thing: &Thing| matches!(thing.lies, Lies::Moved(_));
        if !some.iter().any(|thing| is_moved(thing)) {
            return some;
        }
        let there: BTreeSet<&Original> = some.iter().map(|thing| &thing.at).collect();
        let is_twice = |thing: &Thing| {
            let mut same = self.with_digits(&thing.at.file.digits);
            same.any(|one| there.contains(&one.at) && thing.became(one))
        };
        some.iter().copied().filter(|thing| !is_twice(thing)).collect()
    }

    /// Whether a line is called a mistake by its id in the notes of a folder.
    pub fn is_void(&self, folder: &str, line: &Line) -> bool {
        self.void.contains_key(&(folder, line.id()))
    }

    pub fn cite(&self, thing: &Thing) -> String {
        self.shelf.store.cite(&thing.at)
    }

    /// Where the bytes of a thing are, if they are here: at which path in the store.
    pub fn lies_at(&self, thing: &Thing) -> String {
        match &thing.lies {
            Lies::Moved(path) => path.clone(),
            Lies::Here | Lies::TakenOut | Lies::NotHereYet | Lies::Lost | Lies::Unseen => {
                thing.at.to_string()
            }
        }
    }

    pub fn path(&self, thing: &Thing) -> PathBuf {
        self.shelf.store.root.join(self.lies_at(thing))
    }
}

/// Of which originals a line tells, each with the line that calls it a mistake there: of those at
/// its paths in the folders where it stands, but in one that was renamed or copied only if one
/// lies there. If the folder that it names is none of these, it tells of what is gone there too,
/// so that the old name leads on: that is a mistake if it is one wherever it lies.
fn judged<'s>(
    shelf: &'s Shelf,
    noted: &'s Noted,
    void: &Void<'s>,
    marks: &Marks<'s>,
) -> Vec<(Original, Option<&'s Line>)> {
    let line = &noted.line;
    let Some(named) = Original::read(line.get("file")) else { return Vec::new() };
    let told = shelf.told(noted).into_iter().filter_map(|(folder, path)| {
        let at = Original::read(&path)?;
        let by_id = void.get(&(folder, line.id())).copied();
        let is_told = at == named || shelf.files.contains(&at);
        is_told.then(|| (at, by_id.or_else(|| mark(marks, &path, line))))
    });
    let mut told: Vec<(Original, Option<&Line>)> = told.collect();
    if !told.iter().any(|(at, _)| *at == named) && !shelf.files.contains(&named) {
        let least = told.iter().map(|(_, wrong)| *wrong).min_by_key(Option::is_some);
        told.push((named, least.unwrap_or_else(|| mark(marks, line.get("file"), line))));
    }
    told
}

impl Part<'_> {
    /// Puts the hand-overs in order. A file that comes again as it was, and with nothing said
    /// of when, is an old copy, and keeps its time.
    fn settle(&mut self) {
        self.looks.sort_by(|a, b| (a.line.at, a.line.id()).cmp(&(b.line.at, b.line.id())));
        let mut known: Vec<(&str, Moment, Moment)> = Vec::new();
        for look in &mut self.looks {
            let Some(dated) = Moment::read(look.line.get("dated")) else { continue };
            let name = look.line.get("name");
            let mut same = known.iter_mut().filter(|old| old.0 == name && old.1.is_same(&dated));
            match same.next() {
                Some((_, _, before)) if look.line.get("when").is_empty() => look.time = *before,
                Some((_, _, before)) => *before = look.time.max(*before),
                None => known.push((name, dated, look.time)),
            }
        }
        self.sort();
    }

    /// The latest last.
    fn sort(&mut self) {
        self.looks.sort_by(|a, b| a.order().cmp(&b.order()));
        self.wrong.sort_by(|(a, _), (b, _)| (a.at, a.id()).cmp(&(b.at, b.id())));
    }
}

/// The time that a hand-over tells: when it was read there, or else when it was written down.
fn time(noted: &Noted) -> Moment {
    let line = &noted.line;
    let told = line.at.told(line.get("when")).map_or(line.at, |(_, last)| last.min(line.at));
    if noted.below < line.at { told.min(noted.below.just_before()) } else { told }
}

/// All lines that call something a mistake, each with what it tells in its folders.
fn wrong(shelf: &Shelf) -> impl Iterator<Item = (&str, String, &Line)> {
    let wrong = shelf.lines.iter().filter(|noted| noted.line.kind == Kind::Wrong);
    wrong.flat_map(|noted| {
        let told = shelf.told(noted).into_iter();
        told.map(|(folder, path)| (folder, path, &noted.line))
    })
}

/// The lines that are called a mistake by their ids. The one that does may itself be called a
/// mistake by a later one, and that one again: this goes on until nothing changes any more.
fn void(shelf: &Shelf) -> Void<'_> {
    let wrong: Vec<(&str, String, &Line)> =
        wrong(shelf).filter(|(_, _, line)| !line.get("line").is_empty()).collect();
    let mut void = Void::new();
    for _ in 0..=wrong.len() {
        let counts =
            wrong.iter().filter(|(folder, _, line)| !void.contains_key(&(*folder, line.id())));
        let next: Void =
            counts.map(|(folder, _, line)| ((*folder, line.get("line")), *line)).collect();
        let is_same = next.keys().eq(void.keys());
        void = next;
        if is_same {
            break;
        }
    }
    void
}

/// The paths that lines call a mistake which count themselves.
fn marks<'s>(shelf: &'s Shelf, void: &Void<'s>) -> Marks<'s> {
    let marks = wrong(shelf).filter(|(folder, _, line)| {
        line.get("line").is_empty() && !void.contains_key(&(*folder, line.id()))
    });
    marks.map(|(_, path, line)| (path, line)).collect()
}

/// The last line that calls what this one tells of a path a mistake: up to when, it says.
fn mark<'s>(marks: &Marks<'s>, path: &str, line: &Line) -> Option<&'s Line> {
    let is_meant = |(named, wrong): &&(String, &Line)| {
        let is_below = named.ends_with('/') && path.starts_with(named.as_str());
        (is_below || named == path) && line.at <= wrong.at
    };
    marks.iter().rev().find(is_meant).map(|(_, wrong)| *wrong)
}
