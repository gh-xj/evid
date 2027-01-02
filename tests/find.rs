//! Questions about finding: by word, by address, by the folders alone.
#![cfg(test)]

mod common;

use common::{End, Said, Stop, World, drive, run};
use serde_json::Value;
use std::fs;
use std::time::Duration;

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`.
fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

/// Runs evid in `work` and fails the test if it has not ended after a short while.
fn bounded(world: &World, words: &[&str]) -> Said {
    drive(world.evid("work", words), b"", &Stop::Never, Duration::from_secs(2))
}

/// Writes the file in `work`, stores it in the place and gives the line that was printed.
fn keep(world: &World, place: &str, file: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/{file}"), bytes);
    let said = evid(world, &["add", file, "--in", place]);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().lines().next().unwrap().to_owned()
}

fn list(said: &Said, key: &str) -> Vec<Value> {
    said.json()[key].as_array().unwrap_or_else(|| panic!("no {key}: {said:?}")).clone()
}

fn text<'a>(thing: &'a Value, key: &str) -> &'a str {
    thing[key].as_str().unwrap_or_else(|| panic!("no {key}: {thing}"))
}

fn search(world: &World, words: &str) -> Said {
    evid(world, &["search", words, "--json"])
}

/// The names of the originals that a search found with nothing loosened, in the order given.
fn hits(said: &Said) -> Vec<String> {
    let things = list(said, "things");
    let whole = things.iter().filter(|t| t["loosened"] == "");
    whole.map(|t| text(t, "name").to_owned()).collect()
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

/// A letter with one attached PDF, whose words are only in the encoded bytes.
fn letter_with_attachment() -> String {
    let head = "From: ana@example.org\nSubject: forms\nMIME-Version: 1.0\n\
                Content-Type: multipart/mixed; boundary=XX\n\n";
    let body = "--XX\nContent-Type: text/plain\n\nPlease see attached.\n";
    // "%PDF-1.4\nwidgetword\n" in base64.
    let part = "--XX\nContent-Type: application/pdf; name=\"form-b.pdf\"\n\
                Content-Disposition: attachment; filename=\"form-b.pdf\"\n\
                Content-Transfer-Encoding: base64\n\nJVBERi0xLjQKd2lkZ2V0d29yZAo=\n--XX--\n";
    format!("{head}{body}{part}")
}

// One question by word over everything stored, bodies of messages and names of attachments
// included, returns each hit with the time it came in and a line to cite it by
#[test]
fn e066_an_attachment_is_found_by_its_name_with_the_time_and_a_line_to_cite() {
    let world = world();
    let cite = keep(&world, "T-1", "letter.eml", letter_with_attachment().as_bytes());

    for words in ["form-b", "see attached"] {
        let found = search(&world, words);
        assert_eq!(found.end, End::Exit(0), "{words}: {found:?}");
        let thing = list(&found, "things")[0].clone();
        assert!(text(&thing, "cite").starts_with(&cite), "{found:?}");
        assert!(text(&thing, "at").starts_with("20"), "{found:?}");
    }
}

// and states which parts it did not search.
#[test]
fn e066_words_that_are_only_inside_an_attachment_are_not_answered_with_a_bare_no() {
    let world = world();
    keep(&world, "T-1", "letter.eml", letter_with_attachment().as_bytes());
    assert_eq!(search(&world, "form-b").end, End::Exit(0));

    let found = search(&world, "widgetword");

    // It says how many attachments nobody looked into, as it says so of pictures.
    let said = list(&found, "say")[0].to_string();
    assert!(said.contains("parts not read: 1"), "{found:?}");
}

// and states which parts it did not search.
#[test]
fn e066_an_original_that_cannot_be_read_is_named_as_not_searched() {
    let world = world();
    keep(&world, "T-1", "open.txt", b"apple here\n");
    let locked = keep(&world, "T-1", "locked.txt", b"apple there\n");
    assert!(list(&search(&world, "apple"), "missed").is_empty());
    world.set_mode(&format!("work/{locked}"), 0o000);

    let found = search(&world, "apple");
    let none = search(&world, "there");

    assert_eq!(hits(&found), ["open.txt"], "{found:?}");
    let missed = list(&found, "missed");
    assert!(missed.iter().any(|m| locked.ends_with(text(m, "what"))), "{found:?}");
    assert_eq!(none.end, End::Exit(3), "{none:?}");
}

/// The visible plain files of a place that are not originals: what a file browser shows.
fn overview(world: &World, place: &str) -> Vec<String> {
    let listing = world.listing(&format!("work/.evid/{place}"));
    let visible = listing.lines().filter(|name| !name.starts_with('.') && !name.ends_with('/'));
    let notes = visible.filter(|name| name.starts_with("notes."));
    let read = |name: &str| fs::read_to_string(world.path(&format!("work/.evid/{place}/{name}")));
    notes
        .flat_map(|name| read(name).unwrap().lines().map(str::to_owned).collect::<Vec<_>>())
        .filter(|line| !line.is_empty())
        .collect()
}

// can tell from folder names and one plain text overview, for each stored batch, which matter it
// belongs to, what it holds, when it came, from where, who stored it
#[test]
fn e069_the_folder_of_a_matter_tells_what_came_when_from_where_and_by_whom() {
    let world = world();
    for (place, name, from) in [
        ("receipts-T-12", "taxi.txt", "https://example.org/taxi"),
        ("visa-T-13", "form.txt", "desk of bo"),
    ] {
        world.write(&format!("work/{name}"), name.as_bytes());
        let mut add = world.evid("work", ["add", name, "--in", place, "--from", from]);
        add.env("EVID_BY", "ana");
        let said = run(add);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        let path = said.out().trim().to_owned();
        assert!(world.path(&format!("work/{path}")).is_file(), "{path}");

        let lines = overview(&world, place);

        let file = path.rsplit('/').next().unwrap();
        let line = lines.iter().find(|line| line.contains(file)).unwrap();
        for told in [name, from, "\"ana\"", "\"at\":\"20"] {
            assert!(line.contains(told), "{told} is not in {line}");
        }
    }
}

// and whether a file is an original or the trace of a failed run.
#[test]
fn e069_every_file_that_a_failed_run_left_is_told_from_an_original() {
    let world = world();
    keep(&world, "T-12", "good.txt", b"good\n");
    let script = "echo out; echo err >&2; exit 1";
    let words = ["add", "--in", "T-12", "--name", "run.txt", "--", "sh", "-c", script];
    assert_eq!(evid(&world, &words).end, End::Exit(3));
    let listing = world.listing("work/.evid/T-12");
    let plain =
        |name: &&str| !name.starts_with('.') && !name.ends_with('/') && !name.starts_with("notes.");
    let files: Vec<&str> = listing.lines().filter(plain).collect();
    let traces: Vec<&str> = files.iter().copied().filter(|f| f.starts_with("run")).collect();
    assert_eq!((files.len(), traces.len()), (3, 2), "{listing}");
    let lines = overview(&world, "T-12");

    for file in files {
        let named = format!("\"file\":\"T-12/{file}\"");
        let line = lines.iter().find(|line| line.contains(&named)).unwrap();
        let says = file.contains("EXIT1") || line.contains("\"exit\":1");
        assert_eq!(says, traces.contains(&file), "{file}: {line}");
    }
}

/// Puts a pipe, a socket and a link to a device into this folder of the world.
fn odd_things(world: &World, folder: &str) {
    let bind = "socket(S, PF_UNIX, SOCK_STREAM, 0); bind(S, sockaddr_un(q(a-socket))) or die";
    let line = format!(
        "mkfifo .agent-pipe && ln -s /dev/zero a-device && perl -MSocket -e '{bind}' </dev/null"
    );
    let made = run(world.sh(folder, &line));
    assert_eq!(made.end, End::Exit(0), "{made:?}");
}

// ends in bounded time without opening it and lists it as not read under a word that says what it is
#[test]
fn e072_a_check_of_a_folder_names_the_pipe_the_socket_and_the_device_and_ends() {
    let world = world();
    let cite = keep(&world, "T-1", "a.txt", b"apple\n");
    world.write("work/notes/n.md", cite.as_bytes());
    odd_things(&world, "work/notes");

    let said = bounded(&world, &["check", "notes", "--json"]);

    assert_eq!(said.end, End::Exit(0), "{said:?}");
    let say: Vec<String> =
        list(&said, "say").iter().filter_map(|line| line.as_str().map(str::to_owned)).collect();
    for (name, word) in [(".agent-pipe", "pipe"), ("a-socket", "socket"), ("a-device", "device")] {
        let told = say.iter().any(|line| line.contains(name) && line.contains(word));
        assert!(told, "{name}: {said:?}");
    }
    assert_eq!(list(&said, "things").len(), 1, "{said:?}");
}

/// A store with one thing in T-1 and, made by this line of the shell there, something odd.
fn odd_store(line: &str) -> World {
    let world = world();
    keep(&world, "T-1", "a.txt", b"apple\n");
    let made = run(world.sh("work/.evid/T-1", line));
    assert_eq!(made.end, End::Exit(0), "{made:?}");
    world
}

fn both_end_and_find_the_thing(world: &World) {
    let found = bounded(world, &["search", "apple", "--json"]);
    let checked = bounded(world, &["check", "--json"]);
    assert_eq!(hits(&found), ["a.txt"], "{found:?}");
    assert!(checked.out().contains("pipe"), "{checked:?}");
}

// A search or a check over a folder that holds a named pipe, a socket, a device or another
// non-plain file, hidden or not, ends in bounded time without opening it
#[test]
fn e072_a_hidden_and_a_plain_pipe_in_a_place_stop_neither_search_nor_check() {
    both_end_and_find_the_thing(&odd_store("mkfifo .agent-pipe plain-pipe"));
}

// ends in bounded time without opening it
#[test]
fn e072_a_pipe_named_like_an_original_stops_neither_search_nor_check() {
    both_end_and_find_the_thing(&odd_store("mkfifo b.0123456789abcdef.txt"));
}

// ends in bounded time without opening it
#[test]
fn e072_a_pipe_named_like_a_notes_file_stops_neither_search_nor_check() {
    both_end_and_find_the_thing(&odd_store("mkfifo notes.bo@other-0000.jsonl"));
}

/// One answer of the owner as a collector would write it: a line of JSON.
fn answer(question: &str, option: &str, condition: &str) -> String {
    format!(
        "{{\"from\":\"owner\",\"time\":\"2026-05-03T10:00:00Z\",\"question\":\"{question}\",\
         \"options\":[\"1: no\",\"{option}\"],\"chosen\":2,\"condition\":\"{condition}\"}}\n"
    )
}

// A found answer of the owner is shown together with the whole question, the whole text of the
// option chosen and any condition attached, none of it cut off
#[test]
fn e073_words_of_the_option_find_the_answer_with_question_option_and_condition() {
    let world = world();
    let question = "May the nightly job run while ana is away?";
    let option = "2: yes, open it, but only until Friday";
    let condition = "write each run into the log";
    keep(&world, "ans", "w.jsonl", answer(question, option, condition).as_bytes());

    let found = search(&world, "until Friday");

    assert_eq!(hits(&found), ["w.jsonl"], "{found:?}");
    let shown = list(&found, "things")[0].clone();
    for part in [question, option, condition] {
        assert!(text(&shown, "text").contains(part), "{part}: {found:?}");
    }
}

// none of it cut off
#[test]
fn e073_an_answer_too_long_for_a_search_line_is_whole_behind_the_line_that_it_gives() {
    let world = world();
    let question = format!("May it run? {}END-Q", "context ".repeat(200));
    let option = format!("2: {}only until Friday", "detail ".repeat(200));
    let line = answer(&question, &option, "log each run");
    keep(&world, "ans", "w.jsonl", line.as_bytes());

    let found = search(&world, "until Friday");
    let shown = list(&found, "things")[0].clone();
    let opened = evid(&world, &["cat", text(&shown, "cite")]);

    assert_eq!((opened.end, opened.out()), (End::Exit(0), line.as_str()), "{opened:?}");
}

// Asked whether a thing with a given web address or outside id is already held, the answer is yes
// with a line to cite it, or no with a statement of what it looked at, also when the thing lies
// inside a bulk file.
#[test]
fn e075_an_address_and_an_id_inside_a_bulk_file_are_held_and_unknown_ones_are_not() {
    let world = world();
    world.write("work/terms.html", b"terms page\n");
    let from = "https://example.org/terms";
    let added = evid(&world, &["add", "terms.html", "--in", "web", "--from", from]);
    assert_eq!(added.end, End::Exit(0), "{added:?}");
    let bulk = b"{\"id\":\"MSG-0099\",\"text\":\"hi\"}\n{\"id\":\"MSG-0100\",\"text\":\"ho\"}\n";
    keep(&world, "mail", "bulk.jsonl", bulk);

    for (asked, name) in [(from, "terms.html"), ("MSG-0099", "bulk.jsonl")] {
        let found = search(&world, asked);
        assert_eq!((found.end, hits(&found)), (End::Exit(0), vec![name.to_owned()]), "{found:?}");
        assert!(text(&list(&found, "things")[0], "cite").contains(".evid/"), "{found:?}");
    }
    for asked in ["https://example.org/privacy", "MSG-0555"] {
        let found = search(&world, asked);
        assert_eq!((found.end, hits(&found).len()), (End::Exit(1), 0), "{found:?}");
        assert_eq!(found.json()["store"], ".evid", "{found:?}");
        assert!(!list(&found, "say").is_empty(), "{found:?}");
    }
}

// Asked whether a thing with a given web address or outside id is already held, the answer is yes
// with a line to cite it, or no
#[test]
fn e075_an_address_that_only_begins_a_held_one_is_not_held() {
    let world = world();
    world.write("work/old.html", b"old terms\n");
    let held = "https://example.org/terms-old";
    let added = evid(&world, &["add", "old.html", "--in", "web", "--from", held]);
    assert_eq!(added.end, End::Exit(0), "{added:?}");
    assert_eq!(search(&world, held).end, End::Exit(0));

    let found = search(&world, "https://example.org/terms");

    assert_eq!((found.end, hits(&found).len()), (End::Exit(1), 0), "{found:?}");
}

// When more than one answer of the owner matches a question they are shown from all windows in
// order of time, each with its window
#[test]
fn e076_both_windows_are_shown_by_the_time_of_the_answer_not_of_the_storing() {
    let world = world();
    let line = |time: &str, answer: &str| {
        format!(
            "{{\"from\":\"owner\",\"time\":\"{time}\",\"question\":\"open the port?\",\
             \"answer\":\"{answer}\"}}\n"
        )
    };
    // The later one is stored first; and by the clock on the wall it looks like the earlier day.
    let later = line("2026-05-04T23:00:00-08:00", "no, wait");
    let earlier = line("2026-05-05T02:00:00+00:00", "yes, open it");
    keep(&world, "chat", "window-b.jsonl", later.as_bytes());
    keep(&world, "chat", "window-a.jsonl", earlier.as_bytes());
    let between = line("2026-05-05T05:00:00+00:00", "ask me tomorrow");
    keep(&world, "other", "window-c.jsonl", between.as_bytes());

    let found = search(&world, "open the port");

    let windows = ["window-b.jsonl", "window-c.jsonl", "window-a.jsonl"];
    assert_eq!(hits(&found), windows, "newest first: {found:?}");
    for (thing, name) in list(&found, "things").iter().zip(["window-b", "window-c", "window-a"]) {
        assert!(text(thing, "cite").contains(name), "{found:?}");
    }
}

/// Chinese in a text file, and the same as escaped code points in a data file.
fn chinese(world: &World) {
    keep(world, "zh", "note.txt", "先不要改这份清单\n".as_bytes());
    let escaped = br#"{"text":"\u5148\u4e0d\u8981\u6539\u8fd9\u4efd\u6e05\u5355"}"#;
    keep(world, "zh", "data.json", escaped);
}

// A phrase of Chinese, or of Chinese and English mixed, typed with or without spaces, is found
// wherever those characters stand in that order in the readable text of a stored thing, also where
// the stored bytes hold them as escaped code points
#[test]
fn e078_chinese_with_a_blank_is_found_in_the_note_and_in_the_escaped_data() {
    let world = world();
    chinese(&world);
    keep(&world, "zh", "other.txt", "清单这份改要不先\n".as_bytes());

    for words in ["不要改 这份清单", "不要改这份清单"] {
        let found = search(&world, words);
        assert_eq!(found.end, End::Exit(0), "{words}: {found:?}");
        assert_eq!(sorted(hits(&found)), ["data.json", "note.txt"], "{words}: {found:?}");
    }
}

// A phrase of Chinese, or of Chinese and English mixed, typed with or without spaces, is found
// wherever those characters stand in that order in the readable text of a stored thing
#[test]
fn e078_mixed_text_typed_without_blanks_is_found_where_it_stands_with_them() {
    let world = world();
    keep(&world, "zh", "mix.txt", "请改 config 文件里的端口\n".as_bytes());
    assert_eq!(hits(&search(&world, "改 config 文件")), ["mix.txt"]);

    let found = search(&world, "改config文件");

    assert_eq!((found.end, hits(&found)), (End::Exit(0), vec!["mix.txt".to_owned()]), "{found:?}");
}

// A phrase of Chinese, or of Chinese and English mixed, typed with or without spaces, is found
// wherever those characters stand in that order in the readable text of a stored thing
#[test]
fn e078_mixed_text_typed_with_blanks_is_found_where_it_stands_without_them() {
    let world = world();
    keep(&world, "zh", "mix.txt", "请改log目录里的东西\n".as_bytes());
    assert_eq!(hits(&search(&world, "改log目录")), ["mix.txt"]);

    let found = search(&world, "改 log 目录");

    assert_eq!((found.end, hits(&found)), (End::Exit(0), vec!["mix.txt".to_owned()]), "{found:?}");
}

// and an empty answer names the form of the question that was actually searched.
#[test]
fn e078_an_empty_answer_names_what_was_searched() {
    let world = world();
    chinese(&world);

    let found = search(&world, "苹果香蕉");

    assert_eq!((found.end, list(&found, "things").len()), (End::Exit(1), 0), "{found:?}");
    assert!(list(&found, "say")[0].to_string().contains("苹果香蕉"), "{found:?}");
}

const SENTENCE: &str = "Your request was closed on 3 May";

/// The four ways to the words of a stored thing: searched, quoted, checked, read.
fn four_agree(world: &World, name: &str, cite: &str) {
    let found = search(world, SENTENCE);
    assert!(hits(&found).contains(&name.to_owned()), "{name}: {found:?}");
    let quoted = evid(world, &["add", name, "--in", "page", "--quote", SENTENCE]);
    assert_eq!(quoted.end, End::Exit(0), "{quoted:?}");
    let checked = evid(world, &["check", &format!("{cite} \"{SENTENCE}\""), "--json"]);
    assert_eq!(list(&checked, "things")[0]["words"], "there", "{checked:?}");
    let shown = evid(world, &["cat", cite, "--text"]);
    assert!(shown.out().contains(SENTENCE), "{shown:?}");
}

// For a stored page, letter or PDF whose bytes hide the words (markup, an encoded body, escaped
// characters), a sentence that a person sees when opening it is found by the search, confirmed by
// the check of expected words and by the check of a quote, and shown when the thing is read, all
// four from one worked-out text that can be thrown away and made again from the stored bytes alone
#[test]
fn e079_an_encoded_letter_a_page_and_escaped_data_are_read_the_same_four_ways() {
    let world = world();
    // "Your request was closed on 3 May\n" in base64.
    let letter = "From: ana@example.org\nSubject: n\nContent-Type: text/plain\n\
                  Content-Transfer-Encoding: base64\n\n\
                  WW91ciByZXF1ZXN0IHdhcyBjbG9zZWQgb24gMyBNYXkK\n";
    let page = "<p>Your <span>request</span> was&#32;closed on <b>3</b> May</p>\n";
    let data = "{\"body\":\"Your request was clo\\u0073ed on 3 May\"}\n";
    for (name, bytes) in [("letter.eml", letter), ("page.html", page), ("data.json", data)] {
        assert!(!bytes.contains(SENTENCE), "{name} hides the words");
        let cite = keep(&world, "page", name, bytes.as_bytes());
        four_agree(&world, name, &cite);
        fs::remove_dir_all(world.path("work/.evid/.text-4")).unwrap();
        four_agree(&world, name, &cite);
        // and an agent without the program finds the same sentence by a plain text search
        let line = format!("grep -rl '{SENTENCE}' .evid/.text-4 </dev/null");
        let plain = run(world.sh("work", &line));
        assert!(plain.out().contains(cite.trim_start_matches(".evid/")), "{plain:?}");
    }
}

// a sentence that a person sees when opening it is found by the search
#[test]
fn e079_the_codes_of_a_terminal_in_one_message_hide_none() {
    let world = world();
    let log = "{\"body\":\"caf\\u00e9 open\"}\n{\"body\":\"\u{1b}[31mclosed\"}\n";
    keep(&world, "log", "run.jsonl", log.as_bytes());
    for words in ["café open", "closed"] {
        let found = search(&world, words);
        assert_eq!(hits(&found), ["run.jsonl"], "{words}: {found:?}");
    }
}

/// Two numbers of a list may look like one that is grouped, `17,230`. A copy of the words has no
/// marks between them, and the search goes by that copy to the lines of the original.
#[test]
fn numbers_of_a_list_in_data_are_found_one_by_one_whether_escapes_hide_words_or_not() {
    for note in ["a table", "caf\\u00e9"] {
        let world = world();
        let lines: String = (0..40)
            .map(|line| {
                let last = 400 + line;
                format!(
                    "{{\"note\": \"{note}\", \"counts\": [17,230,{last}], \"sum\": \"9,{last}\"}}\n"
                )
            })
            .collect();
        let cite = keep(&world, "chat", "counts.jsonl", lines.as_bytes());

        for (words, line) in [("407", 8), ("17,230,407", 8), ("439", 40), ("9,412", 13)] {
            let found = search(&world, words);
            let cites: Vec<Value> = list(&found, "things");
            let cites: Vec<&str> =
                cites.iter().filter_map(|thing| thing["cite"].as_str()).collect();
            assert_eq!(cites, [format!("{cite}#{line}")], "{words}: {found:?}");
        }
        assert_eq!(search(&world, "9412").end, End::Exit(1));
    }
}

// a sentence that a person sees when opening it is found by the search
#[test]
fn e079_data_with_two_bytes_a_letter_is_found() {
    let world = world();
    let data: Vec<u16> = "\u{feff}{\"body\":\"caf\\u00e9 open\"}\n".encode_utf16().collect();
    let data: Vec<u8> = data.into_iter().flat_map(u16::to_le_bytes).collect();
    keep(&world, "log", "wide.jsonl", &data);
    let found = search(&world, "café open");
    assert_eq!(hits(&found), ["wide.jsonl"], "{found:?}");
}

// all four from one worked-out text that can be thrown away and made again from the stored bytes
// alone
#[test]
fn e079_a_worked_out_text_that_was_changed_is_named_and_made_again() {
    let page = "<p>Your request was closed</p>\n<p>on 3&#32;May</p>\n";
    let data = "{\"body\":\"clo\\u0073ed\"}\n{\"body\":\"on 3 May\"}\n";
    for (name, bytes) in [("page.html", page), ("data.jsonl", data)] {
        let world = world();
        let cite = keep(&world, "page", name, bytes.as_bytes());
        let copy = format!(".text-4/{}.txt", cite.trim_start_matches(".evid/"));
        let path = format!("work/.evid/{copy}");
        let named = |said: &Said| {
            let things = list(said, "things").into_iter();
            things
                .filter(|thing| thing["file"] == *copy)
                .map(|thing| thing["bytes"].clone())
                .collect::<Vec<_>>()
        };
        assert!(named(&evid(&world, &["check", "--json"])).is_empty());

        world.set_mode(&path, 0o600);
        world.write(&path, b"closed\n");
        let checked = evid(&world, &["check", "--json"]);
        assert_eq!(named(&checked), ["damaged"], "{checked:?}");

        fs::remove_file(world.path(&path)).unwrap();
        let found = search(&world, "on 3 May");
        assert_eq!(hits(&found), [name], "{found:?}");
        assert!(named(&evid(&world, &["check", "--json"])).is_empty());
    }
}

// and an agent without the program finds the same sentence by a plain text search over the folders,
// or the written layout says which stored things such a search cannot reach.
#[test]
fn e079_a_page_with_a_non_breaking_space_is_reached_by_a_plain_text_search() {
    let world = world();
    let page = b"<p>Your request was closed on 3&nbsp;May</p>\n";
    keep(&world, "page", "page.html", page);
    assert_eq!(hits(&search(&world, SENTENCE)), ["page.html"]);

    let line = format!("grep -r '{SENTENCE}' .evid/.text-4 </dev/null");
    let plain = run(world.sh("work", &line));

    assert_eq!(plain.end, End::Exit(0), "{plain:?}");
}

// where no text can be worked out the answer is 'could not read', never 'absent'
#[test]
fn e079_of_a_picture_the_words_could_not_be_looked_for_and_are_never_absent() {
    let world = world();
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0";
    let cite = keep(&world, "scan", "scan.png", picture);
    let plain = keep(&world, "scan", "seen.txt", b"something else\n");

    let quote = format!("\"{SENTENCE}\"");
    let checked = evid(&world, &["check", &format!("{cite} {quote}"), "--json"]);
    let absent = evid(&world, &["check", &format!("{plain} {quote}"), "--json"]);
    let added = evid(&world, &["add", "scan.png", "--in", "scan", "--quote", SENTENCE]);
    let shown = evid(&world, &["cat", &cite, "--text"]);

    assert_eq!(list(&absent, "things")[0]["words"], "absent", "{absent:?}");
    assert_eq!(list(&checked, "things")[0]["words"], "could not look", "{checked:?}");
    assert_eq!((checked.end, added.end), (End::Exit(3), End::Exit(3)), "{added:?}");
    assert_eq!((shown.end, shown.out()), (End::Exit(3), ""), "{shown:?}");
}

#[test]
fn the_sender_and_the_day_that_are_asked_for_are_those_of_one_hand_over() {
    let world = world();
    world.write("work/a.txt", b"alpha\n");
    for (from, when) in [("web", "2020-01-01"), ("mail", "2021-05-05")] {
        let said = evid(&world, &["add", "a.txt", "--in", "p", "--from", from, "--when", when]);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let asked = |from: &str, when: &str| {
        let said = evid(&world, &["search", "alpha", "--from", from, "--when", when]);
        (said.end, said.out().to_owned())
    };
    for (from, when) in [("web", "2020-01-01"), ("mail", "2021-05-05")] {
        assert_eq!(asked(from, when).0, End::Exit(0), "{from} {when}");
    }
    // The row of the thing tells its last hand-over, so the one that fits is told beside it.
    let (_, first) = asked("web", "2020-01-01");
    assert!(first.contains("it came from web on 2020-01-01"), "{first}");
    assert!(!asked("mail", "2021-05-05").1.contains("it came"));

    let (end, said) = asked("web", "2021-05-05");
    assert_eq!(end, End::Exit(1), "{said}");
    assert!(said.contains("[at another time]") && said.contains("[from somebody else]"), "{said}");
}

/// Two lines that meet where a part of a long text ends, each of them long enough to reach out
/// of what is read twice.
#[test]
fn a_phrase_over_two_lines_is_found_once_wherever_a_part_of_the_text_ends() {
    let world = world();
    let part = 4 << 20;
    for (name, before, long) in [("a", part - 6, 20_000), ("b", part - 4100, 3), ("c", part, 6000)]
    {
        let filler = "y".repeat(4999) + "\n";
        let mut text = filler.repeat((before - long) / 5000);
        text.push_str(&"z".repeat(before - text.len() - 6));
        text.push_str(&format!(" alpha\nbravo {}\nalpha bravo\n", "x".repeat(long)));
        text.push_str(&filler.repeat(900));
        text.push_str("omega alpha\nbravo\n");
        let cite = keep(&world, "p", &format!("{name}.txt"), text.as_bytes());
        let found = evid(&world, &["search", "alpha bravo", "--in", &cite, "--json"]);
        assert_eq!(found.end, End::Exit(0), "{name}: {found:?}");
        assert_eq!(list(&found, "things").len(), 3, "{name}");
    }
}

#[test]
fn a_time_that_names_its_zone_is_one_moment_and_what_evid_prints_is_understood() {
    let world = world();
    world.write("work/a.txt", b"alpha\n");
    for (place, when) in [("west", "2021-05-03 09:15-08:00"), ("east", "2021-05-03 09:15+02:00")] {
        let said = evid(&world, &["add", "a.txt", "--in", place, "--when", when]);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let found = |when: &str| {
        let said = evid(&world, &["search", "--when", when, "--json"]);
        let hits = list(&said, "things");
        let hits = hits.iter().filter(|hit| hit["loosened"] == "");
        let place = |cite: &str| cite.split('/').nth(1).unwrap().to_owned();
        hits.map(|hit| place(hit["cite"].as_str().unwrap())).collect::<Vec<_>>()
    };
    // Without a zone it is what the clock showed there.
    assert_eq!(found("2021-05-03 09:15"), ["west", "east"]);
    assert_eq!(found("2021-05-03 09:15-08:00"), ["west"]);
    assert_eq!(found("2021-05-03T07:15Z"), ["east"]);
    assert_eq!(found("2021-05-03T07:00Z..2021-05-03 17:15:59+00:00"), ["west", "east"]);
    assert_eq!(found("2021-05-03T07:16Z..2021-05-03T17:14Z"), [""; 0]);
}

/// `pdftotext` reads the columns of a page one after the other, and with `-layout` line by line.
#[test]
fn a_row_of_a_table_in_a_pdf_is_found_and_so_is_a_sentence_over_two_lines() {
    let world = world();
    world.write(
        "work/bin/pdftotext",
        b"#!/bin/sh\ncase \"$*\" in\n\
          *-layout*) printf 'Terms that go over\\ntwo lines.\\n  Gold card      $95\\n  Blue   $0\\f' ;;\n\
          *) printf 'Terms that go over\\ntwo lines.\\n\\nGold card\\n\\nBlue\\n\\n$95\\n\\n$0\\n' ;;\nesac\n",
    );
    world.set_mode("work/bin/pdftotext", 0o755);
    world.write("work/fees.pdf", b"%PDF-1.4\n\0\0\0\0\n");
    let sh = |line: &str| run(world.sh("work", &format!("PATH=$PWD/bin:$PATH; {line}")));
    let cite = sh("evid add fees.pdf --in p").out().trim().to_owned();
    for words in ["Gold card $95", "Blue $0", "go over two lines."] {
        let said = sh(&format!("evid check '{cite}' '{words}'"));
        assert_eq!(said.end, End::Exit(0), "{words}: {said:?}");
    }
    assert_eq!(sh(&format!("evid check '{cite}' 'Gold card $0'")).end, End::Exit(1));
    let found = sh("evid search gold '$95' --json");
    assert_eq!((found.end, list(&found, "things").len()), (End::Exit(0), 1), "{found:?}");
    // The next version of it may read the page in another way: nobody changed the view.
    world.write("work/bin/pdftotext", b"#!/bin/sh\necho Gold card, 95 dollars\n");
    let checked = sh("evid check --json");
    assert!(list(&checked, "things").is_empty(), "{checked:?}");
}

/// Who asks what happened on a day means the version of that day, not only what is the newest
/// now: an export that came every day was left out of the answer.
#[test]
fn a_day_that_is_asked_for_finds_the_version_of_that_day() {
    let world = world();
    for (day, fee) in [("03", "41"), ("04", "42"), ("04", "43"), ("05", "44")] {
        world.write("work/fees.txt", format!("the fee is {fee}\n").as_bytes());
        let when = format!("2025-05-{day}");
        let said = evid(&world, &["add", "fees.txt", "--in", "T-1", "--when", &when]);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
    let lines = |words: &[&str]| -> Vec<String> {
        let said = evid(&world, words);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
        list(&said, "things").iter().map(|thing| text(thing, "text").to_owned()).collect()
    };
    let of = |when| lines(&["search", "fee", "--when", when, "--json"]);
    assert_eq!(of("2025-05-03"), ["the fee is 41"]);
    assert_eq!(of("2025-05-04"), ["the fee is 43"], "of two on that day the newer one");
    assert_eq!(of("2025-05-03..2025-05-04"), ["the fee is 43"]);
    assert_eq!(of("2025-05-05"), ["the fee is 44"]);
    assert_eq!(lines(&["search", "fee", "--json"]), ["the fee is 44"], "no day: the newest");
}

/// A sentence that goes over a line end is cited by all its lines, so that the citation holds it.
#[test]
fn a_phrase_over_line_ends_is_cited_by_the_lines_from_its_first_to_its_last() {
    let world = world();
    let waived = b"Your fee\nYour annual\nfee is waived,\nsays Ann. The fee\nis 40.\n";
    let waived = keep(&world, "p", "n.txt", waived);
    let rows = b"item,note\nlease,annual\nfee,\"is\npaid\"\nend,x\n";
    let rows = keep(&world, "p", "t.csv", rows);
    for (cite, words, lines) in [
        (&waived, "annual fee is waived", "#2-3"),
        (&waived, "Your annual fee is waived, says", "#2-4"),
        (&waived, "fee is 40.", "#4-5"),
        (&waived, "is waived", "#3"),
        (&rows, "annual fee", "#2-4"),
    ] {
        let phrase = format!("\"{words}\"");
        let said = evid(&world, &["search", &phrase, "--in", cite, "--json"]);
        let found = list(&said, "things");
        let cites: Vec<&str> = found.iter().map(|hit| text(hit, "cite")).collect();
        assert_eq!(cites, [format!("{cite}{lines}")], "{words}: {said:?}");
        assert!(text(&found[0], "text").contains(words), "{words}: {said:?}");
        let said = evid(&world, &["check", &format!("{}{lines} {phrase}", cite)]);
        assert_eq!(said.end, End::Exit(0), "{said:?}");
    }
}

/// That a search works is shown by a word which it finds. A log begins with a time, of whose
/// numbers none is a word by itself: there it is one behind them.
#[test]
fn in_a_log_of_which_each_line_begins_with_a_time_a_search_can_say_no() {
    let world = world();
    keep(&world, "T-1", "a.log", &b"2031-05-03 09:00:00 INFO worker ready\n".repeat(3));
    let said = evid(&world, &["search", "heron"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert!(said.out().contains("does find \"info\""), "{said:?}");

    // Of a log of numbers alone it is the one that is no part of the time.
    keep(&world, "T-2", "b.log", &b"2031-05-03 09:00:00 17\n".repeat(3));
    let said = evid(&world, &["search", "heron", "--in", "T-2"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
    assert!(said.out().contains("does find \"17\""), "{said:?}");
}

/// A no shows that word and the words asked for as a reader sees them, in any script; and of a table
/// of numbers it is one of these.
#[test]
fn a_no_shows_words_of_any_script_and_of_a_table_of_numbers() {
    let asked = "বাংলা";
    for (name, text, word) in [("a.txt", "ভাষা\n", "ভাষা"), ("b.csv", "1200,2000\n30,40\n", "1200")]
    {
        let world = world();
        keep(&world, "T-1", name, text.as_bytes());
        for (command, all) in [("search", &[asked, word][..]), ("ls", &[asked])] {
            let said = evid(&world, &[command, asked]);
            assert_eq!(said.end, End::Exit(1), "{name}: {said:?}");
            let said_all = [said.out(), said.err()].concat();
            let is_shown = |word: &&str| said_all.contains(&format!("\"{word}\""));
            assert!(all.iter().all(is_shown), "{name}: {said:?}");
        }
    }
}

/// Data may write each letter as `\u5df2`. The word that shows that a search works is one that a
/// reader sees of it.
#[test]
fn in_data_that_escapes_each_letter_a_search_can_say_no() {
    let world = world();
    keep(&world, "T-1", "a.json", br#"["\u5df2\u7ecf\u652f\u4ed8\uff0c\u672a\u9000"]"#);
    let said = evid(&world, &["search", "heron"]);
    assert_eq!(said.end, End::Exit(1), "{said:?}");
}

/// Where nothing at all is of that day or from there, the word that shows that a search works was
/// found without asking for it: the answer does not claim more.
#[test]
fn a_no_says_without_which_condition_something_is_found() {
    let world = world();
    world.write("work/a.txt", b"The deposit is paid.\n");
    let said =
        evid(&world, &["add", "a.txt", "--in", "T-1", "--when", "2021-05-01", "--from", "me"]);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    for (asked, named) in [
        (&["--when", "2020-01-01"][..], &["--when"][..]),
        (&["--when", "2021-05-01"], &["--when"]),
        (&[], &[]),
    ] {
        let said = evid(&world, &[&["search", "heron"], asked].concat());
        assert_eq!(said.end, End::Exit(1), "{said:?}");
        let first = said.out().lines().next().unwrap();
        let (_, why) = first.split_once("the same search").unwrap();
        assert_eq!(why.contains("without"), !named.is_empty(), "{first}");
        assert!(named.iter().all(|flag| why.contains(flag)), "{first}");
    }
}

/// Without words a search lists the lines that tell when or from whom; of the others it says how
/// many there are. The mark of the encoding before the first line hides nothing in it.
#[test]
fn lines_that_tell_neither_a_time_nor_a_sender_are_counted() {
    let world = world();
    let lines =
        "\u{feff}{\"from\":\"ida\",\"text\":\"one\"}\n{\"text\":\"two\"}\n\n{\"text\":\"three\"}\n";
    keep(&world, "chat", "a.jsonl", lines.as_bytes());
    keep(&world, "plain", "b.txt", b"one\ntwo\n");
    for (place, shown, is_said) in [("chat", 1, true), ("plain", 1, false)] {
        let said = evid(&world, &["search", "--in", place]);
        let (cites, _) = shown_of(&said);
        assert_eq!((said.end, cites.len()), (End::Exit(0), shown), "{said:?}");
        let all = [said.out(), said.err()].concat();
        assert_eq!(all.contains("no time and no sender: 2"), is_said, "{said:?}");
    }
}

/// Runs evid in `work` as a person does, and gives the citations of the lines it shows, in their
/// order, and its first sentence.
fn shown(world: &World, words: &[&str]) -> (Vec<String>, String) {
    shown_of(&evid(world, words))
}

fn shown_of(said: &Said) -> (Vec<String>, String) {
    let cites = said.out().lines().filter(|line| line.starts_with(".evid/"));
    let cites = cites.map(|line| line.split_whitespace().next().unwrap().to_owned()).collect();
    (cites, said.out().lines().next().unwrap_or_default().to_owned())
}

/// A record of the windows on a screen, in three files of thirty lines each, and older than
/// those a letter and a table with one line each: all of them speak of the harbor.
fn a_busy_record(world: &World) {
    for day in 1..=3 {
        let line = |n: u32| {
            let time = format!("2025-05-0{day}T{:02}:{:02}:00Z", 9 + n / 10, n % 10);
            format!("{{\"time\":\"{time}\",\"title\":\"harbor, window {n}\"}}\n")
        };
        let lines: String = (0..30).map(line).collect();
        keep(world, "screen", &format!("screen-{day}.jsonl"), lines.as_bytes());
    }
    let letter = "From: ana@example.org\nDate: Wed, 2 Apr 2025 10:00:00 +0000\n\nThe harbor fee.\n";
    keep(world, "mail/fees", "letter.eml", letter.as_bytes());
    world.write("work/fee-table.csv", b"harbor,40\npier,20\n");
    let said = evid(world, &["add", "fee-table.csv", "--in", "T-12", "--when", "2019-06-01"]);
    assert_eq!(said.end, End::Exit(0), "{said:?}");
}

fn of<'c>(cites: &'c [String], begins: &str) -> Vec<&'c String> {
    cites.iter().filter(|cite| cite.starts_with(begins)).collect()
}

// Where more lines have the words than are shown, those shown come from each folder of the store
// in turn, and within a folder from each folder and thing in it in turn, of each the newest first
#[test]
fn e913_a_record_that_grows_every_hour_hides_neither_a_letter_nor_a_table() {
    let world = world();
    a_busy_record(&world);

    let (cites, _) = shown(&world, &["search", "harbor"]);

    assert_eq!(cites.len(), 20, "{cites:?}");
    // Of each of the three files its newest six, and all stand in the order of their time.
    for day in 1..=3 {
        let lines: Vec<String> = (25..=30).rev().map(|line| format!("#{line}")).collect();
        let file = of(&cites, &format!(".evid/screen/screen-{day}."));
        let ends = file.iter().zip(&lines).all(|(cite, line)| cite.ends_with(line));
        assert!(file.len() == 6 && ends, "{cites:?}");
    }
    assert!(cites[0].starts_with(".evid/screen/screen-3."), "{cites:?}");
    assert!(cites[18].starts_with(".evid/mail/fees/letter."), "{cites:?}");
    assert!(cites[19].starts_with(".evid/T-12/fee-table."), "{cites:?}");
}

// and within a folder from each folder and thing in it in turn
#[test]
fn e913_many_folders_in_one_hide_nothing_beside_it() {
    let world = world();
    a_busy_record(&world);
    for n in 0..25 {
        keep(&world, &format!("film/v-{n}"), &format!("words-{n}.txt"), b"a harbor at night\n");
    }

    let (cites, _) = shown(&world, &["search", "harbor"]);

    assert_eq!(cites.len(), 20, "{cites:?}");
    assert_eq!(of(&cites, ".evid/mail/fees/letter.").len(), 1, "{cites:?}");
    assert_eq!(of(&cites, ".evid/T-12/fee-table.").len(), 1, "{cites:?}");
    assert_eq!(of(&cites, ".evid/screen/").len(), 9, "{cites:?}");
    assert_eq!(of(&cites, ".evid/film/").len(), 9, "{cites:?}");
}

// the answer says that not all are shown, and how many there are; and a program is given all of
// them, newest first
#[test]
fn e913_the_answer_says_how_many_are_shown_of_how_many_and_a_program_gets_all() {
    let world = world();
    a_busy_record(&world);

    let (_, first) = shown(&world, &["search", "harbor"]);
    let (_, few) = shown(&world, &["search", "harbor", "--in", "mail"]);
    let all = list(&search(&world, "harbor"), "things");

    // Not those of a day or an hour.
    let numbers = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !c.is_ascii_digit() && !":-.+".contains(c));
        words.map(str::to_owned).collect()
    };
    for number in ["92", "20"] {
        assert!(numbers(&first).contains(&number.to_owned()), "no {number}: {first}");
    }
    assert!(!numbers(&few).contains(&"20".to_owned()), "{few}");
    assert_eq!(all.len(), 92);
    let record: Vec<&str> = all.iter().take(90).map(|thing| text(thing, "time")).collect();
    assert!(record.is_sorted_by(|one, next| one >= next), "{record:?}");
    assert!(text(&all[90], "cite").starts_with(".evid/mail/fees/letter."), "{all:?}");
    assert!(text(&all[91], "cite").starts_with(".evid/T-12/fee-table."), "{all:?}");
}

// Where more lines have the words than are shown, those shown come from each folder of the store
// in turn
#[test]
fn e913_where_the_place_has_none_the_best_of_elsewhere_are_not_all_from_one_folder() {
    let world = world();
    a_busy_record(&world);
    keep(&world, "T-13", "note.txt", b"nothing of the kind\n");

    let (cites, _) = shown(&world, &["search", "harbor", "--in", "T-13"]);

    assert_eq!(cites.len(), 5, "{cites:?}");
    assert_eq!(of(&cites, ".evid/mail/fees/letter.").len(), 1, "{cites:?}");
    assert_eq!(of(&cites, ".evid/T-12/fee-table.").len(), 1, "{cites:?}");
}

// A search for the name of a folder or file from which a thing once came, where nothing else has
// that word, names the thing and says that only the path fits; and that is not counted as found.
#[test]
fn e915_the_folder_from_which_a_thing_came_leads_to_it_and_is_no_hit() {
    let world = world();
    world.folder("work/lease-2031");
    let scan = keep(&world, "T-1", "lease-2031/scan.txt", b"3 rooms\n");
    keep(&world, "T-1", "note.txt", b"2 rooms\n");

    let said = search(&world, "lease-2031");

    assert_eq!((said.end, hits(&said)), (End::Exit(1), Vec::new()), "{said:?}");
    let all = list(&said, "things");
    let cites: Vec<&str> = all.iter().map(|thing| text(thing, "cite")).collect();
    assert_eq!(cites, [scan.as_str()], "{said:?}");
    assert!(!text(&all[0], "loosened").is_empty(), "{said:?}");
    // With a word of its text too; and what has the words itself stands alone.
    let both = evid(&world, &["search", "rooms", "lease-2031", "--json"]);
    assert_eq!((both.end, list(&both, "things").len()), (End::Exit(1), 1), "{both:?}");
    let plain = list(&search(&world, "rooms"), "things");
    assert!(plain.len() == 2 && plain.iter().all(|thing| thing["loosened"] == ""), "{plain:?}");
}
