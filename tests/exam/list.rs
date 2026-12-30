//! Reads the two pages that the count is made from: the questions of docs/exam.jsonl, and the
//! lines of docs/not-done.md. What is not in the form is refused, and the page with it: a
//! count over a part of a page would say something false.

use crate::json::{self, Json};

/// A question of the exam: one line of docs/exam.jsonl.
#[derive(Debug, PartialEq)]
pub struct Question {
    /// `E-017`. Its tests are those whose names begin with `e017_`.
    pub id: String,
    pub area: String,
    pub weight: Weight,
    pub title: String,
    /// The sentence that must hold. Each of its tests has it, or the part of it that the test
    /// holds, as a comment above it.
    pub must: String,
}

/// Only a question that must hold stands in the way of a release.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Weight {
    Must,
    Should,
    Later,
    NotOurs,
}

/// The fields of a question, in their order. Nothing else belongs in the list: where a
/// question came from stays where it was written down.
const FIELDS: [&str; 6] = ["id", "area", "weight", "title", "must", "example"];
/// The fields of an example. A question may have none: then `example` is null.
const EXAMPLE: [&str; 3] = ["given", "when", "then"];

/// The questions of the list, one on each line that is not empty.
pub fn questions(list: &str) -> Result<Vec<Question>, String> {
    let mut questions: Vec<Question> = Vec::new();
    for (number, line) in list.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let at = format!("docs/exam.jsonl line {}", number + 1);
        let question = question(line).map_err(|wrong| format!("{at}: {wrong}"))?;
        if questions.iter().any(|known| known.id == question.id) {
            return Err(format!("{at}: {} is there already", question.id));
        }
        questions.push(question);
    }
    if questions.is_empty() {
        return Err("docs/exam.jsonl holds no question".to_owned());
    }
    Ok(questions)
}

fn question(line: &str) -> Result<Question, String> {
    let Json::Fields(fields) = json::read(line)? else {
        return Err("a line is one question, in braces".to_owned());
    };
    let [id, area, weight, title, must, example] = values(&fields, FIELDS)?;
    let id = text("id", id)?;
    if !id.strip_prefix("E-").is_some_and(is_number) {
        return Err(format!("the id {id:?} has to be E- and a number"));
    }
    let weight = match text("weight", weight)?.as_str() {
        "MUST" => Weight::Must,
        "SHOULD" => Weight::Should,
        "LATER" => Weight::Later,
        "NOT OURS" => Weight::NotOurs,
        other => {
            return Err(format!("the weight {other:?} has to be MUST, SHOULD, LATER or NOT OURS"));
        }
    };
    match example {
        Json::Null => {}
        Json::Fields(parts) => {
            for (name, part) in EXAMPLE.iter().zip(values(parts, EXAMPLE)?) {
                text(name, part)?;
            }
        }
        Json::Text(_) => {
            return Err("example has to be null, or given, when and then in braces".to_owned());
        }
    }
    let (area, title, must) = (text("area", area)?, text("title", title)?, text("must", must)?);
    Ok(Question { id, area, weight, title, must })
}

/// The values of fields that have to be exactly these, in this order.
fn values<'a, const N: usize>(
    fields: &'a [(String, Json)],
    names: [&str; N],
) -> Result<[&'a Json; N], String> {
    let found: Vec<&str> = fields.iter().map(|(name, _)| name.as_str()).collect();
    let values: Vec<&Json> = fields.iter().map(|(_, value)| value).collect();
    match <[&Json; N]>::try_from(values) {
        Ok(values) if found == names => Ok(values),
        Ok(_) | Err(_) => Err(format!(
            "its fields are {}: they have to be {}",
            found.join(", "),
            names.join(", ")
        )),
    }
}

/// A text that says something.
fn text(name: &str, value: &Json) -> Result<String, String> {
    match value {
        Json::Text(text) if !text.trim().is_empty() => Ok(text.clone()),
        Json::Text(_) | Json::Null | Json::Fields(_) => {
            Err(format!("{name} has to be a text, and not an empty one"))
        }
    }
}

pub fn is_number(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// The questions that docs/not-done.md speaks of.
#[derive(Debug, Default, PartialEq)]
pub struct NotDone {
    /// Its line is the answer.
    pub whole: Vec<String>,
    /// Its line says which part of the sentence no test holds; the rest needs a test.
    pub part: Vec<String>,
}

/// Reads docs/not-done.md. Its line for a question is `- E-017: why not. Route: the way that
/// remains.`, or `- E-017, in part: ...`; lines of other kinds are passed over.
pub fn not_done(page: &str) -> Result<NotDone, String> {
    let mut found = NotDone::default();
    for (number, line) in page.lines().enumerate() {
        let Some(rest) = line.strip_prefix("- E-") else { continue };
        let form = "write `- E-017: why not. Route: the way that remains.`";
        let form = format!("docs/not-done.md line {}: {form}", number + 1);
        let (number, rest) = rest.split_once(": ").ok_or(&form)?;
        let (why, route) = rest.split_once(" Route: ").ok_or(&form)?;
        let (number, ids) = match number.strip_suffix(", in part") {
            Some(number) => (number, &mut found.part),
            None => (number, &mut found.whole),
        };
        if !is_number(number) || why.trim().is_empty() || route.trim().is_empty() {
            return Err(form);
        }
        ids.push(format!("E-{number}"));
        let id = format!("E-{number}");
        if found.whole.iter().chain(&found.part).filter(|known| **known == id).count() > 1 {
            return Err(format!("docs/not-done.md has two lines for {id}"));
        }
    }
    Ok(found)
}

/// An invented question as a line of the list.
pub const GOOD: &str = concat!(
    r#"{"id": "E-001", "area": "store", "weight": "MUST", "title": "A title", "#,
    r#""must": "It holds; and it is said.", "example": null}"#
);

/// The invented question with one thing changed.
pub fn but(from: &str, to: &str) -> String {
    assert!(GOOD.contains(from), "{from}");
    GOOD.replace(from, to)
}

#[test]
fn a_line_of_the_list_is_read_as_a_question() {
    let line = concat!(
        r#"{"id": "E-017", "area": "get back", "weight": "NOT OURS", "title": "A \"title\"", "#,
        r#""must": "It holds.", "example": {"given": "g", "when": "w", "then": "t"}}"#
    );
    let (id, area, title) = ("E-017".to_owned(), "get back".to_owned(), "A \"title\"".to_owned());
    let read = Question { id, area, weight: Weight::NotOurs, title, must: "It holds.".to_owned() };
    assert_eq!(question(line), Ok(read));
    let weight = |weight| question(&but("MUST", weight)).map(|question| question.weight);
    assert_eq!(
        [weight("MUST"), weight("SHOULD"), weight("LATER")],
        [Ok(Weight::Must), Ok(Weight::Should), Ok(Weight::Later)]
    );
}

#[test]
fn a_line_that_is_not_in_the_form_is_refused_and_told_what_is_wrong() {
    let all = "id, area, weight, title, must, example";
    let cases = [
        (
            but(", \"example\": null", ""),
            format!("its fields are id, area, weight, title, must: they have to be {all}"),
        ),
        (
            but("null}", "null, \"source\": \"a\"}"),
            format!("its fields are {all}, source: they have to be {all}"),
        ),
        (
            but("\"id\": \"E-001\", \"area\": \"store\"", "\"area\": \"store\", \"id\": \"E-001\""),
            format!("its fields are area, id, weight, title, must, example: they have to be {all}"),
        ),
        (but("E-001", "Q1"), "the id \"Q1\" has to be E- and a number".to_owned()),
        (but("E-001", "E-1a"), "the id \"E-1a\" has to be E- and a number".to_owned()),
        (
            but("MUST", "MUSTY"),
            "the weight \"MUSTY\" has to be MUST, SHOULD, LATER or NOT OURS".to_owned(),
        ),
        (but("\"A title\"", "\" \""), "title has to be a text, and not an empty one".to_owned()),
        (but("\"A title\"", "null"), "title has to be a text, and not an empty one".to_owned()),
        (
            but("null", "\"an example\""),
            "example has to be null, or given, when and then in braces".to_owned(),
        ),
        (
            but("null", "{\"given\": \"g\"}"),
            "its fields are given: they have to be given, when, then".to_owned(),
        ),
        (
            but("null", "{\"given\": \"g\", \"when\": \"\", \"then\": \"t\"}"),
            "when has to be a text, and not an empty one".to_owned(),
        ),
        (but("null}", "null"), "a comma or a closing brace is missing".to_owned()),
        ("null".to_owned(), "a line is one question, in braces".to_owned()),
    ];
    for (line, wrong) in cases {
        assert_eq!(question(&line), Err(wrong), "{line}");
    }
}

#[test]
fn the_list_is_refused_whole_when_a_line_is_wrong_and_when_it_holds_nothing() {
    let two = format!("{GOOD}\n\n{}\n", but("E-001", "E-002"));
    assert_eq!(questions(&two).map(|questions| questions.len()), Ok(2));
    let twice = format!("{GOOD}\n{GOOD}\n");
    assert_eq!(questions(&twice), Err("docs/exam.jsonl line 2: E-001 is there already".to_owned()));
    let wrong = format!("{GOOD}\n\nnull\n");
    assert_eq!(
        questions(&wrong),
        Err("docs/exam.jsonl line 3: a line is one question, in braces".to_owned())
    );
    assert_eq!(questions(" \n"), Err("docs/exam.jsonl holds no question".to_owned()));
}

#[test]
fn a_line_of_not_done_names_its_question_the_reason_and_the_way_that_remains() {
    let page = concat!(
        "# Not done\n",
        "\n",
        "- E-002: evid fetches nothing. Route: `curl`, then the file.\n",
        "- another kind\n",
        "- E-003, in part: not the second half. Route: by hand.\n",
    );
    let found = NotDone { whole: vec!["E-002".to_owned()], part: vec!["E-003".to_owned()] };
    assert_eq!(not_done(page), Ok(found));
    let form = "docs/not-done.md line 1: write `- E-017: why not. Route: the way that remains.`";
    for wrong in [
        "- E-002: no way\n",
        "- E-002: Route: a way\n",
        "- E-002: why. Route: \n",
        "- E-2x: why. Route: a way\n",
        "- E-002, partly: why. Route: a way\n",
    ] {
        assert_eq!(not_done(wrong), Err(form.to_owned()), "{wrong}");
    }
    let twice = "- E-002, in part: why. Route: a way\n";
    assert_eq!(
        not_done(&format!("{page}{twice}")),
        Err("docs/not-done.md has two lines for E-002".to_owned())
    );
}
