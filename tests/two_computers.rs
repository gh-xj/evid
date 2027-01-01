//! Questions about two computers, and about what is not the job of the tool.
#![cfg(test)]

mod common;

use common::{End, Said, World, run, run_with_stdin};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Where the system has its own tool for SHA-256, under either of its names.
const SHA: &str = "if command -v shasum >/dev/null; then H='shasum -a 256'; else H=sha256sum; fi";

fn project() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

fn ok(world: &World, words: &[&str]) -> Said {
    let said = evid(world, words);
    assert_eq!(said.end, End::Exit(0), "{words:?} {said:?}");
    said
}

/// Stores a file with these bytes and gives its citation.
fn store(world: &World, name: &str, bytes: &[u8], words: &[&str]) -> String {
    world.write(&format!("work/{name}"), bytes);
    let said = ok(world, &[&["add", name], words].concat());
    assert_eq!(said.out().lines().count(), 1, "{said:?}");
    said.out().trim_end().to_owned()
}

fn things(said: &Said) -> Vec<Value> {
    said.json()["things"].as_array().unwrap().clone()
}

fn say(said: &Said) -> String {
    said.json()["say"].to_string()
}

/// What a sync service does: brings every file that the other side lacks. What is there on both
/// sides with other bytes would become a conflict copy, and is given back.
fn sync(from: &Path, to: &Path, conflicts: &mut Vec<String>) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            sync(&entry.path(), &target, conflicts);
        } else if !target.exists() {
            fs::copy(entry.path(), target).unwrap();
        } else if fs::read(entry.path()).unwrap() != fs::read(&target).unwrap() {
            conflicts.push(target.display().to_string());
        }
    }
}

fn bring(from: &World, to: &World) -> Vec<String> {
    let mut conflicts = Vec::new();
    sync(&from.path("work/.evid"), &to.path("work/.evid"), &mut conflicts);
    conflicts
}

/// The first 64 digits of the SHA-256 of these bytes.
fn sha(world: &World, bytes: &[u8]) -> String {
    let line = format!("{SHA}; $H");
    run_with_stdin(world.sh("work", &line), bytes).out().get(..64).unwrap().to_owned()
}

/// A line of notes as a newer or another evid would write it; `rest` is what follows the id.
fn note(world: &World, place: &str, rest: &str) -> String {
    let id = sha(world, rest.as_bytes()).get(..16).unwrap().to_owned();
    let file = format!("work/.evid/{place}/notes.zed@other-aaaa.jsonl");
    let mut all = fs::read(world.path(&file)).unwrap_or_default();
    all.extend(format!("\n{{\"id\":\"{id}\",{rest}\n").bytes());
    world.write(&file, &all);
    id
}

/// A file whose bytes came from a newer evid, with a line of a sort that this one does not know.
fn newer(world: &World) -> (String, String) {
    let cite = store(world, "n.txt", b"newer\n", &["--in", "N"]);
    let rest = format!(
        "\"kind\":\"seal\",\"at\":\"2020-05-03T10:00:00.000+00:00\",\"evid\":\"9.0.0+new\",\
         \"file\":\"{}\",\"shiny\":1}}",
        cite.strip_prefix(".evid/").unwrap()
    );
    (cite, note(world, "N", &rest))
}

// A program that meets anything written by a newer version of itself names that thing as written by
// a newer version, still answers for everything it does understand, and never calls it invalid as a
// whole, never reports it as absent
#[test]
fn e160_a_newer_line_is_named_and_the_rest_still_answers() {
    let world = project();
    let (cite, _) = newer(&world);
    let checked = ok(&world, &["check", "--json"]);
    assert!(say(&checked).contains("seal") && say(&checked).contains("shiny"), "{checked:?}");
    assert_eq!(ok(&world, &["cat", &cite]).stdout, b"newer\n");
    ok(&world, &["check", &cite]);
}

// names that thing as written by a newer version, still answers for everything it does understand,
// and never calls it invalid as a whole, never reports it as absent, never guesses at its meaning
// and never passes on the output of a failed run as good.
#[test]
fn e160_asked_about_that_file_the_newer_line_is_named() {
    let world = project();
    let (cite, id) = newer(&world);
    let said = ok(&world, &["ls", &cite, "--json"]).out().to_owned();
    let fetched = ok(&world, &["cat", &cite]);
    let all = said + fetched.err();
    let names = [id.as_str(), "seal", "shiny", "9.0.0"];
    assert!(names.iter().any(|n| all.contains(n)), "nothing about it: {all}");
}

// never reports it as absent, never guesses at its meaning and never passes on the output of a
// failed run as good.
#[test]
fn e160_a_failed_run_noted_by_a_newer_evid_is_not_passed_on_as_good() {
    let world = project();
    let good = store(&world, "q.txt", b"good\n", &["--in", "N", "--when", "2020-01-01"]);
    let failed = b"half an ans";
    let hex = sha(&world, failed);
    let file = format!("N/q-EXIT1.{}.txt", hex.get(..16).unwrap());
    world.write(&format!("work/.evid/{file}"), failed);
    let rest = format!(
        "\"kind\":\"came\",\"at\":\"2020-05-03T10:00:00.000+00:00\",\"evid\":\"9.0.0+new\",\
         \"file\":\"{file}\",\"sha256\":\"{hex}\",\"size\":11,\"name\":\"q.txt\",\
         \"ran\":[\"query\"],\"exit\":1,\"shiny\":1}}"
    );
    note(&world, "N", &rest);
    let said = ok(&world, &["cat", "N/q.txt"]);
    assert_eq!(said.stdout, b"good\n", "{said:?}");
    assert!(said.err().contains("q-EXIT1"), "the failed try is not told: {said:?}");
    ok(&world, &["cat", &good]);
}

// report those files in the text and in the machine-readable answer alike as could not read, with
// their number and the reason in plain words, never as fine, damaged or lost.
#[test]
fn e161_what_cannot_be_read_is_counted_and_never_called_fine_damaged_or_lost() {
    let world = project();
    let cites: Vec<String> =
        (0..9).map(|n| store(&world, &format!("f{n}"), &[n], &["--in", "p"])).collect();
    let shut: Vec<String> = cites[..4].iter().map(|c| format!("work/{c}")).collect();
    shut.iter().for_each(|file| world.set_mode(file, 0o000));
    let text = evid(&world, &["check"]);
    let json = evid(&world, &["check", "--json"]);
    assert_eq!((text.end, json.end), (End::Exit(3), End::Exit(3)), "{text:?}{json:?}");
    let missed = json.json()["missed"].as_array().unwrap().clone();
    assert_eq!(missed.len(), 4, "{json:?}");
    assert!(missed.iter().all(|m| !m["why"].as_str().unwrap().is_empty()), "{json:?}");
    assert!(text.out().lines().next().unwrap().contains('4'), "{text:?}");
    for cite in &cites[..4] {
        assert!([text.out(), text.err()].concat().contains(cite.as_str()), "{text:?}");
    }
    assert!(things(&json).is_empty(), "called damaged or lost: {json:?}");
}

/// Nor is it called changed because the same bytes are whole in another place.
#[test]
fn what_cannot_be_read_is_not_called_changed_though_the_same_bytes_lie_elsewhere() {
    let world = project();
    let [shut, _] = ["p", "q"].map(|place| store(&world, "a.json", b"[]\n", &["--in", place]));
    world.write("work/report.md", format!("none, {shut} \"[]\"\n").as_bytes());
    world.set_mode(&format!("work/{shut}"), 0o000);
    let said = evid(&world, &["check"]);
    assert_eq!(said.end, End::Exit(3), "{said:?}");
    assert!(said.out().contains("0 not as they came, 1 not seen"), "{said:?}");
    let said = evid(&world, &["check", "report.md"]);
    assert_eq!(said.end, End::Exit(0), "the bytes are there: {said:?}");
    assert!(said.err().contains("nobody can look now at that path"), "{said:?}");
    // Other bytes there are.
    world.set_mode(&format!("work/{shut}"), 0o600);
    world.write(&format!("work/{shut}"), b"{}\n");
    let said = evid(&world, &["check"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert!(said.out().contains("1 not as they came, 0 not seen"), "{said:?}");
    let said = evid(&world, &["check", "report.md"]);
    assert!(said.err().contains("other bytes lie at that path"), "{said:?}");
}

// When the bytes of a stored file or of the tool's own written notes are not on this computer,
// storing and checking both finish without a crash
#[test]
fn e161_unreadable_notes_stop_neither_storing_nor_checking() {
    let world = project();
    store(&world, "a.txt", b"a\n", &["--in", "p"]);
    let notes = world.listing("work/.evid/p");
    let notes = notes.lines().find(|l| l.starts_with("notes.")).unwrap();
    world.set_mode(&format!("work/.evid/p/{notes}"), 0o000);
    let checked = evid(&world, &["check", "--json"]);
    assert!(checked.json()["missed"].to_string().contains(notes), "{checked:?}");
    assert!(things(&checked).is_empty(), "{checked:?}");
    world.write("work/b.txt", b"b\n");
    let added = evid(&world, &["add", "b.txt", "--in", "q"]);
    assert_eq!(added.out().lines().count(), 1, "{added:?}");
}

/// A thing may have come from another computer before the notes that tell of it. That no note tells
/// of it is said only when all were read.
#[test]
fn what_notes_may_tell_that_nobody_could_read_is_not_called_untold() {
    let world = project();
    store(&world, "a.txt", b"a\n", &["--in", "p"]);
    let notes = world.listing("work/.evid/p");
    let notes = notes.lines().find(|l| l.starts_with("notes.")).unwrap();
    fs::remove_dir_all(world.path("work/.evid/.notes")).unwrap();
    world.set_mode(&format!("work/.evid/p/{notes}"), 0o000);
    let unread = evid(&world, &["check", "--json"]);
    assert_eq!(unread.end, End::Exit(3), "{unread:?}");
    assert_eq!(things(&unread)[0]["note"], "could not look", "{unread:?}");
    world.set_mode(&format!("work/.evid/p/{notes}"), 0o600);
    fs::remove_file(world.path(&format!("work/.evid/p/{notes}"))).unwrap();
    let none = evid(&world, &["check", "--json"]);
    assert_eq!(none.end, End::Exit(0), "{none:?}");
    assert_eq!(things(&none)[0]["note"], "none", "{none:?}");
}

// When two computers store into one shared folder in the same moment, even under one name and even
// as the first file under that name, then after the sync both originals are whole under their own
// hashes, each can be cited and opened from either computer, the sync service has made no conflict
// copy of anything the tool wrote, and the answer says that two things share the name.
#[test]
fn e162_two_computers_storing_one_name_at_once_lose_nothing() {
    let (one, two) = (project(), project());
    one.write("work/notes.txt", b"from one\n");
    two.write("work/notes.txt", b"from two\n");
    let words = ["add", "notes.txt", "--in", "shared"];
    let said = common::at_once([one.evid("work", words), two.evid("work", words)]);
    let cites: Vec<&str> = said.iter().map(|s| s.out().trim_end()).collect();
    assert_ne!(cites[0], cites[1]);
    assert_eq!(bring(&one, &two), Vec::<String>::new());
    assert_eq!(bring(&two, &one), Vec::<String>::new());
    for world in [&one, &two] {
        for (cite, bytes) in cites.iter().zip([b"from one\n", b"from two\n"]) {
            assert_eq!(ok(world, &["cat", cite]).stdout, bytes);
        }
        let listed = things(&ok(world, &["ls", "shared", "--json"]));
        assert!(listed.len() == 2 && listed.iter().all(|t| t["name"] == "notes.txt"), "{listed:?}");
        let fetched = ok(world, &["cat", "shared/notes.txt"]);
        assert!(fetched.err().contains(" of 2"), "{fetched:?}");
        ok(world, &["check"]);
    }
}

// A stored time is kept and shown as the text in which it came, with or without an offset; it is
// read as its writer meant it or reported as unreadable or as having no zone; it is counted into
// the same calendar day on every computer whatever that computer's time zone, also on one without
// zone data
#[test]
fn e163_a_time_near_midnight_falls_on_one_day_in_every_zone() {
    let world = project();
    let line = b"{\"time\":\"2020-05-03T23:30:00+08:00\",\"text\":\"late entry\"}\n";
    store(&world, "log.jsonl", line, &[]);
    store(&world, "told.txt", b"told entry\n", &["--when", "2020-05-03 23:30+08:00"]);
    for zone in ["Asia/Shanghai", "America/Los_Angeles", "Nowhere/Nothing"] {
        let found = |day: &str| {
            let mut command = world.evid("work", ["search", "entry", "--when", day, "--json"]);
            command.env("TZ", zone);
            run(command)
        };
        let on = found("2020-05-03");
        assert_eq!((on.end, things(&on).len()), (End::Exit(0), 2), "{zone} {on:?}");
        assert!(on.out().contains("2020-05-03 23:30+08:00"), "{zone} {on:?}");
        assert!(on.out().contains("2020-05-03T23:30:00+08:00"), "{zone} {on:?}");
        assert_eq!(found("2020-05-04").end, End::Exit(1), "{zone}");
    }
}

// it is read as its writer meant it or reported as unreadable or as having no zone; it is counted
// into the same calendar day on every computer whatever that computer's time zone, also on one
// without zone data, in a zone that is written down and shown with the answer; and a later change
// of that written zone moves no stored time or day without saying so.
#[test]
fn e163_an_unreadable_time_is_refused_and_a_zone_change_moves_nothing() {
    let world = project();
    world.write("work/a.txt", b"a\n");
    let said = evid(&world, &["add", "a.txt", "--when", "3 May around noon"]);
    assert_eq!((said.end, said.out()), (End::Exit(2), ""), "{said:?}");
    let cite = store(&world, "a.txt", b"a\n", &["--when", "2020-05-03 23:30"]);
    for zone in ["UTC", "Pacific/Kiritimati"] {
        let mut command = world.evid("work", ["ls", cite.as_str(), "--json"]);
        command.env("TZ", zone);
        let listed = run(command);
        let told = things(&listed).into_iter().find(|t| t["kind"] == "came").unwrap();
        assert_eq!(told["when"], "2020-05-03 23:30", "{zone}");
    }
}

// An original that this computer itself stored and that is no longer here is reported as lost on the
// very next check, while an original that only another computer stored and that has not arrived is
// reported as not yet here
#[test]
fn e164_lost_here_and_not_yet_arrived_are_two_answers() {
    let (here, there) = (project(), project());
    let a = store(&here, "a.txt", b"a\n", &["--in", "p"]);
    let b = store(&there, "b.txt", b"b\n", &["--in", "q"]);
    bring(&there, &here);
    fs::remove_file(here.path(&format!("work/{b}"))).unwrap();
    let waiting = evid(&here, &["check", "--json"]);
    assert_eq!(waiting.end, End::Exit(3), "{waiting:?}");
    assert!(things(&waiting).iter().all(|t| t["bytes"] != "lost"), "{waiting:?}");
    let missed = waiting.json()["missed"].to_string();
    assert!(missed.contains(b.strip_prefix(".evid/").unwrap()), "{waiting:?}");
    let listed = things(&ok(&here, &["ls", "q", "--json"]));
    assert_eq!(listed[0]["bytes"], "not here yet", "{listed:?}");
    fs::remove_file(here.path(&format!("work/{a}"))).unwrap();
    let checked = evid(&here, &["check", "--json"]);
    assert_eq!(checked.end, End::Exit(1), "{checked:?}");
    let lost = things(&checked);
    assert_eq!(lost.len(), 1, "{checked:?}");
    assert_eq!((&lost[0]["cite"], &lost[0]["bytes"]), (&a.into(), &"lost".into()));
}

// is flagged once that has lasted longer than a stated limit; a batch whose description cannot be
// read is reported as not checked.
#[test]
fn e164_long_missing_from_elsewhere_is_flagged_and_unread_notes_are_not_checked() {
    let world = project();
    let rest = format!(
        "\"kind\":\"came\",\"at\":\"2020-05-03T10:00:00.000+00:00\",\"evid\":\"0.0.1+old\",\
         \"file\":\"q/c.{}.txt\",\"sha256\":\"{}\",\"size\":2,\"name\":\"c.txt\"}}",
        sha(&world, b"c\n").get(..16).unwrap(),
        sha(&world, b"c\n")
    );
    note(&world, "q", &rest);
    let checked = evid(&world, &["check", "--json"]);
    assert_eq!(checked.end, End::Exit(1), "{checked:?}");
    assert_eq!(things(&checked)[0]["bytes"], "lost", "{checked:?}");
    world.set_mode("work/.evid/q/notes.zed@other-aaaa.jsonl", 0o000);
    fs::remove_dir_all(world.path("work/.evid/.notes")).unwrap_or_default();
    let unread = evid(&world, &["check", "--json"]);
    assert_eq!(unread.end, End::Exit(3), "{unread:?}");
    assert!(unread.json()["missed"].to_string().contains("notes.zed"), "{unread:?}");
}

// When the place a file is meant for is unknown or only half present on this computer, the file is
// stored so that the other computer finds it under that same place
#[test]
fn e165_a_place_unknown_or_half_here_is_the_same_place_after_the_sync() {
    for half in [None, Some("work/.evid/garden"), Some("work/.evid/garden/T-9")] {
        let (laptop, second) = (project(), project());
        store(&laptop, "a.txt", b"a\n", &["--in", "garden/T-9"]);
        if let Some(folder) = half {
            second.folder(folder);
        }
        let cite = store(&second, "b.txt", b"b\n", &["--in", "garden/T-9"]);
        assert!(cite.starts_with(".evid/garden/T-9/b."), "{half:?} {cite}");
        assert_eq!(bring(&second, &laptop), Vec::<String>::new());
        let listed = things(&ok(&laptop, &["ls", "garden/T-9", "--json"]));
        assert_eq!(listed.len(), 2, "{half:?} {listed:?}");
    }
}

// or the answer says in plain words where it went instead and why, and in no case does it land
// silently somewhere else.
#[test]
fn e165_without_a_store_the_answer_says_that_it_went_home() {
    let world = World::empty();
    world.write("work/b.txt", b"b\n");
    let said = ok(&world, &["add", "b.txt", "--in", "garden/T-9", "--json"]);
    let cite = things(&said)[0]["cite"].as_str().unwrap().to_owned();
    assert!(cite.starts_with("~/.evid/garden/T-9/"), "{said:?}");
    assert_eq!(said.json()["store"], "~/.evid", "{said:?}");
    assert!(say(&said).contains("~/.evid"), "{said:?}");
}

// With ordinary system tools only and the plain lists of hashes lying beside the files, someone who
// never used the program can recompute the hash of every stored file on the original and on a copy,
// finds zero wrong and zero missing when nothing changed, and finds a single file or list entry that
// someone altered on purpose.
#[test]
fn e167_plain_tools_and_the_notes_check_a_store_and_a_copy_of_it() {
    let world = project();
    for n in 0..5 {
        store(&world, &format!("f{n}.txt"), format!("{n}\n").as_bytes(), &["--in", "p/q"]);
    }
    let line = format!(
        "{SHA}; cat p/notes.*.jsonl .notes/notes.*.jsonl \
         | sed -n 's/.*\"file\":\"\\([^\"]*\\)\",\"sha256\":\"\\([0-9a-f]*\\)\".*/\\2  \\1/p' \
         | sort -u | while read sum file; do \
         [ -f \"$file\" ] || {{ echo missing $file; continue; }}; \
         [ \"$($H < \"$file\" | cut -c1-64)\" = $sum ] || echo wrong $file; done; echo done"
    );
    let verdict = |folder: &str| run(world.sh(folder, &line)).out().to_owned();
    assert_eq!(verdict("work/.evid"), "done\n");
    assert_eq!(run(world.sh("work", "cp -R .evid copy")).end, End::Exit(0));
    assert_eq!(verdict("work/copy"), "done\n");
    let file = world.listing("work/copy/p/q");
    let file = file.lines().find(|l| l.starts_with("f3.")).unwrap();
    world.flip_bit(&format!("work/copy/p/q/{file}"), 0);
    assert_eq!(verdict("work/copy"), format!("wrong p/q/{file}\ndone\n"));
    world.flip_bit(&format!("work/copy/p/q/{file}"), 0);
    let list = world.listing("work/copy/.notes");
    let list = format!("work/copy/.notes/{}", list.lines().find(|l| l.ends_with("jsonl")).unwrap());
    let text = fs::read_to_string(world.path(&list)).unwrap();
    let hex = sha(&world, b"3\n");
    world.write(&list, text.replace(&hex, &"0".repeat(64)).as_bytes());
    assert_eq!(verdict("work/copy"), format!("wrong p/q/{file}\ndone\n"));
}

// its answer about its own identity, names the exact build that produced it
#[test]
fn e168_the_notes_and_the_answers_carry_the_identity_of_the_build() {
    let world = project();
    store(&world, "a.txt", b"a\n", &["--in", "p"]);
    let identity = ok(&world, &["--version"]).out().split_whitespace().last().unwrap().to_owned();
    let (_, build) = identity.split_once('+').expect("a version alone is no build");
    assert!(build.len() >= 8, "{identity}");
    let notes = run(world.sh("work", "cat .evid/p/notes.*.jsonl .evid/.notes/notes.*.jsonl"));
    let lines: Vec<&str> = notes.out().lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2, "{notes:?}");
    for line in lines {
        let line: Value = serde_json::from_str(line).unwrap();
        assert_eq!(line["evid"], identity.as_str());
    }
    assert_eq!(ok(&world, &["ls", "--json"]).json()["evid"], identity.as_str());
}

// and a view names the way in which it was worked out
#[test]
fn e168_a_view_that_the_program_wrote_names_its_build() {
    let world = project();
    store(&world, "a.html", b"<p>words</p>\n", &[]);
    let views = run(world.sh("work", "find .evid/.text-* -type f -not -path '*/.git/*'"));
    let view = views.out().lines().next().expect("a view was made");
    let way = view.trim_start_matches(".evid/.text-").split('/').next().unwrap();
    assert!(way.parse::<u32>().is_ok(), "{view} does not say in which way it was worked out");
}

// When a folder of stored files has been renamed or doubled by the sync service, every original in
// it is still found by the hash of its bytes and none is reported missing.
#[test]
fn e169_a_renamed_or_doubled_folder_loses_nothing() {
    for change in ["mv", "cp -R"] {
        let world = project();
        let cites: Vec<String> =
            (0..3).map(|n| store(&world, &format!("f{n}"), &[n], &["--in", "batch"])).collect();
        let line = format!("{change} .evid/batch '.evid/batch (conflicted copy)'");
        assert_eq!(run(world.sh("work", &line)).end, End::Exit(0));
        let checked = ok(&world, &["check", "--json"]);
        let is_moved = |thing: &Value| thing["bytes"] == "moved";
        assert!(things(&checked).iter().all(is_moved), "{change} {checked:?}");
        for (n, cite) in cites.iter().enumerate() {
            assert_eq!(ok(&world, &["cat", cite]).stdout, [n as u8], "{change} {cite}");
        }
    }
}

// the files and folders the tool itself has added number far fewer than the looks (the design
// states the number per look and per new original), every look can still be found with its time,
// and the same holds with plain folders and no program.
#[test]
fn e170_forty_looks_add_a_handful_of_files() {
    let world = project();
    let day = |n: u32| format!("2020-{:02}-{:02}", 1 + n / 28, 1 + n % 28);
    store(&world, "page.txt", b"version 0\n", &["--in", "p", "--when", &day(0)]);
    let entries = |w: &World| w.listing("work/.evid").lines().count();
    let after_one = entries(&world);
    for n in 1..40 {
        let body = format!("version {}\n", n / 10);
        store(&world, "page.txt", body.as_bytes(), &["--in", "p", "--when", &day(n)]);
    }
    assert_eq!(entries(&world), after_one + 3, "{}", world.listing("work/.evid"));
    let notes = run(world.sh("work", "cat .evid/p/notes.*.jsonl"));
    for n in 0..40 {
        assert!(notes.out().contains(&format!("\"when\":\"{}\"", day(n))), "{n}");
    }
}

// The tool's description says plainly that stored content is not looked through for secrets, and no
// answer says or implies that content is clean.
#[test]
fn e213_the_description_speaks_of_secrets_and_no_answer_calls_content_clean() {
    let world = project();
    let help = ok(&world, &["--help"]);
    assert!(help.out().contains("secrets"), "{help:?}");
    let key = ["pass", "word = ", "example-only"].concat();
    world.write("work/key.txt", key.as_bytes());
    // The path of this world holds the name of the test.
    let here = world.path("work").display().to_string();
    for words in [&["add", "key.txt"][..], &["check"], &["ls"], &["add", "key.txt", "--json"]] {
        let said = ok(&world, words);
        let all = [said.out(), said.err()].concat().replace(&key, "").replace(&here, "");
        for claim in ["clean", "safe", "no secret"] {
            assert!(!all.to_lowercase().contains(claim), "{claim}: {said:?}");
        }
    }
}

// and the written way to check hashes without the program names, for each of those systems, tools
// that the system really ships with.
#[test]
fn e902_the_systems_own_hash_tool_gives_the_digits_in_the_name() {
    let world = project();
    let cite = store(&world, "a.txt", b"a\n", &[]);
    let line = format!("{SHA}; $H '{cite}' | cut -c1-16");
    let said = run(world.sh("work", &line));
    assert!(cite.contains(said.out().trim_end()) && said.out().len() == 17, "{said:?}");
}
