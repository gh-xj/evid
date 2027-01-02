//! `evid ls`: the places; of a place its things; of a thing its versions and their story.
//! No content is printed.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::Exit;
use crate::answer::{Answer, Row, many};
use crate::args::Asked;
use crate::day::Moment;
use crate::name::{Place, loose};
use crate::note::Line;
use crate::story::{Story, Thing};
use crate::tell::{facts, first_words, last_look, row, siblings, size};
use crate::what::{self, Meant, Reach, counted, shell};
use crate::words::named;

pub fn run(asked: &Asked<'_>) -> Answer {
    let words = asked.all();
    let what = words.first().copied().unwrap_or_default();
    if words.len() > 1 {
        return Answer::refused("one thing at a time: write evid ls WHAT");
    }
    what::about(what, Reach::Siblings, |story, meant, _| {
        let place = match &meant {
            Meant::Place(place) => place.clone(),
            Meant::Thing(thing, _) => thing.at.place.clone(),
            Meant::Nothing => Place::default(),
        };
        let answer = match meant {
            Meant::Place(place) if place.as_str().is_empty() => places(story),
            Meant::Place(place) => of_place(story, &place),
            Meant::Thing(thing, _) => {
                of_thing(story, thing, story.name_as(thing, what::name_in(what)))
            }
            Meant::Nothing => return what::nothing(story, what),
        };
        let answer = answer.missing(story.shelf.torn(), Exit::NotUnderstood);
        answer.missing(story.shelf.missed_in(&place), Exit::Yes)
    })
}

fn places(story: &Story) -> Answer {
    let mut places: BTreeMap<&Place, Vec<&Thing>> = BTreeMap::new();
    for thing in story.once(story.things.iter().collect()) {
        places.entry(&thing.at.place).or_default().push(thing);
    }
    let row = |(place, all): (&&Place, &Vec<&Thing>)| {
        let things: Vec<&&Thing> = all.iter().filter(|thing| !thing.is_mistake()).collect();
        let (look, new) = last_look(story, things.iter().map(|thing| **thing));
        let short = |time: Moment| (time != Moment::FIRST).then(|| time.short());
        let (look, new) = (short(look), short(new));
        let bytes: u64 = things.iter().map(|thing| thing.size()).sum();
        let count = |is: &dyn Fn(&Thing) -> bool| things.iter().filter(|thing| is(thing)).count();
        let wrong = all.len() - things.len();
        let is_doubt = |thing: &Thing| {
            facts(story, thing, thing.name()).iter().any(|fact| fact.key == "doubt")
        };
        let doubt = count(&is_doubt);
        let nobody = count(&|thing| thing.last().is_some_and(|line| line.get("by").is_empty()));
        let some = [(wrong, "wrong"), (doubt, "in doubt"), (nobody, "without a name of who")];
        let some = some.iter().filter(|(count, _)| *count > 0);
        let some: String = some.map(|(count, what)| format!(", {count} {what}")).collect();
        let (count, big) = (things.len(), size(bytes));
        let told = |time: &Option<String>| time.clone().unwrap_or("never".to_owned());
        let last = format!("last look {}, last new {}", told(&look), told(&new));
        let lies = story.shelf.links.get(place.as_str()).map(|real| real.display().to_string());
        let to = lies.as_ref().map(|real| format!(" -> {real}")).unwrap_or_default();
        let text = format!("{place}{to}  things: {count}, {big}, {last}{some}");
        let keys = json!({
            "lies": lies,
            "place": place.as_str(), "count": count, "size": bytes, "look": look, "new": new,
            "wrong": wrong, "doubts": doubt, "by_nobody": nobody,
        });
        Row::new(text, keys)
    };
    let rows: Vec<Row> = places.iter().map(row).collect();
    let count = places.values().flatten().filter(|thing| !thing.is_mistake()).count();
    let (places, things) = (many(rows.len(), "place"), many(count, "thing"));
    let first = format!("{}: {places}, {things}", story.shelf.store.shown);
    Answer::yes(first).with(rows)
}

fn of_place(story: &Story, place: &Place) -> Answer {
    let here = story.things.iter().filter(|thing| thing.at.place.is_in(place));
    let here = story.once(here.collect()).into_iter();
    let (wrong, here): (Vec<&Thing>, Vec<&Thing>) = here.partition(|thing| thing.is_mistake());
    // What has a name stands with its older versions; what has none stands alone.
    let mut names: BTreeMap<(&Place, &str, &str), Vec<&Thing>> = BTreeMap::new();
    for thing in &here {
        let name = story.name_as(thing, "");
        let digits = if name.is_empty() { thing.at.file.digits.as_str() } else { "" };
        names.entry((&thing.at.place, name, digits)).or_default().push(thing);
    }
    let mut names: Vec<Vec<&Thing>> = names.into_values().collect();
    for versions in &mut names {
        let is_old = |thing: &Thing| !story.is_current(thing, place) || thing.failed();
        versions.sort_by_key(|thing| (is_old(thing), Reverse(thing.order())));
    }
    names.sort_by_key(|versions| Reverse(versions.iter().map(|thing| thing.order()).max()));
    let mut rows = Vec::new();
    for (number, thing) in names.iter().flat_map(|versions| versions.iter().enumerate()) {
        let mut row = row(story, thing, story.name_as(thing, ""));
        // Commands that printed the same bytes, as nothing at all, are told apart here.
        let mut commands: Vec<String> = Vec::new();
        for ran in thing.looks.iter().rev().map(|look| look.line.list("ran")) {
            let ran = ran.iter().map(|word| shell(word)).collect::<Vec<_>>().join(" ");
            if !ran.is_empty() && !commands.contains(&ran) {
                row.text.push_str(&format!("  command: {ran}"));
                commands.push(ran);
            }
        }
        // Of what came through a pipe nothing tells but how it begins.
        let is_piped = thing.last().is_some_and(|line| line.get("dated").is_empty());
        if commands.is_empty() && is_piped && thing.is_here() {
            row.text.push_str(&format!("  {}", first_words(story, thing)));
        }
        let ran = thing.last().map(|line| line.list("ran")).unwrap_or_default();
        row.keys.extend((!ran.is_empty()).then(|| ("ran".to_owned(), ran.into())));
        row.keys.insert("commands".to_owned(), commands.into());
        row.text.insert_str(0, if number > 0 { "  " } else { "" });
        rows.push(row);
    }
    let (of, count) = (story.shelf.store.cite(place), names.len());
    let wrong = if wrong.is_empty() { String::new() } else { format!(", {} wrong", wrong.len()) };
    let (things, names) = (many(here.len(), "thing"), many(count, "name"));
    let first = format!("{of}: {things} under {names}{wrong}");
    // A number alone may be that of several places.
    let is_same_end = |other: &&Place| {
        let end = other.as_str().rsplit_once('/').map(|(_, end)| loose(end));
        end == Some(loose(place.as_str()))
    };
    let others = counted(story.shelf, story.shelf.places.keys().filter(is_same_end));
    let aside = (!others.is_empty()).then(|| format!("there is also {others}"));
    Answer { aside: aside.into_iter().collect(), ..Answer::yes(first) }.with(rows)
}

/// A thing, with all that has its name: the versions, the newest first, what failed
/// commands printed, and what was a mistake.
fn of_thing(story: &Story, thing: &Thing, name: &str) -> Answer {
    let place = &thing.at.place;
    let versions = story.versions(place, name);
    let version = |thing: &Thing| versions.iter().position(|version| version.at == thing.at);
    let is_kin = |other: &&Thing| {
        let is_named = other.names().contains(&name) && other.at.place == *place;
        is_named || other.at == thing.at || version(other).is_some()
    };
    let mut kin: Vec<&Thing> = story.things.iter().filter(is_kin).collect();
    kin.sort_by_key(|thing| Reverse(thing.order()));
    let which = version(thing);
    let which = which.map(|at| {
        let all = versions.len();
        format!(", version {} of {all} of {}", at + 1, named(name))
    });
    let mut answer = Answer::yes(format!("{}{}", story.cite(thing), which.unwrap_or_default()));
    let mut rows = Vec::new();
    let digits = kin.iter().map(|thing| thing.at.file.digits.clone()).collect();
    let elsewhere = what::elsewhere(&story.shelf.store, &digits);
    for version in kin.iter().map(|thing| (version(thing), thing)) {
        let (number, version) = version;
        let mut row = row(story, version, name);
        row.keys.extend(number.map(|number| ("version".to_owned(), (number + 1).into())));
        rows.push(row);
        rows.extend(version.looks.iter().map(|one| look(one.line, one.time)));
        for (line, wrong) in &version.wrong {
            rows.extend([look(line, line.at), look(wrong, wrong.at)]);
        }
        let twins = story.twins(version).into_iter().map(|twin| story.cite(twin));
        let others = elsewhere.iter().filter(|(file, _)| file.digits == version.at.file.digits);
        let twins = twins.chain(others.map(|(_, cite)| cite.clone()));
        answer.aside.extend(twins.map(|twin| format!("the same bytes lie also at {twin}")));
        answer.aside.extend(siblings(story, version, &BTreeSet::new()));
    }
    answer.with(rows)
}

/// One line of the notes: when it was written and by whom, and all that was seen and said.
fn look(line: &Line, time: Moment) -> Row {
    let shown =
        ["by", "from", "when", "path", "dated", "ran", "exit", "with", "quote", "line", "why"];
    let keys = line.keys();
    let said = shown.iter().filter_map(|key| {
        let value = keys.get(*key)?;
        Some(format!("{key} {}", value.as_str().map_or(value.to_string(), str::to_owned)))
    });
    let told =
        if time.is_same(&line.at) { String::new() } else { format!(", told {}", time.short()) };
    let (id, kind, at) = (line.id(), line.get("kind"), line.at.short());
    let said = said.collect::<Vec<_>>().join(", ");
    Row { text: format!("    {id}  {kind} {at}{told}  {said}"), keys }
}
