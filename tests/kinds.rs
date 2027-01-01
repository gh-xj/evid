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
        ("a.bin", b"\n\x01\x02 two signs of control"),
        ("a.txt", b"\nthe caf\xe9 in another encoding"),
        ("encrypted.asc", locked),
    ] {
        let cite = stored(&world, "letter.eml", &letter("application/octet-stream", name, file));
        assert_eq!(checked(&world, &cite, "not in it"), "could not look", "{name}");
        let said = evid(&world, &["cat", &cite, "--text"]);
        assert!(said.out().contains(&format!("[attached: {name}, not read]")), "{said:?}");
    }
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
