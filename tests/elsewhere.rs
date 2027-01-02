#![cfg(test)]
//! Things that lie elsewhere: a place on another disk, behind a link, and a list of hashes.

mod common;

use std::time::{Duration, Instant};

use common::{End, Said, World, run};

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world.folder("disk/.evid");
    world
}

fn sh(world: &World, line: &str) -> Said {
    run(world.sh("work", line))
}

/// Runs the line, which has to end so.
fn ends(world: &World, line: &str, end: i32) -> Said {
    let said = sh(world, line);
    assert_eq!(said.end, End::Exit(end), "{line}: {said:?}");
    said
}

/// Stores a text under a name in a place, and gives its citation.
fn stored(world: &World, place: &str, name: &str, text: &str) -> String {
    world.write(&format!("work/{name}"), text.as_bytes());
    ends(world, &format!("evid add {name} --in {place} --from the-club"), 0).out().trim().to_owned()
}

/// A project of which one place was moved to a disk, with a link in its old place. It gives the
/// citation of what lies there.
fn moved_out(world: &World) -> String {
    let cite = stored(world, "films", "talk.txt", "The tide turns at noon.\n");
    stored(world, "notes", "list.txt", "Bring a coat.\n");
    ends(world, "mv .evid/films ../disk/.evid/films", 0);
    ends(world, "ln -s ../../disk/.evid/films .evid/films", 0);
    world.write("work/report.md", format!("{cite} \"The tide turns at noon.\"\n").as_bytes());
    cite
}

// A place that was moved to a store on another disk is reached by its old citations through a link
// in its old place, by every command
#[test]
fn e227_a_place_moved_to_another_disk_is_reached_by_its_old_citations() {
    let world = world();
    let cite = moved_out(&world);
    for line in [
        "evid check report.md",
        "evid check",
        "evid search tide",
        "evid ls films",
        "evid check --in films --every 1d",
        "evid check --in ../disk/.evid",
        &format!("evid cat {cite}"),
        &format!("evid ls {cite}"),
        &format!("evid check {cite} turns"),
    ] {
        ends(&world, line, 0);
    }
    assert_eq!(ends(&world, &format!("cat {cite}"), 0).out(), "The tide turns at noon.\n");
    let found = ends(&world, "evid search tide --json", 0).json();
    assert_eq!(found["things"][0]["cite"], format!("{cite}#1"), "{found}");
    // What comes after that lies on the disk, and is cited as before.
    let more = stored(&world, "films", "more.txt", "The tide is out.\n");
    assert!(more.starts_with(".evid/films/more."), "{more}");
    let file = more.strip_prefix(".evid/").unwrap();
    assert!(world.path(&format!("disk/.evid/{file}")).is_file());
    ends(&world, "evid check", 0);
    // Where the place lies is said to people and to programs.
    let there = world.path("disk/.evid/films").to_string_lossy().into_owned();
    assert!(ends(&world, "evid ls", 0).out().contains(&there));
    let places = ends(&world, "evid ls --json", 0).json();
    let of = |name| places["things"].as_array().unwrap().iter().find(|one| one["place"] == name);
    assert_eq!(of("films").unwrap()["lies"], there.as_str());
    assert!(of("notes").unwrap()["lies"].is_null());
}

// while that disk is away each says that it could not look, names where it leads, makes nothing
// there, and calls nothing lost.
#[test]
fn e227_while_the_disk_is_away_nothing_is_lost_and_nothing_is_made() {
    let world = world();
    let cite = moved_out(&world);
    let gone = stored(&world, "notes", "gone.txt", "Leave at ten.\n");
    ends(&world, &format!("rm -f {gone}"), 0);
    world.take_away("disk");
    let before = world.listing("");
    for line in [
        "evid check report.md",
        "evid search tide",
        "evid check --in films",
        // A later try, or one that failed, may stand in the notes there.
        "evid check --in films --every 1d",
        &format!("evid cat {cite}"),
        &format!("evid check {cite} turns"),
        "evid add talk.txt --in films",
        "evid add talk.txt --in films/new",
    ] {
        let said = ends(&world, line, 3);
        let all = [said.out(), said.err()].concat();
        assert!(all.contains("disk/.evid/films"), "{line}: {said:?}");
        assert!(!all.contains("  lost") && !all.contains("never stored"), "{line}: {said:?}");
    }
    assert_eq!(world.listing(""), before);
    // It is still known what lay there, and more may have come since.
    assert!(ends(&world, "evid ls films", 3).out().contains("from the-club"));
    // What is not where it lay may have been moved there: it is named, and not said to be lost.
    let lines = ["evid check", "evid check --in notes", &format!("evid cat {gone}")];
    for line in lines {
        let said = ends(&world, line, 3);
        let all = [said.out(), said.err()].concat();
        assert!(all.contains("notes/gone") && !all.contains("lost:"), "{line}: {said:?}");
        assert!(all.contains("disk/.evid/films"), "{line}: {said:?}");
    }
    world.bring_back("disk");
    for line in lines {
        let said = ends(&world, line, 1);
        assert!([said.out(), said.err()].concat().contains("lost:"), "{line}: {said:?}");
    }
    world.take_away("disk");
    ends(&world, &format!("evid add {gone} --wrong 'not needed'"), 0);
    let said = ends(&world, "evid check", 3);
    let all = [said.out(), said.err()].concat();
    assert!(all.contains("disk/.evid/films") && !all.contains("notes/gone"), "{said:?}");
    // The same bytes in a place that is here are as good, but nobody takes them for moved.
    let twin = stored(&world, "notes", "other.txt", "The tide turns at noon.\n");
    let said = ends(&world, "evid cat films/talk.txt", 3);
    assert_eq!(said.out(), "The tide turns at noon.\n", "a newer one may be there: {said:?}");
    assert_eq!(ends(&world, "evid check report.md --json", 0).json()["things"][0]["means"], *twin);
    ends(&world, "evid check --in films", 3);
    // All else goes on.
    for line in [
        "evid cat .evid/notes/list.*.txt",
        "evid cat notes/list.txt",
        "evid ls notes",
        "evid check --in notes",
        "evid check --in notes --every 1d",
        "evid search coat",
    ] {
        ends(&world, line, 0);
    }
    stored(&world, "notes", "more.txt", "And boots.\n");
    // What exists only once is taken all the same, and said to lie elsewhere.
    let ran = ends(&world, "evid add --in films --name tide.txt -- echo 'Low tide at six.'", 3);
    let there = ran.out().trim().replace('~', &world.path("home").to_string_lossy());
    assert_eq!(std::fs::read_to_string(there).unwrap(), "Low tide at six.\n", "{ran:?}");
    world.bring_back("disk");
    ends(&world, "evid check report.md", 0);
    ends(&world, "evid check", 0);
}

/// The link may get another name; the old citations lead there then, and while the disk is away
/// nobody knows that.
#[test]
fn what_lies_behind_a_link_with_a_new_name_is_not_lost_while_its_disk_is_away() {
    let world = world();
    let cite = moved_out(&world);
    ends(&world, "mv .evid/films .evid/cinema", 0);
    for line in ["evid check report.md", "evid check", "evid cat films/talk.txt"] {
        ends(&world, line, 0);
        world.take_away("disk");
        let said = ends(&world, line, 3);
        let all = [said.out(), said.err()].concat();
        assert!(all.contains(".evid/cinema") && !all.contains("lost:"), "{line}: {said:?}");
        world.bring_back("disk");
    }
    ends(&world, &format!("evid check {cite} turns"), 0);
}

/// What an answer counts is so: nothing was read on a disk that is away, one file that was not
/// stored is one, and what went to the store at home says why.
#[test]
fn what_is_counted_while_a_disk_is_away_is_what_happened() {
    let world = world();
    moved_out(&world);
    stored(&world, "films", "more.txt", "The tide is out.\n");
    world.take_away("disk");
    let said = ends(&world, "evid search tide --in films", 3);
    assert!(
        said.out().contains("read: 0 things") && said.out().contains("not read: 2;"),
        "{said:?}"
    );
    let said = ends(&world, "evid search coat", 0);
    assert!(
        said.out().contains("read: 1 thing ") && said.out().contains("not read: 2"),
        "{said:?}"
    );
    for (files, count) in [("talk.txt", 1), ("talk.txt more.txt", 2)] {
        let said = ends(&world, &format!("evid add {files} --in films"), 3);
        assert!(said.err().contains(&format!("{count} not stored")), "{said:?}");
    }
    let said = ends(&world, "evid add --in films --name six.txt -- echo 'Low tide at six.'", 3);
    assert!(said.err().contains("kept at home") && said.err().contains("disk/.evid"), "{said:?}");
    assert_eq!(said.err().lines().count(), 2, "each is said once: {said:?}");
}

/// Only a link right in the store counts, and only to a place of another one: any other could lead
/// into a repository, in a circle, or twice to the same.
#[test]
fn a_link_that_leads_to_no_place_of_another_store_is_named_and_not_followed() {
    let world = world();
    moved_out(&world);
    world.folder("papers");
    for (name, to) in [
        ("papers", "../../papers"),
        ("circle", "../.evid"),
        ("own", "notes"),
        ("twice", "../../disk/.evid/films"),
        ("nowhere", "../../nowhere"),
        ("whole", "../../disk/.evid"),
        ("notes/deep", "../../../disk/.evid/films"),
    ] {
        ends(&world, &format!("ln -s {to} .evid/{name}"), 0);
        let said = ends(&world, "evid check", 0);
        assert!(said.err().contains(&format!("{name}: not evid's")), "{name}: {said:?}");
        assert!(said.out().contains("2 originals"), "{name}: {said:?}");
        let before = world.listing("");
        if name != "twice" {
            ends(&world, &format!("evid add talk.txt --in {name}"), 2);
        }
        assert_eq!(world.listing(""), before, "{name}");
        ends(&world, &format!("rm .evid/{name}"), 0);
    }
    // The way around that is said for one further down is one.
    ends(&world, "ln -s ../../../disk/.evid/films .evid/notes/deep", 0);
    let said = ends(&world, "evid add talk.txt --in notes/deep", 2);
    let way = said.err().rsplit("write --in ").next().unwrap().trim();
    ends(&world, &format!("evid add talk.txt --in {way}"), 0);
}

/// Two projects have a place on the same disk, and store into it at once, each through its link.
#[test]
fn two_projects_may_share_one_place_behind_links() {
    let world = world();
    world.folder("disk/.evid/films");
    for project in ["work", "other"] {
        world.folder(&format!("{project}/.evid"));
        std::os::unix::fs::symlink(
            "../../disk/.evid/films",
            world.path(&format!("{project}/.evid/films")),
        )
        .unwrap();
    }
    let mut all = Vec::new();
    for number in 0..8 {
        for project in ["work", "other"] {
            let name = format!("{project}-{number}.txt");
            world.write(&format!("{project}/{name}"), name.as_bytes());
            all.push(world.evid(project, ["add", &name, "--in", "films", "--from", "x"]));
            all.push(world.evid(project, ["check"]));
        }
    }
    for said in common::at_once(all) {
        let told = [said.out(), said.err()].concat();
        assert!(!told.contains("cut short, last") && !told.contains("lost"), "{said:?}");
    }
    for project in ["work", "other"] {
        let said = run(world.evid(project, ["check"]));
        assert!(said.out().contains("16 originals, there and unchanged"), "{said:?}");
    }
}

// A list of hashes that came as a file is looked at from the folder where it lay, and what does
// not lie there is not said to be gone.
#[test]
fn e228_paths_in_a_list_that_came_as_a_file_start_where_it_lay() {
    let world = world();
    world.write("tapes/a.mov", b"one\n");
    let hash = "2c8b08da5ce60398e1f19af0e5dccc744df274b826abe585eaba68c525434806";
    for (name, path) in [("beside", "a.mov"), ("below", "tapes/a.mov")] {
        world.write(&format!("tapes/{name}.sha256"), format!("{hash}  {path}\n").as_bytes());
    }
    let add = |name: &str| {
        let cite = ends(&world, &format!("evid add ../tapes/{name}.sha256 --in T-1"), 0);
        cite.out().trim().to_owned()
    };
    let (beside, below) = (add("beside"), add("below"));
    ends(&world, &format!("evid check {beside}"), 0);
    let said = ends(&world, &format!("evid check {below}"), 3);
    assert!(said.err().contains("tapes/a.mov") || said.out().contains("tapes/a.mov"), "{said:?}");
    world.flip_bit("tapes/a.mov", 3);
    ends(&world, &format!("evid check {beside}"), 1);
}

/// The same list from two folders speaks of the files in both, and the answer says in which.
#[test]
fn a_list_that_came_from_two_folders_is_looked_at_in_each_that_is_there() {
    let world = world();
    for tape in ["one", "two"] {
        world.write(&format!("tapes/{tape}/a.mov"), b"one\n");
        ends(&world, &format!("cd ../tapes/{tape} && shasum -a 256 a.mov > SUMS"), 0);
    }
    let add = |tape: &str| {
        let line = format!("evid add ../tapes/{tape}/SUMS --in T-1 --from me");
        ends(&world, &line, 0).out().trim().to_owned()
    };
    let cite = add("one");
    assert_eq!(cite, add("two"));
    ends(&world, &format!("evid check {cite}"), 0);
    for tape in ["one", "two"] {
        world.flip_bit(&format!("tapes/{tape}/a.mov"), 3);
        let said = ends(&world, &format!("evid check {cite}"), 1);
        let other = said.err().lines().find(|line| line.contains("holds something else")).unwrap();
        assert!(other.contains(&format!("tapes/{tape}/a.mov")), "{said:?}");
        world.flip_bit(&format!("tapes/{tape}/a.mov"), 3);
    }
    // One that is gone as a whole says nothing against the other.
    world.take_away("tapes/one");
    let said = ends(&world, &format!("evid check {cite}"), 0);
    assert!(said.err().contains("tapes/two/a.mov: the same"), "{said:?}");
    world.take_away("tapes/two");
    let said = ends(&world, &format!("evid check {cite}"), 3);
    let missed = said.err().lines().find(|line| line.starts_with("missed: ")).unwrap();
    assert!(!missed.trim_end().ends_with(':'), "it says why: {said:?}");
}

/// A folder came with a list of its hashes, was stored, and went. What the list names is in the
/// store, and the digits decide, not the path: nothing is missed.
#[test]
fn what_a_list_names_and_the_store_has_is_looked_for_in_the_store() {
    let world = world();
    for name in ["a.bin", "b.bin"] {
        world.write(&format!("tmp/fetched/{name}"), format!("this is {name}\n").as_bytes());
    }
    ends(&world, "cd ../tmp/fetched && shasum -a 256 a.bin b.bin > SUMS", 0);
    let whole = "evid add --in T-1 --name whole -- shasum -a 256 \"$HOME/../tmp/fetched/a.bin\"";
    let said = ends(&world, whole, 0);
    let whole = said.out().trim().to_owned();
    let said = ends(&world, "evid add ../tmp/fetched --in T-1 --from https://example.org/it", 0);
    let cite = |name: &str| {
        let cite = said.out().lines().find(|cite| cite.contains(&format!("/{name}.")));
        cite.unwrap().to_owned()
    };
    let (list, a) = (cite("SUMS"), cite("a"));
    let is_only_hash = |line: &str| line.ends_with(": a.bin") || line.ends_with(": b.bin");
    assert!(!said.err().lines().any(is_only_hash), "it has the files too: {said:?}");

    ends(&world, "evid add ../tmp/fetched/SUMS --in lists --from https://example.org/it", 0);

    world.take_away("tmp/fetched");
    ends(&world, "evid check", 0);
    ends(&world, "evid check --in lists", 0);
    for list in [&list, &whole] {
        let said = ends(&world, &format!("evid check {list}"), 0);
        assert!(said.err().contains(&a), "it says where the bytes are: {said:?}");
    }
    // The next thing that came by that name is no harm to this one.
    world.write("tmp/fetched/a.bin", b"another release\n");
    ends(&world, "evid check", 0);
    ends(&world, &format!("evid check {list} {whole}"), 0);

    // But bytes that are whole nowhere are not there.
    world.flip_bit(&format!("work/{a}"), 3);
    ends(&world, &format!("evid check {whole}"), 1);
    let said = ends(&world, "evid check", 1);
    assert!(!said.err().contains("b.bin"), "{said:?}");
}

/// The store has one of the two files that a list names: only the other could not be looked at.
#[test]
fn of_what_a_list_names_only_what_the_store_lacks_is_missed() {
    let world = world();
    for name in ["a.bin", "b.bin"] {
        world.write(&format!("tmp/fetched/{name}"), format!("this is {name}\n").as_bytes());
    }
    ends(&world, "cd ../tmp/fetched && shasum -a 256 a.bin b.bin > SUMS", 0);
    ends(&world, "evid add ../tmp/fetched/SUMS ../tmp/fetched/a.bin --in T-1 --from me", 0);
    world.take_away("tmp/fetched");
    let said = ends(&world, "evid check --json", 3).json();
    let missed = said["missed"].as_array().unwrap();
    assert_eq!(missed.len(), 1, "{said}");
    assert!(missed[0].to_string().contains("b.bin"), "{said}");
}

/// `shasum` writes a line end in a name as `\n` and a backslash as `\\`, with one more in front.
#[test]
fn a_list_is_read_as_the_program_wrote_it() {
    let world = world();
    for name in ["new\nline", "back\\slash", "plain name"] {
        world.write(&format!("tapes/{name}"), name.as_bytes());
    }
    ends(&world, "cd ../tapes && shasum -a 256 -- new* back* plain* > SUMS && echo >> SUMS", 0);
    let cite = ends(&world, "evid add ../tapes/SUMS --in T-1 --from me", 0).out().trim().to_owned();
    let said = ends(&world, &format!("evid check {cite}"), 0);
    assert_eq!(said.err().matches(": the same\n").count(), 3, "{said:?}");
    assert!(!said.err().lines().any(|line| line.starts_with("line")), "{said:?}");
    world.flip_bit("tapes/new\nline", 3);
    ends(&world, &format!("evid check {cite}"), 1);
}

/// Stores what `shasum -a 256` prints of files in `work`, and gives its citation.
fn listed(world: &World, place: &str, files: &str) -> String {
    let line = format!("evid add --in {place} --name hashes.txt -- shasum -a 256 {files}");
    let said = ends(world, &line, 0);
    said.out().trim().to_owned()
}

/// What a check says for programs of what is not as it was: the path and the word of each.
fn harmed(world: &World, line: &str, end: i32) -> Vec<(String, String)> {
    let said = ends(world, line, end).json();
    let things = said["things"].as_array().unwrap().iter();
    let bad = things.filter(|one| one["bytes"].is_string() && one["bytes"] != "moved");
    let text = |one: &serde_json::Value| one.as_str().unwrap_or_default().to_owned();
    bad.map(|one| (text(&one["file"]), text(&one["bytes"]))).collect()
}

/// Whoever made the list read what a link leads to, and so does evid: a path that somebody else
/// wrote is no name in the store.
#[test]
fn what_a_list_names_may_lie_behind_a_link() {
    let world = world();
    for name in ["v1.txt", "v2.txt"] {
        world.write(&format!("work/{name}"), format!("this is {name}\n").as_bytes());
    }
    ends(&world, "ln -s v1.txt latest.txt && mkdir real && ln -s real folder", 0);
    ends(&world, "cp v1.txt real/c.txt", 0);
    let cite = listed(&world, "T-1", "latest.txt folder/c.txt");
    ends(&world, "evid check", 0);
    ends(&world, &format!("evid check {cite}"), 0);
    ends(&world, "ln -sf v2.txt latest.txt", 0);
    let said = ends(&world, "evid check", 1);
    assert!(said.out().contains("latest.txt") && !said.out().contains("c.txt"), "{said:?}");
    // One that leads to nothing is gone, and one that leads to itself cannot be looked at.
    ends(&world, "ln -sf v3.txt latest.txt", 0);
    assert_eq!(harmed(&world, "evid check --json", 1), [("latest.txt".into(), "lost".into())]);
    ends(&world, "rm latest.txt && ln -s latest.txt latest.txt", 0);
    ends(&world, "evid check", 3);
}

/// A program reads which file is not what it was, and in which list it stands. The list itself is
/// whole.
#[test]
fn a_program_is_told_which_listed_file_is_not_as_it_was() {
    let world = world();
    for name in ["a", "b", "c"] {
        world.write(&format!("work/{name}.txt"), format!("this is {name}\n").as_bytes());
    }
    let cite = listed(&world, "T-1", "a.txt b.txt c.txt");
    let said = ends(&world, "evid check", 0);
    assert!(said.out().contains("1 original") && said.out().contains("3 files"), "{said:?}");
    world.flip_bit("work/b.txt", 3);
    world.take_away("work/c.txt");
    let (b, c) = (("b.txt".into(), "damaged".into()), ("c.txt".into(), "lost".into()));
    assert_eq!(harmed(&world, "evid check --json", 1), [b, c]);
    let said = ends(&world, "evid check --json", 1).json();
    let things = said["things"].as_array().unwrap();
    assert!(things.iter().all(|one| one["list"] == *cite && one["why"].is_string()), "{said}");
    assert!(things.iter().all(|one| one["cite"].is_null()), "{said}");
}

/// A list that lies somewhere else now, or got another name, is one all the same, and each of its
/// files is told of once; a second copy of it is a second list.
#[test]
fn a_list_that_was_moved_speaks_once_of_each_file() {
    let world = world();
    world.write("work/a.txt", b"one\n");
    let cite = listed(&world, "L", "a.txt");
    world.flip_bit("work/a.txt", 3);
    let bad = || ("a.txt".to_owned(), "damaged".to_owned());
    for (line, count) in [
        ("mv .evid/L .evid/K", 1),
        ("mv .evid/K .evid/B", 1),
        ("cd .evid/B && for f in hashes.*; do mv $f again.${f#hashes.}; done", 1),
        ("cd .evid/B && for f in again.*; do cp $f copied.${f#again.}; done", 2),
        ("cd .evid/B && rm -f copied.* && mv again.* list-of-hashes", 1),
    ] {
        ends(&world, line, 0);
        assert_eq!(harmed(&world, "evid check --json", 1), vec![bad(); count], "{line}");
        let said = ends(&world, "evid check", 1);
        assert!(said.out().contains(&format!("{count} not as they came")), "{line}: {said:?}");
        ends(&world, &format!("evid check {cite}"), 1);
    }
    // So is an original of which the bytes are not what they were.
    let world = self::world();
    stored(&world, "L", "b.txt", "two\n");
    ends(
        &world,
        "mv .evid/L .evid/K && for f in .evid/K/b.*; do chmod 600 $f; echo x >> $f; done",
        0,
    );
    let said = ends(&world, "evid check", 1);
    assert!(said.out().contains("1 original, 1 not as they came"), "{said:?}");
    assert_eq!(said.out().lines().count(), 2, "{said:?}");
}

/// Nothing that still counts says what the files of a list were, once it was called a mistake.
#[test]
fn a_list_that_was_a_mistake_promises_nothing() {
    let world = world();
    world.write("work/a.txt", b"one\n");
    let cite = listed(&world, "T-1", "a.txt");
    world.flip_bit("work/a.txt", 3);
    ends(&world, "evid check", 1);
    ends(&world, &format!("evid add {cite} --wrong 'the file was not done yet'"), 0);
    ends(&world, "evid check", 0);
    // The list itself has to be what it was.
    ends(&world, &format!("chmod 600 {cite} && echo x >> {cite}"), 0);
    ends(&world, "evid check", 1);
}

/// Why nobody could look is said as it is: a folder that is shut does not lack the file.
#[test]
fn a_listed_file_in_a_folder_that_is_shut_is_not_said_to_be_missing_there() {
    let world = world();
    world.write("work/shut/a.txt", b"one\n");
    ends(&world, "shasum -a 256 shut/a.txt > SUMS && evid add SUMS --in T-1 --from me", 0);
    world.set_mode("work/shut", 0o000);
    let said = ends(&world, "evid check", 3);
    world.set_mode("work/shut", 0o700);
    assert!(said.err().contains("denied") && !said.err().contains("it is not in"), "{said:?}");
    world.take_away("work/shut/a.txt");
    assert!(ends(&world, "evid check", 3).err().contains("it is not in"));
}

/// The notes tell in which folder a list was made. Without them a whole path still leads to its
/// file, and of any other it is said that nobody can look.
#[test]
fn a_list_of_which_no_note_tells_is_looked_at_as_far_as_it_goes() {
    let world = world();
    world.write("work/a.txt", b"one\n");
    listed(&world, "T-1", "\"$PWD/a.txt\"");
    ends(&world, "rm -r .evid/.notes .evid/T-1/notes.*", 0);
    ends(&world, "evid check", 0);
    world.flip_bit("work/a.txt", 3);
    ends(&world, "evid check", 1);
    world.flip_bit("work/a.txt", 3);
    let cite = listed(&world, "T-2", "a.txt");
    ends(&world, "evid check", 0);
    ends(&world, "rm -r .evid/.notes .evid/T-2/notes.*", 0);
    for line in ["evid check", "evid check --in T-2", &format!("evid check {cite}")] {
        let said = ends(&world, line, 3);
        assert!([said.out(), said.err()].concat().contains("a.txt"), "{line}: {said:?}");
    }
    // The store may have the bytes itself.
    stored(&world, "T-3", "a.txt", "one\n");
    ends(&world, "evid check --in T-2", 0);
}

/// A list that was handed on from one place of a store to another still speaks of the folder from
/// which it first came.
#[test]
fn a_list_that_went_on_to_another_place_is_looked_at_where_it_first_lay() {
    let world = world();
    world.write("tapes/a.mov", b"one\n");
    ends(&world, "cd ../tapes && shasum -a 256 a.mov > SUMS", 0);
    let first =
        ends(&world, "evid add ../tapes/SUMS --in T-1 --from me", 0).out().trim().to_owned();
    ends(&world, &format!("evid add {first} --in T-2 --from me"), 0);
    ends(&world, "evid check --in T-2", 0);
    world.flip_bit("tapes/a.mov", 3);
    ends(&world, "evid check --in T-2", 1);
}

/// So does one that went on from store to store, and one whose first filing was a mistake.
#[test]
fn a_list_is_looked_at_where_it_first_lay_however_often_it_went_on() {
    let hand_on = |world: &World, from: &str, project: &str| {
        world.folder(&format!("{project}/.evid"));
        let line = format!("cd ../{project} && evid add ../{from} --in lists --from me");
        let cite = ends(world, &line, 0);
        format!("{project}/{}", cite.out().trim())
    };
    for is_mistake in [false, true] {
        let world = world();
        world.write("tapes/a.mov", b"one\n");
        ends(&world, "cd ../tapes && shasum -a 256 a.mov > SUMS", 0);
        let mut last = "tapes/SUMS".to_owned();
        for project in ["one", "two", "three"] {
            let first = last.clone();
            last = hand_on(&world, &last, project);
            if is_mistake && project != "one" {
                let (project, cite) = first.split_once('/').unwrap();
                let line = format!("cd ../{project} && evid add {cite} --wrong 'not here'");
                ends(&world, &line, 0);
            }
        }
        ends(&world, "cd ../three && evid check", 0);
        world.flip_bit("tapes/a.mov", 3);
        ends(&world, "cd ../three && evid check", 1);
    }
}

/// A mistake tells of a folder only if nothing else does: the list of an old copy of the files was
/// taken first, and then the right one, which has the same bytes.
#[test]
fn a_list_that_went_on_is_not_looked_at_where_it_was_taken_by_mistake() {
    let world = world();
    world.write("tapes/a.mov", b"one\n");
    world.write("old/a.mov", b"older\n");
    ends(&world, "cd ../tapes && shasum -a 256 a.mov > SUMS && cp SUMS ../old/", 0);
    let wrong = ends(&world, "evid add ../old/SUMS --in T-1 --from me", 0).out().trim().to_owned();
    ends(&world, &format!("evid add {wrong} --wrong 'of the old copy'"), 0);
    let right = ends(&world, "evid add ../tapes/SUMS --in T-1 --from me", 0);
    world.folder("next/.evid");
    let on = format!("cd ../next && evid add ../work/{} --in T-2 --from me", right.out().trim());
    ends(&world, &on, 0);
    ends(&world, "cd ../next && evid check", 0);
    world.flip_bit("tapes/a.mov", 3);
    ends(&world, "cd ../next && evid check", 1);
}

/// To look at many lists takes about as long in a store to which they were handed on: the notes
/// of the one before it are read once, and not for each list.
#[test]
fn many_lists_that_went_on_are_looked_at_as_fast_as_where_they_first_lay() {
    let world = world();
    for number in 0..600 {
        world.write(&format!("tapes/{number}.mov"), format!("{number}\n").as_bytes());
    }
    ends(&world, "cd ../tapes && shasum -a 256 *.mov | split -l 1 -a 3 - list-", 0);
    ends(&world, "evid add ../tapes/list-* --in lists --from me", 0);
    let checked = |line: &str| {
        let start = Instant::now();
        let said = ends(&world, line, 0);
        assert!(said.out().contains("600 files listed by hash"), "{said:?}");
        start.elapsed()
    };
    let first = checked("evid check");
    world.folder("next/.evid");
    world.folder("last/.evid");
    ends(&world, "cd ../next && evid add ../work/.evid/lists --in lists --from me", 0);
    ends(&world, "cd ../last && evid add ../next/.evid/lists --in lists --from me", 0);
    let last = checked("cd ../last && evid check");
    assert!(last < first * 6 + Duration::from_millis(200), "{first:?}, then {last:?}");
}

/// Whether a store of another computer is here is asked once, however many paths in a text name it:
/// a Mac takes milliseconds to say that nothing of that name is in `/home`.
#[test]
fn a_long_list_of_files_of_another_computer_is_read_at_once() {
    let world = world();
    let line = |number: u32| format!("/home/ana/trip/.evid/T-1/{number}.html\n");
    world.write("work/list.md", (0..3_000).map(line).collect::<String>().as_bytes());
    let said = ends(&world, "evid check list.md --json", 3);
    assert_eq!(said.json()["things"].as_array().unwrap().len(), 3_001);
}

/// Of a list that came through a pipe nobody knows in which folder it was made.
#[test]
fn what_a_list_from_a_pipe_names_is_not_said_to_be_gone() {
    let world = world();
    world.write("tapes/a.mov", b"one\n");
    let add = "evid add - --name SUMS --in T-1 --from me";
    ends(&world, &format!("(cd ../tapes && shasum -a 256 a.mov) | {add}"), 0);
    let said = ends(&world, "evid check", 3);
    assert!(said.err().contains("a.mov"), "{said:?}");
    world.write("work/a.mov", b"one\n");
    ends(&world, "evid check", 0);
    world.flip_bit("work/a.mov", 3);
    ends(&world, "evid check", 1);
    // Of one that evid itself had made the folder is known.
    world.write("work/b.mov", b"two\n");
    listed(&world, "T-2", "b.mov");
    world.take_away("work/b.mov");
    ends(&world, "evid check --in T-2", 1);
}

/// A text may name a folder of a place that lies on another disk, with no mark that it is one.
/// While that disk is away it is still no citation that was cut short.
#[test]
fn a_folder_on_a_disk_that_is_away_stays_a_place_in_a_text() {
    let world = world();
    moved_out(&world);
    world.folder("disk/.evid/films/reel-5f821ad4");
    let cite = stored(&world, "notes", "list.txt", "Bring a coat.\n");
    for (folder, away) in [("films/reel-5f821ad4", 0), ("notes/reel-5f821ad4", 3)] {
        let text = format!("{cite} \"Bring a coat.\", all of it in .evid/{folder}\n");
        world.write("work/report.md", text.as_bytes());
        ends(&world, "evid check report.md", away);
        world.take_away("disk");
        ends(&world, "evid check report.md", away);
        world.bring_back("disk");
    }
}
