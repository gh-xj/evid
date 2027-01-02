//! `evid cat`: gives out the bytes of an original, after comparing them with its digits; or
//! some of its lines; or what a reader sees of it.

use std::io::{self, Cursor, Read};
use std::mem::take;
use std::path::Path;

use crate::answer::{Answer, Missed, many};
use crate::args::Asked;
use crate::cited::way;
use crate::day::Moment;
use crate::note::Line;
use crate::print::is_screen;
use crate::story::{Story, Thing};
use crate::surface::{JSON, TEXT};
use crate::tell::{facts, opened, row, size};
use crate::text::{NoWords, Rest, some_lines, units};
use crate::what::{self, By, Meant, Reach, shell_path};
use crate::words::named;
use crate::{Exit, view};

/// So much is written to a screen at most.
const SCREEN: u64 = 1_000_000;

pub fn run(asked: &Asked<'_>) -> Answer {
    let words = asked.all();
    let [what] = words.as_slice() else {
        return Answer::refused("one thing at a time: write evid cat WHAT");
    };
    what::about(what, Reach::Own, |story, meant, lines| match meant {
        // What a failed command printed is no version of its name.
        Meant::Thing(thing, By::Name) if thing.failed() => {
            let cite = story.cite(thing);
            let end = thing.last().map(Line::end).unwrap_or_default();
            let why = format!("no version of {} is there but {cite}: {end}", named(what));
            let answer = Answer::only(Exit::No, why);
            answer.missing(story.shelf.missed.clone(), Exit::No)
        }
        Meant::Thing(thing, by) => {
            // Of a name, a newer version may lie where nobody could look.
            let (torn, spoils) = match by {
                By::Digits => (Vec::new(), Exit::NotUnderstood),
                By::Name => (story.shelf.torn(), Exit::Yes),
            };
            let name = story.name_as(thing, what::name_in(what));
            let given = give(story, (thing, name), lines, asked).missing(torn, Exit::NotUnderstood);
            // Of a name alone, one in any other place may be meant.
            let missed = if what::is_placed(what) {
                story.shelf.missed_in(&thing.at.place)
            } else {
                story.shelf.missed.clone()
            };
            given.missing(missed, spoils)
        }
        Meant::Place(place) => {
            let place = shell_path(&place.folder(&story.shelf.store.root));
            Answer::refused(format!("this is a place: write evid ls {place}"))
        }
        Meant::Nothing => what::nothing(story, what),
    })
}

fn give<'s>(
    story: &Story<'s>,
    (thing, name): (&Thing<'s>, &str),
    lines: Option<(usize, usize)>,
    asked: &Asked<'_>,
) -> Answer {
    let (mut row, mut answer) = (row(story, thing, name), Answer::new(Exit::Yes, None));
    let by = thing.last().map(|line| line.get("by")).filter(|by| !by.is_empty());
    let by = by.map(|by| format!("  brought by {by}")).unwrap_or_default();
    answer.aside.push(format!("{}{by}", take(&mut row.text)));
    let versions = story.versions(&thing.at.place, name);
    if let Some(at) = versions.iter().position(|version| version.at == thing.at) {
        answer.aside.push(format!("version {} of {}", at + 1, versions.len()));
        row.keys.insert("version".to_owned(), (at + 1).into());
        row.keys.insert("versions".to_owned(), versions.len().into());
    }
    let newer = facts(story, thing, name).into_iter().filter(|fact| fact.key == "newer");
    answer.aside.extend(newer.map(|fact| fact.said));
    let one = match opened(story, thing) {
        Ok(one) => one,
        Err(not) => {
            answer.aside.push(format!("nothing was given out, {}: {}", not.word, not.why));
            row.keys.insert("bytes".to_owned(), not.word.into());
            return Answer { exit: not.exit, ..answer }.with([row]);
        }
    };
    let (said, bytes) = way(story, &thing.at, &one.path, one.instead.as_ref());
    row.keys.insert("bytes".to_owned(), bytes.into());
    // Of what was moved its row tells.
    answer.aside.extend(one.instead.map(|_| said));
    let (mut checked, path) = (one.bytes, story.shelf.store.root.join(one.path));
    row.keys.insert("lies".to_owned(), path.to_string_lossy().into());
    let (mut big, mut some) = (checked.size(), None);
    if asked.has(&TEXT) {
        let text = view::fresh(&path, &thing.at, lines, Rest::LeftOut);
        let doubt = text.as_ref().map_or("", |text| text.doubt);
        answer.aside.extend((!doubt.is_empty()).then(|| doubt.to_owned()));
        some = Some(text.map(|text| text.plain().into_bytes()));
    } else if let Some(lines) = lines {
        let mut all = Vec::new();
        let read = checked.read_to_end(&mut all).map_err(|why| NoWords::Unread(why.to_string()));
        let (of_it, count) = some_lines(&all, lines);
        answer.aside.push(format!("it has {}", many(count, "line")));
        some = Some(read.map(|_| of_it.to_vec()));
    }
    // A file with all of it gets its date, as a copy does: stored again, it is an old copy.
    let dated = thing.last().and_then(|line| Moment::read(line.get("dated")));
    let dated = dated.filter(|_| some.is_none());
    let body: Box<dyn Read> = match some.transpose() {
        Err(why) => {
            let missed = vec![Missed::new(story.cite(thing), why.why())];
            return answer.missing(missed, Exit::Yes);
        }
        Ok(Some(some)) if some.is_empty() && lines.is_some() => {
            answer.aside.push("nothing stands there to be read".to_owned());
            return Answer { exit: Exit::No, ..answer };
        }
        Ok(Some(some)) => {
            row.keys.insert("text".to_owned(), String::from_utf8_lossy(&some).into());
            big = some.len() as u64;
            Box::new(Cursor::new(some))
        }
        Ok(None) => Box::new(checked),
    };
    if asked.has(&JSON) {
        return answer.with([row]);
    }
    if is_screen() {
        return for_screen(answer, body, big, &path);
    }
    Answer { body: Some(body), dated, ..answer }
}

/// The answer for a screen: of what is long, or no text, it only says where it lies.
fn for_screen(mut answer: Answer, mut body: Box<dyn Read>, big: u64, path: &Path) -> Answer {
    let mut head = Vec::new();
    let read = body.by_ref().take(SCREEN).read_to_end(&mut head);
    if big > SCREEN || !units("", &head).is_ok_and(|(_, is_plain)| is_plain) || read.is_err() {
        let (path, big) = (shell_path(path), size(big));
        answer.aside.push(format!("{big}, not for a screen; it lies there: {path}"));
        answer.aside.push(format!("to have it in a file: evid cat {path} > FILE"));
        return answer;
    }
    Answer { body: Some(Box::new(io::Read::chain(Cursor::new(head), body))), ..answer }
}
