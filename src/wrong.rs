//! `evid add WHAT --wrong WHY`: a hand-over was a mistake. Nothing is taken away: one more
//! line says so, and another line can take that back.

use std::collections::BTreeSet;
use std::slice;

use crate::Exit;
use crate::answer::Answer;
use crate::args::Asked;
use crate::day::Moment;
use crate::intake;
use crate::name::{Original, Place, join_path};
use crate::note::{Kind, Line, id_in};
use crate::shelf::Shelf;
use crate::store::Store;
use crate::story::{Story, Thing};
use crate::surface::{DRY_RUN, FROM, IN, NAME, QUOTE, WHEN, WRONG};
use crate::what::{self, Meant, shell_path};

/// What is to be called a mistake.
struct Mistake {
    store: Store,
    /// As lines say it: `file` and a path, or `line` and an id.
    named: BTreeSet<(&'static str, String)>,
    /// The path in the store of what it is about; the notes stand in the outermost folder of it.
    file: String,
    /// The name that was asked for.
    name: String,
}

pub fn run(asked: &Asked<'_>) -> Answer {
    let (mut mistakes, whats) = (Vec::new(), &asked.words);
    // What would be dropped without a word is not taken.
    let has_more = [IN, FROM, QUOTE, WHEN, NAME].iter().any(|flag| asked.has(flag));
    if whats.is_empty() || has_more || asked.behind.is_some() {
        let how = "write evid add WHAT --wrong WHY, and nothing else with it";
        return Answer::refused(format!("--wrong is said of something that is stored: {how}"));
    }
    // All of it is understood before any of it is written down.
    for what in whats {
        let understood = what::about(what, |story, meant, _| match mistake(story, meant, what) {
            Ok(mistake) => {
                mistakes.push(mistake);
                Answer::new(Exit::Yes, None)
            }
            Err(answer) => answer,
        });
        if understood.exit != Exit::Yes {
            return understood;
        }
    }
    let mut answer = Answer::new(Exit::Yes, None);
    for Mistake { store, named, file, name } in mistakes {
        if asked.has(&DRY_RUN) {
            let would = |(_, value)| format!("would be noted as a mistake: {value}");
            answer.aside.extend(named.into_iter().map(would));
            continue;
        }
        let place = Place::there(file.split('/').next().unwrap_or_default());
        let line = |(key, value): &(&'static str, String)| {
            let keys = vec![(*key, value.as_str().into()), ("why", asked.value(&WRONG).into())];
            (place.to_string(), Line::written(Kind::Wrong, keys))
        };
        let lines: Vec<(String, String)> = named.iter().map(line).collect();
        let made = store.make(slice::from_ref(&place));
        if let Err(failed) = made.and_then(|_| intake::note(&store, &lines)) {
            return Answer::unseen(format!("nothing was noted: {failed}"));
        }
        let shelf = Shelf::read(&store);
        let story = Story::of(&shelf);
        let thing = Original::read(&file).and_then(|at| story.meant_by(&at));
        let names = thing.map(Thing::names).unwrap_or_default();
        let is_asked = names.contains(&name.as_str());
        for one in names.into_iter().filter(|one| !is_asked || *one == name) {
            let place = thing.map(|thing| &thing.at.place).unwrap_or(&place);
            let newest = story.versions(place, one).pop();
            let newest = newest.map_or("none".to_owned(), |thing| story.cite(thing));
            let name = join_path(place.as_str(), one);
            answer.aside.push(format!("the newest version of {name} is now: {newest}"));
        }
        for ((_, value), (_, line)) in named.iter().zip(&lines) {
            let back = shell_path(&store.root.join(id_in(line)));
            let done = format!("noted as a mistake: {value}. It stays, and says so");
            answer.aside.push(format!("{done}; to take that back: evid add {back} --wrong WHY"));
        }
    }
    answer
}

fn mistake(story: &Story, meant: Meant, what: &str) -> Result<Mistake, Answer> {
    let (store, shelf) = (story.shelf.store.clone(), story.shelf);
    let digits = what::name_in(what);
    let name = digits.to_owned();
    let known = |what: &str| Answer::only(Exit::No, format!("{what} is called a mistake already"));
    // Digits may be those of a line: then only that line is meant.
    if let Some(line) = shelf.line(digits) {
        let is_known = story.is_void(line)
            || story
                .things
                .iter()
                .any(|thing| thing.wrong.iter().any(|(wrong, _)| wrong.id == line.id));
        let file = shelf.file_of(Some(line)).to_owned();
        let mistake = Mistake { store, named: [("line", name.clone())].into(), file, name };
        return if is_known { Err(known(digits)) } else { Ok(mistake) };
    }
    let (value, things) = match meant {
        Meant::Nothing => return Err(what::nothing(story, what)),
        Meant::Place(place) if place.as_str().is_empty() => {
            return Err(Answer::refused("this is the whole store: name a place in it"));
        }
        Meant::Place(place) => {
            let here = story.things.iter().filter(|thing| thing.at.place.is_in(&place));
            (format!("{place}/"), here.collect::<Vec<_>>())
        }
        Meant::Thing(thing) => {
            // Digits alone may be those of several; behind a path they are those of one.
            let same = story.with_digits(digits).map(|thing| story.cite(thing));
            let same: Vec<String> = same.collect();
            let is_path = what.contains('/') && what.ends_with(&thing.at.to_string());
            if same.len() > 1 && !is_path {
                let same = same.join(" and ");
                return Err(Answer::refused(format!("{what:?} fits {same}: write one of them")));
            }
            (story.lies_at(thing), vec![thing])
        }
    };
    // Of two names that have one original together, only the one that was asked for is meant.
    let one = things.iter().find(|thing| thing.names().contains(&name.as_str()));
    let is_meant = |line: &&Line| one.is_none() || line.get("name") == name;
    let looks = things.iter().flat_map(|thing| &thing.looks).map(|look| look.line);
    let is_all = looks.clone().all(|line| is_meant(&line));
    let looks: Vec<&Line> = looks.filter(is_meant).collect();
    if looks.is_empty() {
        let is_known = things.iter().any(|thing| thing.is_mistake());
        let none = format!("{value} has no note that could be wrong");
        return Err(if is_known { known(&value) } else { Answer::only(Exit::No, none) });
    }
    let now = Moment::now();
    // At the path in the lines of what was moved by hand another one may lie by now.
    let is_others = |file: &str| {
        let is_its = |thing: &&Thing| thing.at.to_string() == file;
        !things.iter().any(is_its) && shelf.store.root.join(file).exists()
    };
    let named = looks.into_iter().map(|line| match line.get("file") {
        // No word of now reaches a line that is ahead of it, but for one that names it.
        file if line.at > now || !is_all || is_others(file) => ("line", line.id.clone()),
        file if value.ends_with('/') && file.starts_with(&value) => ("file", value.clone()),
        // What was moved by hand has the path in its lines under which it came.
        file => ("file", file.to_owned()),
    });
    Ok(Mistake { store, named: named.collect(), file: value, name })
}
