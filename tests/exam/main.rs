//! The exam, counted.
//!
//! docs/exam.jsonl holds the questions that real use has put to evid, one on a line. evid
//! answers a question with tests that carry its number, or with a line in docs/not-done.md
//! that says why not and which way remains. The first test here reads the questions, those
//! lines and every test in the files directly under tests/, and says how many of the questions
//! that must hold are answered, and which are left. docs/testing.md says how a question
//! becomes a test.
#![cfg(test)]

mod json;
mod list;

use std::env::{self, VarError};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use list::{NotDone, Question, Weight};

/// While evid is being built the count only reports. With this variable set to 1, as the
/// release workflow is to set it, the test is red as long as a question that must hold has
/// neither a test nor a line in docs/not-done.md, or a test or a line is tied to no question.
///
/// Empty is as good as not set: a workflow cannot leave a variable out, it can leave it empty.
/// Any other value is refused, so that a `true` or a `yes` is not taken for a complete exam.
const COMPLETE: &str = "EVID_EXAM_COMPLETE";

#[test]
fn the_exam_is_counted_and_a_release_needs_it_complete() {
    let questions =
        list::questions(&read("docs/exam.jsonl")).unwrap_or_else(|wrong| panic!("{wrong}"));
    let not_done =
        list::not_done(&read("docs/not-done.md")).unwrap_or_else(|wrong| panic!("{wrong}"));
    let tests: Vec<Tied> = test_files().iter().flat_map(|file| tied(file, &read(file))).collect();
    let count = count(&questions, &not_done, &tests);

    // The line goes straight to standard error, which the test harness does not hold back:
    // every run of the tests shows where the exam stands. The list is printed as a test
    // prints, and is shown when the test is red or is asked to show it.
    drop(writeln!(io::stderr(), "{}", count.line()));
    println!("{}", count.list());
    gate(env::var(COMPLETE).as_deref(), &count).unwrap_or_else(|red| panic!("{red}"));
}

/// Where the exam stands.
#[derive(Debug, Default, PartialEq)]
struct Count {
    /// How many questions must hold.
    must: usize,
    tested: usize,
    not_done: usize,
    /// The questions that must hold and have neither a test nor a line: a line for each.
    left: Vec<String>,
    /// The tests and lines that count for nothing: a line for each, with what is wrong.
    loose: Vec<String>,
}

impl Count {
    fn line(&self) -> String {
        let Count { must, tested, not_done, left, loose } = self;
        let (left, loose) = (left.len(), loose.len());
        let list = match left + loose {
            0 => "",
            _ => ". The list: cargo test --test exam -- --nocapture",
        };
        format!(
            "exam: {must} must hold: tested {tested}, not done for a written reason {not_done}, \
             left {left}; loose ends {loose}{list}"
        )
    }

    fn list(&self) -> String {
        let left = ("left, with neither a test nor a line in docs/not-done.md:", &self.left);
        let loose = ("loose ends, which count for nothing until they are tied:", &self.loose);
        let shown = [left, loose].map(|(heading, lines)| match lines.is_empty() {
            true => String::new(),
            false => format!("{heading}\n  {}\n", lines.join("\n  ")),
        });
        shown.concat()
    }
}

/// Whether the count lets the tests pass: always, unless the variable asks for a complete exam.
fn gate(complete: Result<&str, &VarError>, count: &Count) -> Result<(), String> {
    let done = count.left.is_empty() && count.loose.is_empty();
    match complete {
        Err(VarError::NotPresent) | Ok("") => Ok(()),
        Ok("1") if done => Ok(()),
        Ok("1") => Err(format!("{COMPLETE} is 1, and the exam is not complete: the list says why")),
        Ok(_) | Err(VarError::NotUnicode(_)) => Err(format!("{COMPLETE} is to be 1, or empty")),
    }
}

/// Counts. A question with a line in docs/not-done.md is not done, whatever tests carry its
/// number: they may hold the way that remains. One of which a line says that a part is not
/// done needs a test for the rest, like any other.
fn count(questions: &[Question], not_done: &NotDone, tests: &[Tied]) -> Count {
    let question = |id: &str| questions.iter().find(|question| question.id == id);
    let mut count = Count::default();
    let mut tested = Vec::new();
    for test in tests {
        let fault = match question(&test.id) {
            None => Some(format!("{} is no question of docs/exam.jsonl", test.id)),
            Some(question) => fault(test, question),
        };
        match fault {
            Some(fault) => count.loose.push(format!("{}: {fault}", test.place)),
            None => tested.push(test.id.as_str()),
        }
    }
    let lines = not_done.whole.iter().chain(&not_done.part);
    for id in lines.filter(|id| question(id).is_none()) {
        count.loose.push(format!("docs/not-done.md: {id} is no question of docs/exam.jsonl"));
    }
    for question in questions.iter().filter(|question| question.weight == Weight::Must) {
        count.must += 1;
        if not_done.whole.contains(&question.id) {
            count.not_done += 1;
        } else if tested.contains(&question.id.as_str()) {
            count.tested += 1;
        } else {
            count.left.push(format!("{} [{}] {}", question.id, question.area, question.title));
        }
    }
    count
}

/// A test that carries the number of a question, as it stands in a file under tests/.
#[derive(Debug, PartialEq)]
struct Tied {
    /// `tests/store.rs: e017_a_changed_file_is_called_changed`
    place: String,
    id: String,
    /// The attributes above it, the nearest first: `#[test]`.
    attributes: Vec<String>,
    /// The comment above it, as one line.
    comment: String,
}

/// Why a test does not count for its question, if it does not.
fn fault(test: &Tied, question: &Question) -> Option<String> {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let has = |attribute: &str| test.attributes.iter().any(|above| above.starts_with(attribute));
    if !has("#[test]") {
        Some("no #[test] stands above it".to_owned())
    } else if has("#[ignore") {
        Some("it is switched off with #[ignore], and holds nothing".to_owned())
    } else if test.comment.is_empty() || !words(&question.must).contains(&words(&test.comment)) {
        let id = &test.id;
        Some(format!(
            "the comment above it is not the sentence of {id}, or a part of it, word for word"
        ))
    } else {
        None
    }
}

/// The tests of the exam in one source file: every `fn e017_...(`, with what stands above it.
fn tied(file: &str, source: &str) -> Vec<Tied> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let mut tied = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        let name = line.strip_prefix("fn ").and_then(|rest| rest.split_once('('));
        let Some((name, id)) = name.and_then(|(name, _)| Some((name, id_of(name)?))) else {
            continue;
        };
        let is_above = |line: &&str| line.starts_with("//") || line.starts_with("#[");
        let above = lines.iter().take(number).rev().copied().take_while(is_above);
        let (comment, attributes): (Vec<&str>, Vec<&str>) =
            above.partition(|line| line.starts_with("//"));
        let comment: Vec<&str> =
            comment.iter().rev().map(|line| line.trim_start_matches('/').trim()).collect();
        let attributes = attributes.iter().map(|line| (*line).to_owned()).collect();
        tied.push(Tied {
            place: format!("{file}: {name}"),
            id,
            attributes,
            comment: comment.join(" "),
        });
    }
    tied
}

/// `e017_a_changed_file_is_called_changed` is a test of the question E-017.
fn id_of(test: &str) -> Option<String> {
    let (number, _) = test.strip_prefix('e')?.split_once('_')?;
    list::is_number(number).then(|| format!("E-{number}"))
}

/// The Rust files that lie directly under tests/: cargo builds each and runs its tests.
fn test_files() -> Vec<String> {
    let entries = fs::read_dir(root().join("tests")).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut files: Vec<String> =
        names.filter(|name| name.ends_with(".rs")).map(|name| format!("tests/{name}")).collect();
    files.sort();
    files
}

fn read(file: &str) -> String {
    fs::read_to_string(root().join(file)).unwrap_or_else(|error| panic!("{file}: {error}"))
}

/// The root of the repository.
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// How a question becomes a test fits on one page, and the test that the page shows is a real one.
#[test]
fn the_page_on_testing_is_short_and_its_example_is_a_test_that_runs() {
    let page = read("docs/testing.md");
    let lines = page.lines().count();
    assert!(lines <= 40, "docs/testing.md has {lines} lines, the ceiling is 40: say it shorter");
    let example = page.split("```rust\n").nth(1).and_then(|rest| rest.split("```").next()).unwrap();
    let is_there = test_files().iter().any(|file| read(file).contains(example));
    assert!(is_there, "the example of docs/testing.md is in no file under tests/, word for word");
}

#[test]
fn a_test_is_found_by_its_name_with_the_comment_and_the_attributes_above_it() {
    let source = concat!(
        "// Not this.\n",
        "\n",
        "// It holds;\n",
        "    //   and it is said.\n",
        "#[cfg(unix)]\n",
        "#[test]\n",
        "fn e017_it_holds() {\n",
        "}\n",
        "\n",
        "fn each_helper(e1_: u8) {}\n",
        "#[test]\n",
        "fn e2e_is_no_number() {}\n",
    );
    let found = Tied {
        place: "tests/store.rs: e017_it_holds".to_owned(),
        id: "E-017".to_owned(),
        attributes: vec!["#[test]".to_owned(), "#[cfg(unix)]".to_owned()],
        comment: "It holds; and it is said.".to_owned(),
    };
    assert_eq!(tied("tests/store.rs", source), [found]);
}

#[test]
fn the_count_says_what_is_tested_what_is_not_done_and_what_is_left() {
    let question = |id, weight| list::but("E-001", id).replace("MUST", weight);
    let list = [
        question("E-001", "MUST"),
        question("E-002", "MUST"),
        question("E-003", "MUST"),
        question("E-004", "SHOULD"),
    ];
    let questions = list::questions(&list.join("\n")).unwrap();
    let test = |name: &str, above: &str| {
        tied("tests/a.rs", &format!("{above}\nfn {name}() {{}}\n")).remove(0)
    };
    let tests = [
        test("e001_it_holds", "// It holds;\n#[test]"),
        test("e001_it_is_said", "// it   is\n// said.\n#[test]\n#[cfg(unix)]"),
        test("e002_the_way_that_remains", "// It holds\n#[test]"),
        test("e003_in_other_words", "// It holds, I think.\n#[test]"),
        test("e003_without_words", "#[test]"),
        test("e003_switched_off", "// It holds;\n#[test]\n#[ignore = \"later\"]"),
        test("e003_no_test", "// It holds;"),
        test("e004_should", "// It holds;\n#[test]"),
        test("e005_of_no_question", "// It holds;\n#[test]"),
    ];
    let not_done = NotDone {
        whole: vec!["E-002".to_owned()],
        part: vec!["E-001".to_owned(), "E-003".to_owned(), "E-006".to_owned()],
    };
    let count = count(&questions, &not_done, &tests);
    let not_the_sentence =
        "the comment above it is not the sentence of E-003, or a part of it, word for word";
    let loose = vec![
        format!("tests/a.rs: e003_in_other_words: {not_the_sentence}"),
        format!("tests/a.rs: e003_without_words: {not_the_sentence}"),
        "tests/a.rs: e003_switched_off: it is switched off with #[ignore], and holds nothing"
            .to_owned(),
        "tests/a.rs: e003_no_test: no #[test] stands above it".to_owned(),
        "tests/a.rs: e005_of_no_question: E-005 is no question of docs/exam.jsonl".to_owned(),
        "docs/not-done.md: E-006 is no question of docs/exam.jsonl".to_owned(),
    ];
    assert_eq!(
        count,
        Count {
            must: 3,
            tested: 1,
            not_done: 1,
            left: vec!["E-003 [store] A title".to_owned()],
            loose
        }
    );
    assert_eq!(
        count.line(),
        "exam: 3 must hold: tested 1, not done for a written reason 1, left 1; loose ends 6. \
         The list: cargo test --test exam -- --nocapture"
    );
    let list = concat!(
        "left, with neither a test nor a line in docs/not-done.md:\n",
        "  E-003 [store] A title\n",
        "loose ends, which count for nothing until they are tied:\n",
        "  tests/a.rs: e003_in_other_words: ",
    );
    assert!(count.list().starts_with(list), "{}", count.list());
}

#[test]
fn the_count_stops_the_tests_only_when_a_complete_exam_is_asked_for() {
    let complete = Count { must: 2, tested: 1, not_done: 1, left: Vec::new(), loose: Vec::new() };
    let line = "exam: 2 must hold: tested 1, not done for a written reason 1, left 0; loose ends 0";
    assert_eq!((complete.line().as_str(), complete.list().as_str()), (line, ""));
    let left = Count { left: vec!["E-003 [store] A title".to_owned()], ..Count::default() };
    let loose = Count {
        loose: vec!["docs/not-done.md: E-006 is no question".to_owned()],
        ..Count::default()
    };
    let unclear = Err("EVID_EXAM_COMPLETE is to be 1, or empty".to_owned());
    for count in [&complete, &left, &loose] {
        assert_eq!(gate(Err(&VarError::NotPresent), count), Ok(()));
        assert_eq!(gate(Ok(""), count), Ok(()));
        for value in ["0", "true", "yes", " 1", "11"] {
            assert_eq!(gate(Ok(value), count), unclear, "{value}");
        }
    }
    assert_eq!(gate(Ok("1"), &complete), Ok(()));
    let red =
        Err("EVID_EXAM_COMPLETE is 1, and the exam is not complete: the list says why".to_owned());
    assert_eq!((gate(Ok("1"), &left), gate(Ok("1"), &loose)), (red.clone(), red));
}
