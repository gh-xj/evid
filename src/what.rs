//! What somebody means by a PLACE or by a WHAT.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::mem;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::Exit;
use crate::answer::{Answer, Row, many};
use crate::cite::{self, Cite};
use crate::name::{FileName, Original, Place, folded, join_path, loose};
use crate::scope::Scope;
use crate::shelf::Shelf;
use crate::store::{FOLDER, Store};
use crate::story::{Story, Thing};
use crate::words::named;

/// So many names are given where one leads nowhere.
const NEAR: usize = 5;

/// What a WHAT leads to.
pub enum Meant<'a, 's> {
    Place(Place),
    Thing(&'a Thing<'s>, By),
    Nothing,
}

/// By what a thing is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// These say which bytes.
    Digits,
    /// Its newest version, of those that are known.
    Name,
}

/// How far an answer looks in a store beyond what is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Own,
    /// Also at what came from the same source.
    Siblings,
    All,
}

/// A place in a store, and what is to be said of how it was understood.
pub struct Spot {
    pub store: Store,
    pub place: Place,
    pub said: Vec<String>,
}

/// Splits a path at its store: `/mnt/.evid/bank` is `/mnt/.evid` and `bank`.
fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.trim_end_matches('/');
    let is_store = |end: usize| {
        let above = text.get(..end).and_then(|path| path.strip_suffix(FOLDER));
        above.is_some_and(|above| above.is_empty() || above.ends_with('/'))
    };
    let mut ends = text.match_indices('/').map(|(at, _)| at).chain([text.len()]);
    match ends.find(|end| is_store(*end)).and_then(|end| text.split_at_checked(end)) {
        Some((store, rest)) => (Some(store), rest.trim_start_matches('/')),
        None => (None, text),
    }
}

/// The folder in which evid was called.
pub fn here() -> Result<PathBuf, Answer> {
    let gone = |why| Answer::unseen(format!("the folder in which evid was called: {why}"));
    env::current_dir().map_err(gone)
}

/// The stores that a path may mean, the nearest first; without one, all above this folder,
/// and the one at home.
fn stores(path: Option<&str>) -> Result<Vec<Store>, Answer> {
    let folder = here()?;
    let stores = match path {
        Some(path) => Store::at(path, &folder),
        None => Store::above(&folder).into_iter().chain(Store::home()).collect(),
    };
    let Some(first) = stores.first() else {
        return Err(Answer::unseen(
            "there is no .evid in this folder or above it; the one at home is ~/.evid",
        ));
    };
    // What cannot be looked into is not passed over: another store would be taken for it.
    match first.root.read_dir() {
        Err(why) if first.root.symlink_metadata().is_ok() => {
            let root = first.root.display();
            Err(Answer::unseen(format!("{root} is there, and cannot be looked into: {why}")))
        }
        Ok(_) | Err(_) => Ok(stores),
    }
}

/// Reads a PLACE.
pub fn spot(text: &str) -> Result<Spot, Answer> {
    let (path, rest) = split(text);
    if path.is_none() && ["/", "~", "../"].iter().any(|begin| rest.starts_with(begin)) {
        let how = "write --in PLACE, or --in FOLDER/.evid/PLACE for the store in a folder";
        return Err(Answer::refused(format!("{} lies in no store: {how}", named(text))));
    }
    let store = stores(path)?.into_iter().next();
    let store = store.ok_or_else(|| Answer::unseen("there is no store"))?;
    if !store.root.is_dir() && Store::home().is_none_or(|home| home != store) {
        let why = "there is no store, and evid makes none but ~/.evid";
        return Err(Answer::unseen(format!("{}: {why}", store.root.display())));
    }
    let place = Place::read(rest).map_err(|near| {
        let shelf = Shelf::read(&store, &Scope::default());
        let there = shelf.places.keys().find(|place| loose(place.as_str()) == loose(rest));
        let near = there.unwrap_or(&near);
        Answer::refused(format!("{} is not the name of a place: write --in {near}", named(rest)))
    })?;
    let there = store.as_there(&place);
    let is_same = there == place;
    let said = (!is_same).then(|| format!("{place} is taken for {there}, which is there"));
    Ok(Spot { store, place: there, said: said.into_iter().collect() })
}

/// Reads of a store what an answer to a WHAT needs. If that leads to nothing there, all of it is
/// read: what somebody may have meant can be anywhere.
fn read(store: &Store, text: &str, reach: Reach) -> Shelf {
    let (folder, last) = text.rsplit_once('/').unwrap_or(("", text));
    let named = |text: &str| Some(store.as_there(&Place::read(text).ok()?));
    let there = |text: &str| named(text).filter(|place| place.folder(&store.root).is_dir());
    let digits = FileName::read(last).map(|file| file.digits);
    let place = if digits.is_none() { there(text) } else { None };
    let is_sure = place.is_some();
    // A name alone may be that of a place, too, which is gone.
    let name = (digits.is_none() && !is_sure && folder.is_empty()).then(|| last.to_owned());
    let around = if name.is_some() { named(text) } else { there(folder) };
    let place = place.or_else(|| around.filter(|_| digits.is_none()));
    let mut scope = Scope::all();
    if reach != Reach::All && (digits.is_some() || place.is_some()) {
        let (digits, has_siblings) = (digits.into_iter().collect(), reach == Reach::Siblings);
        scope = Scope { place, digits, name, has_siblings, ..Scope::default() };
    }
    let shelf = Shelf::read(store, &scope);
    let is_sure = scope.is_all() || is_sure || is_found(&Story::of(&shelf), text);
    if is_sure { shelf } else { Shelf::read(store, &Scope::all()) }
}

/// Whether a text means something in a store of which only that was read. A name that looks like
/// that of an original may be the name of others too, which were not; nor were those with a name
/// that is only written like one which stands alone.
fn is_found(story: &Story, text: &str) -> bool {
    let (folder, last) = text.rsplit_once('/').unwrap_or(("", text));
    if let Some(at) = Original::read(text).filter(|_| FileName::read(last).is_some()) {
        return story.meant_by(&at).is_some();
    }
    match find(story, text) {
        Ok(Meant::Nothing) => false,
        Ok(Meant::Place(_)) => true,
        Ok(Meant::Thing(..)) | Err(_) => {
            !folder.is_empty() || story.names().into_iter().any(|(_, name)| name == last)
        }
    }
}

/// The citation that a WHAT is, if it is one; or what stands there as a line and names none. The
/// name of a file may begin with sixteen digits too: of a card, or as a site calls a picture.
pub fn cited(text: &str) -> Result<Option<Cite>, String> {
    let is_name = |cite: &Cite| {
        let (path, rest) = split(text);
        let stores = stores(path).unwrap_or_default();
        let digits = BTreeSet::from([cite.file.digits.clone()]);
        let lies = |store: &Store| !Shelf::with_digits(store, &digits).is_empty();
        let has_name = |store: &Store| {
            let shelf = read(store, rest, Reach::Own);
            !matches!(find(&Story::of(&shelf), rest), Ok(Meant::Nothing))
        };
        !stores.iter().any(lies) && stores.first().is_some_and(has_name)
    };
    Ok(cite::read(text)?.filter(|cite| !cite::goes_on(text, cite) || !is_name(cite)))
}

/// Reads the store that a WHAT is about, and lets `tell` answer of what is meant there, with
/// the lines behind `#`. Digits are looked for in all the stores that they may mean.
pub fn about(
    text: &str,
    reach: Reach,
    tell: impl FnOnce(&Story, Meant, Option<(usize, usize)>) -> Answer,
) -> Answer {
    let cite = match cited(text) {
        Ok(cite) => cite,
        Err(odd) => {
            let how = "write #88 or #120-134 behind its path, or nothing for the whole of it";
            return Answer::refused(format!("{odd} names no line of an original: {how}"));
        }
    };
    let (path, rest) = match &cite {
        Some(cite) => (Some(cite.store.as_str()), join_path(&cite.place, &cite.file.to_string())),
        None => {
            let (path, rest) = split(text);
            (path, rest.to_owned())
        }
    };
    let mut stores = match stores(path.filter(|path| !path.is_empty())) {
        Ok(stores) => stores,
        Err(answer) => return answer,
    };
    let none = stores.last().map(|store| store.root.display().to_string()).unwrap_or_default();
    stores.retain(|store| store.root.is_dir());
    stores.truncate(if cite.is_some() { stores.len() } else { 1 });
    let last = stores.len();
    for (number, store) in stores.iter().enumerate() {
        let shelf = read(store, &rest, reach);
        let story = Story::of(&shelf);
        let answer = match find(&story, &rest) {
            Ok(Meant::Nothing) if number + 1 < last && shelf.noted(&rest).is_none() => continue,
            Ok(meant) => tell(&story, meant, cite.and_then(|cite| cite.lines)),
            Err(many) => {
                let many = many.join(" and ");
                Answer::refused(format!("{} fits {many}: write one of them", named(text)))
            }
        };
        // The run ends here: to give this memory back piece by piece takes longer than to end.
        mem::forget(story);
        mem::forget(shelf);
        return Answer { store: store.shown.clone(), ..answer };
    }
    Answer::unseen(format!("there is no store at {none}, and none above this folder"))
}

/// Whether a WHAT says in which place it is.
pub fn is_placed(text: &str) -> bool {
    split(text).1.contains('/')
}

/// The name in a WHAT, if one stands in it.
pub fn name_in(text: &str) -> &str {
    text.rsplit('/').next().unwrap_or_default()
}

/// The other stores that can be meant here, each as it is called when it is not the nearest.
fn others(own: &Store) -> impl Iterator<Item = Store> {
    let all = stores(None).unwrap_or_default().into_iter();
    all.filter(|store| store.root != own.root).map(|store| Store::new(store.root))
}

/// Where bytes with these digits lie in the other stores.
pub fn elsewhere(own: &Store, digits: &BTreeSet<String>) -> Vec<(FileName, String)> {
    let cites = |store: Store| {
        let there = Shelf::with_digits(&store, digits).into_iter();
        there.map(|at| (at.file.clone(), store.cite(at))).collect::<Vec<_>>()
    };
    others(own).flat_map(cites).collect()
}

/// Finds what is meant in a store; or gives the citations of all that it fits.
pub fn find<'a, 's>(story: &'a Story<'s>, text: &str) -> Result<Meant<'a, 's>, Vec<String>> {
    let (folder, last) = text.rsplit_once('/').unwrap_or(("", text));
    // A name may look like that of an original, too.
    let at = FileName::read(last).map(|file| Original { place: Place::there(folder), file });
    if let Some(thing) = at.and_then(|at| story.meant_by(&at)) {
        return Ok(Meant::Thing(thing, By::Digits));
    }
    let there = |text: &str| Place::read(text).map(|place| story.shelf.store.as_there(&place));
    match there(text) {
        Ok(place) if text.is_empty() || story.knows(&place) => {
            return Ok(Meant::Place(place));
        }
        Ok(_) | Err(_) => {}
    }
    let folder = there(folder).unwrap_or_default();
    let fits = |is_same: &dyn Fn(&str) -> bool| -> Vec<&'a Thing<'s>> {
        let names = story.names().into_iter().filter(|(place, name)| {
            is_same(name) && (folder.as_str().is_empty() || **place == folder)
        });
        let newest = names.filter_map(|(place, name)| story.newest(place, name));
        let newest: BTreeMap<&Original, &Thing<'s>> =
            newest.map(|thing| (&thing.at, thing)).collect();
        story.once(newest.into_values().collect())
    };
    // What came by just this name, and by mistake, is not another that is only written alike.
    let is_mistake = story.things.iter().any(|thing| {
        let is_here = folder.as_str().is_empty() || thing.at.place == folder;
        is_here && thing.wrong.iter().any(|(line, _)| line.get("name") == last)
    });
    let mut found = fits(&|name| name == last);
    if found.is_empty() && !is_mistake {
        found = fits(&|name| folded(name) == folded(last));
    }
    match found.as_slice() {
        [] => Ok(Meant::Nothing),
        [thing] => Ok(Meant::Thing(thing, By::Name)),
        many => Err(many.iter().map(|thing| story.cite(thing)).collect()),
    }
}

/// The answer where a WHAT leads nowhere: with what somebody may have meant.
pub fn nothing(story: &Story, text: &str) -> Answer {
    let mut near = alike(story.shelf, text);
    let wanted = loose(split(text).1.rsplit('/').next().unwrap_or_default());
    let is_near = |name: &str| {
        let name = loose(name);
        !wanted.is_empty() && !name.is_empty() && (name.contains(&wanted) || wanted.contains(&name))
    };
    let names = story.names().into_iter().filter(|(_, name)| is_near(name));
    let names: Vec<String> =
        names.take(NEAR).map(|(place, name)| join_path(place.as_str(), name)).collect();
    if !names.is_empty() {
        near = [near, names.join(", ")]
            .iter()
            .filter(|some| !some.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
    }
    let near = if near.is_empty() { near } else { format!("; there is {near}") };
    let (folder, last) = split(text).1.rsplit_once('/').unwrap_or(("", split(text).1));
    let is_named = |thing: &&Thing| {
        let mut wrong = thing.wrong.iter().map(|(line, _)| folded(line.get("name")));
        let is_here = folder.is_empty() || thing.at.place.as_str() == folder;
        is_here && wrong.any(|name| name == folded(last))
    };
    let wrong = story.things.iter().filter(is_named);
    let wrong = wrong.map(|thing| story.cite(thing)).collect::<Vec<_>>().join(", ");
    let bytes = if wrong.is_empty() { "never stored" } else { "a mistake" };
    let near = if wrong.is_empty() { near } else { format!(" but by mistake: {wrong}{near}") };
    let (path, rest) = split(text);
    let is_there = |store: &Store| {
        // Who names the store hardly means another; and to read a large one takes a second.
        if path.is_some() {
            return store.root.join(rest).symlink_metadata().is_ok();
        }
        let shelf = read(store, rest, Reach::Own);
        !matches!(find(&Story::of(&shelf), rest), Ok(Meant::Nothing))
    };
    let others = others(&story.shelf.store).filter(is_there);
    let others: Vec<String> = others.map(|store| store.cite(rest)).collect();
    let near = if others.is_empty() { near } else { format!("{near}; but {}", others.join(", ")) };
    let first =
        format!("nothing is stored as {} in {}{near}", named(text), story.shelf.store.shown);
    let row = Row::unsaid(json!({"what": text, "bytes": bytes}));
    let answer = Answer::only(Exit::No, first).with([row]);
    answer.missing(story.shelf.missed_in(&Place::there(folder)), Exit::No)
}

/// The places that are the same as one but for hyphens, blanks and underscores, or but for
/// what stands in front, or that have the same number: each with how much is in it.
pub fn alike(shelf: &Shelf, text: &str) -> String {
    let text = split(text).1;
    let tails = |text: &str| -> BTreeSet<String> {
        let starts = text.match_indices(|c: char| !c.is_alphanumeric()).map(|(at, c)| at + c.len());
        let tails = starts.chain([0]).filter_map(|at| text.get(at..)).map(loose);
        tails.filter(|tail| !tail.is_empty()).collect()
    };
    let number = |text: &str| {
        let number = text.split(|c: char| !c.is_ascii_digit()).rfind(|digits| !digits.is_empty());
        number.map(|digits| digits.trim_start_matches('0').to_owned())
    };
    let last = text.rsplit('/').next().unwrap_or_default();
    let (own, own_tails, own_number) = (loose(text), tails(text), number(last));
    let is_tail = |place: &str| own_tails.contains(&loose(place)) || tails(place).contains(&own);
    let places = shelf.places.keys().filter(|place| {
        let place = place.as_str();
        place != text && (is_tail(place) || own_number.is_some() && number(place) == own_number)
    });
    let mut places: Vec<&Place> = places.collect();
    places.sort_by_key(|place| (loose(place.as_str()) != own, !is_tail(place.as_str())));
    counted(shelf, places)
}

/// Some places, each with how much is in it.
pub fn counted<'p>(shelf: &Shelf, places: impl IntoIterator<Item = &'p Place>) -> String {
    let some = places.into_iter().take(NEAR);
    let some = some.map(|place| format!("{place} ({})", many(shelf.count(place), "thing")));
    some.collect::<Vec<_>>().join(", ")
}

/// A word for a command line, in quotes if a shell would not take it as it is.
pub fn shell(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/._-+@:=,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The same for a path.
pub fn shell_path(path: &Path) -> String {
    shell(&path.to_string_lossy())
}
