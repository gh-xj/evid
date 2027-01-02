//! `evid add WHAT --wrong WHY`: a hand-over was a mistake. Nothing is taken away: one more
//! line says so, and another line can take that back.

use std::collections::BTreeSet;

use crate::Exit;
use crate::answer::Answer;
use crate::args::Asked;
use crate::day::Moment;
use crate::intake;
use crate::name::{Original, Place, join_path};
use crate::note::{Kind, Line, id_in};
use crate::notes::Noted;
use crate::scope::Scope;
use crate::shelf::Shelf;
use crate::store::Store;
use crate::story::{Story, Thing, Told};
use crate::surface::{DRY_RUN, FROM, IN, NAME, QUOTE, WHEN, WRONG};
use crate::what::{self, Meant, Reach, shell_path};
use crate::words::named;

/// What is to be called a mistake.
struct Mistake {
    store: Store,
    /// What the lines say: the folder in whose notes each will stand, the path in the store of
    /// what it is about, and the id of a line, if only that one is meant.
    named: BTreeSet<(String, String, String)>,
    /// The path in the store of what was asked about.
    file: String,
    /// The name that was asked for.
    name: String,
    /// The line that is meant calls something a mistake itself: that is taken back.
    is_back: bool,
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
        let understood = what::about(what, Reach::Own, |story, meant, _| {
            mistake(story, meant, what).map_or_else(
                |answer| answer,
                |mistake| {
                    mistakes.push(mistake);
                    Answer::new(Exit::Yes, None)
                },
            )
        });
        if understood.exit != Exit::Yes {
            return understood;
        }
    }
    let mut answer = Answer::new(Exit::Yes, None);
    for Mistake { store, named, file, name, is_back } in mistakes {
        let what = |(_, path, id): &(String, String, String)| {
            if id.is_empty() { path.clone() } else { id.clone() }
        };
        if asked.has(&DRY_RUN) {
            let would = |one| format!("would be noted as a mistake: {}", what(one));
            answer.aside.extend(named.iter().map(would));
            continue;
        }
        let line = |(folder, path, id): &(String, String, String)| {
            let mut keys = vec![("file", path.as_str().into())];
            keys.extend((!id.is_empty()).then(|| ("line", id.as_str().into())));
            keys.push(("why", asked.value(&WRONG).into()));
            (folder.clone(), Line::written(Kind::Wrong, keys))
        };
        let lines: Vec<(String, String)> = named.iter().map(line).collect();
        let folders: BTreeSet<Place> =
            named.iter().map(|(folder, _, _)| Place::there(folder)).collect();
        let made = store.make(&folders.into_iter().collect::<Vec<_>>());
        match made.and_then(|_| intake::note(&store, &lines)) {
            Ok(once) => answer.aside.extend(once.as_ref().map(intake::only_once)),
            Err(failed) => return Answer::unseen(format!("nothing was noted: {failed}")),
        }
        let at = Original::read(&file);
        let digits = at.iter().map(|at| at.file.digits.clone()).collect();
        let shelf = Shelf::read(&store, &Scope { digits, ..Scope::default() });
        let story = Story::of(&shelf);
        let thing = at.and_then(|at| story.meant_by(&at));
        let names = thing.map(Thing::names).unwrap_or_default();
        let is_asked = names.contains(&name.as_str());
        for one in names.into_iter().filter(|one| !is_asked || *one == name) {
            let Some(place) = thing.map(|thing| &thing.at.place) else { continue };
            let newest = story.versions(place, one).pop();
            let newest = newest.map_or("none".to_owned(), |thing| story.cite(thing));
            let name = join_path(place.as_str(), one);
            answer.aside.push(format!("the newest version of {name} is now: {newest}"));
        }
        for (one, (_, line)) in named.iter().zip(&lines) {
            let back = shell_path(&store.root.join(id_in(line)));
            let done = if is_back {
                format!("taken back: what line {} says of {file} counts no more", what(one))
            } else {
                format!("noted as a mistake: {}. It stays, and says so", what(one))
            };
            answer.aside.push(format!("{done}; to undo that: evid add {back} --wrong WHY"));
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
    if let Some(noted) = shelf.noted(digits) {
        let (folder, file, id) = standing(shelf, noted, noted.line.get("file"));
        let is_it = |wrong: &(&Line, &Line)| wrong.0.id() == id;
        let is_known = story.is_void(&folder, &noted.line)
            || story.things.iter().any(|thing| thing.wrong.iter().any(is_it));
        let (named, is_back) =
            ([(folder, file.clone(), id)].into(), noted.line.kind == Kind::Wrong);
        let mistake = Mistake { store, named, file, name, is_back };
        return if is_known { Err(known(digits)) } else { Ok(mistake) };
    }
    let (value, things, paths) = match meant {
        Meant::Nothing => return Err(what::nothing(story, what)),
        Meant::Place(place) if place.as_str().is_empty() => {
            return Err(Answer::refused("this is the whole store: name a place in it"));
        }
        Meant::Place(place) => {
            // What somebody moved out of it, and not with its folder, is not meant any more.
            let is_out = |thing: &&Thing| {
                let now = story.moved_to(thing).filter(|now| now.told == Told::Elsewhere);
                now.is_some_and(|now| !now.at.place.is_in(&place))
            };
            let here = story.things.iter().filter(|thing| thing.at.place.is_in(&place));
            let (out, here): (Vec<&Thing>, Vec<&Thing>) = here.partition(is_out);
            let each = here.iter().map(|thing| story.lies_at(thing));
            let all = format!("{place}/");
            let paths = if out.is_empty() { vec![all.clone()] } else { each.collect() };
            (all, here, paths)
        }
        Meant::Thing(thing, _) => {
            // Digits alone may be those of several; behind a path they are those of one.
            let same = story.with_digits(digits).map(|thing| story.cite(thing));
            let same: Vec<String> = same.collect();
            let is_path = what.contains('/') && what.ends_with(&thing.at.to_string());
            if same.len() > 1 && !is_path {
                let same = same.join(" and ");
                return Err(Answer::refused(format!(
                    "{} fits {same}: write one of them",
                    named(what)
                )));
            }
            let path = story.lies_at(thing);
            (path.clone(), vec![thing], vec![path])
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
    let by_path = |path: String| {
        let folder = path.split('/').next().unwrap_or_default().to_owned();
        (folder, path, String::new())
    };
    let paths = paths.into_iter().filter(|_| is_all).map(by_path);
    // No word of now reaches a line that is ahead of it, but for one that names it.
    let ids = looks.into_iter().filter(|line| line.at > now || !is_all);
    let ids = ids.filter_map(|line| Some(standing(shelf, shelf.noted(line.id())?, &value)));
    let named = paths.chain(ids).collect();
    Ok(Mistake { store, named, file: value, name, is_back: false })
}

/// The folder in whose notes a line stands, the path there of which it tells, and its id: at a
/// path, if it stands in several.
fn standing(shelf: &Shelf, noted: &Noted, path: &str) -> (String, String, String) {
    let mut told = shelf.told(noted);
    told.sort_by_key(|(_, one)| one != path);
    let (folder, path) = told.into_iter().next().unwrap_or_default();
    (folder.to_owned(), path, noted.line.id().to_owned())
}
