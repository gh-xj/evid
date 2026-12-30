//! JSON that hides its words behind escapes. One line stays one line, so that the number of a
//! line is the same here and in the original.

/// The same text with its escapes read. It need not be JSON that is whole.
pub fn text(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    while let Some((before, behind)) = rest.split_once('\\') {
        out.push_str(before);
        let mut signs = behind.chars();
        match signs.next() {
            Some('u') => {
                let (letter, taken) = letter(behind);
                out.push(letter);
                rest = behind.get(taken..).unwrap_or_default();
                continue;
            }
            Some('n' | 'r' | 't' | 'b' | 'f') => out.push(' '),
            Some(other) => out.push(other),
            None => {}
        }
        rest = signs.as_str();
    }
    out + rest
}

/// The same text with only those letters read that are not ASCII and stand there as `\u5e74`.
pub fn letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, behind)) = rest.split_once("\\u") {
        out.push_str(before);
        let (sign, taken) = letter(text.get(text.len() - behind.len() - 1..).unwrap_or_default());
        let is_letter = !sign.is_ascii() && sign != char::REPLACEMENT_CHARACTER;
        if is_letter {
            out.push(sign)
        } else {
            out.push_str("\\u")
        }
        rest = behind.get(if is_letter { taken - 1 } else { 0 }..).unwrap_or_default();
    }
    out + rest
}

/// The letter that `u5e74`, or a pair of such, stands for, and how many signs it takes.
fn letter(text: &str) -> (char, usize) {
    let unit = |at: usize| u16::from_str_radix(text.get(at + 1..at + 5)?, 16).ok();
    let Some(first) = unit(0) else { return ('u', 1) };
    let second = text.get(5..7).filter(|next| *next == "\\u").and_then(|_| unit(6));
    let pair = [first, second.unwrap_or_default()];
    match char::decode_utf16(pair).next() {
        Some(Ok(letter)) if letter > '\u{ffff}' => (letter, 11),
        Some(Ok(letter)) => (if letter < ' ' { ' ' } else { letter }, 5),
        _ => (char::REPLACEMENT_CHARACTER, 5),
    }
}
