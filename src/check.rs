//! `evid check`: whether all that a store or a place has is there and is what it was;
//! whether somebody looked into a place in time; and, in `cited`, whether a text holds.

use std::collections::BTreeSet;
use std::fs;

use serde_json::{Value, json};

use crate::answer::{Answer, Missed, Row, many, once};
use crate::args::Asked;
use crate::day::{Due, Moment};
use crate::name::Place;
use crate::note::Line;
use crate::story::{Lies, Story, Thing};
use crate::surface::{EVERY, IN, TEXT};
use crate::tell::{Fact, elsewhere, facts, harm, last_look, row, size};
use crate::what::{self, Meant, Reach, shell_path};
use crate::{Exit, cited, each, view};

/// So many things that were cut short are named one by one.
const CUT: usize = 5;
const COPY: &str = "a copy of words was changed, so a search misses some: delete it, and the next \
                    search makes it again";
const OLD: &str = "copies of words that an older evid made, of no use any more";

pub fn run(asked: &Asked<'_>) -> Answer {
    let (texts, place, due) = (asked.all(), asked.value(&IN), Due::read(asked.value(&EVERY)));
    let refused = if !texts.is_empty() && (asked.has(&IN) || asked.has(&EVERY)) {
        "a text or a place, one at a time: write evid check TEXT, or evid check --in PLACE"
    } else if !texts.is_empty() {
        return cited::run(asked).as_verdict();
    } else if asked.has(&TEXT) {
        "--text shows what a text relies on: write evid check --text FILE"
    } else if asked.has(&EVERY) && due.is_none() {
        "--every is a span of time: write --every 31d, or --every 1d/7d for something new too"
    } else if asked.has(&EVERY) && !asked.has(&IN) {
        "--every is asked of a place: write evid check --in PLACE --every 31d"
    } else {
        ""
    };
    if !refused.is_empty() {
        return Answer::refused(refused);
    }
    let answer = what::about(place, Reach::Own, |story, meant, _| match (meant, due) {
        (Meant::Place(place), Some(due)) => in_time(story, &place, due),
        (Meant::Place(place), None) => whole(story, &place),
        (Meant::Thing(thing), _) => {
            let path = shell_path(&story.path(thing));
            Answer::refused(format!("this is a thing: write evid check {path}"))
        }
        // Into a place that is not there nobody ever looked: it is late, whatever is asked.
        (Meant::Nothing, Some(_)) => what::nothing(story, place),
        (Meant::Nothing, None) => Answer { exit: Exit::CouldNot, ..what::nothing(story, place) },
    });
    answer.as_verdict()
}

/// Reads all originals again, and says what else in the store is worth a look.
fn whole(story: &Story, place: &Place) -> Answer {
    let things = story.things.iter().filter(|thing| thing.at.place.is_in(place));
    let things: Vec<&Thing> = things.collect();
    let seen = each(&things, |thing| {
        let not = harm(story, thing);
        let elsewhere = if not.is_none() { elsewhere(story, thing) } else { Vec::new() };
        (not, elsewhere)
    });
    let (mut rows, mut missed, mut said) = (Vec::new(), Vec::new(), Vec::new());
    let (mut doubted, mut doubtful) = (Vec::new(), 0);
    let (mut count, mut taken, mut bytes, mut files, mut away) = (0, 0, 0, BTreeSet::new(), 0);
    for (thing, (not, elsewhere)) in things.iter().zip(seen) {
        let (cite, is_there) = (story.cite(thing), not.is_none());
        let is_out = not.as_ref().is_some_and(|not| not.word == "taken out");
        taken += usize::from(is_out);
        // A file counts once, however many paths lead to it.
        if !is_out && (!is_there || files.insert(story.lies_at(thing))) {
            (count, bytes) = (count + 1, bytes + if is_there { thing.size() } else { 0 });
        }
        let not = not.map(|not| (cite.clone(), not)).into_iter();
        let elsewhere = elsewhere.into_iter();
        let elsewhere =
            elsewhere.filter_map(|(path, found)| Some((format!("{cite}: {path}"), found.err()?)));
        for (what, not) in not.chain(elsewhere) {
            if is_out {
                continue;
            } else if story.shelf.is_away(&thing.at.place) {
                away += 1;
            } else if not.exit == Exit::CouldNot {
                missed.push(Missed::new(what, not.why));
            } else {
                let mut row = row(story, thing, thing.name());
                row.text = format!("{what}  {}: {}", not.word, not.why);
                row.keys.insert("bytes".to_owned(), not.word.into());
                row.keys.insert("why".to_owned(), not.why.into());
                rows.push(row);
            }
        }
        // What was called a mistake raises no doubts any more, but its bytes are looked at.
        if is_there && !thing.is_mistake() {
            let facts = facts(story, thing, story.name_as(thing, ""));
            let facts: Vec<Fact> = facts.into_iter().filter(|fact| fact.key != "newer").collect();
            if facts.iter().any(|fact| !fact.said.is_empty()) {
                doubted.push(Value::from(row(story, thing, thing.name()).keys));
            }
            doubtful += usize::from(facts.iter().any(Fact::is_doubt));
            said.extend(facts.into_iter().map(|fact| (fact.said, cite.clone())));
        }
    }
    let copies = changed_copies(story, &things);
    said.extend(copies.iter().map(|copy| (COPY.to_owned(), story.shelf.store.cite(copy))));
    let of = story.shelf.store.cite(place);
    let bad = rows.len();
    let taken = if taken > 0 { format!("; taken out: {taken}") } else { String::new() };
    let all = many(count, "original");
    let (exit, first) = match (count, bad, missed.len() + away) {
        (0, ..) => (Exit::CouldNot, format!("there is nothing in {of} to check{taken}")),
        (_, 0, 0) => {
            let bytes = size(bytes);
            (Exit::Yes, format!("{of}: {all}, there and unchanged, {bytes}{taken}"))
        }
        (_, _, unseen) => {
            let first = format!("{of}: {all}, {bad} not as they came, {unseen} not seen");
            (if bad > 0 { Exit::No } else { Exit::Yes }, first + &taken)
        }
    };
    let aside = once(said).into_iter().chain(of_the_store(story, place)).collect();
    missed.extend(story.shelf.missed_in(place));
    let doubtful = Some(doubtful);
    let mut answer = Answer { rows, doubtful, aside, ..Answer::new(exit, Some(first)) };
    let copies = copies.iter().map(|copy| json!({"file": copy, "bytes": "damaged"}));
    answer.also(doubted.into_iter().chain(no_originals(story, place)).chain(copies));
    answer.missing(missed, Exit::Yes)
}

/// The copies of the words of these things that are not what they were made as, each by its
/// path in the store.
fn changed_copies(story: &Story, things: &[&Thing]) -> Vec<String> {
    let store = &story.shelf.store;
    let changed = each(things, |thing| view::changed(store, &story.path(thing), &thing.at));
    changed.into_iter().flatten().collect()
}

/// What lies in a place and is no original, and the damaged lines of the notes, for a program.
fn no_originals(story: &Story, place: &Place) -> Vec<Value> {
    let shelf = story.shelf;
    let files = [(&shelf.cut, "cut short"), (&shelf.strays, "not evid's")];
    let files = files.into_iter().flat_map(|(paths, what)| {
        let paths = paths.iter().filter(|path| is_in(path, place));
        paths.map(move |path| json!({"file": path, "bytes": what}))
    });
    let lines = shelf.damaged.iter();
    let lines = lines.map(|(at, twin)| json!({"line": at, "bytes": "damaged", "twin": twin}));
    files.chain(lines).collect()
}

/// Whether the file at this path of the store lies in a place.
fn is_in(path: &str, place: &Place) -> bool {
    Place::there(path.rsplit_once('/').map_or("", |(folder, _)| folder)).is_in(place)
}

/// What is worth knowing of the store around the things: files that are not evid's, or were
/// cut short, and lines of notes that are damaged, strange, or stand there only once.
fn of_the_store(story: &Story, place: &Place) -> Vec<String> {
    let (shelf, mut lines, mut said) = (story.shelf, Vec::new(), Vec::new());
    let root = &shelf.store.root;
    let cut: Vec<&String> = shelf.cut.iter().filter(|path| is_in(path, place)).collect();
    let (cut, unnamed) = if shelf.is_in_work { (Vec::new(), cut) } else { (cut, Vec::new()) };
    for path in cut.iter().take(CUT).map(|path| root.join(path)) {
        let Ok(seen) = fs::metadata(&path) else { continue };
        let when = seen.modified().ok().and_then(Moment::of).map(|when| when.short());
        let (when, big) = (when.unwrap_or_default(), size(seen.len()));
        let (folder, path) = (shell_path(path.parent().unwrap_or(root)), shell_path(&path));
        let store = format!("to store what came: evid add {path} --in {folder}");
        lines.push(format!("cut short, last written {when}, {big}; {store}"));
    }
    lines.extend((cut.len() > CUT).then(|| format!("{} more were cut short", cut.len() - CUT)));
    let why = "an evid is at work and will name it, or it was cut short: check again later";
    said.extend(unnamed.into_iter().map(|path| (why.to_owned(), path.clone())));
    // A thing that lost its digits lies in such a file, and that was said of the thing.
    let lost = story.things.iter().filter_map(|thing| match &thing.lies {
        Lies::Moved(path) => Some(path),
        Lies::Here | Lies::TakenOut | Lies::NotHereYet | Lies::Lost | Lies::Unseen => None,
    });
    let lost: BTreeSet<&String> = lost.collect();
    let links = shelf.links.iter().filter(|(name, _)| Place::there(name).is_in(place));
    said.extend(links.map(|(name, real)| {
        let real = real.display();
        ("by a link, which rg and find follow only with -L".to_owned(), format!("{name} -> {real}"))
    }));
    let strays = shelf.strays.iter().filter(|path| is_in(path, place) && !lost.contains(path));
    said.extend(strays.map(|path| ("not evid's, and left alone".to_owned(), path.clone())));
    let old = view::old(&shelf.store).into_iter().filter(|_| place.as_str().is_empty());
    said.extend(old.map(|folder| (OLD.to_owned(), shelf.store.cite(format!("{folder}/")))));
    for (at, has_twin) in &shelf.damaged {
        let twin = if *has_twin { "its twin is whole" } else { "and no whole twin is there" };
        said.push((format!("a line of the notes is damaged, {twin}"), at.clone()));
    }
    for line in &story.ahead {
        let why = "a line is ahead of now, and counts as the oldest";
        said.push((why.to_owned(), line.id().to_owned()));
    }
    let strange = story.strange.iter();
    said.extend(
        strange.map(|(line, what)| (format!("a newer evid wrote {what}"), line.id().to_owned())),
    );
    for (path, lacking) in shelf.lacking.iter().filter(|_| !shelf.is_in_work) {
        let count = many(lacking.lines().count(), "line");
        let why = format!("its twin has {count} that it lacks; the next add mends that");
        said.push((why, path.display().to_string()));
    }
    lines.extend(once(said));
    lines
}

/// Whether the last look into a place, and the last new thing in it, are recent enough.
fn in_time(story: &Story, place: &Place, due: Due) -> Answer {
    let now = Moment::now();
    let last = |place: &Place| {
        last_look(story, story.things.iter().filter(|thing| thing.at.place.is_in(place)))
    };
    let told = |time: Moment| {
        let ago = format!("{}, {}", time.short(), time.ago(&now));
        if time == Moment::FIRST { "never".to_owned() } else { ago }
    };
    let (of, (look, new)) = (story.shelf.store.cite(place), last(place));
    let (mut exit, mut first, mut said) = (Exit::Yes, of, Vec::new());
    let spans = [("last look", look, Some(due.look)), ("last new thing", new, due.new)];
    for (what, time, span) in spans {
        let Some(span) = span else { continue };
        let is_late = time == Moment::FIRST || time.age(&now) > span;
        exit = if is_late { Exit::No } else { exit };
        let late = if is_late { "too long ago" } else { "in time" };
        first.push_str(&format!("; {what} {}: {late}", told(time)));
    }
    let names = story.names().into_iter().filter(|(at, _)| at.is_in(place));
    let is_empty = |thing: &&Thing| thing.last().is_some_and(Line::is_no_look);
    let tried = names.filter_map(|(place, name)| {
        let last = story.versions(place, name).last().copied().filter(is_empty);
        story.failed_last(place, name).or(last)
    });
    let tried: Vec<String> = tried.map(|tried| story.cite(tried)).collect();
    if !tried.is_empty() {
        exit = Exit::No;
        first.push_str(&format!("; tried since, and not got: {}", tried.join("  ")));
        said = vec![format!("not needed any more? evid add {} --wrong \"WHY\"", tried.join(" "))];
    }
    let below = story.shelf.places.keys().filter(|below| below.is_in(place) && *below != place);
    let mut below: Vec<_> = below.map(|below| (last(below), below)).collect();
    below.sort();
    let row = |((look, new), below): &((Moment, Moment), &Place)| {
        let text = format!("{below}  last look {}  last new {}", told(*look), told(*new));
        let time = |time: &Moment| (*time != Moment::FIRST).then(|| time.text());
        Row::new(text, json!({"place": below.as_str(), "look": time(look), "new": time(new)}))
    };
    let rows = below.iter().map(row).collect();
    let answer = Answer { rows, aside: said, ..Answer::new(exit, Some(first)) };
    let answer = answer.missing(story.shelf.torn(), Exit::NotUnderstood);
    // A later look, or a try that failed, may stand where nobody could read.
    answer.missing(story.shelf.missed_in(place), exit)
}
