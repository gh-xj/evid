//! `evid search`: the lines that have all the words, newest first. One pass over the things
//! answers one question. If it finds nothing, looser questions are asked in the same way, and
//! what they find is marked with what was loosened.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::mem;
use std::time::Duration;

use serde_json::Value;
use serde_json::value::RawValue;

use crate::answer::{Answer, Missed, Row, many};
use crate::args::Asked;
use crate::day::{Moment, Stretch};
use crate::name::{Original, Place, join_path};
use crate::room::Room;
use crate::story::{Lies, Story, Thing};
use crate::surface::{FROM, IN, JSON, WHEN};
use crate::tell::{bare, lies, row};
use crate::text::{
    LETTER, NoWords, UNREAD, Units, all_cells, as_seen, cells, json, rows_of, without_cells,
    without_own,
};
use crate::view;
use crate::what::{self, Meant, Reach};
use crate::words::{
    Seen, Wanted, around, find, folded, has_several, inside, lines, named, parts, phrase, pieces,
    squeezed,
};
use crate::{Exit, each};

/// So many lines are shown, and so many of what a looser question found.
const SHOWN: usize = 20;
const NEAR: usize = 5;
/// So much of a line is shown at most.
const LONG: usize = 2000;
/// So many words can be asked for at once: each is one bit of a `Seen`.
const WORDS: usize = 100;

/// Lines of an original, from and to.
type Lines = Option<(usize, usize)>;

/// How near the lines come to a question, whoever they are from and of whatever time: the
/// words are in none of them, or only inside longer ones, or as they were asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Near {
    #[default]
    Nowhere,
    Inside,
    There,
}

/// What there is to know of a thing that was read; or why it has no words.
type Known = Result<Whole, NoWords>;

/// How many parts of a thing were not read; how many of its lines tell neither a time nor a sender,
/// if those that do were asked for; why what was not found in it may be there all the same; and
/// whether it is a page, which carries data beside what a reader sees.
#[derive(Default)]
struct Whole {
    unread: usize,
    untold: usize,
    doubt: &'static str,
    is_page: bool,
}

/// What puts hits in order, the best first.
type Rank = (Reverse<u32>, Duration, Reverse<Moment>, Lines);

/// What is loosened in a question: one thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Loose {
    Nothing,
    Version,
    Border,
    Data,
    Time,
    Whom,
    Place,
    Path,
    Words,
}

/// One question.
#[derive(Clone)]
struct Asks {
    words: Vec<String>,
    from: String,
    when: Option<Stretch>,
    place: Place,
    /// Only this thing is meant, and all versions of the name by which it was asked for.
    only: Option<(Original, String)>,
    loose: Loose,
    /// So many lines are given: the best for whoever reads them, all for a program.
    most: usize,
}

/// What a message tells of itself: its sender, and its time as it is written there.
#[derive(Default)]
struct Own {
    whom: String,
    written: String,
    time: Option<Moment>,
}

/// A line that was found; or a thing as a whole, by its name and its notes.
struct Hit {
    time: Moment,
    own: Own,
    /// The hand-over that fits, if it is not the last of its thing.
    came: String,
    lines: Lines,
    text: String,
    /// How many of the words it has.
    words: u32,
}

/// A part of a text: the number of its first line, how it stands there and how it is read, and
/// the lines of the original that its lines are, if it does not simply have the same.
struct Part<'t> {
    first: usize,
    raw: &'t str,
    shown: &'t str,
    names: Vec<Lines>,
}

/// One line of a text, and the words that it has.
struct OneLine<'t> {
    number: usize,
    lines: Lines,
    seen: Seen,
    raw: &'t str,
    shown: &'t str,
    units: Units,
}

/// What one pass found: how many lines in how many things, and the best of them, each with the
/// number of its thing; and what it could not read.
#[derive(Default)]
struct Found<'a, 's> {
    things: Vec<&'a Thing<'s>>,
    count: usize,
    of: usize,
    near: Near,
    hits: Vec<(usize, Hit)>,
    /// Those of the things that are pages, or could be.
    pages: Vec<&'a Thing<'s>>,
    mute: usize,
    /// Parts that nothing here reads: of letters, and packed strings.
    unread: usize,
    untold: usize,
    missed: Vec<Missed>,
    /// The places on disks that are away of things that lie there.
    away: Vec<&'a Place>,
}

impl Found<'_, '_> {
    /// How many things or folders were not read. Of what lies on a disk that is away only the
    /// disk is named.
    fn not_read(&self) -> usize {
        let disks: BTreeSet<&str> = self.away.iter().map(|place| place.outermost()).collect();
        (self.missed.len() + self.away.len()).saturating_sub(disks.len())
    }
}

pub fn run(asked: &Asked<'_>) -> Answer {
    let words = asked.all().into_iter().map(phrase).filter(|word| !word.is_empty());
    let words: Vec<String> = words.collect();
    let (what, from, when) = (asked.value(&IN), folded(asked.value(&FROM)), asked.value(&WHEN));
    let stretch = Stretch::read(when);
    if stretch.is_none() && !when.is_empty() {
        let how = "write --when 2031-05-01..2031-05-31, or --when '2031-05-03 09:15'";
        return Answer::refused(format!("--when is a day, or two with .. between: {how}"));
    }
    if words.len() > WORDS {
        return Answer::refused(format!("these are too many words: write at most {WORDS}"));
    }
    // What stands outside the place is counted too.
    let answer = what::about(what, Reach::All, |story, meant, _| {
        let (place, only) = match meant {
            Meant::Place(place) => (place, None),
            Meant::Thing(thing, _) => {
                let name = story.name_as(thing, what::name_in(what)).to_owned();
                (thing.at.place.clone(), Some((thing.at.clone(), name)))
            }
            // Where there is no such place, nobody has looked.
            Meant::Nothing => return Answer { exit: Exit::CouldNot, ..what::nothing(story, what) },
        };
        let most = if asked.has(&JSON) { usize::MAX } else { SHOWN };
        let loose = Loose::Nothing;
        Asks { words, from, when: stretch, place, only, loose, most }.answer(story)
    });
    answer.as_verdict()
}

impl Asks {
    /// The same question with one thing loosened, if it has that.
    fn loosened(&self, loose: Loose) -> Option<Asks> {
        let has_it = match loose {
            Loose::Nothing | Loose::Version => true,
            Loose::Border | Loose::Data | Loose::Words => !self.words.is_empty(),
            Loose::Path => !self.words.is_empty() || !self.from.is_empty(),
            Loose::Time => self.when.is_some(),
            Loose::Whom => !self.from.is_empty(),
            Loose::Place => !self.place.as_str().is_empty(),
        };
        has_it.then(|| Asks { loose, most: NEAR, ..self.clone() })
    }

    fn answer(&self, story: &Story) -> Answer {
        let mut found = self.pass(story);
        let times: Vec<Moment> = found.things.iter().map(|thing| thing.time()).collect();
        let (first, last) = (times.iter().min(), times.iter().max());
        let store = &story.shelf.store;
        let place = match &self.only {
            Some((at, name)) if name.is_empty() => store.cite(at),
            Some((_, name)) => store.cite(join_path(self.place.as_str(), name)),
            None => store.cite(&self.place),
        };
        let is_away = found.things.len() == found.away.len();
        let is_read = found.things.len() - found.away.len();
        let mut read = format!("read: {} of {place}", many(is_read, "thing"));
        if let Some((first, last)) = first.zip(last).filter(|_| !is_away) {
            read.push_str(&format!(", from {} to {}", first.short(), last.short()));
        }
        let older = self.loosened(Loose::Version).map_or(0, |asks| asks.things(story).len());
        let outside = self.loosened(Loose::Place).map(|asks| asks.pass(story));
        let (more, unread) = outside.as_ref().map_or((0, 0), |all| (all.count, all.not_read()));
        let wrong = story.things.iter().filter(|thing| thing.is_mistake() && self.is_meant(thing));
        for (count, what) in [
            (older, "older versions passed over"),
            (wrong.count(), "mistakes passed over"),
            (found.mute, "without words (pictures and the like)"),
            (found.unread, "parts not read"),
            (found.untold, "lines that tell no time and no sender"),
            (found.not_read(), "not read"),
            (more, "more lines elsewhere in the store"),
            (unread, "not read elsewhere"),
        ] {
            read.push_str(&if count > 0 { format!("; {what}: {count}") } else { String::new() });
        }
        let (count, of, asked) = (found.count, found.of, self.asked());
        if count > 0 {
            let (lines, of) = (many(count, "line"), many(of, "thing"));
            let have = if count == 1 { "has" } else { "have" };
            let most = format!("; shown: {}, of each folder in turn the newest", self.most);
            let shown = if count > self.most { most } else { String::new() };
            let first = format!("{lines} in {of} {have} {asked}{shown}; {read}");
            let rows = self.rows(story, &mut found);
            return Answer { rows, missed: found.missed, ..Answer::yes(first) };
        }
        let whom = Asks { words: Vec::new(), when: None, ..self.clone() };
        let came = |asks: Asks| asks.pass(story).count > 0;
        let is_whom = self.from.is_empty() || came(whom.clone());
        let control = control(story, &found.things);
        let (exit, why) = if !is_whom && whom.loosened(Loose::Version).is_some_and(came) {
            (Exit::No, format!("only older versions came from {}", named(&self.from)))
        } else if !is_whom {
            (Exit::CouldNot, format!("nothing here ever came from {}", named(&self.from)))
        } else if self.when.zip(last).is_some_and(|(when, last)| when.is_after(last)) {
            (Exit::CouldNot, "that is after the last look".to_owned())
        } else if let Some((word, cite)) = control {
            let asked = [(self.when.is_some(), "--when"), (!self.from.is_empty(), "--from")];
            let asked = asked.iter().filter(|(is_asked, _)| *is_asked).map(|(_, flag)| *flag);
            let free = asked.collect::<Vec<_>>().join(" and ");
            let free = if free.is_empty() { free } else { format!(" without {free}") };
            (Exit::No, format!("the same search{free} does find {} in {cite}", named(&word)))
        } else {
            let is_seen = found.missed.is_empty();
            let why = if is_seen { "nothing with words is there" } else { "nobody could read it" };
            (Exit::CouldNot, why.to_owned())
        };
        let answer = Answer::new(exit, Some(format!("no line has {asked}; {read}; {why}")));
        let rows = self.nearly(story, &found, outside);
        answer.with(rows).missing(found.missed, Exit::No)
    }

    /// What looser questions find where no line fits: the best of each. Each of them reads all
    /// things once more, but where it is known what it will find.
    fn nearly(&self, story: &Story, found: &Found, mut outside: Option<Found>) -> Vec<Row> {
        let mut rows = Vec::new();
        for loose in [
            Loose::Version,
            Loose::Border,
            Loose::Data,
            Loose::Time,
            Loose::Whom,
            Loose::Place,
            Loose::Path,
        ] {
            let Some(asks) = self.loosened(loose) else { continue };
            let more = match loose {
                Loose::Border if found.near < Near::Inside => None,
                Loose::Time | Loose::Whom if found.near < Near::There => None,
                Loose::Data => Some(asks.pass_over(story, found.pages.clone())),
                Loose::Place => outside.take(),
                Loose::Path => Some(asks.pass_over(story, asks.by_path(&found.things))),
                Loose::Nothing
                | Loose::Version
                | Loose::Border
                | Loose::Time
                | Loose::Whom
                | Loose::Words => Some(asks.pass(story)),
            };
            rows.extend(more.into_iter().flat_map(|mut more| asks.rows(story, &mut more)));
        }
        let words = self.words.iter().flat_map(|word| pieces(word)).take(WORDS);
        let asks = self.loosened(Loose::Words).filter(|_| rows.is_empty());
        let asks = asks.map(|asks| Asks { words: words.collect(), ..asks });
        // One word is no looser than itself.
        let asks = asks.filter(|asks| self.words.len() > 1 || asks.words != self.words);
        rows.extend(asks.iter().flat_map(|asks| asks.rows(story, &mut asks.pass(story))));
        rows
    }

    /// The question, as it was understood.
    fn asked(&self) -> String {
        let mut asked: Vec<String> = self.words.iter().map(|word| named(word)).collect();
        asked.extend((!self.from.is_empty()).then(|| format!("from {}", named(&self.from))));
        asked.extend(self.when.map(|_| "that time".to_owned()));
        if asked.is_empty() { "words".to_owned() } else { asked.join(" and ") }
    }

    /// Whether a thing lies in the place that was asked, and has the name.
    fn is_meant(&self, thing: &Thing) -> bool {
        let is_place = thing.at.place.is_in(&self.place);
        self.only.as_ref().map_or(is_place, |(at, name)| {
            let has_name = || thing.names().contains(&name.as_str());
            thing.at == *at || thing.at.place == at.place && has_name()
        })
    }

    fn is_in_reach<'s>(&self, story: &Story<'s>, thing: &Thing<'s>) -> bool {
        let is_place = self.is_meant(thing);
        let is_current = story.is_current(thing, &self.place)
            || self.only.is_some() && is_place
            || self.is_of_then(story, thing);
        !thing.is_mistake()
            && thing.lies != Lies::TakenOut
            && is_place != (self.loose == Loose::Place)
            && is_current != (self.loose == Loose::Version)
    }

    /// Whether a thing came at the time that was asked for, and nothing newer of its name did
    /// then: who asks what happened on a day means the version of that day.
    fn is_of_then<'s>(&self, story: &Story<'s>, thing: &Thing<'s>) -> bool {
        let Some(when) = self.when.filter(|_| self.loose != Loose::Time) else { return false };
        let came = |thing: &Thing| thing.looks.iter().any(|look| when.holds(&look.time));
        let versions = story.versions(&thing.at.place, story.name_as(thing, ""));
        let mut newer = versions.iter().rev().take_while(|one| one.at != thing.at);
        came(thing) && !newer.any(|one| came(one))
    }

    fn things<'a, 's>(&self, story: &'a Story<'s>) -> Vec<&'a Thing<'s>> {
        let is_in_reach = each(&story.things, |thing| self.is_in_reach(story, thing));
        let things = story.things.iter().zip(is_in_reach).filter(|(_, is_in_reach)| *is_in_reach);
        story.once(things.map(|(thing, _)| thing).collect())
    }

    /// Those of some things that came from a path which has one of the words, or the sender.
    fn by_path<'a, 's>(&self, things: &[&'a Thing<'s>]) -> Vec<&'a Thing<'s>> {
        let has_some = |path: &str| {
            let seen = find(path, &[0], &self.words).remove(&0).unwrap_or_default();
            seen.whole != 0 || !self.from.is_empty() && folded(path).contains(&self.from)
        };
        let is_it =
            |thing: &&&Thing| thing.looks.iter().any(|look| has_some(look.line.get("path")));
        things.iter().filter(is_it).copied().collect()
    }

    fn pass<'a, 's>(&self, story: &'a Story<'s>) -> Found<'a, 's> {
        self.pass_over(story, self.things(story))
    }

    fn pass_over<'a, 's>(&self, story: &'a Story<'s>, things: Vec<&'a Thing<'s>>) -> Found<'a, 's> {
        let mut found = Found { things, ..Found::default() };
        // The biggest first: else one that comes last is waited for.
        let mut order: Vec<(usize, &Thing)> = found.things.iter().copied().enumerate().collect();
        order.sort_by_key(|(_, thing)| Reverse(thing.size()));
        let read = each(&order, |(_, thing)| self.read(story, thing));
        let mut read: Vec<_> = order.into_iter().zip(read).collect();
        read.sort_by_key(|((number, _), _)| *number);
        for ((number, thing), (count, hits, near, known)) in read {
            found.pages.extend(match &known {
                Ok(whole) => whole.is_page.then_some(thing),
                Err(NoWords::Unread(_)) => Some(thing),
                Err(NoWords::Mute) => None,
            });
            found.near = found.near.max(near);
            found.count += count;
            found.of += usize::from(count > 0);
            found.hits.extend(hits.into_iter().map(|hit| (number, hit)));
            match known {
                Err(NoWords::Unread(_)) if story.shelf.is_away(&thing.at.place) => {
                    found.away.push(&thing.at.place);
                }
                Err(NoWords::Unread(why)) => found.missed.push(Missed::new(story.cite(thing), why)),
                Err(NoWords::Mute) => found.mute += 1,
                Ok(Whole { unread, untold, doubt, .. }) => {
                    found.unread += unread;
                    found.untold += untold;
                    let missed = || Missed::new(story.cite(thing), doubt);
                    found.missed.extend((!doubt.is_empty()).then(missed));
                }
            }
        }
        found.missed.extend(story.shelf.missed_in(&self.place));
        found.hits.sort_by_key(|(number, hit)| (self.order(hit), *number));
        found
    }

    /// The best first: what has the most words, what is nearest to the time that was asked
    /// for, what is newest.
    fn order(&self, hit: &Hit) -> Rank {
        (Reverse(hit.words), self.far(&hit.time), Reverse(hit.time), hit.lines)
    }

    /// How far a time is from the one that was asked for, if another will do.
    fn far(&self, time: &Moment) -> Duration {
        let when = self.when.filter(|_| self.loose == Loose::Time);
        when.map(|when| when.misses_by(time)).unwrap_or_default()
    }

    /// Leaves only the best hits. If there are more than are shown, those that are equally good
    /// take turns: of each folder of the store the first, then of each the second, and so within a
    /// folder, down to the thing. What comes in every hour does not hide what came once.
    fn choose(&self, found: &mut Found) {
        if found.hits.len() <= self.most {
            return;
        }
        let paths: Vec<String> = found.things.iter().map(|thing| thing.at.to_string()).collect();
        let path = |number: &usize| paths.get(*number).map(String::as_str).unwrap_or_default();
        let depths = found.hits.iter().map(|(number, _)| path(number).matches('/').count());
        // Its turn, its place among all, and the hit.
        let all = found.hits.iter().enumerate().map(|(at, hit)| (0, at, hit));
        let mut all: Vec<(usize, usize, &(usize, Hit))> = all.collect();
        // From the things up to the folders of the store, each hit gets its turn among those
        // that lie beside it.
        for depth in (0..=depths.max().unwrap_or_default()).rev() {
            let mut turns = BTreeMap::new();
            for (turn, _, (number, hit)) in &mut all {
                let (words, far, ..) = self.order(hit);
                let path = path(number);
                let end = path.match_indices('/').nth(depth).map_or(path.len(), |(at, _)| at);
                let next = turns.entry((words, far, path.get(..end))).or_insert(0);
                *turn = *next;
                *next += 1;
            }
            all.retain(|(turn, ..)| *turn < self.most);
            all.sort_by_key(|(turn, at, (_, hit))| {
                let (words, far, ..) = self.order(hit);
                (words, far, *turn, *at)
            });
        }
        let best: BTreeSet<usize> = all.iter().take(self.most).map(|(_, at, _)| *at).collect();
        let mut places = 0..;
        found.hits.retain(|_| places.next().is_some_and(|at| best.contains(&at)));
    }

    /// The best hits, each with what was loosened for it.
    fn rows(&self, story: &Story, found: &mut Found) -> Box<dyn Iterator<Item = Row>> {
        let how = match self.loose {
            Loose::Nothing => "",
            Loose::Version => "in an older version",
            Loose::Border => "inside longer words",
            Loose::Data => "in the data of a page, where a reader may not see it",
            Loose::Time => "at another time",
            Loose::Whom => "from somebody else",
            Loose::Place => "in another place",
            Loose::Path => "by the path from which it came",
            Loose::Words => "only some of the words",
        };
        self.choose(found);
        let hits = mem::take(&mut found.hits);
        let numbers: BTreeSet<usize> = hits.iter().map(|(number, _)| *number).collect();
        let of_things = numbers.into_iter().filter_map(|number| {
            let thing = found.things.get(number)?;
            let name = story.name_as(thing, self.only.as_ref().map_or("", |(_, name)| name));
            Some((number, (row(story, thing, name), story.cite(thing))))
        });
        let of_things: BTreeMap<usize, (Row, String)> = of_things.collect();
        let row = move |(number, hit): (usize, Hit)| {
            let (mut row, whole) = of_things.get(&number)?.clone();
            let Own { whom, written, time } = &hit.own;
            let time = if time.is_some() { written.clone() } else { hit.time.text() };
            let cite = match hit.lines {
                Some((from, to)) if from == to => format!("{whole}#{from}"),
                Some((from, to)) => format!("{whole}#{from}-{to}"),
                None => whole.clone(),
            };
            row.text = row.text.replacen(&whole, &cite, 1);
            for (is_told, more) in [
                (!written.is_empty(), format!("  written {written}")),
                (!whom.is_empty(), format!("  by {whom}")),
                (!hit.came.is_empty(), format!("  {}", hit.came)),
                (!how.is_empty(), format!("  [{how}]")),
                (!hit.text.is_empty(), format!("\n    {}", hit.text)),
            ] {
                row.text.push_str(if is_told { &more } else { "" });
            }
            for (key, value) in [
                ("cite", cite.as_str()),
                ("text", &hit.text),
                ("time", &time),
                ("whom", whom),
                ("loosened", how),
            ] {
                row.keys.insert(key.to_owned(), value.into());
            }
            Some(row)
        };
        Box::new(hits.into_iter().filter_map(row))
    }

    /// Reads one thing: how many of its lines fit, the best of them, how near the others come,
    /// and what was not read of it. Its name and its notes count as standing in each of its lines.
    fn read(&self, story: &Story, thing: &Thing) -> (usize, Vec<Hit>, Near, Known) {
        let mut told = format!("{} {}", thing.at.place, thing.at.file.given());
        for look in &thing.looks {
            // A path has the folders of all in it: it counts where nothing else is found.
            let path = (self.loose == Loose::Path).then_some("path");
            for key in ["name", "from", "by", "ran", "quote"].into_iter().chain(path) {
                let list = look.line.list(key).join(" ");
                told.push_str(&format!(" {} {list}", look.line.get(key)));
            }
        }
        let told = find(&told, &[0], &self.words).remove(&0).unwrap_or_default();
        let (mut count, mut hits, mut near) = (0, Vec::new(), Near::Nowhere);
        let (mut worst, mut untold) = (None, 0);
        let mut judge = |one: OneLine| {
            near = near.max(self.near(one.seen, told));
            if !self.has_words(one.seen, told) {
                return;
            }
            let own = told_by(one.raw, one.units);
            // Without words, a line that tells neither its time nor its sender is no answer.
            if self.words.is_empty() && own.whom.is_empty() && own.time.is_none() {
                untold += usize::from(!one.raw.trim().is_empty());
                return;
            }
            let Some(hit) = self.judge(thing, one.seen, told, own) else { return };
            count += 1;
            if worst.is_none_or(|worst| self.order(&hit) < worst) {
                let shown = without_cells(one.shown.to_owned());
                let is_one = !shown.trim_end().contains('\n');
                let text = if is_one { shown } else { squeezed(&shown) };
                let lines = one.lines.filter(|_| one.units != Units::Paragraphs);
                hits.push(Hit { lines, text: around(&text, &self.words, LONG), ..hit });
            }
            if hits.len() == self.most.saturating_mul(2) {
                worst = self.best(&mut hits);
            }
        };
        let known = match lies(story, thing).filter(|not| not.exit != Exit::Yes) {
            Some(not) => Err(NoWords::Unread(not.why)),
            None => self.lines_of(story, thing, told, &mut judge),
        };
        // It was found out at its end that the bytes are not what they were.
        if known.is_err() {
            (count, hits) = (0, Vec::new());
        }
        near = near.max(self.near(told, told));
        let whole = self.judge(thing, told, told, Own::default());
        // The thing as a whole stands for all of its lines.
        let is_told = count == 0 || whole.is_none();
        let untold = if is_told { 0 } else { untold };
        if count == 0 {
            (count, hits) = (whole.iter().count(), whole.into_iter().collect());
        }
        self.best(&mut hits);
        (count, hits, near, known.map(|whole| Whole { untold, ..whole }))
    }

    /// Leaves of some hits the best, in their order, and gives the rank of the last of them.
    fn best(&self, hits: &mut Vec<Hit>) -> Option<Rank> {
        hits.sort_by_key(|hit| self.order(hit));
        hits.truncate(self.most);
        hits.last().map(|hit| self.order(hit))
    }

    /// Hands over the lines of a thing that could fit, and counts the parts of letters and the
    /// packed strings that nothing here reads. `told` are the words that stand in its name and its
    /// notes.
    fn lines_of(
        &self,
        story: &Story,
        thing: &Thing,
        told: Seen,
        each: &mut dyn FnMut(OneLine),
    ) -> Known {
        if self.loose == Loose::Data {
            for one in view::data(&story.path(thing), &thing.at).unwrap_or_default() {
                // A word alone is a name or a number there.
                let some = one.words.lines().filter(|line| has_several(line));
                let text = as_seen(without_own(&some.collect::<Vec<_>>().join("\n")));
                let (starts, names) = (lines(&text), Vec::new());
                let whole = Part { first: 1, raw: &text, shown: &text, names };
                self.part(&whole, [&starts, &starts], one.units, each);
            }
            return Ok(Whole { is_page: true, ..Whole::default() });
        }
        let text = view::open(&story.shelf.store, &story.path(thing), &thing.at)?;
        let units = text.units;
        let whole = Whole { doubt: text.doubt, is_page: text.is_page, ..Whole::default() };
        let copy = text.copy.as_ref().filter(|_| !self.words.is_empty());
        // What was not read is counted all the same: the quick look asks for its mark too.
        let asked: Vec<String> = self.words.iter().cloned().chain([folded(UNREAD)]).collect();
        let seen = copy.and_then(|mut copy| inside(&mut copy, &asked).ok()?);
        let mark = 1_u128 << self.words.len();
        let unread = copy.filter(|_| seen.is_none_or(|seen| seen & mark != 0));
        let unread = unread.map_or(0, view::unread);
        if seen.is_some_and(|seen| !self.can_have_words(seen & (mark - 1), told)) {
            return Ok(Whole { unread, ..whole });
        }
        let wanted = copy.and_then(|copy| self.wanted(copy, told).ok());
        // A mailbox is held whole.
        let _room = (units == Units::Letters).then(|| Room::take(thing.size()));
        if units == Units::Letters {
            let text = view::all(text)?;
            let (starts, names): (Vec<usize>, Vec<Lines>) = letters(&text).into_iter().unzip();
            let all = Part { first: 1, raw: &text, shown: &without_own(&text), names };
            self.part(&all, [&starts, &starts], units, each);
            let unread = memchr::memmem::find_iter(text.as_bytes(), UNREAD).count();
            return Ok(Whole { unread, ..whole });
        }
        let mut source: Box<dyn Read> = match &wanted {
            Some(wanted) => Box::new(Wanted::new(text.text, wanted)),
            None => text.text,
        };
        let mut unread = unread;
        let read = parts(&mut source, &mut |first, again, raw| {
            let shown = match units {
                Units::Messages => Cow::Owned(json::seen(raw)),
                Units::Cells(b',') => Cow::Owned(cells(raw, b',')),
                Units::Paragraphs => Cow::Owned(without_own(raw)),
                Units::Lines | Units::Cells(_) | Units::Letters => Cow::Borrowed(raw),
            };
            let (mut raws, mut starts, mut names) = (lines(raw), lines(&shown), Vec::new());
            if copy.is_none() && matches!(units, Units::Messages | Units::Paragraphs) {
                // Of the lines that come again, in the next part.
                let end = starts.get(again.saturating_sub(first)).copied().unwrap_or(shown.len());
                let some = shown.get(..end).unwrap_or_default().as_bytes();
                unread += memchr::memmem::find_iter(some, UNREAD).count();
            }
            if let Units::Cells(sign) = units {
                let rows = rows_of(raw, sign);
                let ends = rows.iter().skip(1).copied().chain([raws.len()]);
                let of_row = |(at, end)| Some((first + at, first + end - 1));
                names = rows.iter().zip(ends).map(of_row).collect();
                raws = rows.iter().filter_map(|at| raws.get(*at).copied()).collect();
                starts = rows.iter().filter_map(|at| starts.get(*at).copied()).collect();
            }
            let part = Part { first, raw, shown: &shown, names };
            // A line that comes again is judged there, with what follows it.
            self.part(&part, [&raws, &starts], units, &mut |one| {
                if one.number < again {
                    each(one);
                }
            });
        });
        read.map(|()| Whole { unread, ..whole }).map_err(|why| NoWords::Unread(why.to_string()))
    }

    /// The numbers of the lines that can have enough of the words, by a view, which has the same
    /// lines: to read out the others of the original takes long. It does not say which commas part
    /// two numbers, so here all do.
    fn wanted(&self, mut view: &File, told: Seen) -> io::Result<BTreeSet<usize>> {
        let mut wanted = BTreeSet::new();
        view.rewind()?;
        parts(&mut view, &mut |first, again, shown| {
            let shown = all_cells(shown);
            let seen = find(&shown, &lines(&shown), &self.words).into_iter();
            let seen = seen.filter(|(_, seen)| self.can_have_words(seen.inside, told));
            wanted.extend(seen.map(|(unit, _)| first + unit).filter(|number| *number < again));
        })?;
        Ok(wanted)
    }

    /// The same for a part of a text; `starts` is where its lines begin, as they stand there
    /// and as they are read.
    fn part(
        &self,
        part: &Part,
        starts: [&[usize]; 2],
        units: Units,
        each: &mut dyn FnMut(OneLine),
    ) {
        let [raws, starts] = starts;
        let mut seen = find(part.shown, starts, &self.words);
        if self.words.is_empty() {
            seen.extend((0..starts.len()).map(|unit| (unit, Seen::default())));
        }
        for (unit, seen) in seen {
            let own = |unit: usize| {
                let number = part.first + unit;
                part.names.get(unit).copied().unwrap_or(Some((number, number)))
            };
            // A phrase that goes over a line end stands in the lines from its first to its last.
            let last = unit + seen.more;
            let lines = own(unit).zip(own(last)).map(|((from, _), (_, to))| (from, to));
            let number = lines.map_or(part.first + unit, |(from, _)| from);
            let (raw, shown) =
                (between(part.raw, raws, unit, unit), between(part.shown, starts, unit, last));
            each(OneLine { number, lines, seen, raw, shown, units });
        }
    }

    /// Whether something that has these words, or is told of a thing with those, has enough.
    fn has_words(&self, seen: Seen, told: Seen) -> bool {
        match self.loose {
            Loose::Words => seen.whole != 0,
            Loose::Border => self.near(seen, told) >= Near::Inside,
            Loose::Nothing
            | Loose::Version
            | Loose::Data
            | Loose::Time
            | Loose::Whom
            | Loose::Place
            | Loose::Path => self.near(seen, told) == Near::There,
        }
    }

    /// How near something that has these words comes, if it is told of a thing with those.
    fn near(&self, seen: Seen, told: Seen) -> Near {
        let all = (1_u128 << self.words.len()) - 1;
        if (seen.whole != 0 || all == 0) && (seen.whole | told.whole) == all {
            Near::There
        } else if seen.inside != 0 && (seen.inside | told.inside) == all {
            Near::Inside
        } else {
            Near::Nowhere
        }
    }

    /// Whether some line of a text can have enough of the words, if these are all that stand in
    /// it, be it inside longer ones.
    fn can_have_words(&self, seen: u128, told: Seen) -> bool {
        let all = Seen { inside: seen, ..Seen::default() };
        self.loose == Loose::Words && seen != 0 || self.near(all, told) >= Near::Inside
    }

    /// Whether a line fits, with the sender and the time that it tells of itself; if it tells
    /// none, those of a hand-over of its thing are asked, both of the same one.
    fn judge(&self, thing: &Thing, seen: Seen, told: Seen, own: Own) -> Option<Hit> {
        if !self.has_words(seen, told) {
            return None;
        }
        let is_from = |whom: &str| folded(whom).contains(&self.from);
        let holds = |time: &Moment| self.when.is_none_or(|when| when.holds(time));
        let fits = |(whom, time): &(&str, Moment)| {
            (is_from(&own.whom) || is_from(whom)) != (self.loose == Loose::Whom)
                && holds(own.time.as_ref().unwrap_or(time)) != (self.loose == Loose::Time)
        };
        let key = if self.loose == Loose::Path { "path" } else { "from" };
        let looks = thing.looks.iter().map(|look| (look.line.get(key), look.time));
        let none = thing.looks.is_empty().then(|| ("", thing.time()));
        let looks = looks.chain(none).filter(fits);
        let (whom, at) = looks.min_by_key(|(_, time)| (self.far(time), Reverse(*time)))?;
        // What stands in the row of the thing is its last hand-over.
        let is_other = own.time.is_none() && !at.is_same(&thing.time()) || key == "path";
        let from = if whom.is_empty() { String::new() } else { format!(" from {}", bare(whom)) };
        let came =
            if is_other { format!("it came{from} on {}", at.short()) } else { String::new() };
        let (time, words) = (own.time.unwrap_or(at), (seen.whole | seen.inside).count_ones());
        Some(Hit { time, own, came, lines: None, text: String::new(), words })
    }
}

/// The lines of a text from one to another, by the places where its lines begin.
fn between<'t>(text: &'t str, starts: &[usize], from: usize, to: usize) -> &'t str {
    let end = starts.get(to + 1).copied().unwrap_or(text.len());
    starts.get(from).and_then(|start| text.get(*start..end)).unwrap_or_default()
}

/// The first word of the newest thing that has one, and where it stands: a search that does
/// not find it there does not work.
fn control(story: &Story, things: &[&Thing]) -> Option<(String, String)> {
    let mut things: Vec<&&Thing> = things.iter().filter(|thing| thing.is_here()).collect();
    things.sort_by_key(|thing| Reverse(thing.time()));
    things.into_iter().find_map(|thing| {
        let words = view::open(&story.shelf.store, &story.path(thing), &thing.at).ok()?;
        let mut head = Vec::new();
        words.text.take(1 << 14).read_to_end(&mut head).ok()?;
        let text = String::from_utf8_lossy(&head);
        // As the search itself reads them.
        let text = match words.units {
            Units::Messages => json::escapes(&text),
            Units::Cells(b',') => cells(&text, b','),
            Units::Lines | Units::Cells(_) | Units::Letters | Units::Paragraphs => text.into(),
        };
        let is_word = |word: &String| {
            let asks = Asks {
                words: vec![word.clone()],
                from: String::new(),
                when: None,
                place: Place::default(),
                only: None,
                loose: Loose::Nothing,
                most: 1,
            };
            asks.read(story, thing).0 > 0
        };
        // A log begins with a time and a table with ids, and what stands between the signs of
        // these is no word by itself.
        let mut all = pieces(&folded(&text));
        all.retain(|word| word.chars().count() > 1);
        all.truncate(WORDS);
        let seen = find(&text, &[0], &all).remove(&0).unwrap_or_default();
        let whole = all.into_iter().enumerate().filter(|(bit, _)| seen.whole >> bit & 1 == 1);
        let word = whole.map(|(_, word)| word).take(NEAR).find(is_word)?;
        Some((word, story.cite(thing)))
    })
}

/// Where the letters of a mailbox begin, each with the lines of the original that it is. The
/// numbers have to go on from one to the next: a line in a letter that only looks like that
/// begins none.
fn letters(text: &str) -> Vec<(usize, Lines)> {
    let (mut all, mut next) = (Vec::new(), 1);
    for start in lines(text) {
        let line = text.get(start..).and_then(|rest| rest.lines().next()).unwrap_or_default();
        let numbers = line.strip_prefix(LETTER).and_then(|rest| rest.strip_suffix(']'));
        let numbers = numbers.and_then(|numbers| numbers.split_once('-'));
        let numbers = numbers.and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)));
        if let Some((from, to)) = numbers.filter(|(from, _)| *from == next) {
            all.push((start, Some((from, to))));
            next = to + 1;
        }
    }
    if all.is_empty() { vec![(0, None)] } else { all }
}

/// The sender and the time that a message tells of itself: a letter at its head, a line of
/// JSON under the names that these commonly have.
fn told_by(line: &str, units: Units) -> Own {
    if units == Units::Letters {
        let head = |name: &str| {
            let mut head = line.lines().take_while(|line| !line.is_empty());
            head.find_map(|line| line.strip_prefix(name)).unwrap_or_default()
        };
        let (whom, written) = (head("from: ").to_owned(), head("date: ").to_owned());
        return Own { whom, time: Moment::of_letter(&written), written };
    }
    // The mark that tells of the encoding stands before the first line.
    let line = line.trim_start_matches('\u{feff}');
    let is_message = units == Units::Messages && line.starts_with('{');
    let line = if is_message { line.trim_end().trim_end_matches(',') } else { "" };
    // Such a line may have megabytes under other names: they stay where they are.
    let message: BTreeMap<String, &RawValue> = serde_json::from_str(line).unwrap_or_default();
    let value = |key: &str| serde_json::from_str::<Value>(message.get(key)?.get()).ok();
    let whom = ["from", "sender", "author", "name"].iter().find_map(|key| {
        let value = value(key)?;
        value.as_str().or(value.get("name").and_then(Value::as_str)).map(str::to_owned)
    });
    let time = ["time", "date", "timestamp", "created_at", "at"].iter().find_map(|key| {
        let value = value(key)?;
        let text = value.as_str().and_then(|text| Some((Moment::FIRST.told(text)?.0, text)));
        let text = text.map(|(time, text)| (time, text.to_owned()));
        text.or_else(|| value.as_i64().and_then(Moment::counted).map(|time| (time, time.text())))
    });
    let (time, written) = time.unzip();
    let whom = whom.unwrap_or_default();
    Own { whom, written: written.unwrap_or_default(), time }
}
