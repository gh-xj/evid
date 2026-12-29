//! Reads a line of docs/exam.jsonl as JSON. It reads what the list is made of: texts in quotes,
//! fields in braces, and null. A number, a list in brackets or a `true` would be a mistake in
//! the list, and is refused like any other.
//!
//! evid has no reader of JSON to borrow yet, and a crate for this one page would take one of
//! the few places that tests/ceilings.rs leaves. When evid has a reader, this file can go.

use std::str::Chars;

#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Text(String),
    Fields(Vec<(String, Json)>),
}

/// Reads a line as one value.
pub fn read(line: &str) -> Result<Json, String> {
    let mut rest = line.chars();
    let value = value(&mut rest)?;
    match after_blanks(&mut rest) {
        None => Ok(value),
        Some(more) => Err(format!("{more:?} follows the end of the question")),
    }
}

/// Takes the next character that is no blank.
fn after_blanks(rest: &mut Chars<'_>) -> Option<char> {
    rest.find(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))
}

fn value(rest: &mut Chars<'_>) -> Result<Json, String> {
    let Some(first) = after_blanks(rest) else {
        return Err("the line ends in the middle".to_owned());
    };
    match first {
        '"' => Ok(Json::Text(text(rest)?)),
        '{' => fields(rest),
        'n' if rest.by_ref().take(3).eq("ull".chars()) => Ok(Json::Null),
        other => Err(format!("{other:?} begins no text in quotes, no fields in braces, no null")),
    }
}

/// The fields up to the closing brace; the opening one was read.
fn fields(rest: &mut Chars<'_>) -> Result<Json, String> {
    let mut fields: Vec<(String, Json)> = Vec::new();
    loop {
        match after_blanks(rest) {
            Some('}') if fields.is_empty() => return Ok(Json::Fields(fields)),
            Some('"') => {}
            Some(_) | None => return Err("the name of a field, in quotes, is missing".to_owned()),
        }
        let name = text(rest)?;
        if fields.iter().any(|(known, _)| *known == name) {
            return Err(format!("{name} is there twice"));
        }
        if after_blanks(rest) != Some(':') {
            return Err(format!("a colon is missing after {name}"));
        }
        fields.push((name, value(rest)?));
        match after_blanks(rest) {
            Some(',') => {}
            Some('}') => return Ok(Json::Fields(fields)),
            Some(_) | None => return Err("a comma or a closing brace is missing".to_owned()),
        }
    }
}

/// The text up to the closing quote; the opening one was read.
fn text(rest: &mut Chars<'_>) -> Result<String, String> {
    let mut text = String::new();
    loop {
        let Some(next) = rest.next() else {
            return Err("a text has no closing quote".to_owned());
        };
        match next {
            '"' => return Ok(text),
            '\\' => text.push(escaped(rest)?),
            control if control < ' ' => return Err(format!("{control:?} has to be an escape")),
            other => text.push(other),
        }
    }
}

/// The character that an escape stands for; its backslash was read.
fn escaped(rest: &mut Chars<'_>) -> Result<char, String> {
    let half = "an escape is half a character";
    let Some(letter) = rest.next() else {
        return Err("a text has no closing quote".to_owned());
    };
    let code = match letter {
        '"' | '\\' | '/' => return Ok(letter),
        'b' => 0x8,
        'f' => 0xC,
        'n' => 0xA,
        'r' => 0xD,
        't' => 0x9,
        'u' => match four_hex(rest)? {
            // A character beyond U+FFFF is written as two halves, each an escape of its own.
            high @ 0xD800..=0xDBFF if rest.next() == Some('\\') && rest.next() == Some('u') => {
                let low = four_hex(rest)?.checked_sub(0xDC00).filter(|low| *low < 0x400);
                0x10000 + ((high - 0xD800) << 10) + low.ok_or(half)?
            }
            code => code,
        },
        other => return Err(format!("\\{other} is no escape")),
    };
    char::from_u32(code).ok_or(half.to_owned())
}

fn four_hex(rest: &mut Chars<'_>) -> Result<u32, String> {
    let digits: String = rest.by_ref().take(4).collect();
    let code = u32::from_str_radix(&digits, 16).ok();
    let four = digits.len() == 4 && digits.chars().all(|c| c.is_ascii_hexdigit());
    code.filter(|_| four).ok_or(format!("\\u{digits} is no escape: it takes four of 0-9 and a-f"))
}

#[test]
fn texts_fields_and_null_are_read_with_every_escape() {
    let line = r#" {"a": "caf\u00e9 \ud83d\uDCCE \"\\\/\b\f\n\r\t", "b" :{"c":null,"d":{}} } "#;
    let inner = Json::Fields(vec![
        ("c".to_owned(), Json::Null),
        ("d".to_owned(), Json::Fields(Vec::new())),
    ]);
    let a = Json::Text("caf\u{e9} \u{1f4ce} \"\\/\u{8}\u{c}\n\r\t".to_owned());
    assert_eq!(read(line), Ok(Json::Fields(vec![("a".to_owned(), a), ("b".to_owned(), inner)])));
}

#[test]
fn what_is_no_json_of_this_kind_is_refused_and_told_what_is_wrong() {
    let cases = [
        ("", "the line ends in the middle"),
        ("7", "'7' begins no text in quotes, no fields in braces, no null"),
        ("[]", "'[' begins no text in quotes, no fields in braces, no null"),
        ("nul", "'n' begins no text in quotes, no fields in braces, no null"),
        ("null null", "'n' follows the end of the question"),
        ("\u{a0}null", "'\\u{a0}' begins no text in quotes, no fields in braces, no null"),
        (r#"{"a": null"#, "a comma or a closing brace is missing"),
        (r#"{"a": null,}"#, "the name of a field, in quotes, is missing"),
        (r#"{"a" null}"#, "a colon is missing after a"),
        (r#"{"a": null, "a": null}"#, "a is there twice"),
        (r#""a"#, "a text has no closing quote"),
        (r#""a\"#, "a text has no closing quote"),
        ("\"a\tb\"", "'\\t' has to be an escape"),
        (r#""\x""#, "\\x is no escape"),
        (r#""\u00g9""#, "\\u00g9 is no escape: it takes four of 0-9 and a-f"),
        (r#""\u+0e9""#, "\\u+0e9 is no escape: it takes four of 0-9 and a-f"),
        (r#""\ud83d""#, "an escape is half a character"),
        (r#""\ud83d\u0041""#, "an escape is half a character"),
        (r#""\udcce""#, "an escape is half a character"),
    ];
    for (line, wrong) in cases {
        assert_eq!(read(line), Err(wrong.to_owned()), "{line}");
    }
}
