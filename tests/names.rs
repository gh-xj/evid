//! Questions about names and places: what a thing is filed under, and what finds it again.
#![cfg(test)]

mod common;

use common::{End, Said, World, run, run_with_stdin};
use serde_json::Value;
use std::fs;
use unicode_normalization::UnicodeNormalization;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

/// Stores these bytes as a file of this name in this place and gives the citation.
fn keep(world: &World, place: &str, name: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/in/{name}"), bytes);
    let said = evid(world, &["add", &format!("in/{name}"), "--in", place]);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

/// Stores what a command prints, whether it fails or not, and gives the citation.
fn ran(world: &World, place: &str, command: &[&str]) -> String {
    let mut words = vec!["add", "--in", place, "--"];
    words.extend(command);
    let said = evid(world, &words);
    assert!(!said.out().is_empty(), "{said:?}");
    said.out().trim().to_owned()
}

/// Both streams, for what may be said on either.
fn all(said: &Said) -> String {
    format!("{}{}", said.out(), said.err())
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

/// The lines of a listing of a place that are entries or belong to one, without the sentence
/// that heads it.
fn entries(said: &Said) -> String {
    said.out().lines().skip(1).collect::<Vec<_>>().join("\n")
}

// Every listing of a stored output of a command or search shows the full command
#[test]
fn e139_commands_that_differ_only_in_where_an_argument_ends_are_listed_apart() {
    let world = world();
    world.write("work/f", b"a refund due\n");
    ran(&world, "T-1", &["grep", "-e", "refund due", "f"]);
    ran(&world, "T-2", &["grep", "-e", "refund", "due", "f"]);

    let one = entries(&evid(&world, &["ls", "T-1"]));
    let two = entries(&evid(&world, &["ls", "T-2"]));

    let kept_whole =
        |listing: &str| listing.contains("'refund due'") || listing.contains("\"refund due\"");
    assert!(one.contains("refund") && two.contains("refund"), "{one}\n{two}");
    assert_eq!((kept_whole(&one), kept_whole(&two)), (true, false), "{one}\n{two}");
}

// so that two different queries can be told apart without opening either.
#[test]
fn e139_two_searches_that_found_nothing_are_both_in_the_listing_of_their_place() {
    let world = world();
    world.write("work/f", b"nothing of that\n");
    ran(&world, "T-1", &["grep", "refund", "f"]);
    ran(&world, "T-1", &["grep", "invoice", "f"]);

    let listed = entries(&evid(&world, &["ls", "T-1"]));

    assert!(listed.contains("grep invoice f"), "{listed}");
    assert!(listed.contains("grep refund f"), "{listed}");
}

// Every listing of a stored output of a command or search shows the full command or the searched
// words it came from
#[test]
fn e139_a_stored_search_is_listed_with_the_words_that_were_searched() {
    let world = world();
    keep(&world, "T-1", "mail.txt", b"a zebrafinch wrote\n");
    let found = evid(&world, &["search", "zebrafinch"]);
    let stored =
        run_with_stdin(world.evid("work", ["add", "-", "--in", "T-2"]), found.out().as_bytes());
    assert_eq!(stored.end, End::Exit(0), "{stored:?}");

    let listed = entries(&evid(&world, &["ls", "T-2"]));

    assert!(listed.contains("zebrafinch"), "{listed}");
}

// the thing is recorded under none of them as if that place had been named, from whatever folder
// the request is made, and the answer lists every candidate in a form that can be used as given.
#[test]
fn e140_a_number_that_fits_two_places_goes_under_neither_from_inside_either() {
    for folder in ["work", "work/.evid/garden/108", "work/.evid/work"] {
        let world = world();
        keep(&world, "work/108", "a.txt", b"a\n");
        keep(&world, "garden/108", "b.txt", b"b\n");
        world.write("work/bill.txt", b"bill\n");
        let bill = world.path("work/bill.txt");
        let before = world.listing("work/.evid/work/108") + &world.listing("work/.evid/garden/108");

        let said = run(world.evid(folder, ["add", bill.to_str().unwrap(), "--in", "108"]));

        let after = world.listing("work/.evid/work/108") + &world.listing("work/.evid/garden/108");
        assert_eq!((said.end, after), (End::Exit(0), before), "{folder}: {said:?}");
        for candidate in ["work/108", "garden/108"] {
            assert!(said.err().contains(candidate), "{folder}: {said:?}");
            let used = evid(&world, &["add", "bill.txt", "--in", candidate]);
            assert!(used.out().starts_with(&format!(".evid/{candidate}/")), "{used:?}");
        }
    }
}

// Whenever storing brings a place into being that did not exist before, the answer says that the
// place is new
#[test]
fn e142_only_the_storing_that_makes_a_place_says_so_and_names_where_it_wrote() {
    let world = world();
    keep(&world, "T-130", "a.txt", b"a\n");
    world.write("work/note.txt", b"note\n");

    let first = evid(&world, &["add", "note.txt", "--in", "T-13O"]);
    let again = evid(&world, &["add", "note.txt", "--in", "T-13O"]);

    assert!(first.out().starts_with(".evid/T-13O/note."), "{first:?}");
    assert!(world.path(&format!("work/{}", first.out().trim())).is_file());
    // A remark about the place itself names it, and is no citation of the thing.
    let new = |said: &Said| {
        said.err().lines().any(|line| line.contains("T-13O") && !line.contains(".evid/"))
    };
    assert_eq!((new(&first), new(&again)), (true, false), "{first:?}\n{again:?}");
}

// no thing is recorded under a place taken from the caller's surroundings without the answer
// naming that place as taken from there; storing one thing in a place other than the usual one
// does not change where any later thing is stored
#[test]
fn e142_neither_the_folder_one_stands_in_nor_the_last_place_decides_where_a_thing_goes() {
    let world = world();
    keep(&world, "T-130", "a.txt", b"a\n");
    keep(&world, "T-13O", "b.txt", b"b\n");
    world.write("work/later.txt", b"later\n");
    let later = world.path("work/later.txt");

    let said = run(world.evid("work/.evid/T-130", ["add", later.to_str().unwrap()]));

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.out().starts_with(".evid/inbox/later."), "{said:?}");
    assert!(!world.listing("work/.evid/T-130").contains("later"));
    assert!(!world.listing("work/.evid/T-13O").contains("later"));
}

// One written form of a place is accepted unchanged for storing, for looking up and inside a
// citation
#[test]
fn e143_the_written_form_of_a_place_stores_looks_up_and_cites() {
    let world = world();
    let cite = keep(&world, "shop/T-22", "a.txt", b"a\n");

    assert!(cite.starts_with(".evid/shop/T-22/"), "{cite}");
    for words in [["ls", "shop/T-22"].as_slice(), &["check", "--in", "shop/T-22"]] {
        let said = evid(&world, words);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let found = evid(&world, &["search", "--in", "shop/T-22"]);
    assert!(found.out().contains(&cite), "{found:?}");
    assert_eq!(evid(&world, &["cat", &cite]).stdout, b"a\n");
}

// a place given in the trackers' usual form or as a pasted citation either resolves to that same
// place or is reported as not understood without any new place coming into being.
#[test]
fn e143_the_trackers_form_is_refused_and_makes_no_place() {
    let world = world();
    keep(&world, "T-22", "a.txt", b"a\n");
    world.write("work/b.txt", b"b\n");
    let before = world.listing("work/.evid");

    let stored = evid(&world, &["add", "b.txt", "--in", "shop:T-22"]);

    assert_eq!(stored.end, End::Exit(2), "{stored:?}");
    for words in [["ls", "shop:T-22"].as_slice(), &["check", "--in", "shop:T-22"]] {
        let said = evid(&world, words);
        assert!(matches!(said.end, End::Exit(1..=3)), "{said:?}");
        assert!(all(&said).contains("T-22 ("), "the place that is there is named: {said:?}");
    }
    assert_eq!(world.listing("work/.evid"), before);
}

// a place given in the trackers' usual form or as a pasted citation either resolves to that same
// place or is reported as not understood without any new place coming into being.
#[test]
fn e143_a_pasted_citation_as_the_place_makes_no_oddly_named_place() {
    let world = world();
    keep(&world, "T-22", "a.txt", b"a\n");
    world.write("work/b.txt", b"b\n");
    let pasted = ".evid/T-22/offer.0123456789abcdef.txt";

    let stored = evid(&world, &["add", "b.txt", "--in", pasted]);

    let places = world.listing("work/.evid");
    assert!(!places.contains("offer.0123456789abcdef.txt/"), "{stored:?}\n{places}");
}

// A lookup under a name that holds nothing answers differently from 'nothing is held anywhere'
// whenever another place shares the number or differs slightly in name, listing those places
#[test]
fn e144_a_number_that_holds_nothing_lists_the_places_that_share_it_with_their_counts() {
    let world = world();
    for n in 0..7 {
        keep(&world, "garden/T-40", &format!("{n}.txt"), format!("{n}\n").as_bytes());
    }
    let before = world.listing("");

    let asked = evid(&world, &["ls", "T-40"]);
    let elsewhere = evid(&world, &["ls", "T-41"]);
    let every = evid(&world, &["ls"]);

    assert_eq!(asked.end, End::Exit(1), "{asked:?}");
    let said = all(&asked);
    let count = said.split_once("garden/T-40").map(|(_, after)| after.contains('7'));
    assert_eq!(count, Some(true), "{asked:?}");
    assert!(!all(&elsewhere).contains("garden"), "{elsewhere:?}");
    assert!(every.out().contains("garden/T-40"), "{every:?}");
    assert!(!all(&asked).contains("mkdir") && !all(&asked).contains("evid add"), "{asked:?}");
    assert_eq!(world.listing(""), before);
}

// whenever another place shares the number or differs slightly in name, listing those places
#[test]
fn e144_the_store_at_home_that_holds_the_number_is_not_answered_with_bare_nothing() {
    let world = world();
    world.folder("home/.evid");
    world.write("work/a.txt", b"a\n");
    let home = world.path("home/.evid/T-40");
    let stored = evid(&world, &["add", "a.txt", "--in", home.to_str().unwrap()]);
    assert_eq!(stored.end, End::Exit(0), "{stored:?}");

    let asked = evid(&world, &["ls", "T-40"]);

    assert!(all(&asked).contains(".evid/T-40"), "{asked:?}");
}

// a lookup by a number that fits several places never returns one place's contents as the whole
// answer
#[test]
fn e144_a_number_that_is_also_a_place_of_its_own_still_names_the_others() {
    let world = world();
    keep(&world, "work/108", "a.txt", b"a\n");
    keep(&world, "garden/108", "b.txt", b"b\n");
    keep(&world, "108", "c.txt", b"c\n");

    let asked = evid(&world, &["ls", "108"]);

    assert!(all(&asked).contains("work/108"), "{asked:?}");
    assert!(all(&asked).contains("garden/108"), "{asked:?}");
}

// A stored thing can afterwards be made reachable under a corrected or a further place and name,
// with its bytes unchanged, with every earlier citation still leading to it, and with a lookup
// under either place finding it.
#[test]
fn e145_a_thing_gets_a_further_place_and_a_corrected_name_and_the_old_citation_holds() {
    let world = world();
    let old = keep(&world, "T-5", "deed.pdf", b"%PDF deed\n");

    let further = evid(&world, &["add", &old, "--in", "T-6", "--name", "deed-fixed.pdf"]);

    assert_eq!(further.end, End::Exit(0), "{further:?}");
    for what in [old.as_str(), further.out().trim(), "T-6/deed-fixed.pdf", "T-5/deed.pdf"] {
        assert_eq!(evid(&world, &["cat", what]).stdout, b"%PDF deed\n", "{what}");
    }
    for place in ["T-5", "T-6"] {
        let listed = evid(&world, &["ls", place]);
        assert!(listed.out().contains(&format!(".evid/{place}/deed")), "{listed:?}");
    }
}

// Storing a thing, or asking about a stored thing, whose recorded origin equals that of other
// stored things reports those other looks and whether their bytes are the same or different,
// whatever the file names are.
#[test]
fn e147_a_look_at_the_same_address_under_another_name_is_named_both_ways() {
    let world = world();
    let from = "https://example.org/terms";
    world.write("work/terms-old.html", b"march\n");
    world.write("work/page2.html", b"may\n");
    let march = evid(&world, &["add", "terms-old.html", "--in", "T-1", "--from", from]);
    let march = march.out().trim().to_owned();

    let may = evid(&world, &["add", "page2.html", "--in", "T-2", "--from", from]);
    let asked = evid(&world, &["ls", &march]);

    let cite = may.out().trim();
    assert!(may.err().contains(&march), "{may:?}");
    assert!(all(&asked).contains(cite), "{asked:?}");
}

// reports those other looks and whether their bytes are the same or different
#[test]
fn e147_of_three_looks_the_one_that_differs_is_not_hidden_behind_a_later_equal_one() {
    let world = world();
    let from = "https://example.org/terms";
    let mut cites = Vec::new();
    for (name, bytes) in [("a.html", "march\n"), ("b.html", "may\n"), ("c.html", "march\n")] {
        world.write(&format!("work/{name}"), bytes.as_bytes());
        let said = evid(&world, &["add", name, "--in", "T-1", "--from", from]);
        cites.push(said.out().trim().to_owned());
    }

    let asked = evid(&world, &["ls", &cites[0]]);

    assert!(all(&asked).contains(&cites[2]), "{asked:?}");
    assert!(all(&asked).contains(&cites[1]), "{asked:?}");
}

// A citation stays within an upper length that the design states and that fits a table cell
// beside its claim, and followed by hand in plain folders it still leads to exactly one file.
#[test]
fn e148_long_names_are_cut_and_the_short_form_of_22_characters_leads_to_one_file() {
    let world = world();
    let long = "长".repeat(80);
    let cite = keep(&world, "T-1", &format!("{long}.txt"), b"one\n");
    let other = keep(&world, "T-1", &format!("{long}x{long}.txt").replace('长', "a"), b"two\n");

    for (cite, bytes) in [(&cite, b"one\n"), (&other, b"two\n")] {
        let file = cite.rsplit('/').next().unwrap();
        assert!(file.chars().count() <= 60 + 1 + 16 + 4, "{file}");
        assert_eq!(fs::read(world.path(&format!("work/{cite}"))).unwrap(), bytes);
        let digits = file.rsplit('.').nth(1).unwrap();
        let short = format!(".evid/{digits}");
        assert_eq!(short.len(), 22);
        assert_eq!(evid(&world, &["cat", &short]).stdout, bytes);
        let found = run(world.sh("work", &format!("find .evid -name '*{digits}*'")));
        assert_eq!(found.out().lines().count(), 1, "{found:?}");
    }
}

// Two different things stored without a given name (from different addresses, or as outputs of
// different commands) are never presented as an earlier and a later version of one another
#[test]
fn e149_nameless_things_are_no_versions_of_one_another_but_a_named_file_has_them() {
    let world = world();
    for (id, bytes) in [("1", "one\n"), ("2", "two\n")] {
        let from = format!("https://example.org/a?id={id}");
        let words = ["add", "-", "--in", "T-1", "--from", from.as_str()];
        let said = run_with_stdin(world.evid("work", words), bytes.as_bytes());
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    ran(&world, "T-1", &["sh", "-c", "echo three; exit 1"]);
    ran(&world, "T-1", &["sh", "-c", "echo four; exit 1"]);
    keep(&world, "T-2", "page.html", b"one version\n");
    keep(&world, "T-2", "page.html", b"another version\n");
    let versioned = |place: &str| {
        let listed = things(&evid(&world, &["ls", place, "--json"]));
        let newer = listed.iter().filter(|t| !t["newer"].is_null()).count();
        (listed.len(), newer)
    };

    assert_eq!(versioned("T-1"), (4, 0));
    assert_eq!(versioned("T-2"), (2, 1));
}

// no file is recorded as the script of a run unless it was given as such.
#[test]
fn e149_a_file_that_a_command_reads_is_its_script_only_when_it_was_given() {
    let world = world();
    world.write("work/s.sh", b"echo hi\n");
    let script = |place: &str, words: &[&str]| {
        let said = evid(&world, words);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        let cite = said.out().lines().last().unwrap().to_owned();
        let told = things(&evid(&world, &["ls", &cite, "--json"]));
        assert!(told.iter().any(|t| t["kind"] == "came"), "{place}: {told:?}");
        told.iter().any(|t| !t["with"].is_null())
    };

    let named = script("T-1", &["add", "--in", "T-1", "--", "sh", "s.sh"]);
    let given = script("T-2", &["add", "s.sh", "--in", "T-2", "--", "sh", "s.sh"]);

    assert_eq!((named, given), (false, true));
}

// The origin recorded for a stored thing equals, character for character, the address given at
// storing, including everything after the question mark and any non-Latin part.
#[test]
fn e150_the_recorded_address_is_the_given_one_to_the_character() {
    let world = world();
    let addresses = [
        "https://example.org/search?q=开户&page=2",
        " https://example.org/a b?x=1&y=%E5%BC%80#frag ",
        "https://EXAMPLE.org/cafe\u{301}/?q=a+b&&",
    ];
    for (n, address) in addresses.iter().enumerate() {
        world.write("work/p.html", format!("{n}\n").as_bytes());
        let stored = evid(&world, &["add", "p.html", "--in", "T-1", "--from", address]);

        let told = things(&evid(&world, &["ls", stored.out().trim(), "--json"]));

        let line = told.iter().rfind(|t| t["kind"] == "came" && t["from"] == *address);
        assert!(line.is_some(), "{address:?}: {told:?}");
    }
}

// Storing or looking up under a name that differs from an existing name only in capitals,
// hyphens, blanks or a missing prefix returns an answer that names the existing one, and the
// contents of the two are neither merged nor silently chosen between.
#[test]
fn e151_a_lookup_under_another_spelling_names_the_place_that_is_there() {
    let world = world();
    keep(&world, "Tax-2031", "a.txt", b"a\n");

    for spelled in ["TAX-2031", "tax 2031", "tax_2031", "tax2031", "2031"] {
        for words in [["ls", spelled].as_slice(), &["check", "--in", spelled]] {
            let said = evid(&world, words);
            assert!(all(&said).contains("Tax-2031"), "{spelled}: {said:?}");
        }
    }
    let unlike = evid(&world, &["ls", "rent-2032"]);
    assert!(!all(&unlike).contains("Tax-2031"), "{unlike:?}");
}

// Storing or looking up under a name that differs from an existing name only in capitals,
// hyphens, blanks or a missing prefix returns an answer that names the existing one
#[test]
fn e151_storing_under_another_spelling_names_the_existing_one_and_merges_only_capitals() {
    for spelled in ["tax_2031", "tax2031", "2031", "TAX-2031"] {
        let world = world();
        keep(&world, "Tax-2031", "a.txt", b"a\n");
        world.write("work/b.txt", b"b\n");

        let said = evid(&world, &["add", "b.txt", "--in", spelled]);

        assert!(said.err().contains("Tax-2031"), "{spelled}: {said:?}");
        let merged = world.listing("work/.evid/Tax-2031").contains("b.0263829989b6fd95");
        assert_eq!(merged, spelled == "TAX-2031", "{spelled}: {said:?}");
    }
}

// For every name in a corpus of odd names the thing is stored, and each line the tool prints for
// it, when read back, leads to that thing and to no other.
#[test]
fn e152_every_odd_name_is_stored_and_its_printed_lines_and_its_name_lead_back() {
    let world = world();
    let names = [
        "report .txt",
        ":memo",
        "a*b?.txt",
        "[x].md",
        "说明.txt",
        " lead",
        "-dash.txt",
        "q\"u'ote.txt",
        ".hidden",
        "a#88.txt",
        "two\nlines.txt",
        "back\\slash.txt",
    ];
    for name in names {
        let bytes = format!("content of {name:?}\n");
        let cite = keep(&world, "T-9", name, bytes.as_bytes());

        for what in [cite.clone(), format!("T-9/{name}")] {
            let read = evid(&world, &["cat", &what]);
            assert_eq!(read.stdout, bytes.as_bytes(), "{what:?}: {read:?}");
        }
    }
    let listed = evid(&world, &["ls", "T-9"]);
    let lines: Vec<&str> =
        listed.out().lines().skip(1).filter_map(|line| line.split("  ").next()).collect();
    assert_eq!(lines.len(), names.len(), "{listed:?}");
    let mut read: Vec<Vec<u8>> =
        lines.iter().map(|cite| evid(&world, &["cat", cite]).stdout).collect();
    read.sort();
    read.dedup();
    assert_eq!(read.len(), names.len(), "{listed:?}");
}

// each line the tool prints for it, when read back, leads to that thing and to no other.
#[test]
fn e152_a_name_that_looks_like_an_originals_name_is_found_by_that_name() {
    for name in ["report.0123456789abcdef.txt", "deadbeefdeadbeef.md", "0123456789abcdef"] {
        let world = world();
        keep(&world, "T-9", name, b"the thing\n");
        let listed = evid(&world, &["ls", "T-9"]);
        assert_eq!(listed.end, End::Exit(0), "{listed:?}");

        let read = evid(&world, &["cat", &format!("T-9/{name}")]);

        assert_eq!(read.stdout, b"the thing\n", "{name}: {read:?}");
    }
}

// A place that is named in full and exists is accepted without a question even when another
// place shares its number
#[test]
fn e153_a_place_named_in_full_is_taken_for_storing_and_every_read() {
    let world = world();
    keep(&world, "work/108", "a.txt", b"a\n");
    keep(&world, "garden/108", "b.txt", b"b\n");

    let cite = keep(&world, "work/108", "c.txt", b"c\n");

    assert!(cite.starts_with(".evid/work/108/"), "{cite}");
    for words in [["ls", "work/108"].as_slice(), &["check", "--in", "work/108"]] {
        let said = evid(&world, words);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        assert!(!all(&said).contains("garden"), "{said:?}");
    }
    let found = evid(&world, &["search", "--in", "work/108"]);
    assert!(found.out().contains(&cite) && !found.out().contains(".evid/garden"), "{found:?}");
}

// Copying out, or holding in plain folders, two things whose names differ only in capitals or in
// the encoding of an accented letter yields two distinct files with the right bytes each
#[test]
fn e154_capital_and_accent_twins_with_their_own_bytes_copy_out_as_two_files() {
    let pairs = [("Anna.txt", "anna.txt"), ("caf\u{e9}.txt", "cafe\u{301}.txt")];
    for (one, two) in pairs {
        let world = world();
        let first = keep(&world, "T-1", one, b"first\n");
        world.folder("work/other");
        world.write(&format!("work/other/{two}"), b"second\n");
        let second = evid(&world, &["add", &format!("other/{two}"), "--in", "T-1"]);
        let second = second.out().trim().to_owned();

        let copy = run(world.sh("work", "mkdir out && cp .evid/T-1/*.txt out/"));

        assert_eq!(copy.end, End::Exit(0), "{copy:?}");
        assert_eq!(fs::read_dir(world.path("work/out")).unwrap().count(), 2, "{one}");
        assert_eq!(fs::read(world.path(&format!("work/{first}"))).unwrap(), b"first\n");
        assert_eq!(fs::read(world.path(&format!("work/{second}"))).unwrap(), b"second\n");
    }
}

// yields two distinct files with the right bytes each or a report naming the clash, never one
// file reported as two.
#[test]
fn e154_capital_twins_with_the_same_bytes_are_not_one_file_reported_as_two() {
    let world = world();
    keep(&world, "T-1", "Anna.txt", b"same\n");
    world.write("work/other/anna.txt", b"same\n");
    let second = evid(&world, &["add", "other/anna.txt", "--in", "T-1"]);
    assert_eq!(second.end, End::Exit(0), "{second:?}");

    let listed = things(&evid(&world, &["ls", "T-1", "--json"]));

    let files = fs::read_dir(world.path("work/.evid/T-1")).unwrap();
    let originals = files
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_string_lossy().ends_with(".txt")
        })
        .count();
    assert_eq!(listed.len(), originals, "{listed:?}");
}

/// A project with forty things, some of them output of commands, and a text that cites each.
fn project() -> World {
    let world = world();
    let mut doc = String::new();
    for n in 0..36 {
        let place = format!("T-{}", n % 3);
        let cite = keep(&world, &place, &format!("第{n}.txt"), format!("fact {n}\n").as_bytes());
        doc = format!("{doc}{cite} \"fact {n}\"\n");
    }
    for n in 36..40 {
        let cite = ran(&world, "T-run", &["echo", "fact", &n.to_string()]);
        doc = format!("{doc}{cite} \"fact {n}\"\n");
    }
    world.write("work/doc.md", doc.as_bytes());
    world
}

// A project folder with its stored things, copied to another path on a computer with another user
// name, passes the same check as before and every citation inside it still leads to its file
#[test]
fn e155_a_copied_project_passes_the_same_checks_under_another_user() {
    let old = project();
    let new = World::empty();
    let copy = format!("cp -Rp . '{}'", new.path("work/copied project").display());
    assert_eq!(run(old.sh("work", &copy)).end, End::Exit(0));
    let before = evid(&old, &["check", "doc.md", "--json"]);
    fs::rename(old.path("work"), old.path("moved-away")).unwrap();

    let check = |words: &[&str]| {
        let mut command = new.evid("work/copied project", words);
        command.env("USER", "ana").env("EVID_BY", "ana");
        run(command)
    };
    let after = check(&["check", "doc.md", "--json"]);
    let store = check(&["check"]);

    assert_eq!((before.end, after.end, store.end), (End::Exit(0), End::Exit(0), End::Exit(0)));
    let states = |said: &Said| -> Vec<(Value, Value)> {
        things(said).iter().map(|t| (t["bytes"].clone(), t["words"].clone())).collect()
    };
    assert_eq!(states(&after), states(&before));
    assert_eq!(states(&after).len(), 40);
}

// and every citation inside it still leads to its file, with no absolute path needing a change.
#[test]
fn e155_a_place_named_by_its_full_path_is_still_cited_from_the_project() {
    let world = world();
    world.write("work/a.txt", b"a\n");
    let full = world.path("work/.evid/T-1");

    let said = evid(&world, &["add", "a.txt", "--in", full.to_str().unwrap()]);

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert!(said.out().starts_with(".evid/T-1/"), "{said:?}");
}

// Asking by a name whose contents have been moved or superseded never returns an older version as
// the current one: the answer gives the newest version wherever it lies, or says that the thing
// has moved
#[test]
fn e141_the_old_name_after_a_move_says_where_to_and_never_passes_off_an_old_one() {
    let world = world();
    keep(&world, "old", "rates.csv", b"v1\n");
    let second = keep(&world, "old", "rates.csv", b"v2\n");
    world.folder("work/.evid/new");
    let to = second.replace(".evid/old/", ".evid/new/");
    fs::rename(world.path(&format!("work/{second}")), world.path(&format!("work/{to}"))).unwrap();
    keep(&world, "new", "rates.csv", b"v3\n");

    let said = evid(&world, &["cat", "old/rates.csv"]);

    assert_ne!(said.stdout, b"v1\n", "{said:?}");
    assert!(said.stdout == b"v3\n" || said.err().contains(".evid/new/"), "{said:?}");
}

// or says that this could not be determined.
#[test]
fn e141_when_the_newest_version_is_gone_the_older_one_is_not_handed_out_for_it() {
    let world = world();
    keep(&world, "T-1", "rates.csv", b"v1\n");
    let newest = keep(&world, "T-1", "rates.csv", b"v2\n");
    world.take_away(&format!("work/{newest}"));

    let said = evid(&world, &["cat", "T-1/rates.csv"]);

    assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{said:?}");
}

/// Two names that are written alike on the disk have one original, if their bytes are the same.
fn alike() -> World {
    let world = world();
    for (words, name) in
        [("v1", "a_b.txt"), ("v3", "a_b.txt"), ("v1", "a b.txt"), ("v2", "a b.txt")]
    {
        let line = format!("echo {words} | evid add - --in p --name '{name}'");
        assert_eq!(run(world.sh("work", &line)).end, End::Exit(0));
    }
    world
}

#[test]
fn of_two_names_that_are_written_alike_each_has_its_own_versions() {
    let world = alike();
    let cat = |name: &str| all(&evid(&world, &["cat", &format!("p/{name}")]));
    assert!(cat("a_b.txt").starts_with("v3\n"), "{}", cat("a_b.txt"));
    assert!(cat("a b.txt").starts_with("v2\n"), "{}", cat("a b.txt"));

    // The command that makes an old one the newest again makes it that of the name it came by.
    let line = "echo v1 | evid add - --in p --name 'a b.txt' --when 2020-01-01 2>&1";
    let said = run(world.sh("work", &format!("{line} | sed -n 's/.*if this one is: //p'")));
    let said = said.out().trim().to_owned();
    assert!(said.contains("--name 'a b.txt'"), "{said}");
    assert_eq!(run(world.sh("work", &said)).end, End::Exit(0), "{said}");
    assert!(cat("a_b.txt").starts_with("v3\n"), "{}", cat("a_b.txt"));
    assert!(cat("a b.txt").starts_with("v1\n"), "{}", cat("a b.txt"));
}

#[test]
fn what_is_the_newest_of_one_of_its_names_is_found_and_called_the_newest() {
    let world = world();
    for (words, name) in [("v1", "a_b.txt"), ("v1", "a b.txt"), ("v2", "a b.txt")] {
        let line = format!("echo {words} | evid add - --in p --name '{name}'");
        assert_eq!(run(world.sh("work", &line)).end, End::Exit(0));
    }
    assert_eq!(evid(&world, &["search", "v1", "--in", "p"]).end, End::Exit(0));
    let said = all(&evid(&world, &["cat", "p/a_b.txt"]));
    assert!(said.contains("version 1 of 1") && !said.contains("the newest version is"), "{said}");
    let said = all(&evid(&world, &["cat", "p/a b.txt"]));
    assert!(said.starts_with("v2\n") && said.contains("version 2 of 2"), "{said}");
}

#[test]
fn a_name_that_only_a_failed_command_had_has_no_version_to_hand_out() {
    let world = world();
    let line = "evid add --in p --name a.txt -- sh -c 'echo 502 Bad Gateway; exit 1'";
    assert_eq!(run(world.sh("work", line)).end, End::Exit(3));
    let said = evid(&world, &["cat", "p/a.txt"]);
    assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{said:?}");
    assert!(said.err().contains("no version of \"p/a.txt\""), "{said:?}");
    let cite = entries(&evid(&world, &["ls", "p/a.txt"]));
    let cite = cite.split_whitespace().find(|word| word.contains("EXIT1")).unwrap().to_owned();
    assert_eq!(evid(&world, &["cat", &cite]).out(), "502 Bad Gateway\n");
    // A name of sixteen digits is one too, as of a moment or of a picture.
    for name in ["2031050312000000.json", "3f9c2ab1deadbeef"] {
        let fetch = |words: &str| {
            let line = format!("evid add --in q --name {name} -- sh -c 'echo {words}'");
            run(world.sh("work", &line)).out().trim().to_owned()
        };
        fetch("502 Bad Gateway; exit 1");
        let said = evid(&world, &["cat", name]);
        assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{said:?}");
        let good = fetch("40 USD");
        fetch("503 Bad Gateway; exit 1");
        assert_eq!(evid(&world, &["cat", name]).out(), "40 USD\n");
        assert_eq!(evid(&world, &["add", &good, "--wrong", "no"]).end, End::Exit(0));
        let said = evid(&world, &["cat", name]);
        assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{said:?}");
    }
}

/// A path that says its store is looked for in the others by its file alone: to read all that
/// a large one holds, for a place that is not there, took a second each time.
#[test]
fn a_path_into_one_store_that_leads_nowhere_names_another_that_has_the_file() {
    let world = world();
    world.write("work/given.txt", b"of the home\n");
    let home = run(world.evid("work", ["add", "given.txt", "--in", "~/.evid/bank"]));
    assert_eq!(home.end, End::Exit(0), "{home:?}");
    let cite = home.out().split_whitespace().next().unwrap().to_owned();
    let file = cite.strip_prefix("~/.evid/").unwrap();
    let ask = |what: &str| evid(&world, &["ls", what]);
    let there = ask(&format!(".evid/{file}"));
    assert_eq!(there.end, End::Exit(1), "{there:?}");
    assert!(all(&there).contains(&format!("; but {cite}")), "{there:?}");
    assert!(all(&ask(".evid/bank")).contains("; but ~/.evid/bank"));
    assert!(all(&ask("bank/given.txt")).contains("; but ~/.evid/bank/given.txt"));
    let nowhere = ask(".evid/bank/other.txt");
    assert_eq!(nowhere.end, End::Exit(1), "{nowhere:?}");
    assert!(!all(&nowhere).contains("but"), "{nowhere:?}");
}

#[test]
fn a_name_that_was_a_mistake_does_not_lead_to_one_that_differs_in_capitals() {
    let world = world();
    for (words, name) in [("upper", "README.txt"), ("lower", "readme.txt")] {
        let line = format!("echo {words} | evid add - --in p --name {name}");
        assert_eq!(run(world.sh("work", &line)).end, End::Exit(0));
    }
    for exit in [0, 1] {
        let marked = evid(&world, &["add", "p/readme.txt", "--wrong", "a trial"]);
        assert_eq!(marked.end, End::Exit(exit), "{marked:?}");
        let said = evid(&world, &["cat", "p/readme.txt"]);
        assert_eq!(said.end, End::Exit(1), "{said:?}");
        assert!(said.err().contains("but by mistake") && said.err().contains("p/README.txt"));
    }
    assert_eq!(evid(&world, &["cat", "p/README.txt"]).out(), "upper\n");
}

#[test]
fn a_thing_without_a_name_is_meant_by_its_path_wherever_else_its_bytes_lie() {
    let world = world();
    let line = "echo none | evid add - --in p; echo none | evid add - --in p/s";
    let cites = run(world.sh("work", line)).out().to_owned();
    let cite = cites.lines().next().unwrap();
    assert_eq!(evid(&world, &["search", "none", "--in", cite]).end, End::Exit(0));
    let digits = evid(&world, &["add", cite.rsplit('/').next().unwrap(), "--wrong", "one?"]);
    assert_eq!(digits.end, End::Exit(2), "{digits:?}");
    let marked = evid(&world, &["add", cite, "--wrong", "this one"]);
    assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    assert_eq!(evid(&world, &["search", "none", "--in", "p/s"]).end, End::Exit(0));
}

/// `a b.txt` and `a_b.txt` are written alike on the disk: with the same bytes they are one file.
#[test]
fn a_mistake_under_one_of_two_names_leaves_the_other_as_it_is() {
    let world = world();
    let give = |name: &str, text: &str| {
        world.write("work/given.txt", text.as_bytes());
        let said = run(world.evid("work", ["add", "given.txt", "--in", "P", "--name", name]));
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    };
    give("a_b.txt", "old");
    give("a_b.txt", "new");
    give("a b.txt", "new");
    let of = |args: &[&str]| run(world.evid("work", args));
    assert_eq!(of(&["add", "P/a b.txt", "--wrong", "meant another"]).end, End::Exit(0));
    assert_eq!(of(&["cat", "P/a_b.txt"]).out(), "new");
    let gone = of(&["cat", "P/a b.txt"]);
    assert_eq!(gone.end, End::Exit(1), "{gone:?}");
    assert!(gone.err().contains("but by mistake"), "{gone:?}");
    let again = of(&["add", "P/a b.txt", "--wrong", "again"]);
    assert_eq!(again.end, End::Exit(1), "{again:?}");
}

/// macOS `tar` writes `é` as two signs, and a disk of macOS knows the file by both names.
#[test]
fn a_name_that_a_copy_wrote_in_two_signs_is_the_same_name() {
    let world = world();
    world.write("work/がく é.txt", b"words\n");
    let said = run(world.evid("work", ["add", "がく é.txt", "--in", "T"]));
    let cite = said.out().trim().to_owned();
    let (lies, name) = (world.path(&format!("work/{cite}")), cite.rsplit('/').next().unwrap());
    let two = lies.with_file_name(name.nfd().collect::<String>());
    fs::rename(&lies, &two).unwrap();
    let is_one = lies.exists();
    let said = run(world.evid("work", ["check", &cite]));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    assert_eq!(said.err().contains("nothing lies at that path"), !is_one, "{said:?}");
    assert_eq!(run(world.evid("work", ["cat", &cite])).out(), "words\n");
}

#[test]
fn a_path_that_lies_in_no_store_is_no_place() {
    let world = World::empty();
    world.folder("work/.evid");
    world.write("work/a.txt", b"one\n");
    for place in ["/tmp/none", "~/none", "../none"] {
        let said = run(world.evid("work", ["add", "a.txt", "--in", place]));
        assert_eq!(said.end, End::Exit(2), "{place}: {said:?}");
        assert!(said.err().contains("lies in no store"), "{place}: {said:?}");
    }
    let whole = format!("{}/.evid/T-1", world.path("work").display());
    assert_eq!(run(world.evid("work", ["add", "a.txt", "--in", &whole])).end, End::Exit(0));
}

/// Some archives call a picture by the first digits of its own hash. Of such a name nothing was
/// left, so that all pictures of a page became versions of one thing called `png`.
#[test]
fn a_file_that_is_called_by_its_own_digits_keeps_them_as_its_name() {
    let world = world();
    for bytes in [&b"one picture"[..], b"another picture"] {
        let cite = keep(&world, "T-9", "x.png", bytes);
        let digits = cite.split('.').nth(2).unwrap();
        let name = format!("{digits}.png");
        let cite = keep(&world, "T-1/img", &name, bytes);
        assert_eq!(cite, format!(".evid/T-1/img/{digits}.{name}"));
        assert_eq!(evid(&world, &["cat", &format!("T-1/img/{name}")]).stdout, bytes);
        let again = evid(&world, &["add", &cite, "--in", "T-2"]);
        assert_eq!(again.out().trim(), format!(".evid/T-2/{digits}.{name}"), "{again:?}");
    }
    let listed = things(&evid(&world, &["ls", "T-1/img", "--json"]));
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(listed.iter().all(|thing| thing.get("newer").is_none()), "{listed:?}");
}

/// A name may begin with sixteen digits that are no hash: of a card, or as a site calls a picture.
#[test]
fn a_name_that_begins_with_sixteen_digits_is_found_by_itself() {
    let world = world();
    for (number, name) in [
        "1234567890123456 receipt.pdf",
        "3f9c2ab1deadbeef_large.jpg",
        "3f9c2ab1deadbeef@2x.png",
        "3f9c2ab1deadbeef (1).png",
        "3f9c2ab1deadbeef-1.json",
        "3f9c2ab1deadbeef.min.js",
        "3f9c2ab1deadbeef.tar.gz",
    ]
    .iter()
    .enumerate()
    {
        let bytes = format!("{number} walrus\n");
        let cite = keep(&world, "T", name, bytes.as_bytes());
        for what in [(*name).to_owned(), format!("T/{name}"), format!(".evid/T/{name}"), cite] {
            assert_eq!(evid(&world, &["cat", &what]).out(), bytes, "{what}");
            let said = evid(&world, &["search", "walrus", "--in", &what]);
            assert_eq!(said.end, End::Exit(0), "{what}: {said:?}");
        }
        let marked = evid(&world, &["add", &format!("T/{name}"), "--wrong", "a trial"]);
        assert_eq!(marked.end, End::Exit(0), "{name}: {marked:?}");
        let said = evid(&world, &["cat", &format!("T/{name}")]);
        assert_eq!(said.end, End::Exit(1), "{name}: {said:?}");
    }
    // The digits of an original lead to it, whatever stands behind them.
    let cite = keep(&world, "T", "fees.txt", b"The fee is waived.\n");
    let digits = cite.rsplit('.').nth(1).unwrap();
    for what in
        [digits.to_owned(), format!("{digits} \"The fee is waived.\""), format!("{digits}#1")]
    {
        assert_eq!(evid(&world, &["cat", &what]).out(), "The fee is waived.\n", "{what}");
    }
}
