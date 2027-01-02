//! What a page, a letter, a table or a broken text says is found, shown and confirmed alike: there
//! is one way to read each kind of file, for a search, for `cat --text` and for a check.
#![cfg(test)]

mod common;

use common::{End, Said, World, run};

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Runs evid in `work`.
fn evid(world: &World, words: &[&str]) -> Said {
    run(world.evid("work", words))
}

/// Stores a file with these bytes, and gives its citation.
fn stored(world: &World, name: &str, bytes: &[u8]) -> String {
    world.write(&format!("work/{name}"), bytes);
    let said = evid(world, &["add", name, "--in", "T-1", "--from", "ana"]);
    assert_eq!(said.end, End::Exit(0), "{name}: {said:?}");
    said.out().trim().to_owned()
}

/// What a check says of these words in that thing.
fn checked(world: &World, cite: &str, words: &str) -> String {
    let said = evid(world, &["check", &format!("{cite} \"{words}\""), "--json"]).json();
    said["things"][0]["words"].as_str().unwrap_or_default().to_owned()
}

/// A text with two bytes for each letter, and the mark that says so.
fn wide(text: &str) -> Vec<u8> {
    let signs = text.encode_utf16().flat_map(u16::to_le_bytes);
    [0xff, 0xfe].into_iter().chain(signs).collect()
}

/// Looks for words that stand in that thing and in no other, in each of the three ways.
fn found(world: &World, cite: &str, words: &str) {
    let searched = evid(world, &["search", words]);
    assert!(searched.end == End::Exit(0) && searched.out().contains(cite), "{words}: {searched:?}");
    assert_eq!(checked(world, cite, words), "there", "{cite} {words}");
    let shown = evid(world, &["cat", cite, "--text"]);
    assert!(shown.out().contains(words), "{words}: {shown:?}");
}

/// What a title or a box for text says is shown as it is written: a tag that is spoken of there
/// begins nothing, and neither does a comment. Whatever stands behind it is seen.
#[test]
fn a_tag_that_a_title_speaks_of_hides_nothing_of_its_page() {
    let world = world();
    for (name, page) in [
        ("style", "<title>The <style> element</title>\n<p>the walrus fee"),
        ("script", "<TITLE lang=en>How <script> works</Title >\n<p>the walrus fee"),
        ("box", "<p>intro<textarea rows=3><!-- paste here</textarea>\n<p>the walrus fee"),
        ("example", "<textarea><template><svg></textarea><p>the walrus fee"),
        ("drawing", "<svg><title/><text>x</text></svg><p>the walrus fee"),
        ("open", "<p>intro<textarea>\nthe walrus fee"),
    ] {
        let (words, rest) = (format!("walrus fee of {name}"), format!("{page} of {name}"));
        found(&world, &stored(&world, &format!("{name}.html"), rest.as_bytes()), &words);
    }
    let page = b"<title>On <style> &amp; <!-- more</title><p>an otter";
    found(&world, &stored(&world, "words.html", page), "On <style> & <!-- more");
    // What only a script knows is found too, and said to be that.
    let page = b"<title>On <style></title><script>var a = {\"b\": \"the heron fee\"}</script><p>x";
    let cite = stored(&world, "data.html", page);
    assert_eq!(checked(&world, &cite, "the heron fee"), "there");
}

/// A browser ends a comment at `--!>` as well, and at once where nothing stands in it.
#[test]
fn a_comment_ends_where_a_browser_ends_it() {
    let world = world();
    for (name, page) in [
        ("wrong", "<p>intro<!-- banner --!><p>the walrus fee"),
        ("first", "<!-- a --!> <!-- b --><p>the walrus fee"),
        ("short", "<!--><p>the walrus fee"),
        ("dash", "<!---><p>the walrus fee"),
        ("signs", "<!-- a --! b -- > c -> d --><p>the walrus fee"),
    ] {
        let (words, rest) = (format!("walrus fee of {name}"), format!("{page} of {name}"));
        found(&world, &stored(&world, &format!("{name}.html"), rest.as_bytes()), &words);
    }
    for (name, page) in [
        ("still", "<!--!> the otter fee --><p>seen"),
        ("open", "<p>seen<!-- the otter fee"),
        ("later", "<!-- the --! otter fee --><p>seen"),
    ] {
        let cite = stored(&world, &format!("{name}.html"), page.as_bytes());
        assert_eq!(checked(&world, &cite, "otter fee"), "absent", "{page}");
    }
}

/// A page of a megabyte that is made of nothing but such marks is read in one go: nobody looks
/// through all the rest of it for the end of each.
#[test]
fn a_page_full_of_odd_marks_takes_no_time() {
    let world = world();
    for (name, mark) in [
        ("ends", "<template></template>"),
        ("wrong", "<!--x--!>"),
        ("alone", "<title/>x<textarea/>"),
        ("plain", "<title></title>"),
        ("crossed", "</template><style></style>"),
    ] {
        let page = mark.repeat(1_000_000 / mark.len()) + &format!("<p>the walrus fee of {name}");
        let cite = stored(&world, &format!("{name}.html"), page.as_bytes());
        assert_eq!(checked(&world, &cite, &format!("walrus fee of {name}")), "there");
    }
}

/// A letter with one file, of this kind and with this name.
fn letter(kind: &str, name: &str, file: &[u8]) -> Vec<u8> {
    let head = format!(
        "From: ann@example.org\nSubject: the file\nContent-Type: multipart/mixed; boundary=b\n\n\
         --b\n\nsee below\n--b\nContent-Type: {kind}\n\
         Content-Disposition: attachment; filename=\"{name}\"\n"
    );
    [head.as_bytes(), file, b"\n--b--\n"].concat()
}

/// A file that hangs on a letter is read as it is by itself. Many a program calls each of them
/// `application/octet-stream`.
#[test]
fn a_text_that_hangs_on_a_letter_is_read_whatever_its_kind_is_called() {
    let world = world();
    for (kind, name, file, words) in [
        ("application/octet-stream", "fees.csv", "\nitem,fee\nwalrus,4200", "walrus,4200"),
        (
            "application/json",
            "r.json",
            "\n{\"note\": \"the peli\\u0063an fee\"}",
            "the pelican fee",
        ),
        ("application/octet-stream", "p.html", "\n<p>the <b>otter</b> fee", "the otter fee"),
        ("application/octet-stream", "o.eml", "\nSubject: the badger fee\n\nx", "the badger fee"),
        ("application/xml", "a.xml", "\n<fee>of the heron</fee>", "of the heron"),
        ("application/x-log", "log", "\n首年年费减免", "首年年费减免"),
        // Between two pages of a printed text, and what colours the log of a build.
        (
            "application/octet-stream",
            "pages.txt",
            "\none\n\x0c\ntwo of the newt",
            "two of the newt",
        ),
        (
            "application/x-log",
            "ci.log",
            "\n\x1b[32mok\x1b(B\x1b[m of the stoat\x07",
            "of the stoat",
        ),
        ("message/delivery-status", "", "\nStatus: 5.1.1\nAction: failed", "Action: failed"),
        (
            "application/octet-stream",
            "b.txt",
            "Content-Transfer-Encoding: base64\n\ndGhlIGliaXMgZmVl",
            "the ibis fee",
        ),
        (
            // Two bytes for each sign, and a mark before them: so some programs write a table.
            "application/vnd.ms-excel",
            "wide.txt",
            "Content-Transfer-Encoding: base64\n\n//5pAHQAZQBtAAkAZgBlAGUACgBpAGoAcwB2AG8AZwBlAGwACQA0ADIAMAAwAA==",
            "ijsvogel\t4200",
        ),
        (
            "application/octet-stream",
            "q.txt",
            "Content-Transfer-Encoding: quoted-printable\n\ndie Geb=C3=BChr der Str=\n=C3=B6me",
            "die Gebühr der Ströme",
        ),
    ] {
        let cite = stored(&world, "letter.eml", &letter(kind, name, file.as_bytes()));
        found(&world, &cite, words);
        assert_eq!(checked(&world, &cite, "not in it"), "absent", "{kind} {name}");
    }
    // What is no text, or one that another program has to read or to unlock, is not read, and
    // nobody says that words are not in it.
    let locked = b"\n-----BEGIN PGP MESSAGE-----\n\nhQEMA5vJ\n-----END PGP MESSAGE-----";
    for (name, file) in [
        ("a.pdf", b"\n%PDF-1.4 of no more than ASCII".as_slice()),
        ("a.rtf", b"\n{\\rtf1 of no more than ASCII}"),
        ("a.bin", b"\n\0\0\0\x01\0\0\0\x02\0\0\0 zeros"),
        ("a.txt", b"\nthe caf\xe9 in another encoding"),
        ("encrypted.asc", locked),
    ] {
        let cite = stored(&world, "letter.eml", &letter("application/octet-stream", name, file));
        assert_eq!(checked(&world, &cite, "not in it"), "could not look", "{name}");
        let said = evid(&world, &["cat", &cite, "--text"]);
        assert!(said.out().contains(&format!("[attached: {name}, not read]")), "{said:?}");
    }
}

/// An empty line stands between the head of a letter and its text. Where it was lost, or somebody
/// called a text a letter that has no head, no word is passed over.
#[test]
fn a_letter_without_an_empty_line_below_its_head_or_without_a_head_is_read() {
    let world = world();
    for lost in [b"".as_slice(), b"\xff\n"] {
        let (way, body) = (b"Content-Transfer-Encoding: base64\n", b"dGhlIGliaXMgZmVl");
        let file = [way.as_slice(), lost, body].concat();
        let cite = stored(&world, "a.eml", &letter("application/octet-stream", "b.txt", &file));
        found(&world, &cite, "the ibis fee");
    }
    let draft = "to do: the puffin fee\nis due\n\nask Ann\n";
    for (name, bytes) in [("b.eml", draft.into()), ("c.mbox", draft.into()), ("d.eml", wide(draft))]
    {
        let cite = stored(&world, name, &bytes);
        assert_eq!(checked(&world, &cite, "the puffin fee is due"), "there", "{name}");
        assert_eq!(checked(&world, &cite, "ask Bob"), "absent", "{name}");
    }
    // A line that is no field ends no head while fields are below it.
    let odd = "Subject : The heron\n>From ann Thu May 1 09:00:00 2031\nX-A: b;\nc=d\n\
               Content-Transfer-Encoding: base64\n\ndGhlIHR1cmFjbyBmZWU=\n";
    let cite = stored(&world, "e.eml", odd.as_bytes());
    found(&world, &cite, "the turaco fee");
    assert_eq!(checked(&world, &cite, "subject: The heron"), "there");
    // Notes above a letter, and the rest of a field, are neither fields nor lost.
    let notes = "Budget: the gannet fee\nask Ann\nSubject: The heron\nand the godwit fee\n\
                 To: Ben\n\nthe dunlin fee\n";
    let cite = stored(&world, "f.eml", notes.as_bytes());
    for words in ["Budget: the gannet fee", "ask Ann", "and the godwit fee", "the dunlin fee"] {
        found(&world, &cite, words);
    }
    // Below notes and an empty line all is text, a head too. What is packed there is not read, and
    // that is said.
    let packed = "Subject: The swift\nTo: Ben\nContent-Type: text/plain\n\
                  Content-Transfer-Encoding: base64\n\ndGhlIGF2b2NldCBmZWU=\n";
    for notes in ["Saved by Ann", "Source: Ann", "Saved by Ann\n\nin May"] {
        let cite = stored(&world, "g.eml", format!("{notes}\n\n{packed}").as_bytes());
        assert_eq!(checked(&world, &cite, &notes.replace('\n', " ")), "there", "{notes}");
        assert_eq!(checked(&world, &cite, "Subject: The swift To: Ben"), "there", "{notes}");
        assert_eq!(checked(&world, &cite, "the avocet fee"), "could not look", "{notes}");
    }
    let about = "Set it so.\n\nContent-Type: text/html\n\nWrite <b> for the crane, not <i>.\n";
    let cite = stored(&world, "j.eml", about.as_bytes());
    assert_eq!(checked(&world, &cite, "Write <b> for the crane, not <i>."), "there");
    assert_eq!(checked(&world, &cite, "the avocet fee"), "absent");
    let draft = "Hi Ben,\n\nFrom: Ann\nSubject: The ruff fee\n\nThat is all.\n";
    let cite = stored(&world, "h.eml", draft.as_bytes());
    assert_eq!(checked(&world, &cite, "Hi Ben, From: Ann Subject: The ruff fee"), "there");
    // A mark at the beginning of a mailbox makes no note of its first line.
    let sent = "From ann@example.org Mon Jan  5 10:00:00 2026\nX-Mailer: curlew\nTo: Ben\n\nhi\n";
    let cite = stored(&world, "i.mbox", format!("\u{feff}{sent}\n{sent}").as_bytes());
    assert_eq!(checked(&world, &cite, "curlew"), "absent");
    let shown = evid(&world, &["cat", &cite, "--text"]);
    assert_eq!(shown.out().matches("to: Ben").count(), 2, "{shown:?}");
}

/// Letters that hang on letters, and data with letters in it: there is an end to it, and what
/// lies deeper is not called absent.
#[test]
fn files_within_files_without_an_end_are_named_as_not_read() {
    let world = world();
    let one = "Content-Type: application/octet-stream; name=a.eml\n\nFrom: a\nDate: b\n";
    let deep = one.repeat(60_000) + "\nthe deep fee\n";
    let cite = stored(&world, "deep.eml", deep.as_bytes());
    assert_eq!(checked(&world, &cite, "the deep fee"), "could not look");
    let cite = stored(&world, "few.eml", (one.repeat(3) + "\nthe near fee\n").as_bytes());
    found(&world, &cite, "the near fee");
}

/// A log that was cut in the middle of a letter, or that got a line from a program with another
/// encoding, is read as what the rest of it is. But nobody says that words are not in it.
#[test]
fn a_few_broken_bytes_do_not_change_what_the_others_say() {
    let world = world();
    let text = "第一行：首年年费减免\n项目延期到 café 开门\n".as_bytes();
    let cut = [text, b"\xe5\xb9"].concat();
    let mixed = [text, b"caf\xe9\n"].concat();
    let page = [b"<p>".as_slice(), text, b"\xe5"].concat();
    let message = [b"{\"a\": \"".as_slice(), text, b"\xff\"}\n"].concat();
    for (name, bytes) in
        [("a.log", cut), ("b.log", mixed.clone()), ("c.html", page), ("d.json", message)]
    {
        let cite = stored(&world, name, &bytes);
        found(&world, &cite, "首年年费减免");
        found(&world, &cite, "café 开门");
        assert_eq!(checked(&world, &cite, "次年年费"), "could not look", "{name}");
    }
    let cite = stored(&world, "letter.eml", &[b"Subject: s\n\n".as_slice(), &mixed].concat());
    found(&world, &cite, "首年年费减免");
    // A line of one byte for a letter, added to a log with two.
    for line in ["ERROR the heron\r\n", "ERROR the herons\r\n"] {
        let cite = stored(&world, "wide.log", &[&wide("started\r\n"), line.as_bytes()].concat());
        assert_eq!(checked(&world, &cite, "started"), "there");
        assert_eq!(checked(&world, &cite, line.trim_end()), "could not look");
    }
    // What has another encoding as a whole is read by that.
    for (name, bytes, words) in [
        ("west.txt", b"The caf\xe9 takes a fee\n".as_slice(), "The café takes"),
        ("china.txt", b"\xc4\xea\xb7\xd1\xbc\xf5\xc3\xe2 45 \xd4\xaa\n", "年费减免 45 元"),
    ] {
        found(&world, &stored(&world, name, bytes), words);
    }
}

/// A cell within quotation marks may go over lines, whichever sign parts the cells of a table.
#[test]
fn a_row_of_any_table_may_go_over_lines() {
    let world = world();
    let table = |sign: &str, word: &str| {
        let rows = format!("item|note|fee\nlease|\"{word}\ndeadline May\"|4,200\nend|x|1\n");
        rows.replace('|', sign)
    };
    for (name, sign) in [("a.tsv", "\t"), ("b.csv", ";"), ("c.csv", ","), ("d.csv", "\t")] {
        let word = format!("renewal-{}", name.replace('.', "-"));
        let cite = stored(&world, name, table(sign, &word).as_bytes());
        let said = evid(&world, &["search", &word, "deadline"]);
        assert!(said.out().contains(&format!("{cite}#2-3")), "{name}: {said:?}");
        // A comma is one of a number, unless it parts the cells.
        let number = if sign == "," { "there" } else { "absent" };
        assert_eq!(checked(&world, &cite, "200"), number, "{name}");
        assert_eq!(checked(&world, &cite, "deadline May"), "there", "{name}");
    }
    // A mark within a cell begins none, also behind a sign that parts the cells of others.
    let cite = stored(&world, "e.tsv", b"a\tit says, \"walrus\nb\tno \"otter\" at 5\" \n");
    for words in [["walrus", "otter"], ["says", "no"]] {
        let said = evid(&world, &["search", words[0], words[1], "--in", &cite]);
        assert_ne!(said.end, End::Exit(0), "{said:?}");
    }
}

/// Calendars and address cards fold their lines, also within a word and within a letter, and write
/// some signs behind a backslash. A reader sees neither.
#[test]
fn a_calendar_and_a_card_are_read_without_their_folds() {
    let world = world();
    let calendar = |word: &str| {
        let word = word.as_bytes();
        let (head, tail) = word.split_at(word.len() - 2);
        let parts: [&[u8]; 5] = [
            b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDESCRIPTION:Join us in the ",
            head,
            b"\r\n ",
            tail,
            b" room\\, fourth floor.\\nBring a b\r\n\tadge.\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        ];
        parts.concat()
    };
    for (name, word) in [("a.ics", "walrus"), ("b.txt", "海象"), ("c", "otter")] {
        let cite = stored(&world, name, &calendar(word));
        found(&world, &cite, &format!("the {word} room, fourth floor."));
        assert_eq!(checked(&world, &cite, "Bring a badge."), "there", "{name}");
        assert_eq!(checked(&world, &cite, "fourth floor.nBring"), "absent", "{name}");
    }
    for (kind, word) in [("text/calendar; charset=utf-8", "heron"), ("application/ics", "海牛")] {
        let file = [b"\n".as_slice(), &calendar(word)].concat();
        let cite = stored(&world, "letter.eml", &letter(kind, "invite.ics", &file));
        found(&world, &cite, &format!("the {word} room, fourth floor."));
    }
    let card = b"BEGIN:VCARD\nVERSION:3.0\nORG:The Pelican Comp\n any\\; Fees\nEND:VCARD\n";
    found(&world, &stored(&world, "ann.vcf", card), "The Pelican Company; Fees");
    // Some programs write two bytes for each letter.
    let text = String::from_utf8_lossy(card).replace("Pelican", "Grebe");
    found(&world, &stored(&world, "bob.vcf", &wide(&text)), "The Grebe Company; Fees");
    let file = [b"\n".as_slice(), &wide(&text.replace("Grebe", "Stork"))].concat();
    let cite = stored(&world, "card.eml", &letter("text/vcard", "card.vcf", &file));
    found(&world, &cite, "The Stork Company; Fees");
    // What only tells of them is read as it stands.
    let text = b"BEGIN:VCALENDAR is how one begins.\nAs in C:\\notes\\new there.\n";
    found(&world, &stored(&world, "about.txt", text), "As in C:\\notes\\new there.");
}

/// An event among others, a card among others and a letter in a mailbox are found by words out of
/// several of their lines, and named by the lines that they are. So they are when somebody asks for
/// some of them.
#[test]
fn one_of_several_events_cards_or_letters_is_named_by_its_lines() {
    let world = world();
    let event = |word: &str| {
        let alarm = "BEGIN:VALARM\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n";
        format!(
            "BEGIN:VEVENT\r\nSUMMARY:The {word} me\r\n eting\r\n{alarm}LOCATION:Room {word}7\r\nEND:VEVENT\r\n"
        )
    };
    let events = ["walrus", "otter", "heron"].map(event).concat();
    let calendar = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n");
    let card = |word: &str| format!("BEGIN:VCARD\nFN:Ann {word}\nTEL:{word}7\nEND:VCARD\n");
    let letter = |word: &str| {
        let head = "From ann@example.org Mon Jan  6 09:15:00 2031\nFrom: ann@example.org\n";
        format!("{head}Subject: The {word} meeting\n\nIn room {word}7.\n\n")
    };
    let of = |one: &dyn Fn(&str) -> String| ["walrus", "otter", "heron"].map(one).concat();
    for (name, text, lines) in [
        ("all.ics", calendar, (11, 18)),
        ("all.vcf", of(&card), (5, 8)),
        ("all.mbox", of(&letter), (7, 12)),
    ] {
        let cite = stored(&world, name, text.as_bytes());
        let one = format!("{cite}#{}-{}", lines.0, lines.1);
        let answer = evid(&world, &["search", "otter", "otter7", "--json"]).json();
        let cites: Vec<&str> = answer["things"]
            .as_array()
            .unwrap()
            .iter()
            .map(|thing| thing["cite"].as_str().unwrap())
            .collect();
        assert!(cites.contains(&one.as_str()), "{one}: {cites:?}");
        assert_eq!(checked(&world, &one, "otter7"), "there", "{one}");
        assert_eq!(checked(&world, &one, "heron7"), "absent", "{one}");
        // Seen as text, each part says which lines of the whole file it is.
        let part = format!("{cite}#{}-{}", lines.0, text.lines().count());
        for (asked, count) in [(&cite, 3), (&part, 2)] {
            let said = evid(&world, &["cat", "--text", asked]);
            let named = format!("[lines {}-{}]", lines.0, lines.1);
            assert!(said.out().contains(&named), "{asked}: {said:?}");
            assert!(said.out().matches("[lines ").count() >= count, "{asked}: {said:?}");
        }
        assert_eq!(evid(&world, &["check", "--in", "T-1"]).end, End::Exit(0), "{name}");
    }
}

/// A file says at its beginning how its letters are written: by a mark, or as XML does.
#[test]
fn a_file_is_read_by_the_encoding_that_its_beginning_tells() {
    let world = world();
    let data = wide("{\"note\": \"the walrus caf\\u00e9 fee\"}\n");
    found(&world, &stored(&world, "out.txt", &data), "the walrus café fee");
    let page = wide("<!DOCTYPE html><p>the <b>otter</b> caf&eacute; fee");
    found(&world, &stored(&world, "page.txt", &page), "the otter café fee");
    let mail = wide("From: a@example.org\nSubject: Fees\n\nThe =3D heron fee\n");
    found(&world, &stored(&world, "out.eml", &mail), "The =3D heron fee");
    // "остаток" and "комиссия", as Windows writes them in Russia.
    let (rest, fee) = (b"\xee\xf1\xf2\xe0\xf2\xee\xea", b"\xea\xee\xec\xe8\xf1\xf1\xe8\xff");
    let head = b"<?xml version=\"1.0\" encoding=\"windows-1251\"?>\n<a>".as_slice();
    found(&world, &stored(&world, "bank.xml", &[head, rest, b"</a>\n"].concat()), "остаток");
    // Without evid too: the view has the words as all else here is written.
    let views = world.listing("work/.evid");
    assert!(views.contains("bank"), "{views}");
    let found_by_grep = run(world.sh("work", "grep -rl 'остаток' .evid"));
    assert!(found_by_grep.out().contains("bank"), "{found_by_grep:?}");
    let long = b"<b>filler</b>\n".repeat(2000);
    let long = [head, &long, b"<c>", fee, b"</c></a>\n"].concat();
    found(&world, &stored(&world, "feed.xml", &long), "комиссия");
    let file = [b"\n".as_slice(), head, fee, b" 7</a>"].concat();
    let cite = stored(&world, "letter.eml", &letter("application/octet-stream", "f.xml", &file));
    found(&world, &cite, "комиссия 7");
    // With four bytes for a letter its mark begins as with two. It is not read, and that is said.
    let signs = "the heron".chars().flat_map(|sign| u32::from(sign).to_le_bytes());
    let file: Vec<u8> = [0xff, 0xfe, 0, 0].into_iter().chain(signs).collect();
    for name in ["four.txt", "four.json", "four.html"] {
        let cite = stored(&world, name, &file);
        let said = evid(&world, &["search", "heron", "--in", &cite]);
        assert_eq!(said.end, End::Exit(3), "{name}: {said:?}");
        let said = evid(&world, &["check", &format!("{cite} \"the heron\"")]);
        assert_eq!(said.end, End::Exit(3), "{name}: {said:?}");
    }
}
