//! Questions about getting back what was stored: which bytes, which version, and what is said.
#![cfg(test)]

mod common;

use common::{End, Said, World, run};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`.
fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

/// The line that `add` printed first.
fn cite_of(said: &Said) -> String {
    said.out().lines().next().unwrap_or_else(|| panic!("{said:?}")).to_owned()
}

/// Writes the file in `work`, stores it in the place and gives the line that was printed.
fn keep(world: &World, place: &str, file: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/{file}"), bytes);
    let said = evid(world, &["add", file, "--in", place]);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    cite_of(&said)
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap_or_else(|| panic!("{said:?}")).clone()
}

fn first(said: &Said) -> Value {
    things(said).first().unwrap_or_else(|| panic!("{said:?}")).clone()
}

fn text<'a>(thing: &'a Value, key: &str) -> &'a str {
    thing[key].as_str().unwrap_or_else(|| panic!("no {key}: {thing}"))
}

fn missed(said: &Said) -> usize {
    said.json()["missed"].as_array().map_or(0, Vec::len)
}

/// The cites of the things that a listing names.
fn cites(said: &Said) -> Vec<String> {
    things(said).iter().filter_map(|t| t["cite"].as_str().map(str::to_owned)).collect()
}

/// The note files of a place and their twins, as names inside the world.
fn notes(world: &World, place: &str) -> Vec<String> {
    let mut found = Vec::new();
    for folder in [format!("work/.evid/{place}"), "work/.evid/.notes".to_owned()] {
        for name in world.listing(&folder).lines().filter(|name| name.starts_with("notes.")) {
            found.push(format!("{folder}/{name}"));
        }
    }
    assert_eq!(found.len(), 2, "{found:?}");
    found
}

fn read(world: &World, file: &str) -> String {
    fs::read_to_string(world.path(file)).unwrap()
}

// a request for the current version of that name returns the bytes of the good result, and the
// failed result is still stored, marked as failed, and can be opened on request.
#[test]
fn e039_the_good_result_stays_current_and_the_failed_one_is_kept_marked_and_opens() {
    let world = world();
    keep(&world, "T-1", "balance.txt", b"good 40\n");
    let words = ["add", "--in", "T-1", "--name", "balance.txt", "--", "sh", "-c"];
    let failed = run(world.evid("work", words.iter().chain(&["echo boom; exit 1"])));
    assert_eq!(failed.end, End::Exit(3), "{failed:?}");

    let current = evid(&world, &["cat", "T-1/balance.txt"]);
    let listed = evid(&world, &["ls", "T-1", "--json"]);
    let opened = evid(&world, &["cat", &cite_of(&failed)]);

    assert_eq!((current.end, current.out()), (End::Exit(0), "good 40\n"), "{current:?}");
    assert_eq!((opened.end, opened.out()), (End::Exit(0), "boom\n"), "{opened:?}");
    let marked: Vec<Value> = things(&listed).into_iter().filter(|t| t["exit"] == 1).collect();
    assert_eq!(marked.len(), 1, "{listed:?}");
    assert_eq!(marked[0]["cite"].as_str(), Some(cite_of(&failed).as_str()));
}

fn mail(n: u32, body: &str) -> String {
    format!(
        "From ana@example.org Mon May  3 10:00:{n:02} 2031\nMessage-ID: <MSG-{n:04}@example.org>\n\
         Subject: s{n}\n\n{body}\n\n"
    )
}

// exactly one line to cite that message is returned without storing the message a second time, and
// opening that citation gives the complete message including its body
#[test]
fn e040_one_message_of_a_bulk_file_gets_one_line_that_opens_all_of_it() {
    let world = world();
    let bulk: String = (0..30).map(|n| mail(n, &format!("first of {n}\n\nlast of {n}"))).collect();
    keep(&world, "T-2", "day.mbox", bulk.as_bytes());
    let originals = |world: &World| world.listing("work/.evid/T-2");
    let before = originals(&world);

    let found = evid(&world, &["search", "MSG-0012@example.org", "--json"]);

    assert_eq!(things(&found).len(), 1, "{found:?}");
    let opened = evid(&world, &["cat", text(&first(&found), "cite")]);
    assert!(opened.out().contains("<MSG-0012@example.org>"), "{opened:?}");
    assert!(opened.out().contains("first of 12\n\nlast of 12"), "{opened:?}");
    assert!(!opened.out().contains("MSG-0013"), "{opened:?}");
    assert_eq!(originals(&world), before);
}

// opening that citation gives the complete message including its body, or else states that what
// is shown is shortened
#[test]
fn e040_a_body_line_that_begins_with_from_does_not_cut_the_message() {
    let world = world();
    let body = "Dear ana,\n\nFrom here on the price changes.\nThe last word is zebra.";
    let bulk = mail(1, "short") + &mail(2, body) + &mail(3, "short");
    keep(&world, "T-2", "day.mbox", bulk.as_bytes());

    let found = evid(&world, &["search", "MSG-0002@example.org", "--json"]);
    assert_eq!(things(&found).len(), 1, "{found:?}");
    let opened = evid(&world, &["cat", text(&first(&found), "cite")]);

    assert!(opened.out().contains("Dear ana"), "{opened:?}");
    assert!(opened.out().contains("The last word is zebra."), "{opened:?}");
}

// Starting from a citation written next to a claim, the complete cited original as it came from
// outside, together with where it came from and who stored it, is in front of the reader after one
// step
#[test]
fn e041_one_step_from_the_citation_shows_the_original_its_origin_and_who_stored_it() {
    let world = world();
    let page = b"<p>the fee is 40</p>\n<p>end of page</p>\n";
    world.write("work/T-3/page.html", page);
    let from = "https://example.org/fees";
    let mut add = world.evid("work", ["add", "T-3/page.html", "--in", "T-3", "--from", from]);
    add.env("EVID_BY", "ana-stored-it");
    let cite = cite_of(&run(add));
    world.write("work/reports/note.md", format!("the fee is 40\n{cite}\n").as_bytes());

    let opened = run(world.evid("work", ["cat", &cite]));

    assert_eq!(opened.stdout, page, "{opened:?}");
    assert!(opened.err().contains(from) && opened.err().contains("ana-stored-it"), "{opened:?}");
    // and a reader who does not have the program reaches it on the disk.
    assert_eq!(fs::read(world.path(&format!("work/{cite}"))).unwrap(), page);
}

// still opens exactly the bytes that match its hash as long as those bytes exist anywhere in the
// store, and the answer says what has changed since the citation was written
#[test]
fn e043_moved_and_its_name_reused_the_old_citation_opens_the_old_bytes_and_says_both() {
    let world = world();
    let old = keep(&world, "T-4", "plan.pdf", b"old plan\n");
    let unchanged = first(&evid(&world, &["cat", &old, "--json"]));
    assert_eq!((unchanged["bytes"].as_str(), unchanged.get("newer")), (Some("good"), None));
    world.folder("work/.evid/archive");
    fs::rename(
        world.path(&format!("work/{old}")),
        world.path("work/.evid/archive/renamed-by-hand.pdf"),
    )
    .unwrap();
    let new = keep(&world, "T-4", "plan.pdf", b"new plan\n");

    let opened = evid(&world, &["cat", &old]);
    let said = first(&evid(&world, &["cat", &old, "--json"]));

    assert_eq!((opened.end, opened.out()), (End::Exit(0), "old plan\n"), "{opened:?}");
    assert_eq!((said["bytes"].as_str(), said["newer"].as_str()), (Some("moved"), Some(&*new)));
}

// also when it was reached only by following a move.
#[test]
fn e043_reached_by_following_a_move_the_answer_still_says_that_it_was_withdrawn() {
    let world = world();
    let old = keep(&world, "T-4", "plan.pdf", b"old plan\n");
    let marked = evid(&world, &["add", &old, "--wrong", "superseded"]);
    assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    fs::rename(world.path("work/.evid/T-4"), world.path("work/.evid/T-9")).unwrap();
    let said = evid(&world, &["cat", &old, "--json"]);

    let thing = first(&said);
    assert_eq!(thing["bytes"], "moved", "{said:?}");
    assert_eq!(thing["wrong"], "superseded", "{said:?}");
    assert_eq!(evid(&world, &["cat", &old]).out(), "old plan\n");
}

/// The answers that are to come back as they were once a mark is taken back.
fn answers(world: &World, cite: &str) -> Vec<String> {
    let listed = evid(world, &["ls", "T-5", "--json"]);
    let found = evid(world, &["search", "oops", "--json"]);
    let checked = evid(world, &["check", cite, "--json"]);
    let opened = evid(world, &["cat", cite]);
    vec![
        listed.json()["things"].to_string(),
        found.json()["things"].to_string(),
        checked.json()["things"].to_string(),
        opened.out().to_owned(),
        opened.err().to_owned(),
    ]
}

// afterwards it no longer appears in ordinary listings or raises warnings, all its bytes are
// unchanged, still stored and still checked for damage, a citation to it opens the bytes together
// with the statement that it was withdrawn, which delivery and why, in the forms for people and
// for programs and never as 'never stored', and taking the mark back restores exactly the earlier
// answers
#[test]
fn e045_a_mistake_leaves_the_listings_opens_with_why_and_taken_back_all_is_as_before() {
    let world = world();
    let cite = keep(&world, "T-5", "oops.html", b"oops page\n");
    let before = answers(&world, &cite);

    let marked = evid(&world, &["add", &cite, "--wrong", "wrong page"]);

    assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    assert!(cites(&evid(&world, &["ls", "T-5", "--json"])).is_empty());
    assert!(things(&evid(&world, &["search", "oops", "--json"])).is_empty());
    for words in [["cat", &cite, "--json"], ["check", &cite, "--json"]] {
        let said = evid(&world, &words);
        assert_eq!(first(&said)["wrong"], "wrong page", "{said:?}");
        assert_eq!(first(&said)["bytes"], "good", "{said:?}");
    }
    let opened = evid(&world, &["cat", &cite]);
    assert_eq!(opened.out(), "oops page\n", "{opened:?}");
    assert!(opened.err().contains("wrong page"), "{opened:?}");

    let history = things(&evid(&world, &["ls", &cite, "--json"]));
    let line = history.iter().find(|t| t["kind"] == "wrong").unwrap();
    let back = evid(&world, &["add", text(line, "id"), "--wrong", "it was right"]);
    assert_eq!(back.end, End::Exit(0), "{back:?}");
    assert_eq!(answers(&world, &cite), before);
}

// all its bytes are unchanged, still stored and still checked for damage, a citation to it opens
// the bytes together with the statement that it was withdrawn, which delivery and why, in the
// forms for people and for programs and never as 'never stored'
#[test]
fn e045_a_withdrawn_thing_is_never_called_never_stored_and_is_still_checked_for_damage() {
    let world = world();
    world.write("work/box/oops.html", b"oops page\n");
    world.write("work/box/more.html", b"more page\n");
    let added = evid(&world, &["add", "box", "--in", "T-5/delivery"]);
    let cite = added.out().lines().find(|line| line.contains("oops")).unwrap().to_owned();
    let marked = evid(&world, &["add", "T-5/delivery", "--wrong", "wrong batch"]);
    assert_eq!(marked.end, End::Exit(0), "{marked:?}");

    let name = cite.rsplit('/').next().unwrap();
    let digits = name.split('.').nth(1).unwrap().to_owned();
    for what in [cite.clone(), format!("{cite} \"oops page\""), digits] {
        let said = evid(&world, &["cat", &what, "--json"]);
        assert_eq!(first(&said)["bytes"], "good", "{what}: {said:?}");
        assert_eq!(first(&said)["wrong"], "wrong batch", "{what}: {said:?}");
    }
    let sound = evid(&world, &["check", "--json"]);
    assert_eq!(sound.end, End::Exit(0), "{sound:?}");
    world.flip_bit(&format!("work/{cite}"), 3);
    let damaged = evid(&world, &["check", "--json"]);
    assert_eq!(damaged.end, End::Exit(1), "{damaged:?}");
}

// Whenever a version older than the newest stored one is handed out or listed as current because
// the newest failed, came back far smaller or is otherwise in doubt, that same answer says so and
// points to the set-aside one, in the form for people and in the form for programs
#[test]
fn e047_after_a_failed_newest_every_answer_with_the_earlier_one_points_to_it() {
    let world = world();
    keep(&world, "T-6", "contacts.csv", b"ana,1\nbo,2\n");
    let calm = first(&evid(&world, &["cat", "T-6/contacts.csv", "--json"]));
    assert_eq!(calm.get("tried"), None, "{calm}");
    let words =
        ["add", "--in", "T-6", "--name", "contacts.csv", "--", "sh", "-c", "echo a; exit 1"];
    let failed = cite_of(&evid(&world, &words));

    for words in [["cat", "T-6/contacts.csv", "--json"], ["ls", "T-6/contacts.csv", "--json"]] {
        let said = evid(&world, &words);
        assert!(said.json().to_string().contains(&failed), "{said:?}");
    }
    let listed = evid(&world, &["ls", "T-6", "--json"]);
    let current = things(&listed).into_iter().find(|t| t.get("tried").is_some());
    assert_eq!(current.map(|t| t["tried"].clone()), Some(Value::from(failed.clone())));
    let shown = evid(&world, &["cat", "T-6/contacts.csv"]);
    assert_eq!(shown.out(), "ana,1\nbo,2\n", "{shown:?}");
    assert!(shown.err().contains(&failed), "{shown:?}");
}

// is accepted as it stands wherever a stored thing is asked for and opens exactly the cited bytes,
// also after the folder of the thing has moved.
#[test]
fn e048_every_form_that_evid_writes_is_taken_as_it_stands_also_after_a_move() {
    let world = world();
    let bytes = "He said \"no\" today\nline two\n";
    world.write("work/q.txt", bytes.as_bytes());
    world.folder("work/with blank/.evid");
    let blank = world.path("work/with blank/.evid/T");
    let near = evid(&world, &["add", "q.txt", "--in", "T-7", "--quote", "He said \"no\""]);
    let home = evid(&world, &["add", "q.txt", "--in", "~/.evid/T-7"]);
    let far = evid(&world, &["add", "q.txt", "--in", blank.to_str().unwrap()]);
    let forms = [cite_of(&near), cite_of(&home), cite_of(&far)];
    assert!(forms[0].contains('"') && forms[1].starts_with('~') && forms[2].starts_with('\''));
    fs::rename(world.path("work/.evid/T-7"), world.path("work/.evid/U-7")).unwrap();
    fs::rename(world.path("home/.evid/T-7"), world.path("home/.evid/U-7")).unwrap();
    fs::rename(&blank, world.path("work/with blank/.evid/U")).unwrap();

    for form in &forms {
        let opened = evid(&world, &["cat", form]);
        assert_eq!((opened.end, opened.out()), (End::Exit(0), bytes), "{form}: {opened:?}");
        let listed = evid(&world, &["ls", form]);
        assert_eq!(listed.end, End::Exit(0), "{form}: {listed:?}");
        let checked = evid(&world, &["check", form]);
        assert_eq!(checked.end, End::Exit(0), "{form}: {checked:?}");
    }
    let bare = forms[0].split(' ').next().unwrap();
    let line = evid(&world, &["cat", &format!("{bare}#2")]);
    assert_eq!(line.out(), "line two\n", "{line:?}");
}

// A citation copied whole from a report, in every form in which the tool itself writes one, is
// accepted as it stands wherever a stored thing is asked for and opens exactly the cited bytes,
// also after the folder of the thing has moved
#[test]
fn e048_a_pasted_citation_can_be_marked_as_a_mistake_after_its_folder_moved() {
    let world = world();
    let cite = keep(&world, "T-7", "q.txt", b"a line\n");
    fs::rename(world.path("work/.evid/T-7"), world.path("work/.evid/U-7")).unwrap();
    assert_eq!(evid(&world, &["cat", &cite]).out(), "a line\n");

    let marked = evid(&world, &["add", &cite, "--wrong", "trial"]);

    assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    assert_eq!(first(&evid(&world, &["cat", &cite, "--json"]))["wrong"], "trial");
}

/// What a request for the current version of list.csv hands out.
fn current(world: &World) -> String {
    evid(world, &["cat", "T-8/list.csv"]).out().to_owned()
}

fn told(world: &World, bytes: &[u8], when: &str) {
    world.write("work/list.csv", bytes);
    let said = evid(world, &["add", "list.csv", "--in", "T-8", "--when", when]);
    assert_eq!(said.end, End::Exit(0), "{when}: {said:?}");
}

fn now(world: &World, form: &str) -> String {
    run(world.sh("work", &format!("date -u {form}"))).out().trim().to_owned()
}

// (a) Two versions handed over within one second, the second with a reading time told only to the
// whole second: the second, or cannot be ordered. (b) One version read and handed over in the
// morning, another handed over that evening with its reading time told only as that day's date:
// the evening one, or cannot be ordered
#[test]
fn e049_a_time_told_to_the_second_or_only_as_a_day_does_not_put_the_later_one_behind() {
    let world = world();
    keep(&world, "T-8", "list.csv", b"first\n");
    let second = now(&world, "+%Y-%m-%dT%H:%M:%S");
    told(&world, b"second\n", &second);
    assert_eq!(current(&world), "second\n", "told {second}");

    let day = now(&world, "+%Y-%m-%d");
    told(&world, b"evening\n", &day);
    assert_eq!(current(&world), "evening\n", "told {day}");

    told(&world, b"morning of May\n", "2026-05-03T09:10");
    told(&world, b"that day in May\n", "2026-05-03");
    assert_eq!(current(&world), "evening\n", "an old day is not the current one");
}

// (c) A version with a told reading time, then an older export handed over with its reading time
// told as an empty value: the first, or cannot be ordered; the answer names the empty time, and
// the moment of storing does not take its place without a word. (d) A newer export, then an older
// export with its older reading time told, then the newer export again with unchanged bytes: the
// newer one.
#[test]
fn e049_an_empty_or_older_told_time_does_not_make_an_older_export_current() {
    let world = world();
    told(&world, b"newer\n", "2026-06-02T10:00");
    world.write("work/list.csv", b"older\n");
    let before = world.listing("work/.evid");

    let empty = evid(&world, &["add", "list.csv", "--in", "T-8", "--when", ""]);

    assert_eq!(empty.end, End::Exit(2), "{empty:?}");
    assert!(empty.err().contains("--when"), "{empty:?}");
    assert_eq!((world.listing("work/.evid"), current(&world)), (before, "newer\n".to_owned()));
    told(&world, b"older\n", "2026-05-01T10:00");
    assert_eq!(current(&world), "newer\n");
    keep(&world, "T-8", "list.csv", b"newer\n");
    assert_eq!(current(&world), "newer\n");
}

/// Makes the notes say that all so far was seen in 2035, as a computer would that stood ahead:
/// each line gets the id that docs/format.md says it has.
fn set_clock_ahead(world: &World) {
    for file in notes(world, "T-8") {
        let mut out = String::new();
        for line in read(world, &file).lines().filter(|line| !line.is_empty()) {
            let at = line.find("\"at\":\"").unwrap() + 6;
            let mut ahead = line.to_owned();
            ahead.replace_range(at..at + 4, "2035");
            world.write("tmp/hashed", ahead.get(25..).unwrap().as_bytes());
            let sum = run(world.sh("tmp", "shasum -a 256 hashed"));
            ahead.replace_range(7..23, sum.out().get(..16).unwrap());
            out = out + "\n" + &ahead;
        }
        fs::set_permissions(world.path(&file), fs::Permissions::from_mode(0o600)).unwrap();
        world.write(&file, out.as_bytes());
    }
}

// (e) A version stored while the computer's clock stood years ahead, then one stored after the
// clock was set right: the second, or cannot be ordered; and no report on what nobody has looked
// at for too long counts the look dated in the future as a look for the days up to that date
#[test]
fn e049_a_look_from_a_clock_years_ahead_is_neither_current_nor_a_fresh_look() {
    let world = world();
    keep(&world, "T-8", "list.csv", b"while ahead\n");
    let due = ["check", "--in", "T-8", "--every", "1d"];
    assert_eq!(evid(&world, &due).end, End::Exit(0));
    set_clock_ahead(&world);
    assert_eq!(current(&world), "while ahead\n", "the rewritten note is still read");

    let report = evid(&world, &due);

    assert_eq!(report.end, End::Exit(1), "{report:?}");
    keep(&world, "T-8", "list.csv", b"set right\n");
    assert_eq!(current(&world), "set right\n");
    assert_eq!(evid(&world, &due).end, End::Exit(0));
}

// every item that an unmarked delivery also brought is still in the current set, and the listing of
// the current set agrees with asking for each item by its identifier.
#[test]
fn e050_taking_back_the_second_delivery_keeps_what_the_first_also_brought() {
    let world = world();
    world.write("work/one/m6.txt", b"message 6\n");
    world.write("work/one/m7.txt", b"message 7\n");
    world.write("work/two/m7.txt", b"message 7\n");
    world.write("work/two/m8.txt", b"message 8\n");
    for delivery in ["one", "two"] {
        assert_eq!(evid(&world, &["add", delivery, "--in", "mail"]).end, End::Exit(0));
    }
    assert_eq!(cites(&evid(&world, &["ls", "mail", "--json"])).len(), 3);
    for name in ["mail/m7.txt", "mail/m8.txt"] {
        let history = things(&evid(&world, &["ls", name, "--json"]));
        let from_two = history.iter().find(|t| {
            t["kind"] == "came" && t["path"].as_str().is_some_and(|p| p.contains("/two/"))
        });
        let id = text(from_two.unwrap(), "id");
        let marked = evid(&world, &["add", id, "--wrong", "second delivery"]);
        assert_eq!(marked.end, End::Exit(0), "{marked:?}");
    }

    let listed = cites(&evid(&world, &["ls", "mail", "--json"]));

    assert_eq!(listed.len(), 2, "{listed:?}");
    for name in ["m6", "m7", "m8"] {
        let asked = evid(&world, &["cat", &format!("mail/{name}.txt"), "--json"]);
        let thing = first(&asked);
        let held = thing.get("wrong").is_none()
            && thing["cite"].as_str().is_some_and(|cite| listed.iter().any(|l| l == cite));
        assert_eq!(held, name != "m8", "{name}: {asked:?}");
    }
}

// its own answer, also in the form for programs, says that what it hands out may be incomplete or
// not the newest.
#[test]
fn e052_an_unreadable_or_missing_batch_is_named_by_the_reads_that_needed_it() {
    let world = world();
    for n in 1..=5 {
        keep(&world, &format!("set/b{n}"), &format!("i{n}.txt"), format!("item {n}\n").as_bytes());
    }
    let whole = evid(&world, &["ls", "set", "--json"]);
    assert_eq!((whole.end, missed(&whole)), (End::Exit(0), 0), "{whole:?}");

    world.set_mode("work/.evid/set/b3", 0o000);
    let listed = evid(&world, &["ls", "set", "--json"]);
    let asked = evid(&world, &["cat", "i3.txt", "--json"]);
    world.set_mode("work/.evid/set/b3", 0o700);
    world.take_away("work/.evid/set/b3");
    let found = evid(&world, &["search", "item", "--json"]);

    assert_eq!(listed.end, End::Exit(3), "{listed:?}");
    assert!(missed(&listed) > 0, "{listed:?}");
    assert_eq!(asked.end, End::Exit(3), "{asked:?}");
    assert_eq!(things(&found).len(), 4, "{found:?}");
    assert!(missed(&found) > 0, "{found:?}");
}

// When a part of the store that a read depends on is missing or unreadable, the read does not
// report plain success
#[test]
fn e052_a_damaged_note_of_the_newest_version_does_not_hand_out_the_older_one_as_plain_success() {
    let world = world();
    keep(&world, "col", "n.txt", b"old\n");
    keep(&world, "col", "n.txt", b"new\n");
    assert_eq!(current_of(&world, "col/n.txt").out(), "new\n");
    for file in notes(&world, "col") {
        let mut lines: Vec<String> = read(&world, &file).lines().map(str::to_owned).collect();
        let last = lines.last_mut().unwrap();
        *last = last.replace("\"name\":\"n.txt\"", "\"name\":\"n.txq\"");
        world.write(&file, lines.join("\n").as_bytes());
    }

    let said = evid(&world, &["cat", "col/n.txt", "--json"]);

    let whole = first(&said)["cite"]
        .as_str()
        .is_some_and(|cite| evid(&world, &["cat", cite]).out() == "new\n");
    assert!(whole || said.end != End::Exit(0) || missed(&said) > 0, "{said:?}");
}

fn current_of(world: &World, name: &str) -> Said {
    evid(world, &["cat", name])
}

// Handing a stored file out to a working folder and storing that folder again creates no new
// version and leaves the answer to which version is current unchanged
#[test]
fn e053_an_old_version_handed_out_and_stored_again_does_not_become_current() {
    let world = world();
    let old = keep(&world, "T-9", "plan.md", b"plan one\n");
    // The file was written well before it is handed out again.
    keep(&world, "T-9", "plan.md", b"plan two\n");
    let before = first(&evid(&world, &["cat", "T-9/plan.md", "--json"]));
    world.folder("work/out");
    let out = run(world.sh("work", &format!("evid cat '{old}' > out/plan.md")));
    assert_eq!(out.end, End::Exit(0), "{out:?}");

    let again = evid(&world, &["add", "out", "--in", "T-9"]);

    assert_eq!(again.end, End::Exit(0), "{again:?}");
    assert_eq!(current_of(&world, "T-9/plan.md").out(), "plan two\n");
    let after = first(&evid(&world, &["cat", "T-9/plan.md", "--json"]));
    assert_eq!((&after["cite"], &after["version"]), (&before["cite"], &before["version"]));
}

// and the time the original was read and the time it was stored are both recorded as separate facts.
#[test]
fn e053_when_it_was_read_and_when_it_was_stored_are_two_facts() {
    let world = world();
    told(&world, b"a\n", "2026-01-05");

    let said = evid(&world, &["ls", "T-8/list.csv", "--json"]);

    let came = things(&said).into_iter().find(|t| t["kind"] == "came").unwrap();
    assert_eq!(came["when"], "2026-01-05", "{said:?}");
    assert!(text(&came, "at").starts_with(&now(&world, "+%Y-%m-%d")), "{said:?}");
}

// After a mistaken delivery is corrected, the current set holds the rightly stated version of the
// wrong thing and every other file that delivery brought; handing the same bytes over with a
// corrected statement is accepted
#[test]
fn e054_the_same_bytes_stated_rightly_are_taken_and_the_rest_of_the_delivery_stays() {
    let world = world();
    world.write("work/box/march.csv", b"m,3\n");
    world.write("work/box/other.csv", b"o,1\n");
    let added = evid(&world, &["add", "box", "--in", "bank/2031-02"]);
    let wrong = added.out().lines().find(|line| line.contains("march")).unwrap().to_owned();
    assert_eq!(evid(&world, &["add", &wrong, "--wrong", "is March"]).end, End::Exit(0));

    let right = evid(&world, &["add", "box/march.csv", "--in", "bank/2031-03"]);
    let back = evid(&world, &["add", "box/march.csv", "--in", "bank/2031-02", "--name", "2.csv"]);

    assert_eq!((right.end, back.end), (End::Exit(0), End::Exit(0)), "{right:?} {back:?}");
    let listed = evid(&world, &["ls", "bank", "--json"]);
    let mut names: Vec<String> =
        things(&listed).iter().map(|t| text(t, "file").to_owned()).collect();
    names.sort();
    assert_eq!(names.len(), 3, "{listed:?}");
    assert!(names[0].starts_with("bank/2031-02/2."), "{listed:?}");
    assert!(names[1].starts_with("bank/2031-02/other."), "{listed:?}");
    assert!(names[2].starts_with("bank/2031-03/march."), "{listed:?}");
}

// a correction or mark that changes nothing, or names a delivery that does not exist, says so
// instead of reporting success.
#[test]
fn e054_a_mark_that_changes_nothing_or_names_nothing_is_no_success_and_writes_nothing() {
    let world = world();
    let cite = keep(&world, "bank", "march.csv", b"m,3\n");
    assert_eq!(evid(&world, &["add", &cite, "--wrong", "first"]).end, End::Exit(0));
    let noted = |world: &World| notes(world, "bank").iter().map(|f| read(world, f)).collect();
    let before: String = noted(&world);

    for what in [cite.as_str(), "0123456789abcdef", "bank/2031-07", "bank/april.csv"] {
        let said = evid(&world, &["add", what, "--wrong", "again"]);
        assert_eq!(said.end, End::Exit(1), "{what}: {said:?}");
    }

    let after: String = noted(&world);
    assert_eq!(after, before);
}

// a fetch through the tool gives out no bytes, reports the damage, and later health checks still
// report it.
#[test]
fn e056_no_form_of_fetching_gives_out_a_damaged_original_and_each_check_says_it_again() {
    let world = world();
    let cite = keep(&world, "T-10", "contract.txt", b"the fee is 40\n");
    assert_eq!(evid(&world, &["cat", &cite]).out(), "the fee is 40\n");
    world.flip_bit(&format!("work/{cite}"), 0);
    let line = format!("{cite}#1");

    for words in [
        vec!["cat", &cite],
        vec!["cat", &line],
        vec!["cat", &cite, "--text"],
        vec!["cat", "T-10/contract.txt"],
    ] {
        let said = evid(&world, &words);
        assert_eq!((said.end, said.out()), (End::Exit(1), ""), "{words:?}: {said:?}");
    }
    let asked = evid(&world, &["cat", &cite, "--json"]);
    assert_eq!(first(&asked)["bytes"], "damaged", "{asked:?}");
    for _ in 0..2 {
        let health = evid(&world, &["check", "--json"]);
        assert_eq!(health.end, End::Exit(1), "{health:?}");
        assert!(health.json().to_string().contains("damaged"), "{health:?}");
    }
}

// When the bytes on disk no longer match the hash in a citation, a fetch through the tool gives out
// no bytes, reports the damage
#[test]
fn e056_a_search_does_not_hand_on_the_changed_bytes_as_if_they_were_the_original() {
    let world = world();
    let cite = keep(&world, "T-10", "contract.txt", b"the fee is 40\n");
    assert_eq!(things(&evid(&world, &["search", "fee", "--json"])).len(), 1);
    fs::set_permissions(world.path(&format!("work/{cite}")), fs::Permissions::from_mode(0o600))
        .unwrap();
    world.write(&format!("work/{cite}"), b"the fee is 90\n");

    let found = evid(&world, &["search", "fee", "--json"]);

    let handed_on = things(&found).iter().any(|t| {
        t["bytes"] != "damaged" && t["text"].as_str().is_some_and(|text| text.contains("90"))
    });
    assert!(!handed_on, "{found:?}");
}

// A stored thing asked for by its name alone comes back in one step, byte for byte as it was stored,
// with the answer saying which version it is, when it came and whether other versions exist
#[test]
fn e057_by_name_the_newest_whole_with_its_number_by_line_exactly_the_cited_bytes() {
    let world = world();
    let one: &[u8] = b"one\r\n\0\xff no end";
    let two: &[u8] = b"two\n\n\n";
    let first_cite = keep(&world, "T-11", "notes.txt", one);
    let second_cite = keep(&world, "T-11", "notes.txt", two);

    let by_name = evid(&world, &["cat", "notes.txt"]);
    let said = first(&evid(&world, &["cat", "notes.txt", "--json"]));
    let by_line = evid(&world, &["cat", &first_cite]);
    let old = first(&evid(&world, &["cat", &first_cite, "--json"]));

    assert_eq!((by_name.end, by_name.stdout.as_slice()), (End::Exit(0), two), "{by_name:?}");
    assert_eq!(text(&said, "cite"), second_cite);
    assert!(text(&said, "at").starts_with("20"), "{said}");
    assert_eq!(by_line.stdout, one, "{by_line:?}");
    assert_eq!(text(&old, "newer"), second_cite);
    // and the same bytes can be reached in the folders with plain tools.
    assert_eq!(fs::read(world.path(&format!("work/{first_cite}"))).unwrap(), one);
}

// with the answer saying which version it is, when it came and whether other versions exist
#[test]
fn e057_by_name_the_answer_for_a_program_gives_the_number_of_the_version() {
    let world = world();
    keep(&world, "T-11", "notes.txt", b"one\n");
    keep(&world, "T-11", "notes.txt", b"two\n");

    let said = first(&evid(&world, &["cat", "notes.txt", "--json"]));

    assert_eq!(said["version"], 2, "{said}");
}

// a correction or mark that changes nothing, or names a delivery that does not exist, says so
// instead of reporting success.
#[test]
fn e054_a_mark_on_a_thing_in_a_renamed_place_takes_effect_or_is_no_success() {
    let world = world();
    let cite = keep(&world, "T-4", "p.txt", b"old\n");
    fs::rename(world.path("work/.evid/T-4"), world.path("work/.evid/T-9")).unwrap();
    let there = cite.replace("T-4", "T-9");

    let marked = evid(&world, &["add", &there, "--wrong", "superseded"]);

    let after = first(&evid(&world, &["cat", &there, "--json"]));
    assert!(marked.end != End::Exit(0) || after["wrong"] == "superseded", "{marked:?} {after}");
}

/// Good bytes from another place stand in for damaged ones at the place that was asked for. That
/// is said, and where they lie: else nobody looks after the damaged file.
#[test]
fn a_whole_copy_that_stands_in_for_a_damaged_original_is_named() {
    let world = world();
    let asked = keep(&world, "T-1", "a.txt", b"one\n");
    let other = keep(&world, "T-2", "a.txt", b"one\n");
    let sound = evid(&world, &["cat", &asked]);
    world.flip_bit(&format!("work/{asked}"), 3);

    let said = evid(&world, &["cat", &asked]);

    assert_eq!((said.end, said.out()), (End::Exit(0), "one\n"), "{said:?}");
    assert!(said.err().contains(&other) && !sound.err().contains(&other), "{said:?}");
}
