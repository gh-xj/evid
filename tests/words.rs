#![cfg(test)]
//! Which words stand in an original, and where in a text words are taken for what a citation
//! relies on.

mod common;

use common::{End, Said, World, run};

/// "年费", as GBK writes it.
const YEARLY: &[u8] = b"\xc4\xea\xb7\xd1";

fn evid(world: &World, line: &str) -> Said {
    run(world.sh("work", &format!("evid {line}")))
}

fn world() -> World {
    let world = World::empty();
    world.folder("work/.evid");
    world
}

/// Stores these words, and gives their citation.
fn stored(world: &World, name: &str, words: &str) -> String {
    world.write(&format!("work/{name}"), words.as_bytes());
    let said = evid(world, &format!("add {name} --in T-1"));
    assert_eq!(said.end, End::Exit(0), "{said:?}");
    said.out().trim().to_owned()
}

/// What `check` says of the words behind each citation in a text.
fn judged(world: &World, text: &str) -> Vec<String> {
    world.write("work/text.md", text.as_bytes());
    let json = evid(world, "check text.md --json").json();
    let words = json["things"].as_array().unwrap().iter().filter(|one| !one["cite"].is_null());
    words.map(|one| one["words"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn words_are_there_if_a_reader_sees_them_and_whole() {
    let world = world();
    let cite = stored(
        &world,
        "zh.txt",
        "发布 版本v2 了\n第二行说，\n然后结束。The end.\n下一句。\nIt costs 10.\nThe fee\n  is 40.\n",
    );
    let cases = [
        // Where a line of Chinese ends, nobody reads a blank; beside a Chinese letter, neither.
        ("第二行说，然后结束。", "there"),
        ("第二行说， 然后结束", "there"),
        ("然后结束。The end.", "there"),
        ("下一句。 It costs", "there"),
        ("发布版本 v2", "there"),
        ("The fee is 40", "there"),
        ("The feeis 40", "absent"),
        ("the fee is 40", "nearly"),
        ("costs 1", "absent"),
        ("版本v", "absent"),
        ("第三行说", "absent"),
    ];
    let text: String = cases.iter().map(|(words, _)| format!("{cite} \"{words}\"\n")).collect();
    let expected: Vec<&str> = cases.iter().map(|(_, expected)| *expected).collect();
    assert_eq!(judged(&world, &text), expected);
}

#[test]
fn words_belong_to_a_citation_if_only_marks_and_one_line_end_are_between() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two three\n");
    for (text, expected) in [
        ("C \"one two\"", "there"),
        ("`C` \"one two\"", "there"),
        ("[it](C) “one two”", "there"),
        ("(**C**)\n\"one two\"", "there"),
        ("_C_ \"one two\"", "there"),
        ("__C#1__ \"one two\"", "there"),
        ("> C\r\n> 「one two」", "there"),
        ("\"C\" \"one two\"", "there"),
        ("“C”“one two”", "there"),
        ("C\n\n\"one two\"", "none given"),
        ("C says \"one two\"", "none given"),
        // Quotation marks around a path open no words behind it.
        ("{\"cite\": \"C\", \"next\": \"four\"}", "none given"),
        ("[\"C\",\n \"four\"]", "none given"),
        ("C \"four\"", "absent"),
        ("C \"one two", "could not look"),
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), [expected], "{text}");
    }
}

#[test]
fn a_program_gets_every_line_that_is_found_and_a_reader_the_newest() {
    let world = world();
    let day = |n: usize| format!("2026-{:02}-{:02}", n / 28 + 1, n % 28 + 1);
    let said = |n: usize| format!("{{\"time\":\"{}T08:00:00Z\",\"text\":\"fee {n}\"}}\n", day(n));
    stored(&world, "chat.jsonl", &(0..90).map(said).collect::<String>());
    stored(&world, "table.csv", &(0..45).map(|n| format!("fee,{n}\n")).collect::<String>());

    let all = evid(&world, "search fee --json").json();
    let things = all["things"].as_array().unwrap();
    assert_eq!(things.len(), 135);
    let times: Vec<&str> = things.iter().map(|hit| hit["time"].as_str().unwrap()).collect();
    // The table came today, after all that was said in the chat.
    assert!(times.iter().take(45).all(|time| *time == times[0]));
    assert!(times.iter().skip(45).is_sorted_by(|a, b| a > b), "{times:?}");

    let shown = evid(&world, "search fee --in T-1/chat.jsonl");
    let first = shown.out().lines().next().unwrap();
    assert!(first.starts_with("yes: 90 lines in 1 thing have"), "{first}");
    let newest: Vec<String> = (70..90).rev().map(|n| format!("\"text\":\"fee {n}\"")).collect();
    let lines: Vec<&str> = shown.out().lines().filter(|line| line.contains("fee ")).collect();
    assert_eq!(lines.len(), 20, "{shown:?}");
    assert!(lines.iter().zip(&newest).all(|(line, text)| line.contains(text)), "{shown:?}");
}

#[test]
fn a_text_that_does_not_name_its_encoding_is_read_by_a_guess_that_claims_no_absence() {
    let world = world();
    world.write("work/crc.csv", b"Name,Note\nAffiliated,don\x92t know\n");
    // "日期,金额" and "年费 45" as a bank in China writes them.
    let table = b"\xc8\xd5\xc6\xda,\xbd\xf0\xb6\xee\n2031-05-03,\xc4\xea\xb7\xd1 45\n";
    world.write("work/bank.csv", table);
    let said = evid(&world, "add crc.csv bank.csv --in T-1");
    let cites: Vec<&str> = said.out().lines().collect();

    let text = |at: usize, words: &str| format!("{} \"{words}\"\n", cites[at]);
    let text =
        text(0, "Affiliated") + &text(0, "don’t know") + &text(1, "年费 45") + &text(1, "月费");
    assert_eq!(judged(&world, &text), ["there", "there", "there", "could not look"]);

    let found = evid(&world, "search 年费 --json");
    assert_eq!((found.end, found.json()["things"].as_array().unwrap().len()), (End::Exit(0), 1));
    let not = evid(&world, "search 月费 --json");
    assert_eq!((not.end, not.json()["missed"].as_array().unwrap().len()), (End::Exit(3), 2));
}

/// Many a file says UTF-8 and is none, and of a long one only its middle shows it. So it is read by
/// a guess there too: what is found in it is there, and a search says no more than a check.
#[test]
fn a_file_that_names_its_encoding_falsely_or_breaks_it_further_down_claims_no_absence() {
    let filler = "filler line\n".repeat(900);
    let cases = [
        (
            "a.xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<a>Z\u{fc}rich fee</a>\n".to_owned(),
        ),
        (
            "b.xml",
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<a>Z\u{fc}rich fee</a>\n".to_owned(),
        ),
        ("c.html", "<html><meta charset=\"utf-8\"><p>The Z\u{fc}rich fee</html>\n".to_owned()),
        ("d.json", "{\"text\": \"the Z\u{fc}rich fee\"}\n".to_owned()),
        (
            "e.jsonl",
            format!(
                "{{\"text\": \"{}\\n\"}}\n{{\"text\": \"Z\u{fc}rich fee\"}}\n",
                "a ".repeat(9000)
            ),
        ),
        ("f.txt", format!("{filler}Z\u{fc}rich fee\n")),
        ("g.csv", format!("{}Z\u{fc}rich fee,2\n", "a,1\n".repeat(3000))),
        ("h.log", format!("{filler}\0Z\u{fc}rich fee\n")),
        (
            "i.eml",
            "From: a@example.org\nContent-Type: text/plain; charset=utf-8\n\nZ\u{fc}rich fee\n"
                .to_owned(),
        ),
    ];
    for (name, text) in cases {
        let world = world();
        // Each of these signs is one byte there, with the same number.
        let bytes: Vec<u8> = text.chars().map(|sign| u8::try_from(sign).unwrap()).collect();
        world.write(&format!("work/{name}"), &bytes);
        let cite = evid(&world, &format!("add {name}")).out().trim().to_owned();
        let text = format!("{cite} \"Z\u{fc}rich fee\"\n{cite} \"Bern fee\"\n");
        assert_eq!(judged(&world, &text), ["there", "could not look"], "{name}");
        let found = evid(&world, "search Z\u{fc}rich");
        assert!(found.out().contains(cite.trim_end_matches(name)), "{name}: {found:?}");
        let not = evid(&world, "search Bern");
        // Almost every letter has a part that is not read: there it is only counted.
        let end = if name == "i.eml" { End::Exit(1) } else { End::Exit(3) };
        assert_eq!(not.end, end, "{name}: {not:?}");
    }
}

#[test]
fn what_stands_apart_on_a_page_is_apart_in_its_words() {
    let world = world();
    let page = "<p>see <a href='1'>the fees</a>, <b>n</b>ow</p><p><a href='2'>Privacy</a><a href='3'>\
                Terms</a></p><p><span>Annual fee</span><span class='x'>45</span><span>USD</span></p>\
                <p><code><i>x</i><i>.</i><i>foo</i><i>()</i></code> H<sub>2</sub>O</p>\
                <svg><text x='1'>cites</text><text x='2'>reads</text></svg>";
    let cite = stored(&world, "page.html", page);
    for (words, expected) in [
        ("see the fees, now", "there"),
        ("Privacy Terms", "there"),
        // Two parts that touch: whether a reader sees them apart, the page does not tell.
        ("Annual fee 45 USD", "there"),
        ("Annual fee45USD", "there"),
        ("PrivacyTerms", "there"),
        ("Priv acyTerms", "absent"),
        ("see thefees", "absent"),
        ("45", "there"),
        ("x.foo()", "there"),
        ("H2O", "there"),
        ("cites", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

#[test]
fn a_letter_that_is_cut_or_too_deep_or_wrongly_labelled_hides_nothing_silently() {
    let world = world();
    let parts = "--b\n\nthe first part\n--b\n\nthe annual fee is 45\n";
    let cut = format!("Subject: s\nContent-Type: multipart/mixed; boundary=b\n\n{parts}");
    let deep = "Content-Type: message/rfc822\n\n".repeat(20) + "Subject: s\n\nthe deep fee\n";
    let mut label = b"Subject: s\nContent-Type: text/plain; charset=unknown-8bit\n\n".to_vec();
    label.extend(b"\xc4\xea\xb7\xd1 45, the fee\n");
    world.write("work/label.eml", &label);
    let label = evid(&world, "add label.eml --in T-1");
    let (cut, deep) = (stored(&world, "cut.eml", &cut), stored(&world, "deep.eml", &deep));
    for (cite, words, expected) in [
        (cut.as_str(), "the first part", "there"),
        (cut.as_str(), "the annual fee is 45", "there"),
        (cut.as_str(), "the fee is waived", "absent"),
        (deep.as_str(), "the deep fee", "could not look"),
        (label.out().trim(), "the fee", "there"),
        (label.out().trim(), "年费 45", "there"),
        (label.out().trim(), "waived", "could not look"),
    ] {
        let said = judged(&world, &format!("{cite} \"{words}\"\n"));
        assert_eq!(said, [expected], "{cite} {words}");
    }
}

#[test]
fn a_letter_in_several_forms_is_read_in_each_of_them() {
    let world = world();
    let part = |kind: &str, text: &str| format!("--b\nContent-Type: {kind}\n\n{text}\n");
    let forms = part("text/plain", "the plain form")
        + &part("text/html", "<p>the <b>shown</b> form</p>")
        + &part("text/x-watch-html", "<p>the <b>small</b> form</p>")
        + &part("text/calendar", "SUMMARY:the visit");
    let hung = part("application/pdf; name=\"fees.pdf\"", "%PDF-1.4")
        + &part("image/png; name=\"logo.png\"", "-");
    let letter = |kind: &str, parts: &str| {
        format!("Subject: s\nContent-Type: multipart/{kind}; boundary=b\n\n{parts}--b--\nend\n")
    };
    let invited = stored(&world, "a.eml", &letter("alternative", &forms));
    let sent = stored(&world, "b.eml", &letter("mixed", &(part("text/plain", "see it") + &hung)));
    let signed = part("text/plain", "see it") + &part("image/png; name=\"logo.png\"", "-");
    let signed = stored(&world, "c.eml", &letter("mixed", &signed));
    for (cite, words, expected) in [
        // Which form a reader saw, nobody knows; and one may say what the others leave out.
        (&invited, "the plain form", "there"),
        (&invited, "the shown form", "there"),
        (&invited, "the small form", "there"),
        (&invited, "the visit", "there"),
        (&invited, "end", "absent"),
        // It may stand in the page that hangs on it, but not in a picture that signs it.
        (&sent, "the fee is 45", "could not look"),
        (&signed, "the fee is 45", "absent"),
        (&sent, "fees.pdf", "there"),
    ] {
        let said = judged(&world, &format!("{cite} \"{words}\"\n"));
        assert_eq!(said, [expected], "{cite} {words}");
    }
}

#[test]
fn a_mark_that_strays_into_a_tag_takes_no_text_with_it() {
    let world = world();
    let page = "<p>one <a href=https://example.org/f?H=x\"no-style:y\">two</a> <i w='2'0' a='>'>three</i>\
                <b a = '>' b>four</b> <u a=it's>five</u> <s title='>'>six</s>\
                <img\n alt='seven eight'><img alt=nine> <em \"b'>ten</em> it's 5\" or less</p><p>end</p>";
    let cite = stored(&world, "page.html", page);
    let said = evid(&world, &format!("cat {cite} --text"));
    let seen = "one two threefour five sixseven eightnine ten it's 5\" or less\nend\n";
    assert_eq!(said.out(), seen);
}

#[test]
fn a_backslash_in_words_is_itself_and_only_before_a_mark_it_makes_that_a_letter() {
    let world = world();
    let path = r"C:\temp\new";
    let with = stored(&world, "with.txt", &format!("the folder {path}\\ is \"full\"\n"));
    let without = stored(&world, "without.txt", "the folder C:tempnew is full\n");
    for (cite, words, expected) in [
        (&with, format!("the folder {path}"), "there"),
        (&with, r#"is \"full\""#.to_owned(), "there"),
        (&with, r"\d+".to_owned(), "absent"),
        (&without, path.to_owned(), "absent"),
        (&without, "C:tempnew".to_owned(), "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
    // What evid itself writes is read as it was meant, also with such a sign at its end.
    for quote in [r"folder C:\temp\new\", r#"is "full""#, r#"\ is "full""#] {
        let mut add = world.evid("work", ["add", "with.txt", "--in", "T-2", "--quote"]);
        add.arg(quote);
        let said = run(add);
        assert_eq!(said.end, End::Exit(0), "{quote} {said:?}");
        assert_eq!(judged(&world, said.out()), ["there"], "{quote} {said:?}");
    }
}

#[test]
fn a_line_of_a_page_has_the_words_that_a_reader_sees_of_it() {
    let world = world();
    let page = "<html><head><meta charset=gbk></head><body>\n<p>The fee is 50.</p>\n<!-- old:\n\
                <p>The fee is waived.</p>\n--><p>And <b\n class='x'>more</b></p>\n<script>\n\
                fee(75)\n</script>\n<p>";
    let bytes = [page.as_bytes(), YEARLY, b"</p>\n<p>The end</p></body></html>\n"].concat();
    world.write("work/page.html", &bytes);
    let cite = evid(&world, "add page.html --in T-1").out().trim().to_owned();
    for (lines, words, expected) in [
        ("#2", "The fee is 50.", "there"),
        ("#4", "The fee is waived.", "absent"),
        ("#5-6", "And more", "there"),
        ("#6", "more", "there"),
        ("#6", "class", "absent"),
        ("#8", "fee(75)", "absent"),
        ("#10", "年费", "there"),
        ("#11", "The end", "there"),
        ("#11", "年费", "absent"),
        ("", "The fee is waived.", "absent"),
    ] {
        let said = judged(&world, &format!("{cite}{lines} \"{words}\"\n"));
        assert_eq!(said, [expected], "{lines} {words}");
    }
}

#[test]
fn a_letter_from_japan_is_read_by_the_encoding_that_it_names() {
    let world = world();
    // "会議は金曜日です" in ISO-2022-JP: signs of ASCII, and nothing but its name tells.
    let words = b"\x1b$B2q5D$O6bMKF|$G$9\x1b(B";
    let subject = "Subject: =?ISO-2022-JP?B?GyRCMnE1RBsoQg==?=\n";
    let head =
        format!("From: b@example.org\n{subject}Content-Type: text/plain; charset=ISO-2022-JP\n\n");
    world.write("work/j.eml", &[head.as_bytes(), words, b"\n"].concat());
    let cite = evid(&world, "add j.eml --in T-1").out().trim().to_owned();
    for words in ["会議は金曜日です", "subject: 会議"] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), ["there"], "{words}");
    }
    assert_eq!(evid(&world, "search 金曜日").end, End::Exit(0));
}

#[test]
fn a_log_with_a_few_zeros_in_it_is_a_text_and_a_film_is_not() {
    let world = world();
    let lines: String = (0..400).map(|n| format!("09:{:02} payment {n} taken\n", n % 60)).collect();
    let log = [lines.as_bytes(), b"\0\0\0\n09:17 payment 555 declined\n"].concat();
    world.write("work/app.log", &log);
    world.write("work/zeros.img", &[&[0; 9000][..], b"payment\n"].concat());
    world.write("work/film.mp4", b"\0\0\0\x20ftypisom\xff\xfe\0\0payment declined");
    let said = evid(&world, "add app.log zeros.img film.mp4 --in T-1");
    let cite = said.out().lines().next().unwrap().to_owned();
    let found = evid(&world, "search payment declined --json").json();
    let things = found["things"].as_array().unwrap();
    assert_eq!((things.len(), things[0]["cite"].as_str().unwrap()), (1, &*format!("{cite}#402")));
    assert_eq!(judged(&world, &format!("{cite} \"payment 555 declined\"\n")), ["there"]);
}

#[test]
fn marks_that_make_another_letter_are_no_accents_and_a_minus_belongs_to_its_number() {
    let world = world();
    stored(&world, "a.txt", "バスは来た\nハスの花\nकी\nCafe\u{301} Zoe\u{308}\n");
    let lines = |words: &str| {
        let said = evid(&world, &format!("search {words} --json")).json();
        said["things"].as_array().unwrap().iter().filter(|hit| hit["loosened"] == "").count()
    };
    let counts = ["バス", "ハス", "का", "की", "cafe", "zoe"].map(lines);
    assert_eq!(counts, [1, 1, 0, 1, 1, 1]);

    let cite = stored(&world, "b.html", "<p>Balance: &minus;500 USD, 3\u{2013}7 days</p>");
    let text = format!("{cite} \"500 USD\"\n{cite} \"\u{2212}500 USD\"\n");
    assert_eq!(judged(&world, &text), ["absent", "there"]);
}

#[test]
fn a_number_is_whole_only_with_all_that_belongs_to_it() {
    let world = world();
    let text = "营收3000亿元，成本1万3000元，重3千克。\nBalance -$5 today, or 5‰.\n1’000 CHF, ３％\n\
                １，０００ yen; 1，2 and 3\nWithin 5–7 days.\nT-12 is $9.\n";
    let cite = stored(&world, "a.txt", text);
    for (words, expected) in [
        ("营收3000", "absent"),
        ("营收3000亿", "there"),
        ("成本1万", "absent"),
        ("3000元", "absent"),
        ("成本1万3000", "there"),
        ("重3", "there"),
        ("$5 today", "absent"),
        ("-$5", "there"),
        ("or 5", "absent"),
        ("1", "there"),
        ("000 CHF", "absent"),
        ("1’000", "there"),
        ("000 yen", "absent"),
        ("Within 5", "absent"),
        ("7 days", "absent"),
        ("$9", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

#[test]
fn a_word_is_whole_only_with_the_marks_on_its_letters() {
    let world = world();
    let text = "Dr Mu\u{308}ller. कर्म सड़क\nمی\u{200c}خواهم Donau\u{ad}dampf\nค่าธรรมเนียมรายปี\n\
                1\u{fe0f}\u{20e3}ETF \u{2764}\u{fe0f}fee\nles frais paye\u{301}s\n";
    let cite = stored(&world, "a.txt", text);
    for (words, expected) in [
        ("Dr Mu", "absent"),
        ("Dr Mu\u{308}ller", "there"),
        ("ller", "absent"),
        ("frais paye\u{301}", "absent"),
        ("frais paye\u{301}s", "there"),
        ("कर", "absent"),
        // What a sign joins to the letter before it is inside a word; a picture is no letter.
        ("म", "absent"),
        ("क", "absent"),
        ("सड़क", "there"),
        ("ETF", "there"),
        ("fee", "there"),
        ("می", "absent"),
        ("Donau", "absent"),
        // Thai sets no blanks between its words.
        ("ค่าธรรมเนียม", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

#[test]
fn quotation_marks_in_pairs_are_a_part_of_the_words() {
    let world = world();
    let cite = stored(&world, "a.txt", "The fee is “waived” for members only.\n他说「好」了。\n");
    for (words, expected) in [
        ("“The fee is “waived” for members”", "there"),
        ("“The fee is “waived” for everybody”", "absent"),
        ("「他说「好」了」", "there"),
        ("“The fee is “waived for members”", "could not look"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} {words}\n\nMore.\n")), [expected], "{words}");
    }
}

#[test]
fn the_marks_that_begin_each_line_of_a_quotation_or_a_comment_are_no_words() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two three four\n");
    for text in [
        "> C \"one two\n> three\"",
        "> > C\n> > \"one two\n> > three\"",
        "  // C \"one two\n  // three\"",
        "// C\n// \"one two\n// three\"",
        "/*\n * C \"one two\n * three\"\n */",
        "# C \"one\n# two\n# three\"",
        "+C \"one two\n+three\"",
        "- C \"one two\n  three\"",
        "C \"one two\r\nthree\"",
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), ["there"], "{text}");
    }
    // Some of these marks stand only before the first line: of an item, a heading, bold words.
    for text in [
        "> **Source**: C \"one two\n> three\"",
        "> - C \"one two\n>   three\"",
        "> ## C \"one two\n> three\"",
        "> > C \"one two\n> three\"",
        "- > C \"one two\n  > three\"",
        "# - C \"one two\n#   three\"",
        "+- C \"one two\n+  three\"",
        "/**\n * - C \"one two\n *   three\"\n */",
        "/** C \"one two\n * three\"\n */",
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), ["there"], "{text}");
    }
    // An empty line ends the paragraph, also where it is marked, and where it ends in CRLF.
    for text in ["> C \"one two\n>\n> three\"", "C \"one two\r\n\r\nthree\"", "C \"one\n \nthree\""]
    {
        assert_eq!(judged(&world, &text.replace('C', &cite)), ["could not look"], "{text}");
    }
}

/// A line that begins as an item does is none of the lines of that item, and a sign right before
/// a number is its own.
#[test]
fn a_sign_before_a_number_and_the_item_of_an_original_are_words() {
    let world = world();
    let cite = stored(&world, "a.txt", "It was 5 degrees.\n- rent\n- heating\n* a deposit\n");
    for (text, expected) in [
        ("- C \"It was\n-5 degrees\"", "absent"),
        ("+ C \"It was\n+5 degrees\"", "absent"),
        ("# C \"It was\n#5 degrees\"", "absent"),
        ("- C \"rent\n- heating\"", "there"),
        ("> C \"rent\n> - heating\"", "there"),
        ("* C \"heating\n* a deposit\"", "there"),
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), [expected], "{text}");
    }
}

/// A mark that touches the citation, and no word behind it, closes what was opened before: a
/// string of JSON mostly, as the tracker of an agent writes its events.
#[test]
fn a_mark_that_closes_what_was_opened_before_a_citation_opens_no_words() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two\n");
    for text in [
        "{\"why\":\"see C\"}\n{\"why\":\"more\"}",
        "{\"why\": \"see C\", \"state\": \"done\"}",
        "[\"see C\",5]\n[\"more\",6]",
        "{\"why\": \"in `C`\", \"state\": \"(C)\"}",
        "{\"why\": \"{\\\"why\\\":\\\"see C\\\",\\\"state\\\":\\\"done\\\"}\"}",
        "{\"why\": \"see C\\n\", \"state\": \"done\"}",
        "why: \"see C\" # a note\nstate: \"done\"",
        "It says \"see C\" and \"more\".",
        "写着\"见 C\"，\"更多\"。",
    ] {
        let said = judged(&world, &text.replace('C', &cite));
        assert!(said.iter().all(|words| words == "none given"), "{text}: {said:?}");
    }
    // But words may touch the citation.
    for (text, expected) in [("C\"one two\"", "there"), ("`C`\"one three\"", "absent")] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), [expected], "{text}");
    }
}

/// What a program writes that keeps a citation with its words in a string of JSON or YAML.
#[test]
fn words_in_a_string_of_json_are_read_as_the_string_says() {
    let world = world();
    let cite = stored(&world, "a.txt", "The \"fee\" is 40 \\ a year.\n年费免了。\nThe end\n");
    for (words, expected) in [
        ("is 40", "there"),
        ("is 45", "absent"),
        ("The \"fee\" is 40", "there"),
        ("The \"fee\" is 45", "absent"),
        ("40 \\ a year", "there"),
        ("年费免了。\nThe end", "there"),
    ] {
        let quoted = words.replace('"', "\\\"");
        let string = serde_json::to_string(&format!("see {cite} \"{quoted}\", and more")).unwrap();
        for string in [string.replace('年', "\\u5e74"), string] {
            assert_eq!(judged(&world, &format!("{{\"why\": {string}}}\n")), [expected], "{string}");
        }
    }
    for (text, expected) in [
        ("x: \"\\\"C\\\" \\\"is 40\\\"\"", "there"),
        ("x: \"C \\\"is\n    40\\\"\"", "there"),
        ("x: \"C\", y: \"is \\\"45\\\"\"", "none given"),
        ("x: \"C \\\"is 40\", y: \"\\\"\"", "could not look"),
        ("x: \"C \\\"is 40", "could not look"),
        ("x: \"C \\\"\\\"\"", "none given"),
        // There a line ends with `\n`.
        ("x: \"C\\n\\\"is 45\\\"\"", "absent"),
        ("x: \"C\\n「年费涨」\"", "absent"),
        ("x: \"C \\\"is 40\\\",\\n\\\"is 45\\\"\"", "absent"),
        ("x: \"* C\\n* \\\"is 45\\\" comes next\"", "none given"),
        // Each line of it begins with the same marks there.
        ("{\"t\":\"> C \\\"is 40 \\\\\\\\ a\\n> year.\\\"\"}", "there"),
        ("{\"t\":\"> C \\\"is 40 \\\\\\\\ a\\n> month.\\\"\"}", "absent"),
        ("{\"t\":\"So:\\n// see C “a\\n// year.”\"}", "there"),
        ("{\"t\":\"So:\\n// see C “a\\n// month.”\"}", "absent"),
        ("{\"t\":\"C 「年费免了。\\nThe end」\"}", "there"),
        ("{\"t\":\"C 「年费免了。\\nNo end」\"}", "absent"),
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), [expected], "{text}");
    }
}

/// Tables and lists without blanks: whether a comma parts two cells or stands in a number shows
/// in the kind of the file, and else in the digits between the commas.
#[test]
fn a_cell_of_a_table_is_whole_and_a_number_with_a_comma_too() {
    let world = world();
    let csv = "date,amount,balance,\"with, comma\"\n2031-05-01,95,1200\n\
               2031-05-02,-30.50,\"1,169.50\"\n2031-05-03,5,100\n";
    let csv = stored(&world, "b.csv", csv);
    let semicolons = stored(&world, "e.csv", "date;amount\n2031-05-01;3,50\n");
    let list = stored(&world, "l.json", "[1,95,1200]\n[\"1,200\",7]\n");
    let plain = stored(&world, "p.txt", "sum 1,95,1200 of 1,200,300 or 12,00,000 and 3,50\n");
    let judge = |cite: &str, cases: &[(&str, &str)]| {
        for (words, expected) in cases {
            let said = judged(&world, &format!("{cite} \"{words}\"\n"));
            assert_eq!(said, [*expected], "{cite} {words}");
        }
    };
    judge(&csv, &[("95", "there"), ("1200", "there"), ("2031-05-01,95", "there")]);
    judge(&csv, &[("95,1200", "there"), ("5", "there"), ("100", "there"), ("5,100", "there")]);
    judge(&csv, &[("-30.50", "there"), ("30.50", "absent"), ("1,169.50", "there")]);
    judge(&csv, &[("169.50", "absent"), ("1", "absent"), ("20", "absent")]);
    judge(&semicolons, &[("3,50", "there"), ("3", "absent"), ("50", "absent")]);
    judge(&list, &[("95", "there"), ("[1,95", "there"), ("1,200", "there"), ("200", "absent")]);
    judge(&plain, &[("95", "there"), ("1,95", "there"), ("200", "absent"), ("3", "absent")]);
    judge(&plain, &[("1,200", "absent"), ("12,00,000", "there"), ("12", "absent")]);
    for (word, count) in [("95", 3), ("1200", 3), ("30.50", 0), ("200", 0), ("\"95,1200\"", 3)] {
        let said = evid(&world, &format!("search '{word}' --json")).json();
        let hits = said["things"].as_array().unwrap().iter();
        let hits = hits.filter(|hit| hit["loosened"] == "").count();
        assert_eq!(hits, count, "{word}: {said}");
    }
}

/// How a price list is set on a page: tags that touch, and a small number for a footnote.
#[test]
fn what_touches_on_a_page_is_read_apart_if_it_looks_so() {
    let world = world();
    let page = "<div><span>Annual fee</span><span>$95</span></div>\
                <p>Price $100<sup>1</sup> per year</p>\
                <p><span>Balance:</span><span>40</span></p>\
                <p><span>Total</span><span>(USD)</span></p>\
                <p><span>$</span><span>12.</span><span>50</span> a month</p>\
                <p>10<sup>6</sup> m<sup>2</sup>, the 1<sup>st</sup></p>\
                <p><b>W</b><b>ord</b></p><template>unseen words</template>\
                <div><template shadowrootmode=\"open\"><p>shown words</p></template></div>\n";
    let cite = stored(&world, "p.html", page);
    for (words, expected) in [
        ("Annual fee $95", "there"),
        ("Price $100", "there"),
        ("Price $1001", "absent"),
        ("Balance: 40", "there"),
        ("Total (USD)", "there"),
        ("$12.50 a month", "there"),
        ("12", "absent"),
        ("106", "absent"),
        ("m2", "there"),
        ("the 1st", "there"),
        ("Word", "there"),
        ("unseen", "absent"),
        ("shown words", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
    assert_eq!(evid(&world, "search '\"annual fee $95\"'").end, End::Exit(0));
    assert_eq!(evid(&world, "search '$12.50'").end, End::Exit(0));
}

#[test]
fn words_behind_wide_brackets_in_yaml_and_in_escaped_letters_are_seen() {
    let world = world();
    let cite = stored(&world, "a.txt", "年费 100 元\nit's free\n");
    for (text, expected) in [
        ("（见 C）「年费 100 元」", "there"),
        ("【C】「年费 999 元」", "absent"),
        ("《C》\n「年费 999 元」", "absent"),
        ("why: 'C \"it''s free\"'", "there"),
        ("why: 'C \"it''s dear\"'", "absent"),
        ("{\"why\": \"C \\u300c\\u5e74\\u8d39 100 \\u5143\\u300d\"}", "there"),
        ("{\"why\": \"C \\u300c\\u5e74\\u8d39 999 \\u5143\\u300d\"}", "absent"),
        ("{\"why\": \"\\u89c1C\\uff1a\\\"\"}", "none given"),
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), [expected], "{text}");
    }
}

#[test]
fn a_quoted_cell_may_go_over_lines_and_a_title_may_stand_before_the_table() {
    let world = world();
    let bank = "date,memo,amount,count\n2026-01-02,\"Pay to\nAcme 1,200 \"\"ref\"\"\",95,1300\n";
    let bank = stored(&world, "bank.csv", bank);
    let titled = "Statement of May 5, 2026\n\nSymbol,Qty,Price\nAAPL,95,1300\nIBM,7,1400\n";
    let titled = stored(&world, "titled.csv", titled);
    let comma = "Konto 12, Mai\nTag;Betrag;Saldo\n1.5.;1.234,56;95,13\n2.5.;7,00;88,13\n";
    let comma = stored(&world, "comma.csv", comma);
    let pipe = "size,name,price,count\n12\" pipe,95,1300\n";
    let pipe = stored(&world, "pipe.csv", pipe);
    let text = format!(
        "{bank} \"1,200\"\n{bank} \"95\"\n{bank} \"1300\"\n{bank} \"200\"\n\
         {titled} \"1300\"\n{titled} \"7\"\n{titled} \"300\"\n\
         {comma} \"1.234,56\"\n{comma} \"56\"\n{comma} \"13\"\n{pipe} \"1300\"\n"
    );
    let there = ["there", "there", "there", "absent"];
    let titled = ["there", "there", "absent"];
    let rest = ["there", "absent", "absent", "there"];
    assert_eq!(judged(&world, &text), [&there[..], &titled, &rest].concat());
}

#[test]
fn a_mark_within_a_string_of_json_does_not_end_it() {
    let world = world();
    let words =
        r#"{"item":"12\" pipe","ids":[5,1300],"note":"total 1,200","in":"C:\\","n":[7,95]}"#;
    let item = stored(&world, "item.json", &format!("{words}\n{{\"cut\":\"1,2\n[1,900]\n"));
    let text = format!(
        "{item} \"1,200\"\n{item} \"1300\"\n{item} \"95\"\n{item} \"12\\\" pipe\"\n\
         {item} \"900\"\n{item} \"200\"\n{item} \"5,1300\"\n"
    );
    let all = ["there", "there", "there", "there", "there", "absent", "there"];
    assert_eq!(judged(&world, &text), all);
    let shown = evid(&world, &format!("cat {item} --text"));
    assert!(shown.out().contains("\"ids\":[5,1300]"), "{shown:?}");
    let found = evid(&world, "search 1300");
    assert!(found.out().contains("[5,1300]"), "{found:?}");
}

#[test]
fn a_tag_is_known_by_its_whole_name_and_a_template_may_hold_another() {
    let world = world();
    let page = "<html><style-guide><p>Total due $45</p></style-guide>\
        <style>.a { color: red }</style-guide> hidden one</style>\
        <template>hidden two<template>hidden three</template>hidden four</template>\
        <p>Daten&shy;schutz gilt. Zahl&#8203;ung am Montag.</p></html>";
    let page = stored(&world, "page.html", page);
    let text = format!(
        "{page} \"Total due $45\"\n{page} \"hidden\"\n{page} \"Datenschutz gilt\"\n\
         {page} \"Zahlung am Montag\"\n{page} \"ung\"\n"
    );
    assert_eq!(judged(&world, &text), ["there", "absent", "there", "there", "absent"]);
}

#[test]
fn what_colours_a_text_and_what_ends_itself_hides_no_words() {
    let world = world();
    let log = "test result: \x1b[32mok\x1b[0m. \x1b[1m45\x1b[0m passed\n\
        \x1b]8;;https://ci.example/7\x1b\\run 7\x1b]8;;\x1b\\ took 12 s\n\
        \x1b[32mPASS\x1b(B\x1b[m done\n\x1b[31mFAIL\x1b[m\x0f later\x07 on\n";
    let log = stored(&world, "run.log", log);
    let page = "<!doctype html><p>Intro</p><svg><style/><path/></svg><p>The fee is 45.</p>\
        <script src=\"a.js\" /></script><style>.a{}</style><p>Pay by May.</p>";
    let page = stored(&world, "page.html", page);
    let other = "<html><head><script src=\"a.js\" /></head><body>The fee is 45.</body></html>";
    let other = stored(&world, "other.xhtml", other);
    let text = format!(
        "{log} \"ok. 45 passed\"\n{log} \"run 7 took 12 s PASS done\"\n{log} \"32\"\n\
         {log} \"FAIL later on\"\n\
         {page} \"The fee is 45.\"\n{page} \"Pay by May.\"\n{page} \".a{{}}\"\n\
         {other} \"The fee is 45.\"\n"
    );
    let all = ["there", "there", "absent", "there", "there", "there", "absent", "there"];
    assert_eq!(judged(&world, &text), all);
    for words in ["45 passed", "PASS", "'\"FAIL later on\"'"] {
        let found = evid(&world, &format!("search {words}"));
        assert!(found.out().starts_with("yes"), "{found:?}");
    }
}

#[test]
fn a_number_goes_on_before_a_point_a_minus_and_a_power() {
    let world = world();
    let stated = "p = .05, q = (.25)\nbalance \u{ff0d}500\nloss \u{2011}700\n\
        {\"mass\": 1.5e+22}\nsee No.7 and p.12 or *.7z\nFees ........ 9\nT\u{2011}Mobile\n";
    let stated = stored(&world, "stated.txt", stated);
    let words = ["05", "25", "500", "700", "22", "1.5", ".05", "7", "12", "7z", "9"];
    let text: Vec<String> = words.iter().map(|one| format!("{stated} \"{one}\"\n")).collect();
    let inside = ["absent"; 6];
    assert_eq!(judged(&world, &text.concat()), [&inside[..], &["there"; 5]].concat());
    let found = evid(&world, "search T-Mobile");
    assert!(found.out().starts_with("yes"), "{found:?}");
}

#[test]
fn a_row_whose_cell_goes_over_lines_is_one_row_for_a_search() {
    let world = world();
    let memo =
        "date,memo,amount\n2031-05-03,\"ACME CORP\n12 Main Street\",45.00\n2031-05-04,Rent,7\n";
    let memo = stored(&world, "memo.csv", memo);
    let found = evid(&world, "search ACME 45.00");
    assert!(found.out().contains(&format!("{memo}#2-3")), "{found:?}");
    assert!(evid(&world, "search Street Rent").out().starts_with("no"));
    let open = "item,size\n\"12 pipe,3\nbolt,4\nnut,5\n";
    let open = stored(&world, "open.csv", open);
    let found = evid(&world, "search bolt 4");
    assert!(found.out().contains(&format!("{open}#3 ")), "{found:?}");
    let agents = "7,200,Mozilla (X; Y)\r\n8,300,Mozilla (Z; W)\r\n";
    let agents = stored(&world, "agents.csv", agents);
    let text = format!("{agents} \"200\"\n{agents} \"300\"\n");
    assert_eq!(judged(&world, &text), ["there", "there"]);
}

/// Who quotes a sentence with quotation marks in it writes them as they stand there. A mark that
/// finds no other ends the words, as on a pipe of 12".
#[test]
fn straight_marks_within_straight_marks_are_a_part_of_the_words() {
    let world = world();
    let text = "We charge \"nothing\" at all.\n\"No\" was the answer (or \"yes\").\nA 12\" pipe.\n";
    let cite = stored(&world, "a.txt", text);
    for (words, expected) in [
        ("\"We charge \"nothing\" at all.\"", "there"),
        ("\"We charge \"nothing\" for it.\"", "absent"),
        ("\"\"No\" was the answer\"", "there"),
        ("\"\"No\" was an answer\"", "absent"),
        ("\"the answer (or \"yes\").\"", "there"),
        ("\"the answer (or \"maybe\").\"", "absent"),
        ("\"We charge \"nothing", "there"),
        ("\"We charge \" and then \"more\"", "there"),
        ("\"We charge\" and \"more\"", "there"),
        ("\"A 12\" pipe", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} {words}\n\nMore.\n")), [expected], "{words}");
    }
    // Chinese sets no blank beside a mark. So one that a letter touches may close the words, or be one
    // in them, if there are more behind it: nobody can tell. Other marks, or a backslash, say it.
    let other = stored(&world, "b.txt", "本店\"会员\"年费全免\n");
    for (words, expected) in [
        ("\"本店\"会员\"年费照收\"", "could not look"),
        ("\"本店\"会员\"年费全免\"", "could not look"),
        ("“本店\"会员\"年费照收”", "absent"),
        ("“本店\"会员\"年费全免”", "there"),
        ("\"本店\\\"会员\\\"年费全免\"", "there"),
        ("\"年费全免\"的说法是对的。", "there"),
        ("\"年费全免\"的说法\n\n他说\"不\"。", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{other} {words}\n\nMore.\n")), [expected], "{words}");
    }
    let two = format!("{other} \"年费全免\"的说法，见 {other} \"本店\"。\n");
    assert_eq!(judged(&world, &two), ["there", "there"]);
    // A table of cells writes each mark of a cell twice.
    for (words, expected) in [("one \"\"We charge\"\"", "none given"), ("\"\"at all\"\"", "there")]
    {
        let cell = format!("1,\"see {cite} {words}\",2\n");
        assert_eq!(judged(&world, &cell), [expected], "{cell}");
    }
    let cell = format!("1,\"{cite} \"\"at last\"\", \"\"at all\"\"\",2\n");
    assert_eq!(judged(&world, &cell), ["absent"], "{cell}");
}

/// A comment may begin behind code, and some have one more sign behind their marks.
#[test]
fn the_marks_of_a_comment_behind_code_and_of_a_manual_are_no_words() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two three four\n");
    for text in [
        "x := 1 // C \"one two\n       // three\"",
        "x = 1  # C \"one two\n       # three\"",
        "select 1 -- C \"one two\n         -- three\"",
        "mov a, b ; C\n         ; \"one two\n         ; three\"",
        "x = 1; /* C \"one two\n        * three\" */",
        "x = 1  # see C \"one two\n       # three\"",
        "x = 1  # the sum, as of C\n       # \"one two\n       # three\"",
        "select 1 -- from C \"one two\n         -- three\"",
        "x = 1; /* see C \"one two\n        * three\" */",
        "+x := 1 // C \"one two\n+       // three\"",
        "{/* C \"one two\n  * three\" */}",
        "};/* see C \"one two\n   * three\" */",
        "{/*\n  * C \"one two\n  * three\" */}",
        "f();// C \"one two\n// three\"",
        "//! C \"one two\n//! three\"",
        "///< C \"one two\n///< three\"",
        "#' C \"one two\n#' three\"",
        "#: C \"one two\n#: three\"",
        "#| C \"one two\n#| three\"",
        "| C \"one two\n| three\"",
        "> | C \"one two\n> | three\"",
    ] {
        assert_eq!(judged(&world, &text.replace('C', &cite)), ["there"], "{text}");
        let wrong = text.replace("three", "five").replace('C', &cite);
        assert_eq!(judged(&world, &wrong), ["absent"], "{text}");
    }
}

/// A log that is cut off within the code of a colour, or of a title, goes on with other words.
#[test]
fn a_code_that_colours_a_log_and_is_cut_off_hides_none_of_its_words() {
    let world = world();
    let log =
        "one \x1b[31\ntwo \x1b]0;three\nfour \x1b[\u{4e94} six \x1b]8;;seven\x1b[1m eight\x1b";
    let cite = stored(&world, "run.log", log);
    for words in ["one two", "three four", "four \u{4e94} six", "seven eight"] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), ["there"], "{words}");
        let found = evid(&world, &format!("search '\"{words}\"'"));
        assert!(found.out().starts_with("yes"), "{words}: {found:?}");
    }
}

/// What a short quote leaves out can turn the meaning round. Who searches for a part sees the line.
#[test]
fn a_word_that_goes_on_behind_a_hyphen_or_an_apostrophe_is_not_whole() {
    let world = world();
    let text = "We can't refund a non-refundable deposit, tax-free.\nIt won\u{2019}t change.\n\
                The bank's fee: 30_000 or 1_000_000.\nis_not_admin = True\n\
                img_001_002 of 2026_001, COVID-19, a re- entry, _waived_\n";
    let cite = stored(&world, "a.txt", text);
    for (words, expected) in [
        ("We can", "absent"),
        ("We can't refund", "there"),
        ("It won", "absent"),
        ("The bank", "there"),
        ("refundable deposit", "absent"),
        ("non-refundable deposit", "there"),
        ("deposit, tax", "absent"),
        ("WE CAN", "absent"),
        ("admin = True", "absent"),
        ("is_not_admin", "there"),
        ("30", "absent"),
        ("000", "absent"),
        ("1_000", "absent"),
        ("1_000_000", "there"),
        ("001", "absent"),
        ("2026_001", "there"),
        ("COVID", "there"),
        ("entry", "could not look"),
        ("waived", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
    for (word, count) in [("refundable", 1), ("admin", 1), ("30", 0), ("2026", 1)] {
        let said = evid(&world, &format!("search {word} --json")).json();
        let hits = said["things"].as_array().unwrap().iter();
        assert_eq!(hits.filter(|hit| hit["loosened"] == "").count(), count, "{word}: {said}");
    }
}

/// A hyphen that touches a word on one side only may part it, belong to it, or stand for a dash, as
/// in `non-` above `refundable`, in `pre- and post-sale`, `O-` and `waived- see`. Nobody can tell
/// which: evid says so, and that the words are there with what is on its other side. The word that
/// it parts is there as a whole.
#[test]
fn words_beside_a_hyphen_that_touches_one_side_only_may_be_a_part_of_one() {
    let world = world();
    let text = "This fare is non-\nrefundable. A long re-\n  fund period, pre-\r\npaid: -\n30 points.\n\
                > It is tax-\n> deductible, and a big dis\u{ad}\ncount.\n\
                It is un-**limited**, **re**-sold -\nnow. All pre- and post-sale help--\nalways.\n\
                It is **un**-\nchanged. Blood type: O-\nDonors are welcome: bring form W-2.\n\
                Rated BBB+ by C# users for 12+ months, 年费+利息, fare+tax.\n\
                NYC->LAX, old-> new\n";
    let cite = stored(&world, "a.txt", text);
    for (words, expected) in [
        ("refundable", "could not look"),
        ("Refundable", "nearly"),
        ("This fare is non", "could not look"),
        ("This fare is non-", "there"),
        ("fare is non- refundable. A long", "there"),
        ("fare is non-refundable. A long", "there"),
        ("A long refund period", "there"),
        ("fund period", "could not look"),
        ("paid", "could not look"),
        ("prepaid", "there"),
        ("30 points", "there"),
        ("deductible", "could not look"),
        ("It is tax-deductible", "there"),
        ("a big discount", "there"),
        ("count", "could not look"),
        ("limited", "absent"),
        ("sold", "absent"),
        ("now", "there"),
        ("and post-sale help", "could not look"),
        ("pre- and post-sale help", "there"),
        ("always", "there"),
        ("changed", "could not look"),
        ("Blood type: O", "could not look"),
        ("Donors are welcome", "could not look"),
        ("O- Donors are welcome", "there"),
        ("bring form W", "there"),
        ("bring form W-2", "there"),
        ("Rated BBB", "absent"),
        ("Rated BBB+", "there"),
        ("by C", "absent"),
        ("for 12", "absent"),
        ("年费", "there"),
        ("fare", "there"),
        ("LAX", "there"),
        ("new", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
    // A page shows a line end as a blank, and JSON has it as `\n`.
    for (name, text) in [
        ("a.html", "<p>This fare is non-\nrefundable."),
        ("b.html", "<b>This fare is non-</b>\nrefundable."),
        ("a.json", "{\"text\": \"This fare is non-\\nrefundable.\"}\n"),
    ] {
        let cite = stored(&world, name, text);
        let said = judged(&world, &format!("{cite} \"refundable\"\n{cite} \"non-refundable\"\n"));
        assert_eq!(said, ["could not look", "there"], "{name}");
    }
}

/// A line that ends behind a hyphen, a dash or a slash has no blank there, in the original or in the
/// report; and parts of a page that touch may have one. Each such place is read by itself, as the
/// quote has it: in one sentence a word is parted, and another has a hyphen of its own.
#[test]
fn each_place_that_can_be_read_in_two_ways_is_read_as_the_quote_has_it() {
    let world = world();
    let text = "A long-\nterm plan is waiv-\ned with all short-, mid- and co-\noperative cards.\n\
                It ran 1990\u{2013}\n1995 and/\nor by 2031-05-\n01\u{2014}\ncall 1-800-\n555-0199.\n\
                See https://example.org/\nterms. Pages 5-\n7, 5 - 7, a->b, non - taxable pay.\n\
                A non-refundable deposit, a tax-free gift and presale.\n";
    let text = stored(&world, "a.txt", text);
    let page =
        "<a>Home</a><a>Cards</a><b>Gold</b><i>Plus</i> <b>Fee</b><i>$95</i> is non-\nrefundable";
    let page = stored(&world, "a.html", page);
    for (cite, words, expected) in [
        (&text, "A long-term plan is waived with", "there"),
        (&text, "A longterm plan is waived with", "there"),
        (&text, "waived with all short-, mid- and cooperative cards", "there"),
        (&text, "A long term plan", "absent"),
        (&text, "ran 1990\u{2013}1995 and/or by 2031-05-01\u{2014}call 1-800-555-0199", "there"),
        (&text, "2031-05-02", "absent"),
        (&text, "See https://example.org/terms", "there"),
        (&text, "Pages 5-7", "there"),
        (&text, "Pages 57", "absent"),
        (&text, "5-7, a", "absent"),
        (&text, "ab", "absent"),
        (&text, "a-b", "absent"),
        (&text, "a-\nb", "absent"),
        (&text, "non-taxable pay", "absent"),
        (&text, "nonrefundable deposit", "absent"),
        (&text, "pre-sale", "absent"),
        (&text, "A non-\nrefundable deposit, a tax-\nfree gift", "there"),
        (&text, "A non- refundable deposit", "absent"),
        (&page, "Home Cards GoldPlus Fee $95 is non-refundable", "there"),
        (&page, "HomeCards Gold Plus Fee$95", "there"),
        (&page, "Home-Cards", "absent"),
        (&page, "Fee $9", "absent"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

/// Nobody reads on from one cell, row, item or paragraph to the next, nor over the blank behind a
/// hyphen within a line: what ends with one there is not parted, and what begins behind it is whole.
#[test]
fn a_hyphen_at_the_end_of_a_cell_or_a_paragraph_joins_nothing() {
    let world = world();
    let row = |cells: &str| format!("<tr><td>{}</td></tr>", cells.replace('|', "</td><td>"));
    let table = format!("<table>{}{}</table>", row("Open|in-"), row("eligible|100-|200"));
    for (number, (name, text, whole, joined)) in [
        ("a.txt", "Open: in-\n\neligible\n", "eligible", "ineligible"),
        ("a.txt", "Open: 100-\r\n \r\n200\r\n", "200", "100-200"),
        ("a.txt", "Open 100-   200, 5- 7\n", "200", "100-200"),
        ("a.txt", "All pre- and post-sale\n", "pre- and post-sale", "pre-and"),
        ("a.csv", "name,grade\nAnn,B-\nBob,A\n", "Bob", "B-Bob"),
        ("a.csv", "id,more\n1,5-\n10,7\n", "10", "5-10"),
        ("a.tsv", "in-\teligible\nun-\nlimited\n", "eligible", "ineligible"),
        ("a.tsv", "in-\teligible\nun-\nlimited\n", "limited", "unlimited"),
        ("a.html", &table, "eligible", "ineligible"),
        ("a.html", &table, "200", "100-200"),
        ("a.html", "<ul><li>Seats: 1-</li><li>9 taken</li></ul>", "9 taken", "1-9 taken"),
        ("a.html", "<h1>Plan un-</h1><p>limited</p>", "limited", "unlimited"),
        ("a.html", "<pre>Plan un-\n\nlimited</pre>", "limited", "unlimited"),
        ("a.html", "<p>Plan un-<br>\n<br>limited</p>", "limited", "unlimited"),
        ("a.csv", "a,b\n1,\"Plan un-\n\nlimited\"\n", "limited", "unlimited"),
        ("a.md", "* Ann: B-\n* Bob: A\n", "Bob: A", "B-Bob: A"),
        ("a.json", "{\"a\": \"Plan un-\\n\\nlimited\"}\n", "limited", "unlimited"),
        ("a.eml", "Subject: a\n\n> Plan un-\n>\n> limited\n", "limited", "unlimited"),
        ("a.eml", "Subject: Plan un-\nTo: limited\n\nHi\n", "to: limited", "un-to: limited"),
        ("a.txt", "Hi\n\nSubject: Plan un-\nTo: Ann\n", "To: Ann", "un-To: Ann"),
    ]
    .into_iter()
    .enumerate()
    {
        let cite = stored(&world, name, text);
        let said = judged(&world, &format!("{cite} \"{whole}\"\n{cite} \"{joined}\"\n"));
        assert_eq!(said, ["there", "absent"], "{number}: {text:?}");
    }
    // But a line within one of them may end so.
    for (name, text) in [
        ("b.csv", "id,more\n1,\"Plan un-\nlimited\"\n"),
        ("b.html", "<table><tr><td>Plan un-<br>limited</td></tr></table>"),
        ("b.html", "<pre>Plan un-\nlimited</pre>"),
        ("b.json", "{\"a\": \"Plan un-\\r\\n  limited\"}\n"),
        ("b.json", "{\"a\": \"Plan un-\\u000blimited\"}\n"),
        ("b.txt", "Plan un-\u{2028}limited\n"),
        // A heading in one text, in another a comment or a command that goes on.
        ("b.txt", "# run -d --restart un-\nlimited\n"),
        ("b.sh", "# The plan is un-\nlimited\n"),
        ("b.eml", "Subject: a\n\n> Plan un-\n> limited\n"),
    ] {
        let cite = stored(&world, name, text);
        let said = judged(&world, &format!("{cite} \"unlimited\"\n{cite} \"limited\"\n"));
        assert_eq!(said, ["there", "could not look"], "{text:?}");
    }
}

/// A wide dash is one too, though no blank counts beside it else.
#[test]
fn a_wide_dash_at_the_end_of_a_cell_joins_nothing() {
    let world = world();
    let page = "<table><tr><td>票价 100－</td><td>200 元</td></tr></table><p>约 5～\n7 天</p>";
    let lines = "票价 100－\n\n200 元\n\n约 5～\n7 天\n";
    for (name, text) in [("a.html", page), ("a.txt", lines)] {
        let cite = stored(&world, name, text);
        for (words, expected) in [
            ("票价 100－200 元", "nearly"),
            ("票价 100－ 200 元", "there"),
            ("票价 100－\\n\\n200 元", "there"),
            ("200 元", "there"),
            ("200 元 约 5～", "there"),
            ("约 5～7 天", "there"),
            ("约 5～ 7 天", "there"),
        ] {
            let said = judged(&world, &format!("{cite} \"{words}\"\n"));
            assert_eq!(said, [expected], "{name}: {words}");
        }
    }
}

/// Found with quotes cut at random from real texts: a line that parts what stands above it from what
/// stands below is quoted with both, and a path ends where a heading was put right behind it.
#[test]
fn a_dash_that_stands_alone_is_quoted_as_it_is() {
    let world = world();
    let text =
        "第二轮\n\n---\n\n第三轮\n\n- 第一条\n～～～\n\n下一段 in tax/index.md#### Phase 1\n";
    let cite = stored(&world, "a.md", text);
    for words in
        ["--- 第三轮", "第二轮\n> ---\n> 第三轮 - 第一条", "～～～ 下一段", "in tax/index.md"]
    {
        let words = words.replace('\n', "\n  ");
        assert_eq!(judged(&world, &format!("> {cite} \"{words}\"\n")), ["there"], "{words}");
    }
}

/// The address of a cell ends with it, one in brackets with them, and one in a sentence with that.
#[test]
fn an_address_ends_where_its_cell_or_its_bracket_does() {
    let world = world();
    let table = "name,link,fee\nAnn,https://example.org/a,200\nBen,(https://example.org/b),then\n\
                 Cid,https://example.org/c;d,5\n\"Dan\",\"https://example.org/e,f\",6\n";
    let text = "![logo](https://example.org/a)Welcome to `https://example.org/b`,then \
                https://example.org/c,d and https://example.org/e_(f)_g. Did you read \
                https://example.org/h? Or _https://example.org/i_ or ~~https://example.org/j~~?\n";
    for (name, text, words, expected) in [
        ("a.csv", table, "https://example.org/a", "there"),
        ("a.csv", table, "Ann,https://example.org/a", "there"),
        ("a.csv", table, "(https://example.org/b)", "there"),
        ("a.csv", table, "https://example.org/c", "absent"),
        ("a.csv", table, "https://example.org/e", "absent"),
        ("a.md", text, "![logo](https://example.org/a)", "there"),
        ("a.md", text, "![logo](https://example.or", "absent"),
        ("a.md", text, "Welcome to `https://example.org/b`", "there"),
        ("a.md", text, "then https://example.org/c", "absent"),
        ("a.md", text, "and https://example.org/e_(f)", "absent"),
        ("a.md", text, "Did you read https://example.org/h", "there"),
        ("a.md", text, "Or _https://example.org/i", "there"),
        ("a.md", text, "or ~~https://example.org/j", "there"),
    ] {
        let cite = stored(&world, name, text);
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

/// Found with quotes cut at random from real texts: a number goes on behind a wide mark, as in
/// `7：15`, but not where a line ends beside it; and only an address that ends the words goes on.
#[test]
fn neither_a_number_nor_an_address_goes_on_behind_a_blank() {
    let world = world();
    let text = "版本 0.5.7：\n1. 上轮两条都好了。\n开门 7：15，票价 1，200 元。\n\
                见 https://example.org/a 说明 Ben\nTerms: https://example.org/terms-old\n\
                房租 300\n－20 手续费\n";
    let cite = stored(&world, "a.md", text);
    for (words, expected) in [
        ("版本 0.5.7", "there"),
        ("1. 上轮两条都好了", "there"),
        ("开门 7", "absent"),
        ("15", "absent"),
        ("票价 1", "absent"),
        ("票价 1，200 元", "there"),
        ("https://example.org/a 说明", "there"),
        ("Terms: https://example.org/terms", "absent"),
        ("Terms: https://example.org/terms-old", "there"),
        ("房租 300", "there"),
        ("－20 手续费", "there"),
    ] {
        assert_eq!(judged(&world, &format!("{cite} \"{words}\"\n")), [expected], "{words}");
    }
}

/// A blank of another width is one, and lines that are named in a way of their own are not
/// passed over together with the words behind them.
#[test]
fn words_behind_a_wide_blank_or_an_odd_range_are_compared() {
    let world = world();
    let cite = stored(&world, "a.txt", "one two three\n");
    for behind in [
        "\u{3000}「W」",
        "\u{a0}\"W\"",
        "\u{202f}\u{200b}\"W\"",
        "#1\u{ff5e}1 \"W\"",
        "#1\u{301c}1 \"W\"",
        "#1\u{ff0d}1 \"W\"",
        "#1\u{2011}1 \"W\"",
        "#1\u{2212}1 \"W\"",
        "\u{ff03}1 \"W\"",
    ] {
        for (words, expected) in [("one two", "there"), ("one six", "absent")] {
            let text = format!("{cite}{}\n", behind.replace('W', words));
            assert_eq!(judged(&world, &text), [expected], "{text}");
        }
    }
}
