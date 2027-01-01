//! Questions about words that a line of JSON holds packed in a string: base64 or hex of a text,
//! of a letter, of a list of properties, of JSON, or of bytes that nobody here reads.
#![cfg(test)]

mod common;

use common::{End, Said, World, run};
use serde_json::Value;

const SENTENCE: &str = "Your request was closed on 3 May";

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`.
fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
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

fn search(world: &World, words: &str) -> Said {
    evid(world, &["search", words, "--json"])
}

/// The citations of the lines that a search found with nothing loosened.
fn cites(said: &Said) -> Vec<String> {
    let things = list(said, "things");
    let whole = things.iter().filter(|thing| thing["loosened"] == "");
    whole.map(|thing| thing["cite"].as_str().unwrap().to_owned()).collect()
}

/// What a check of these words in that citation says of them, and how it ends.
fn checked(world: &World, cite: &str, words: &str) -> (String, End) {
    let said = evid(world, &["check", &format!("{cite} \"{words}\""), "--json"]);
    let things = list(&said, "things");
    (things[0]["words"].as_str().unwrap().to_owned(), said.end)
}

/// The same signs, each written as its number.
fn as_numbers(signs: &str) -> String {
    signs.bytes().map(|sign| format!("\\u{sign:04X}")).collect()
}

/// Bytes in base64, with `+/` and `=` at the end.
fn base64(bytes: &[u8]) -> String {
    let signs = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let bits =
            three.iter().zip([16, 8, 0]).fold(0, |all, (byte, at)| all | u32::from(*byte) << at);
        for at in [18, 12, 6, 0].into_iter().take(three.len() + 1) {
            out.push(char::from(signs[usize::try_from(bits >> at & 63).unwrap()]));
        }
        out.push_str(&"=".repeat(3 - three.len()));
    }
    out
}

/// The same as an address takes it: `-_` for `+/`, and no `=`.
fn base64_for_addresses(bytes: &[u8]) -> String {
    base64(bytes).replace('+', "-").replace('/', "_").replace('=', "")
}

/// Bytes as a good compression leaves them: no order in them.
fn noise(count: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[0]
    };
    (0..count).map(|_| next()).collect()
}

/// A text as a program on a phone archives it with the kinds of its objects: their names, and
/// the text behind its length, in one byte, or in `0x81` and two.
fn archived(text: &str) -> Vec<u8> {
    let mut bytes = b"\x04\x0bstreamtyped\x81\xe8\x03\x84\x01@\x84\x84\x84\x12NSAttributedString\
                      \x00\x84\x84\x08NSObject\x00\x85\x92\x84\x84\x84\x08NSString\x01\x94\x84\x01+"
        .to_vec();
    let length = u16::try_from(text.len()).unwrap();
    match u8::try_from(length) {
        Ok(short) if short < 0x80 => bytes.push(short),
        _ => bytes.extend([&[0x81], &length.to_le_bytes()[..]].concat()),
    }
    bytes.extend(text.as_bytes());
    bytes.extend(b"\x86\x84\x02iI\x01\x0c\x92\x84\x84\x84\x0cNSDictionary\x00\x94\x84\x01i\x01\x92\x84\
                   \x84\x84\x08NSNumber\x00\x84\x84\x07NSValue\x00\x94\x84\x01*\x84\x99\x99\x00\x86\x86");
    bytes
}

/// An object of a list of properties: its kind (4 bytes, 5 ASCII, 6 UTF-16), its length and
/// what it is.
fn object(kind: u8, count: usize, bytes: &[u8]) -> Vec<u8> {
    let count = u8::try_from(count).unwrap();
    let mut object =
        if count < 15 { vec![kind << 4 | count] } else { vec![kind << 4 | 15, 0x10, count] };
    object.extend(bytes);
    object
}

/// A list of properties (`bplist00`) of these objects, as small as such a list can be.
fn properties(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"bplist00".to_vec();
    let mut offsets = Vec::new();
    for object in objects {
        offsets.push(u8::try_from(bytes.len()).unwrap());
        bytes.extend(object);
    }
    let table = u64::try_from(bytes.len()).unwrap();
    bytes.extend(offsets);
    bytes.extend([0, 0, 0, 0, 0, 0, 1, 1]);
    for number in [u64::try_from(objects.len()).unwrap(), 0, table] {
        bytes.extend(number.to_be_bytes());
    }
    bytes
}

/// A letter from Ann to Ben whose words are in base64, with a form attached.
fn letter(words: &str) -> String {
    let form = [&b"%PDF-1.4\n"[..], &noise(600)].concat();
    format!(
        "From: Ann <ann@example.org>\r\nTo: Ben <ben@example.org>\r\n\
         Date: Mon, 2 Nov 2026 09:15:00 +0100\r\nSubject: the request\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\n\
         Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n\
         {}\r\n--b1\r\nContent-Type: application/pdf; name=\"form.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"form.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n--b1--\r\n",
        base64(format!("{words}\r\n").as_bytes()),
        base64(&form)
    )
}

/// Ninety messages, of which seven hold their words only packed; and those words with the
/// numbers of their lines.
fn messages() -> (String, Vec<(usize, &'static str)>) {
    let long = "The lease of the flat ends in May. The lease of the flat ends in May. The lease of \
                the flat ends in May. Ben keeps the spare keys until then.";
    let packed = [
        (4, "Ann asked whether the blue folder is ready"),
        (18, "OK"),
        (31, "你好，明天见"),
        (45, "see you at the harbour 😀"),
        (59, long),
        (72, "482913"),
        (86, "Ben will bring the umbrella"),
    ];
    let mut lines = String::new();
    for line in 1..=90 {
        let words = packed.iter().find(|(at, _)| *at == line).map(|(_, words)| words);
        lines.push_str(&match words {
            Some(words) => format!(
                "{{\"id\": {line}, \"text\": null, \"body\": \"{}\", \"from\": \"Ann\"}}\n",
                base64(&archived(words))
            ),
            None => format!(
                "{{\"id\": {line}, \"text\": \"message number {line}\", \"from\": \"Ben\"}}\n"
            ),
        });
    }
    (lines, packed.to_vec())
}

/// Three lines: a letter whose attached form nobody here reads, bytes that are packed once
/// more, and plain words.
fn mixed(words: &str) -> String {
    let packed = [&[0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0x03][..], &noise(3000)].concat();
    format!(
        "{{\"id\": 1, \"raw\": \"{}\"}}\n{{\"id\": 2, \"blob\": \"{}\"}}\n\
         {{\"id\": 3, \"text\": \"in plain words\"}}\n",
        base64_for_addresses(letter(words).as_bytes()),
        base64(&packed)
    )
}

// such an item is either found or counted among the unread, and never answered as 'nothing
// there'.
#[test]
fn e067_of_ninety_messages_the_seven_that_hold_their_words_packed_are_found_at_their_lines() {
    let world = world();
    let (messages, packed) = messages();
    assert!(packed.iter().all(|(_, words)| !messages.contains(words)), "they are packed");
    let cite = keep(&world, "chat", "messages.jsonl", messages.as_bytes());
    let asked = ["blue folder", "OK", "明天见", "harbour", "spare keys", "482913", "umbrella"];

    for ((line, words), asked) in packed.iter().zip(asked) {
        assert!(words.contains(asked), "{words}");
        let found = search(&world, asked);
        assert_eq!(found.end, End::Exit(0), "{asked}: {found:?}");
        assert!(cites(&found).contains(&format!("{cite}#{line}")), "{asked}: {found:?}");
    }
}

// A search answer states how many stored items it could not read as text (encoded, encrypted, not
// on this disk, present only in the cloud)
#[test]
fn e067_packed_bytes_that_nobody_here_reads_are_counted_by_every_search() {
    let world = world();
    keep(&world, "log", "mixed.jsonl", mixed(SENTENCE).as_bytes());

    // The form attached to the letter, and the bytes that are packed once more.
    for words in ["lighthouse", "plain words", "closed on 3 May"] {
        let found = search(&world, words);
        let said = list(&found, "say")[0].to_string();
        assert!(said.contains("parts not read: 2"), "{words}: {found:?}");
    }
}

// where no text can be worked out the answer is 'could not read', never 'absent'
#[test]
fn e079_words_that_may_stand_in_packed_bytes_that_nobody_reads_are_never_absent() {
    let world = world();
    let cite = keep(&world, "log", "mixed.jsonl", mixed("The keys are with Ben").as_bytes());

    let words = "the lighthouse keeper";
    let none = (String::from("could not look"), End::Exit(3));
    assert_eq!(checked(&world, &format!("{cite}#1"), words), none);
    assert_eq!(checked(&world, &format!("{cite}#2"), words), none);
    assert_eq!(checked(&world, &format!("{cite}#3"), words), ("absent".to_owned(), End::Exit(1)));
    assert_eq!(checked(&world, &format!("{cite}#1"), "The keys are with Ben").0, "there");
}

/// The four ways to the words of a stored thing: searched, quoted, checked, read.
fn four_agree(world: &World, name: &str, cite: &str) {
    let found = search(world, SENTENCE);
    assert!(cites(&found).iter().any(|found| found.starts_with(cite)), "{name}: {found:?}");
    let quoted = evid(world, &["add", name, "--in", "log", "--quote", SENTENCE]);
    assert_eq!(quoted.end, End::Exit(0), "{name}: {quoted:?}");
    assert_eq!(checked(world, cite, SENTENCE), ("there".to_owned(), End::Exit(0)), "{name}");
    let shown = evid(world, &["cat", cite, "--text"]);
    assert!(shown.out().contains(SENTENCE), "{name}: {shown:?}");
}

// a sentence that a person sees when opening it is found by the search, confirmed by the check of
// expected words and by the check of a quote, and shown when the thing is read
#[test]
fn e079_a_sentence_packed_in_any_way_is_read_the_same_four_ways() {
    let world = world();
    let inner = properties(&[object(5, 9, b"the label")]);
    let wide: Vec<u8> = SENTENCE.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let listed = properties(&[object(6, wide.len() / 2, &wide), object(4, inner.len(), &inner)]);
    let json = format!("{{\"text\": \"{SENTENCE}\", \"numbers\": [1, 2]}}");
    let page = format!("<p>{SENTENCE}</p>");
    let lines: Vec<String> = base64(SENTENCE.as_bytes())
        .as_bytes()
        .chunks(16)
        .map(|line| String::from_utf8(line.to_vec()).unwrap())
        .collect();
    let packed = [
        ("letter.jsonl", base64_for_addresses(letter(SENTENCE).as_bytes())),
        ("listed.jsonl", base64(&listed)),
        ("json.jsonl", base64(json.as_bytes())),
        ("hex.jsonl", SENTENCE.bytes().map(|byte| format!("{byte:02x}")).collect()),
        ("lines.jsonl", lines.join("\\n") + "\\n"),
        ("page.jsonl", format!("data:text/html;base64,{}", base64(page.as_bytes()))),
        // Many a program writes some signs of a string as numbers.
        ("numbers.jsonl", base64(SENTENCE.as_bytes()).replace('=', "\\u003d")),
        ("capitals.jsonl", as_numbers(&base64(json.as_bytes()))),
        ("ends.jsonl", lines.join("\\u000d\\u000a")),
        // As PowerShell takes a command: two bytes a letter, and no mark that says so.
        (
            "pairs.jsonl",
            base64(&SENTENCE.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()),
        ),
        ("latin.jsonl", base64(&[SENTENCE.as_bytes(), b", said the caf\xe9"].concat())),
        // A draft has no date yet.
        ("draft.jsonl", base64(letter(SENTENCE).replace("Date:", "X-Was:").as_bytes())),
    ];
    for (name, packed) in packed {
        let line = format!("{{\"id\": 7, \"value\": \"{packed}\", \"from\": \"Ann\"}}\n");
        let cite = keep(&world, "log", name, line.as_bytes());
        four_agree(&world, name, &cite);
    }
    // What a list holds in a list is read too.
    let found = search(&world, "the label");
    assert!(cites(&found).iter().any(|cite| cite.contains("listed.")), "{found:?}");
}

// confirmed by the check of expected words and by the check of a quote
#[test]
fn e079_a_quote_of_the_packed_string_itself_or_across_its_line_is_confirmed() {
    let world = world();
    let packed = base64(&archived(SENTENCE));
    let line = format!("{{\"id\": 7, \"body\": \"{packed}\", \"from\": \"Ann\"}}\n");
    let cite = keep(&world, "chat", "chat.jsonl", line.as_bytes());
    // Across the line: a quote in a citation writes `\"` for a quote sign.
    let across = format!("body\\\": \\\"{packed}\\\", \\\"from\\\": \\\"Ann");

    for quote in [packed, across, SENTENCE.to_owned()] {
        assert_eq!(checked(&world, &cite, &quote), ("there".to_owned(), End::Exit(0)), "{quote}");
    }
}

// and an agent without the program finds the same sentence by a plain text search over the folders
#[test]
fn e079_a_plain_text_search_finds_a_packed_message_at_the_number_of_its_line() {
    let world = world();
    let (messages, _) = messages();
    let cite = keep(&world, "chat", "messages.jsonl", messages.as_bytes());
    assert_eq!(search(&world, "umbrella").end, End::Exit(0));

    let line = "grep -rn 'Ben will bring the umbrella' .evid/.text-4 </dev/null";
    let plain = run(world.sh("work", line));

    assert_eq!(plain.end, End::Exit(0), "{plain:?}");
    let file = cite.trim_start_matches(".evid/");
    assert!(plain.out().contains(&format!("{file}.txt:86:")), "{plain:?}");
}

// a sentence that a person sees when opening it is found by the search, confirmed by the check of
// expected words and by the check of a quote
#[test]
fn e079_names_numbers_and_paths_that_look_packed_stay_as_they_are() {
    let world = world();
    let words = [
        "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "123e4567-e89b-12d3-a456-426614174000",
        "usr/local/bin/tool",
        "n4bQgYhMfWWaL+qgxVrQFaO/TxsrC4Is0V1sFbDwCgg=",
        "XK7ZP2MX9WD4TR6YBN3H",
        "18c2f9a7b3e4d5f6a1",
        "Thanksgiving",
        "20261102091500",
    ];
    let lines: String = words.iter().map(|words| format!("{{\"value\": \"{words}\"}}\n")).collect();
    let cite = keep(&world, "ids", "ids.jsonl", lines.as_bytes());

    for (line, words) in words.iter().enumerate() {
        assert_eq!(cites(&search(&world, words)), [format!("{cite}#{}", line + 1)], "{words}");
        assert_eq!(checked(&world, &cite, words), ("there".to_owned(), End::Exit(0)), "{words}");
    }
    // Nothing in it is hidden, so it has no view.
    let listing = world.listing("work/.evid");
    assert!(!listing.contains(".text-4/ids/"), "{listing}");
}

// all four from one worked-out text that can be thrown away and made again from the stored bytes
// alone
#[test]
fn e079_a_view_that_an_older_evid_made_is_not_read_and_is_named_by_the_check() {
    let world = world();
    let line = format!("{{\"id\": 7, \"body\": \"{}\"}}\n", base64(&archived(SENTENCE)));
    let cite = keep(&world, "chat", "chat.jsonl", line.as_bytes());
    let old = format!("work/.evid/.text-1/{}.txt", cite.trim_start_matches(".evid/"));
    world.write(&old, b"{\"id\": 7, \"body\": \"the old view says lighthouse\"}\n");

    assert_eq!(search(&world, "lighthouse").end, End::Exit(1));
    assert_eq!(search(&world, SENTENCE).end, End::Exit(0));
    let whole = evid(&world, &["check", "--json"]);
    assert_eq!(whole.end, End::Exit(0), "{whole:?}");
    let said = list(&whole, "say");
    assert!(said.iter().any(|line| line.to_string().contains(".evid/.text-1/")), "{whole:?}");
    // It is left where it is.
    assert!(world.path(&old).exists());
}

/// A long path or name may have no sign that base64 has not. It is found by each of its words, as
/// the check finds it, and nothing of it is called a part that nobody read.
#[test]
fn a_long_path_and_a_long_name_in_data_are_words_and_no_packing() {
    let world = world();
    let path = "services/billing/internal/handlers/invoices/quarterly/renderTotalsForTheQuarter";
    let path = format!("{path}/andTheYearThatEndsNow");
    let name =
        "the_total_of_all_invoices_of_the_last_quarter_before_the_books_are_closed_and_sent_out";
    let lines = format!("{{\"at\": \"{path}\"}}\n{{\"at\": \"{name}\", \"b\": \"\\u00e9\"}}\n");
    let cite = keep(&world, "log", "log.jsonl", lines.as_bytes());

    for (words, line) in [("billing", 1), ("andTheYearThatEndsNow", 1), (&path, 1), (name, 2)] {
        let found = search(&world, words);
        assert_eq!(cites(&found), [format!("{cite}#{line}")], "{words}: {found:?}");
        assert_eq!(checked(&world, &cite, words), ("there".to_owned(), End::Exit(0)), "{words}");
    }
    let none = search(&world, "lighthouse");
    assert_eq!(none.end, End::Exit(1), "{none:?}");
}

/// What nobody here reads may be no packing at all: its own signs are found, all of them.
#[test]
fn the_signs_of_a_string_that_was_not_read_are_all_there_for_a_search() {
    let world = world();
    let key = base64(&noise(300)).replace(['+', '/'], "x");
    let end = key.get(key.len() - 30..).unwrap();
    keep(&world, "keys", "key.jsonl", format!("{{\"key\": \"{key}\"}}\n").as_bytes());

    assert_eq!(search(&world, &key).end, End::Exit(0));
    let inside = search(&world, end);
    assert!(inside.out().contains("inside longer words"), "{inside:?}");
}

/// Output of a command has no name that says what it is: a list may begin with anything, and a
/// string may stand alone. A text that begins with a bracket or a quotation mark is none, nor is
/// a table with a title in such marks: its rows may go over several lines.
#[test]
fn data_without_a_name_that_says_so_is_read_as_data_and_a_text_is_not() {
    let world = world();
    let packed = base64(SENTENCE.as_bytes());
    for (name, line) in [
        ("null", format!("[null,{{\"body\": \"{packed}\"}}]")),
        ("number", format!("[1.5, \"{packed}\"]\n")),
        ("string", format!("\"{packed}\"\n")),
        ("strings", format!("\"one\"\n\"{packed}\"\n")),
    ] {
        let cite = keep(&world, "out", name, line.as_bytes());
        four_agree(&world, name, &cite);
    }
    for (name, line) in [
        ("log", "[1] C:\\new done\n"),
        ("said", "\"No,\" said Ann of C:\\new, \"not I\"\n"),
        ("title", "\"What Ann has\"\nC:\\new and more\n"),
        ("column.csv", "\"C:\\old\"\n\"C:\\new\"\n"),
    ] {
        let cite = keep(&world, "text", name, line.as_bytes());
        assert_eq!(checked(&world, &cite, "C:\\new").0, "there", "{name}");
        assert!(search(&world, "C:\\new").out().contains(&cite), "{name}");
    }
    for (name, title) in [("a.csv", "\"What Ann has\"\n"), ("b.csv", "\"What Ann has, 2031\"\n")] {
        let table = format!("{title}what,fee,left\n\"an old\nred door\",12,30\n");
        let cite = keep(&world, "table", name, table.as_bytes());
        for words in ["an old red door", "door 30"] {
            let said = evid(&world, &["search", words, "--in", "table"]);
            assert!(said.out().contains(&format!("{cite}#3-4 ")), "{name}: {said:?}");
        }
    }
}

/// Deeper than four packings nobody looks: what stands there is not read, and never absent.
#[test]
fn words_packed_five_deep_are_not_called_absent() {
    let world = world();
    let mut packed = base64(format!("{{\"k\": \"{}\"}}", base64(b"the red lamp")).as_bytes());
    for _ in 0..3 {
        packed = base64(format!("{{\"k\": \"{packed}\"}}").as_bytes());
    }
    let cite = keep(&world, "deep", "a.json", format!("{{\"k\": \"{packed}\"}}").as_bytes());

    let found = search(&world, "the red lamp");
    assert!(cites(&found).iter().any(|found| found.starts_with(&cite)), "{found:?}");
    assert_eq!(checked(&world, &cite, "the red lamp").0, "there");
    assert_eq!(search(&world, "the green lamp").end, End::Exit(3));
    assert_eq!(checked(&world, &cite, "the green lamp").0, "could not look");
}

/// Records of libraries are parted by the signs 1D, 1E and 1F. What stands between them is text
/// like any other, whatever evid marks with such signs itself.
#[test]
fn words_between_the_signs_that_part_records_are_found_shown_and_confirmed() {
    let world = world();
    let record = "one\u{1d}the red lamp\u{1e}of Ann\u{1f}is lit\u{1d}two";
    let plain = format!("{record}\n").into_bytes();
    let guessed = [plain.as_slice(), b"caf\xe9\n"].concat();
    let data = format!("{{\"a\": \"caf\\u00e9\", \"b\": \"{record}\"}}\n").into_bytes();
    for (name, bytes) in [("a.txt", plain), ("b.dat", guessed), ("c.jsonl", data)] {
        let cite = keep(&world, "records", name, &bytes);
        for words in ["the red lamp", "Ann", "is lit", "two"] {
            let found = search(&world, words);
            assert!(found.out().contains(&cite), "{name}, {words}: {found:?}");
            let shown = evid(&world, &["cat", &cite, "--text"]);
            assert!(shown.out().contains(words), "{name}, {words}: {shown:?}");
            assert_eq!(checked(&world, &cite, words).0, "there", "{name}, {words}");
        }
    }
}

/// Views are made by many at once, and one of them gives them their names. None is lost, and
/// nothing half made is left, though the last sign of some shows only at the end that they are
/// no text that could be read line by line.
#[test]
fn of_three_hundred_files_each_gets_its_view_in_one_search() {
    let world = world();
    let long = format!("{{\"note\": \"caf\\u00e9 {}\"}}\n", "a word ".repeat(200)).repeat(900);
    for number in 0..300 {
        let mut text = format!("{{\"note\": \"the lamp\\nno {number}\"}}\n").into_bytes();
        if number % 60 == 0 {
            text.extend(long.as_bytes());
            text.push(0xe9);
        }
        world.write(&format!("work/in/{number}.json"), &text);
    }
    let stored = evid(&world, &["add", "in", "--in", "chat"]);
    assert_eq!(stored.end, End::Exit(0), "{stored:?}");

    let found = search(&world, "lamp no");

    let said = list(&found, "say").iter().map(Value::to_string).collect::<String>();
    assert!(said.contains("300 lines in 300 things have"), "{said}");
    let listing = world.listing("work/.evid/.text-4");
    assert_eq!(listing.lines().filter(|line| line.contains(".json.txt")).count(), 295);
    assert!(!listing.contains("~evid"), "{listing}");
    let whole = evid(&world, &["check"]);
    assert_eq!(whole.end, End::Exit(0), "{whole:?}");
    assert!(!whole.out().contains("copy of words"), "{whole:?}");
}
