//! Questions about large files.
#![cfg(test)]

mod common;

use common::{End, Said, World, at_once, kill_after, run};
use std::fs;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

fn project() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

/// The one citation that a storing printed.
fn add(world: &World, words: &[&str]) -> String {
    let said = evid(world, &[&["add"], words].concat());
    assert_eq!((said.end, said.out().lines().count()), (End::Exit(0), 1), "{said:?}");
    said.out().trim_end().to_owned()
}

/// Bytes that differ from place to place and from seed to seed.
fn big(seed: u8, size: usize) -> Vec<u8> {
    (0..size).map(|i| seed.wrapping_add((i / 251) as u8).wrapping_add(i as u8)).collect()
}

// With the outside disk detached, with its folder deleted while the disk is attached, and with one
// file damaged, a verification gives three different answers (could not look, gone, damaged) and
// names the place; where it cannot tell an absent disk from a deleted folder it says could not look
// and does not guess; nothing is created at an absent place; and name and hash of each big file are
// still listed while the disk is detached.
#[test]
fn e191_detached_deleted_and_damaged_are_told_apart_and_the_list_stays() {
    let world = project();
    world.write("disk/films/a.mov", &big(1, 5000));
    world.write("disk/films/b.mov", &big(2, 5000));
    let line = "cd \"$HOME/../disk/films\" && if command -v shasum >/dev/null; \
                then shasum -a 256 \"$PWD\"/*.mov; else sha256sum \"$PWD\"/*.mov; fi";
    let list = run(world.sh("work", line)).stdout;
    world.write("work/films.sha256", &list);
    let cite = add(&world, &["films.sha256"]);
    let check = |end: i32| {
        let said = evid(&world, &["check", &cite]);
        assert_eq!(said.end, End::Exit(end), "{said:?}");
        let all = [said.out(), said.err()].concat();
        assert!(end == 0 || all.contains("disk/films"), "the place is not named: {said:?}");
        all
    };
    check(0);
    world.take_away("disk");
    let detached = check(3);
    assert_eq!(evid(&world, &["cat", &cite]).stdout, list);
    assert!(!world.listing("").contains("disk/"), "something was made at the absent place");
    world.bring_back("disk");
    world.take_away("disk/films/a.mov");
    let gone = check(1);
    world.bring_back("disk/films/a.mov");
    world.flip_bit("disk/films/a.mov", 7);
    let damaged = check(1);
    assert!(detached != gone && gone != damaged, "{detached}{gone}{damaged}");
    fs::remove_dir_all(world.path("disk/films")).unwrap();
    check(3);
}

// A file of any size is stored whole and unchanged by the same act as a small one and the answer
// says where its bytes now lie; when the place for big files cannot be reached, the answer says so
// and the file is not reported as stored.
#[test]
fn e192_a_big_file_goes_to_an_outside_disk_whole_or_not_at_all() {
    let world = project();
    world.folder("disk/.evid");
    let bytes = big(3, 48 << 20);
    world.write("work/talk.m4a", &bytes);
    let place = world.path("disk/.evid/talks").display().to_string();
    let cite = add(&world, &["talk.m4a", "--in", &place]);
    assert!(cite.starts_with(&place), "{cite}");
    assert!(fs::read(&cite).unwrap() == bytes, "the stored bytes differ");

    world.take_away("disk");
    let said = evid(&world, &["add", "talk.m4a", "--in", &place]);
    assert!(matches!(said.end, End::Exit(1..=3)), "{said:?}");
    assert_eq!(said.out(), "", "{said:?}");
    assert!([said.out(), said.err()].concat().contains("disk/.evid"), "{said:?}");
    assert!(!world.listing("").contains("disk/"), "something was made at the absent place");
}

// After two projects of the same name have stored big files into one shared outside folder, one
// after the other and at the same instant, every file each of them stored is found from its own
// citation with matching bytes and no file has been moved or replaced.
#[test]
fn e194_two_projects_of_one_name_share_an_outside_folder() {
    let world = World::empty();
    world.folder("disk/.evid");
    let place = world.path("disk/.evid/media").display().to_string();
    let contents: Vec<Vec<u8>> = (0..4).map(|n| big(n, 4 << 20)).collect();
    let folders = ["ana/media", "ben/media", "ana/media", "ben/media"];
    let names = ["first.mov", "first.mov", "clip.mov", "clip.mov"];
    for n in 0..4 {
        world.write(&format!("work/{}/{}", folders[n], names[n]), &contents[n]);
    }
    let command = |n: usize| {
        world.evid(&format!("work/{}", folders[n]), ["add", names[n], "--in", place.as_str()])
    };
    let mut said = vec![run(command(0)), run(command(1))];
    said.extend(at_once([command(2), command(3)]));
    for (said, bytes) in said.iter().zip(&contents) {
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        let found = run(world.evid("work", ["cat", said.out().trim_end()]));
        assert!(found.stdout == *bytes, "{}", said.out());
    }
}

/// One line with thousands of citations, as a program writes it, and odd marks behind each, or none
/// at all: each citation is judged, and the time grows with the length of the line, not faster.
#[test]
fn a_long_line_full_of_citations_and_odd_marks_takes_no_time() {
    let world = project();
    world.write("work/a.txt", b"one two three\n");
    let cite = add(&world, &["a.txt", "--in", "T-1"]);
    let digits = cite.split('.').nth(2).unwrap().to_owned();
    let pages: Vec<(&str, String, &str)> = vec![
        ("nothing between them", format!("{cite}#1x"), ""),
        ("a list without blanks", format!("\"{cite}\","), ""),
        ("a straight mark that opens another", format!("{cite} \"a (\"b "), ""),
        ("marks that never close", format!("{cite} \u{201c}one \u{201c}two "), ""),
        ("a comment behind each", format!("{cite} \"one two\" // "), ""),
        ("line ends of a string", format!("\\n> {cite} \\\"one two\\\""), ""),
        ("digits alone", format!("{digits} \"one two\" "), ""),
        ("marks before the line", format!("{cite} \"one two\" "), "> // "),
    ];
    // One after the other: all at once they would wait for each other.
    let many = 10_000;
    for (number, (name, one, lead)) in pages.into_iter().enumerate() {
        let (file, lead) =
            (format!("page-{number}.md"), lead.repeat(if lead.is_empty() { 0 } else { many }));
        world.write(&format!("work/{file}"), (lead + &one.repeat(many)).as_bytes());
        let said = evid(&world, &["check", &file]);
        assert!(matches!(said.end, End::Exit(0..=3)), "{name}: {:?}", said.end);
        assert!(said.out().contains(&many.to_string()), "{name}: {}", said.out());
    }
}

// After a store of a big file has been interrupted two or more times in a row, the same store tried
// again succeeds with no person touching the disk
#[test]
fn e195_after_two_kills_in_a_row_the_same_storing_succeeds() {
    let world = project();
    let bytes = big(4, 48 << 20);
    world.write("work/film.mov", &bytes);
    let words = ["add", "film.mov", "--in", "f"];
    let mut kills = 0;
    for wait in [60, 45, 30, 20, 10, 5, 2, 0] {
        if kills == 2 {
            break;
        }
        let said = kill_after(world.evid("work", words), wait);
        // A run that got through starts the row again.
        if said.end == End::KILLED {
            kills += 1;
        } else {
            kills = 0;
            fs::remove_dir_all(world.path("work/.evid")).unwrap();
            world.folder("work/.evid");
        }
    }
    assert_eq!(kills, 2, "not killed twice in a row");
    let cite = add(&world, &words[1..]);
    assert!(evid(&world, &["cat", &cite]).stdout == bytes, "{cite}");
}

// When another program changes a file while it is being stored or given out, the result is either
// the bytes of one single state with their hash, or a refusal that says the file changed under way.
#[test]
fn e196_a_file_written_to_while_it_is_stored_is_one_state_or_refused() {
    let world = project();
    let size: u64 = 32 << 20;
    world.write("work/db.bin", &vec![0; size as usize]);
    let file = fs::File::options().write(true).open(world.path("work/db.bin")).unwrap();
    let stop = AtomicBool::new(false);
    let said = thread::scope(|scope| {
        // In every single state the number at the end is the one at the start, or one more.
        scope.spawn(|| {
            let mut n = 0u64;
            while !stop.load(Ordering::Relaxed) {
                n += 1;
                file.write_all_at(&n.to_le_bytes(), size - 8).unwrap();
                file.write_all_at(&n.to_le_bytes(), 0).unwrap();
            }
        });
        let said = evid(&world, &["add", "db.bin"]);
        stop.store(true, Ordering::Relaxed);
        said
    });
    if said.end == End::Exit(0) {
        let cite = said.out().trim_end();
        let stored = fs::read(world.path(&format!("work/{cite}"))).unwrap();
        let number = |at: usize| u64::from_le_bytes(stored[at..at + 8].try_into().unwrap());
        let (first, last) = (number(0), number(stored.len() - 8));
        assert!(last.wrapping_sub(first) <= 1, "two states in one: {first} and {last}");
        assert_eq!(evid(&world, &["check"]).end, End::Exit(0));
    } else {
        assert_eq!((said.end, said.out()), (End::Exit(3), ""), "{said:?}");
        assert!(said.err().contains("db.bin"), "{said:?}");
    }
}

// When another program changes a file while it is being stored or given out, the result is either
// the bytes of one single state with their hash, or a refusal
#[test]
fn e196_an_original_written_to_while_it_is_given_out_is_whole_or_refused() {
    let world = project();
    let bytes = big(5, 16 << 20);
    world.write("work/db.bin", &bytes);
    let cite = add(&world, &["db.bin"]);
    let stored = format!("work/{cite}");
    world.set_mode(&stored, 0o600);
    let file = fs::File::options().write(true).open(world.path(&stored)).unwrap();
    let (at, byte) = (bytes.len() - 1, bytes[bytes.len() - 1]);
    let stop = AtomicBool::new(false);
    let said = thread::scope(|scope| {
        scope.spawn(|| {
            let mut other = false;
            while !stop.load(Ordering::Relaxed) {
                other = !other;
                file.write_all_at(&[byte ^ u8::from(other)], at as u64).unwrap();
            }
        });
        let said = evid(&world, &["cat", &cite]);
        stop.store(true, Ordering::Relaxed);
        said
    });
    if said.end == End::Exit(0) {
        assert!(said.stdout == bytes, "given out with success, but not the cited bytes");
    } else {
        assert!(matches!(said.end, End::Exit(1 | 3)), "{:?} {}", said.end, said.err());
    }
}

#[test]
fn a_command_that_prints_what_no_disk_takes_does_not_run_for_ever() {
    let world = World::empty();
    world.folder("work/.evid");
    // No file gets longer than 32 KB, in neither store; and `yes` never stops by itself.
    let line = "trap '' XFSZ; ulimit -f 64; evid add --in T-1 -- yes";
    let said = run(world.sh("work", line));
    assert_eq!((said.end, said.out()), (End::Exit(3), ""), "{said:?}");
    assert!(said.err().contains("the first part of it lies in"), "{said:?}");
}

/// The words of a log stand in it again and again, and nothing in it ends a sentence.
#[test]
fn words_that_stand_in_twenty_thousand_places_are_checked_at_once() {
    let world = World::empty();
    world.folder("work/.evid");
    let line = |n: u32| format!("2031-05-03 12:00 INFO request ok id={n}\n");
    world.write("work/app.log", (0..20_000).map(line).collect::<String>().as_bytes());
    let cite = run(world.evid("work", ["add", "app.log"])).out().trim().to_owned();
    let start = Instant::now();
    let said = run(world.evid("work", ["check", &cite, "INFO request ok", "--json"]));
    assert_eq!((said.end, &said.json()["things"][0]["places"]), (End::Exit(0), &20_000.into()));
    assert!(start.elapsed() < Duration::from_secs(8), "{:?}", start.elapsed());
}
