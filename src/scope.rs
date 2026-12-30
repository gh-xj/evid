//! What somebody wants to know of a store, and what of all that it has can matter to that. A
//! store may have a hundred thousand things, and a question is mostly about one: with that come
//! a few others, and the rest is not even held. What is told of a thing is the same as if all had
//! been read; so says a test that asks both ways.

use std::collections::{BTreeSet, HashSet};

use crate::name::{FileName, Place};
use crate::notes::{Files, Notes, Sight, digits, hash};

/// What somebody wants to know of a store.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// All that is in this place. The empty one is the store itself.
    pub place: Option<Place>,
    /// The things, or the lines, with these digits.
    pub digits: BTreeSet<String>,
    /// The things that came by this name, wherever they are.
    pub name: Option<String>,
    /// Also what else came from where these did.
    pub has_siblings: bool,
    /// Whether anything ever came from these addresses, each as `bare` gives it.
    pub web: BTreeSet<String>,
}

impl Scope {
    pub fn all() -> Scope {
        Scope { place: Some(Place::default()), ..Scope::default() }
    }

    pub fn is_all(&self) -> bool {
        self.has(&Place::default())
    }

    /// Whether all in a place is asked about.
    pub fn has(&self, place: &Place) -> bool {
        self.place.as_ref().is_some_and(|asked| place.is_in(asked))
    }
}

/// A web address without what does not tell two pages apart.
pub fn bare(web: &str) -> String {
    let web = web.split('#').next().unwrap_or_default().trim_end_matches('/');
    web.split_once("://").map_or(web, |(_, rest)| rest).to_owned()
}

/// What can matter to a question.
pub struct Closed {
    /// The lines, by their numbers.
    pub lines: Vec<u32>,
    things: HashSet<u64>,
}

impl Closed {
    pub fn has(&self, file: &FileName) -> bool {
        self.things.contains(&hash(&file.digits))
    }

    /// Finds it.
    pub fn of(notes: &mut Notes, files: &Files, scope: &Scope) -> Closed {
        let mut lie: Vec<Lie> = Vec::new();
        for (place, names) in files {
            let place = notes.places.number(place.as_str());
            let names = names.split_terminator('/');
            let names = names.filter_map(|name| Some((FileName::read(name)?.digits, name)));
            lie.extend(names.map(|(digits, name)| (place, hash(name), hash(&digits))));
        }
        lie.sort_unstable();
        let links = Links::of(notes, &lie);
        let sights = || (0..).zip(&notes.sights);
        let mut things = HashSet::new();
        links.follow(&mut things, links.asked(&lie, scope));
        if scope.has_siblings {
            let own = sights().filter(|(_, sight)| things.contains(&sight.digits));
            let from = own.map(|(_, sight)| sight.from).filter(|from| *from != 0);
            let from: BTreeSet<u64> = from.collect();
            let same = sights().filter(|(_, sight)| from.contains(&sight.from));
            links.follow(&mut things, same.map(|(_, sight)| sight.digits));
        }
        // One of which no line tells was copied there by hand, and may be a version of anything in
        // its place.
        let mut is_told = vec![false; lie.len()];
        for (line, sight) in sights() {
            for place in notes.told(line) {
                let at = lie.partition_point(|(one, file, _)| (*one, *file) < (place, sight.file));
                let is_it = lie.get(at).is_some_and(|one| (one.0, one.1) == (place, sight.file));
                is_told.get_mut(at).filter(|_| is_it).into_iter().for_each(|told| *told = true);
            }
        }
        let bare = lie.iter().zip(&is_told).filter(|(_, is_told)| !**is_told);
        let odd = sights().filter(|(_, sight)| sight.is_odd).map(|(_, sight)| sight.digits);
        links.follow(&mut things, bare.map(|((.., digits), _)| *digits).chain(odd));
        let is_held = |sight: &Sight| sight.is_odd || things.contains(&sight.digits);
        let lines = sights().filter(|(_, sight)| is_held(sight)).map(|(line, _)| line);
        Closed { lines: lines.collect(), things }
    }
}

/// An original that lies there: its place, its name and its digits.
type Lie = (u32, u64, u64);

/// What leads from one thing to others, sorted by where it begins: digits to the lines that name
/// them, a name to the places where a line tells of it, digits to the places where they lie.
struct Links<'n> {
    notes: &'n Notes,
    lines: Vec<(u64, u32)>,
    names: Vec<(u64, (u32, u32))>,
    files: Vec<(u64, u32)>,
}

impl<'n> Links<'n> {
    fn of(notes: &'n Notes, lie: &[Lie]) -> Links<'n> {
        let (mut lines, mut names) = (Vec::new(), Vec::new());
        for (line, sight) in (0..).zip(&notes.sights) {
            lines.push((sight.digits, line));
            if sight.name != 0 {
                let places = notes.told(line).filter(|place| *place != sight.place);
                names.extend(places.chain([sight.place]).map(|place| (sight.name, (place, line))));
            }
        }
        let mut files: Vec<(u64, u32)> = lie.iter().map(|(place, _, one)| (*one, *place)).collect();
        lines.sort_unstable();
        names.sort_unstable();
        files.sort_unstable();
        Links { notes, lines, names, files }
    }

    /// The digits of what a question is about.
    fn asked(&self, lie: &[Lie], scope: &Scope) -> impl Iterator<Item = u64> {
        let places = self.notes.places.texts.iter();
        let places: Vec<bool> = places.map(|place| scope.has(&Place::there(place))).collect();
        let is_asked = |place: u32| places.get(place as usize) == Some(&true);
        let ids: BTreeSet<u64> = scope.digits.iter().map(|one| digits(one)).collect();
        let name = scope.name.as_deref().map(hash);
        let told = |line: u32| self.notes.told(line).any(is_asked);
        let is_it = |one: &Sight| ids.contains(&one.id) || name == Some(one.name);
        let lines = (0..).zip(&self.notes.sights);
        let lines = lines.filter(|(line, one)| is_it(one) || is_asked(one.place) || told(*line));
        let mut asked: Vec<u64> = lines.map(|(_, one)| one.digits).collect();
        asked.extend(lie.iter().filter(|(place, ..)| is_asked(*place)).map(|(.., one)| *one));
        asked.extend(scope.digits.iter().map(|one| hash(one)));
        asked.into_iter()
    }

    /// Takes in these digits, with all to which they lead: the lines and the files that have them;
    /// of each name that those lines give, all versions in each place where they lie or lay; and
    /// what these lead to again. So nothing that is told of one of them is missing.
    fn follow(&self, taken: &mut HashSet<u64>, digits: impl Iterator<Item = u64>) {
        let sight = |line: u32| self.notes.sight(line);
        let mut open: Vec<u64> = digits.filter(|one| *one != 0 && taken.insert(*one)).collect();
        while let Some(one) = open.pop() {
            let mut places: BTreeSet<u32> = under(&self.files, &one).collect();
            let mut names = BTreeSet::new();
            for line in under(&self.lines, &one) {
                places.extend(self.notes.told(line));
                places.extend(sight(line).map(|sight| sight.place));
                names.extend(sight(line).map(|sight| sight.name).filter(|name| *name != 0));
            }
            for name in &names {
                let versions = self.versions(name, &places).filter_map(sight);
                let versions = versions.map(|sight| sight.digits);
                open.extend(versions.filter(|one| *one != 0 && taken.insert(*one)));
            }
        }
    }

    /// The lines that tell of a name in one of these places. Both can be thousands, of a name as
    /// well as of one thing: what is less of the two is gone through.
    fn versions(&self, name: &u64, places: &BTreeSet<u32>) -> impl Iterator<Item = u32> {
        let all = part(&self.names, name);
        let (each, asked) =
            if all.len() > places.len() { (&[][..], Some(places)) } else { (all, None) };
        let each = each.iter().filter(|(_, (place, _))| places.contains(place));
        let there = asked.into_iter().flatten().flat_map(move |place| {
            let from = all.partition_point(|(_, (one, _))| one < place);
            let rest = all.get(from..).unwrap_or_default().iter();
            rest.take_while(move |(_, (one, _))| one == place)
        });
        each.chain(there).map(|(_, (_, line))| *line)
    }
}

/// What a key has of all.
fn part<'a, V>(all: &'a [(u64, V)], key: &u64) -> &'a [(u64, V)] {
    let rest = all.get(all.partition_point(|(one, _)| one < key)..).unwrap_or_default();
    rest.get(..rest.partition_point(|(one, _)| one == key)).unwrap_or_default()
}

/// All that a key leads to.
fn under<'a, V: Copy>(all: &'a [(u64, V)], key: &u64) -> impl Iterator<Item = V> + use<'a, V> {
    part(all, key).iter().map(|(_, to)| *to)
}
