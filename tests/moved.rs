#![cfg(test)]
//! What a person does to a store with plain tools: folders renamed or removed, a file handed out
//! and brought back. The store has to say what is the case afterwards, and to go on working.

mod common;

use common::{End, Said, World, run};
use serde_json::Value;
use std::fs;

/// A line for the shell in `work`, in which `evid` is the program that is tested.
fn sh(world: &World, line: &str) -> Said {
    run(world.sh("work", line))
}

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world.folder("work/out");
    world
}

/// Stores a file with these words, and gives its citation.
fn keep(world: &World, place: &str, name: &str, words: &str) -> String {
    world.write(&format!("work/{name}"), words.as_bytes());
    let said = sh(world, &format!("evid add {name} --in {place}"));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

/// The same of a file that somebody sent.
fn from_chase(world: &World, place: &str, name: &str, words: &str) {
    world.write(&format!("work/{name}"), words.as_bytes());
    done(world, &format!("evid add {name} --in {place} --from chase"));
}

/// Runs a line that has to do what it says.
fn done(world: &World, line: &str) {
    let said = sh(world, line);
    assert_eq!(said.end, End::Exit(0), "{line}: {said:?}");
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap_or_else(|| panic!("{said:?}")).clone()
}

#[test]
fn a_place_that_was_removed_is_known_and_can_be_called_a_mistake() {
    let world = world();
    keep(&world, "T-1", "a.txt", "stays\n");
    keep(&world, "T-7", "b.txt", "one\n");
    keep(&world, "T-7/deep", "c.txt", "two\n");
    world.take_away("work/.evid/T-7");

    let gone = sh(&world, "evid check --in T-7");
    assert_eq!(gone.end, End::Exit(1), "{gone:?}");
    assert_eq!(gone.out().matches("lost").count(), 2, "{gone:?}");
    assert_eq!(sh(&world, "evid add T-7 --wrong 'removed on purpose'").end, End::Exit(0));

    let whole = sh(&world, "evid check");
    assert_eq!(whole.end, End::Exit(0), "{whole:?}");
    assert_eq!(sh(&world, "evid add a.txt --in T-7").end, End::Exit(0));
}

#[test]
fn a_renamed_place_is_counted_once_and_can_be_called_a_mistake() {
    let world = world();
    for (name, words) in [("a.txt", "one\n"), ("b.txt", "two\n")] {
        keep(&world, "T-4", name, words);
    }
    assert_eq!(sh(&world, "mv .evid/T-4 .evid/T-9").end, End::Exit(0));

    let places = things(&sh(&world, "evid ls --json"));
    let places: Vec<(&Value, &Value)> =
        places.iter().map(|place| (&place["place"], &place["count"])).collect();
    assert_eq!(places, [(&Value::from("T-9"), &Value::from(2))]);

    let marked = sh(&world, "evid add T-9 --wrong 'a trial'");
    assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    let said = sh(&world, "evid ls T-9/a.txt --json");
    assert_eq!((said.end, &things(&said)[0]["bytes"]), (End::Exit(1), &"a mistake".into()));
    assert!(sh(&world, "evid ls T-9").out().contains("0 things under 0 names, 2 wrong"));
}

#[test]
fn a_file_renamed_within_its_folder_is_one_version_and_not_two() {
    let world = world();
    let old = keep(&world, "T-1", "plan.md", "plan one\n");
    keep(&world, "T-1", "plan.md", "plan two\n");
    let new = old.replace("plan.", "first-plan.");
    assert_eq!(sh(&world, &format!("mv {old} {new}")).end, End::Exit(0));

    for cite in [&old, &new] {
        let said = sh(&world, &format!("evid cat {cite}"));
        assert_eq!((said.end, said.out()), (End::Exit(0), "plan one\n"), "{said:?}");
        assert!(said.err().contains("the newest version is .evid/T-1/plan."), "{said:?}");
    }
    let said = sh(&world, "evid cat T-1/plan.md --json");
    let newest = &things(&said)[0];
    assert_eq!((&newest["version"], &newest["versions"]), (&2.into(), &2.into()), "{said:?}");
}

#[test]
fn what_somebody_moved_is_one_thing_whatever_is_asked() {
    let world = world();
    let old = keep(&world, "T-1", "fee.txt", "45 a year\n");
    let new = old.replace("/T-1/", "/old/");
    let moved = sh(&world, &format!("mkdir .evid/old && mv {old} {new}"));
    assert_eq!(moved.end, End::Exit(0), "{moved:?}");

    let said = sh(&world, "evid ls --json");
    let places: Vec<Value> = things(&said).iter().map(|place| place["place"].clone()).collect();
    assert_eq!(places, ["old"], "{said:?}");
    assert!(sh(&world, "evid check").out().contains(": 1 original, there and unchanged, 10 bytes"));
    // The new path is given; the old one only to whoever asks in the old place.
    for (more, cite) in [("", &new), ("--in old", &new), ("--in T-1", &old)] {
        let said = sh(&world, &format!("evid search year --json {more}"));
        let cites: Vec<String> =
            things(&said).iter().map(|hit| hit["cite"].as_str().unwrap().to_owned()).collect();
        assert_eq!(cites, [format!("{cite}#1")], "{said:?}");
    }
    for what in ["fee.txt", "T-1/fee.txt", "old/fee.txt", old.as_str(), new.as_str()] {
        let said = sh(&world, &format!("evid cat {what}"));
        assert_eq!((said.end, said.out()), (End::Exit(0), "45 a year\n"), "{said:?}");
    }
}

/// It lost its digits too: then only its bytes tell which one it is.
#[test]
fn a_file_that_got_a_name_of_its_own_is_named_by_every_answer_and_is_no_strangers() {
    let world = world();
    let old = keep(&world, "T-1", "fee.txt", "45 a year\n");
    let renamed = ".evid/T-1/old/mine.txt";
    let moved = sh(&world, &format!("mkdir .evid/T-1/old && mv {old} {renamed}"));
    assert_eq!(moved.end, End::Exit(0), "{moved:?}");
    for line in ["ls T-1", "ls fee.txt", "cat fee.txt", "search year", "check"] {
        let said = sh(&world, &format!("evid {line}"));
        assert_eq!(said.end, End::Exit(0), "{line} {said:?}");
        assert!(format!("{}{}", said.out(), said.err()).contains(renamed), "{line} {said:?}");
        let json = sh(&world, &format!("evid {line} --json")).out().to_owned();
        assert!(line == "check" || json.contains(renamed), "{line} {json}");
    }
    for line in ["evid check", "evid check --json"] {
        let said = sh(&world, line);
        assert!(!format!("{}{}", said.out(), said.err()).contains("not evid's"), "{said:?}");
    }
}

#[test]
fn a_file_that_was_handed_out_whole_has_the_date_of_the_original() {
    let world = world();
    world.write("work/plan.md", b"plan one\n");
    world.set_modified("work/plan.md", common::moment("2026-03-04T05:06:07Z"));
    let old = sh(&world, "evid add plan.md --in T-1").out().trim().to_owned();
    let date = |line: &str| {
        let said = sh(&world, &format!("rm -f out/f; {line}; date -r out/f +%Y"));
        said.out().trim().to_owned()
    };
    assert_eq!(date(&format!("evid cat {old} > out/f")), "2026");
    // Only a file that is the same as the original gets its date.
    let this_year = sh(&world, "date +%Y").out().trim().to_owned();
    assert_eq!(date(&format!("evid cat '{old}#1' > out/f")), this_year);
    assert_eq!(date(&format!("echo a > out/f; evid cat {old} >> out/f")), this_year);
    assert_eq!(date(&format!("(evid cat {old}; echo a) > out/f")), this_year);
}

#[test]
fn bytes_that_become_the_newest_again_are_said_to_be_with_the_line_that_undoes_it() {
    let world = world();
    keep(&world, "T-1", "plan.md", "plan one\n");
    keep(&world, "T-1", "plan.md", "plan two\n");

    world.write("work/plan.md", b"plan one\n");
    let again = sh(&world, "evid add plan.md --in T-1");
    let undo = again.err().lines().find_map(|line| line.split_once("old copy: ")).unwrap().1;
    assert_eq!(sh(&world, "evid cat T-1/plan.md").out(), "plan one\n");

    assert_eq!(sh(&world, undo).end, End::Exit(0), "{undo}");
    assert_eq!(sh(&world, "evid cat T-1/plan.md").out(), "plan two\n");
}

#[test]
fn a_mark_reaches_a_thing_that_came_from_a_clock_ahead_of_this_one() {
    let world = world();
    let cite = keep(&world, "T-1", "a.txt", "one\n");
    // The line as another computer would have written it whose clock is a year ahead.
    let notes = sh(&world, "cat .evid/T-1/notes.*.jsonl").out().trim().to_owned();
    let line: Value = serde_json::from_str(&notes).unwrap();
    let at = line["at"].as_str().unwrap();
    let year = at.split('-').next().unwrap();
    let ahead = format!("\"at\":\"{}", year.parse::<u32>().unwrap() + 1);
    let later = notes.replacen(&format!("\"at\":\"{year}"), &ahead, 1);
    // The id is made of all that stands behind it.
    let rest = later.split_once(',').unwrap().1;
    let id: String = sha256(&world, rest).chars().take(16).collect();
    let later = format!("{{\"id\":\"{id}\",{rest}\n");
    for file in ["T-1", ".notes"] {
        let own = sh(&world, &format!("ls .evid/{file}/notes.*.jsonl")).out().trim().to_owned();
        world.write(&format!("work/{own}"), later.as_bytes());
    }

    assert_eq!(sh(&world, &format!("evid add {cite} --wrong trial")).end, End::Exit(0));

    let said = sh(&world, &format!("evid cat {cite} --json"));
    assert_eq!(things(&said)[0]["wrong"], "trial", "{said:?}");
}

fn sha256(world: &World, text: &str) -> String {
    world.write("work/out/line", text.as_bytes());
    let said = sh(world, "shasum -a 256 out/line || sha256sum out/line");
    said.out().split(' ').next().unwrap().to_owned()
}

/// On a disk that has no room for all it knows of a file, macOS keeps the rest beside it, as
/// `._NAME`. It goes and comes with its file, and nobody can do anything about it.
#[test]
fn what_macos_keeps_beside_a_file_is_passed_over_in_silence() {
    let world = world();
    let cite = keep(&world, "T-1", "a.txt", "the rules\n");
    let (folder, name) = cite.rsplit_once('/').unwrap();
    world.write(&format!("work/{folder}/._{name}"), b"\0\x05\x16\x07");
    let said = sh(&world, "evid check");
    assert_eq!((said.end, said.err()), (End::Exit(0), ""), "{said:?}");
    assert!(!said.out().contains("._"), "{said:?}");
    world.write(&format!("work/{folder}/._alone"), b"\0\x05\x16\x07");
    let said = sh(&world, "evid check");
    assert!(format!("{said:?}").contains("._alone"), "{said:?}");
}

/// Only a folder right in a store has notes of its own, and is whole wherever it lies.
#[test]
fn nothing_is_stored_through_a_link_further_down_and_the_way_around_is_said() {
    let world = world();
    world.folder("big disk/.evid/films");
    world.write("work/a.txt", b"a\n");
    let line = "mkdir .evid/T-1; ln -s '../../../big disk/.evid/films' .evid/T-1/films";
    assert_eq!(sh(&world, line).end, End::Exit(0));
    for place in ["T-1/films", "T-1/films/new"] {
        let said = sh(&world, &format!("evid add a.txt --in {place}"));
        assert_eq!((said.end, said.out()), (End::Exit(2), ""), "{said:?}");
        assert!(said.err().contains("films is a link"), "{said:?}");
        let way = said.err().rsplit("write --in ").next().unwrap().trim().to_owned();
        let stored = sh(&world, &format!("evid add a.txt --in {way}"));
        assert_eq!(stored.end, End::Exit(0), "{stored:?}");
        assert_eq!(sh(&world, &format!("evid cat {}", stored.out().trim())).out(), "a\n");
    }
    assert!(!sh(&world, "ls -a 'big disk/.evid'").out().contains("notes"));
}

#[test]
fn an_unchanged_file_that_is_read_now_is_a_look_of_now() {
    let world = world();
    keep(&world, "T-1", "a.txt", "one\n");
    let now = sh(&world, "evid add a.txt --in T-1 --when now");
    assert!(now.err().contains("this is look ") && !now.err().contains("read there"), "{now:?}");
    let told = "sed -n 's/.*\"when\":\"\\([^\"]*\\).*/\\1/p' .evid/T-1/notes.*.jsonl";
    let told = sh(&world, told).out().trim().to_owned();
    let found = sh(&world, &format!("evid search one --when '{told}'"));
    assert_eq!(found.end, End::Exit(0), "{told}: {found:?}");
}

/// Somebody gives a place another name, and more comes to it there.
#[test]
fn a_name_in_a_renamed_place_leads_to_what_came_to_the_new_one() {
    let world = world();
    for fee in ["fee is 10", "fee is 20"] {
        keep(&world, "P", "a.txt", fee);
    }
    fs::rename(world.path("work/.evid/P"), world.path("work/.evid/P2")).unwrap();
    assert_eq!(sh(&world, "evid cat P/a.txt").out(), "fee is 20");
    keep(&world, "P2", "a.txt", "fee is 30");
    for what in ["P/a.txt", "P2/a.txt", "a.txt"] {
        let said = sh(&world, &format!("evid cat {what}"));
        assert_eq!((said.end, said.out()), (End::Exit(0), "fee is 30"), "{what}: {said:?}");
    }
    let found = sh(&world, "evid search fee --json").json();
    let found = found["things"].as_array().unwrap();
    assert_eq!((found.len(), &found[0]["text"]), (1, &"fee is 30".into()), "{found:?}");
}

/// Somebody puts an old version aside: it does not become a new one by that.
#[test]
fn an_old_version_that_was_put_aside_stays_an_old_one() {
    let world = world();
    let old = keep(&world, "P", "a.txt", "fee is 10");
    let new = keep(&world, "P", "a.txt", "fee is 20");
    world.folder("work/.evid/P/old");
    let name = old.rsplit('/').next().unwrap();
    let aside = format!("work/.evid/P/old/{name}");
    fs::rename(world.path(&format!("work/{old}")), world.path(&aside)).unwrap();
    let found = sh(&world, "evid search fee --json").json();
    let found = found["things"].as_array().unwrap();
    assert_eq!((found.len(), &found[0]["text"]), (1, &"fee is 20".into()), "{found:?}");
    let said = sh(&world, "evid cat P/old/a.txt");
    assert_eq!(said.out(), "fee is 10");
    assert!(said.err().contains(&format!("the newest version is {new}")), "{said:?}");
    assert_eq!(sh(&world, "evid cat P/a.txt").out(), "fee is 20");
}

#[test]
fn a_place_that_was_put_aside_keeps_its_notes_when_the_same_file_comes_again() {
    let world = world();
    keep(&world, "T", "r.csv", "old\n");
    world.write("work/r.csv", b"year-end\n");
    assert_eq!(sh(&world, "evid add r.csv --in T --from bank").end, End::Exit(0));
    let aside = "mv .evid/T .evid/T-2025; evid add r.csv --in T";
    assert_eq!(sh(&world, aside).end, End::Exit(0));

    let old = sh(&world, "evid cat T-2025/r.csv");
    assert_eq!(old.out(), "year-end\n", "{old:?}");
    assert!(old.err().contains("version 2 of 2"), "{old:?}");
    let bank = sh(&world, "evid search --from bank --in T-2025 --json");
    assert_eq!(things(&bank).len(), 1, "{bank:?}");
    let listed = sh(&world, "evid ls T-2025");
    assert!(!listed.out().contains("no note"), "{listed:?}");

    // A mistake that is called one there is none of the file that came to T since.
    assert_eq!(sh(&world, "evid add T-2025/r.csv --wrong x").end, End::Exit(0));
    assert_eq!(sh(&world, "evid cat T-2025/r.csv").out(), "old\n");
    assert_eq!(sh(&world, "evid cat T/r.csv").out(), "year-end\n");
}

#[test]
fn an_unchanged_file_that_comes_to_a_renamed_place_is_the_one_that_is_there() {
    let world = world();
    keep(&world, "T", "r.csv", "balance 1\n");
    world.write("work/r.csv", b"balance 2\n");
    let two = sh(&world, "evid add r.csv --in T --from bank").out().trim().to_owned();
    let again = "mv .evid/T .evid/U; evid add r.csv --in U --when now";
    assert_eq!(sh(&world, again).end, End::Exit(0));

    let found = sh(&world, "evid search balance --json");
    assert_eq!(things(&found).len(), 1, "{found:?}");
    let bank = sh(&world, "evid search --from bank --in U --json");
    assert_eq!(things(&bank).len(), 1, "{bank:?}");

    keep(&world, "U", "r.csv", "balance 3\n");
    for name in ["T/r.csv", "U/r.csv", "r.csv"] {
        assert_eq!(sh(&world, &format!("evid cat {name}")).out(), "balance 3\n", "{name}");
    }
    let old = sh(&world, &format!("evid check --text \"{two}\" --json"));
    assert!(old.out().contains("newer"), "{old:?}");
}

#[test]
fn the_name_in_a_renamed_place_leads_on_though_an_old_version_is_lost() {
    let world = world();
    let one = keep(&world, "T", "r.csv", "fee 1\n");
    keep(&world, "T", "r.csv", "fee 2\n");
    world.take_away(&format!("work/{one}"));
    assert_eq!(sh(&world, "mv .evid/T .evid/U").end, End::Exit(0));
    keep(&world, "U", "r.csv", "fee 3\n");
    assert_eq!(sh(&world, "evid cat T/r.csv").out(), "fee 3\n");
}

#[test]
fn a_copy_of_a_place_knows_what_the_place_knew() {
    let world = world();
    keep(&world, "T/deep", "r.csv", "fee 1\n");
    keep(&world, "T/deep", "r.csv", "fee 2\n");
    assert_eq!(sh(&world, "cp -R .evid/T .evid/U; mkdir .evid/V").end, End::Exit(0));
    assert_eq!(sh(&world, "evid cat U/deep/r.csv").out(), "fee 2\n");
    // The folder may also lie in another one now.
    assert_eq!(sh(&world, "mv .evid/U .evid/V/U").end, End::Exit(0));
    assert_eq!(sh(&world, "evid cat V/U/deep/r.csv").out(), "fee 2\n");
    assert_eq!(sh(&world, "evid check").end, End::Exit(0));
}

#[test]
fn a_renamed_folder_tells_its_own_story_while_its_old_name_goes_on() {
    let world = world();
    let alpha = keep(&world, "bank", "st.txt", "balance alpha\n");
    done(&world, "mv .evid/bank .evid/bank-2030");
    let beta = keep(&world, "bank", "st.txt", "balance beta\n");
    let found = sh(&world, "evid search alpha");
    assert!(found.out().starts_with("yes"), "{found:?}");
    let read = sh(&world, "evid cat bank-2030/st.txt");
    assert_eq!(read.out(), "balance alpha\n");
    assert!(!read.err().contains("newest"), "{read:?}");
    assert_eq!(sh(&world, "evid cat bank/st.txt").out(), "balance beta\n");
    // Its old citation holds, and names what is newer under the old name.
    let old = sh(&world, &format!("evid cat {alpha}"));
    assert_eq!(old.out(), "balance alpha\n");
    assert!(old.err().contains(&beta), "{old:?}");
}

#[test]
fn a_mistake_is_one_only_in_the_folder_of_which_it_was_said() {
    let world = world();
    let kept = keep(&world, "tax", "s.csv", "fee alpha\n");
    let copied = "cp -Rp .evid/tax .evid/tax-draft && cp -Rp .evid/tax .evid/tax-try";
    done(&world, copied);
    done(&world, "evid add tax-draft --wrong a-draft");
    done(&world, "evid add tax-try/s.csv --wrong a-try");
    for gone in ["tax-draft", "tax-try"] {
        let read = sh(&world, &format!("evid cat {gone}/s.csv"));
        assert!(read.err().contains("by mistake"), "{read:?}");
    }
    // Also when the draft is thrown away, with its notes, and more is stored since.
    done(&world, "rm -r .evid/tax-draft");
    keep(&world, "more", "o.txt", "other\n");
    assert_eq!(sh(&world, "evid cat tax/s.csv").out(), "fee alpha\n");
    assert_eq!(sh(&world, &format!("evid check {kept}")).end, End::Exit(0));
    assert!(sh(&world, "evid search alpha --in tax").out().starts_with("yes"));

    keep(&world, "bank", "s.csv", "real 2031\n");
    done(&world, "mv .evid/bank .evid/bank-2031");
    keep(&world, "bank", "j.csv", "junk\n");
    keep(&world, "bank", "s.csv", "real 2031\n");
    done(&world, "evid add bank --wrong a-test");
    assert_eq!(sh(&world, "evid cat bank-2031/s.csv").out(), "real 2031\n");
    assert!(sh(&world, "evid search real").out().starts_with("yes"));
    assert!(sh(&world, "evid cat bank/j.csv").err().contains("by mistake"));
    assert!(sh(&world, "evid cat bank/s.csv").err().contains("by mistake"));
    // What was moved out of a place alone is not below it any more.
    keep(&world, "box", "one.txt", "one\n");
    keep(&world, "box", "two.txt", "two\n");
    done(&world, "mkdir .evid/out && mv .evid/box/one.* .evid/out/");
    done(&world, "evid add box --wrong all-of-it");
    assert_eq!(sh(&world, "evid cat out/one.txt").out(), "one\n");
    assert!(sh(&world, "evid cat box/two.txt").err().contains("by mistake"));
    done(&world, "evid add out/one.txt --wrong this-too");
    assert!(sh(&world, "evid cat out/one.txt").err().contains("by mistake"));
    assert!(sh(&world, "evid cat box/one.txt").err().contains("by mistake"));
}

#[test]
fn a_folder_within_a_place_that_was_renamed_keeps_what_is_known_of_its_files() {
    let world = world();
    from_chase(&world, "bank/2031", "s.csv", "bal alpha\n");
    done(&world, "mv .evid/bank/2031 .evid/bank/y2031");
    from_chase(&world, "bank/2031", "s.csv", "bal alpha\n");
    let listed = sh(&world, "evid ls bank/y2031");
    assert!(listed.out().contains("from chase"), "{listed:?}");
    assert_eq!(sh(&world, "evid cat bank/y2031/s.csv").out(), "bal alpha\n");
    assert!(sh(&world, "evid search alpha --in bank/y2031 --from chase").out().starts_with("yes"));
    // A newer one under the old path does not hide it where somebody asks for its folder.
    from_chase(&world, "bank/2031", "s.csv", "bal beta\n");
    assert!(sh(&world, "evid search alpha --in bank/y2031").out().starts_with("yes"));
}

/// One of two copies was removed, and nobody may read the other: what cannot be read is named, and
/// not the path where nothing lies.
#[test]
fn of_two_copies_the_one_that_nobody_can_read_is_named() {
    let world = world();
    let one = keep(&world, "A", "a.txt", "one\n");
    let two = keep(&world, "B", "a.txt", "one\n");
    done(&world, &format!("rm -f {two}"));
    world.set_mode(&format!("work/{one}"), 0o000);
    for line in ["evid check --in B", &format!("evid check {two}"), &format!("evid cat {two}")] {
        let said = sh(&world, line);
        let all = [said.out(), said.err()].concat();
        assert_eq!(said.end, End::Exit(3), "{line}: {said:?}");
        assert!(all.contains(&one) && all.contains("denied"), "{line}: {said:?}");
    }
    world.set_mode(&format!("work/{one}"), 0o400);
    done(&world, "evid check --in B");
}
