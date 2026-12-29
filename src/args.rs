//! Reads a command line against the table in `surface`. Nothing in here knows a command or a
//! flag by its name: what the table does not hold is not understood.
//!
//! The whole grammar:
//!
//! ```text
//! evid [FLAG]... [COMMAND [FLAG | OPERAND]... [-- OPERAND...]]
//! ```
//!
//! - The first word that is not a flag names the command. The words after it are its operands.
//! - A flag is written in full. One that takes a value takes the next word, whatever that word
//!   looks like: `--name VALUE`, never `--name=VALUE`.
//! - A word that begins with a dash is a flag of the table, or the line is refused. It is never
//!   taken for an operand: an operand that begins with a dash comes after `--`.
//! - No flag is given twice. A value that was given empty is not a value that was not given.
//! - Every word stays as the system handed it over, also when it is not UTF-8.

use std::ffi::{OsStr, OsString};

use crate::surface::{Command, Flag, Surface};

/// What a command line asks for, once every word of it was understood.
#[derive(Debug)]
pub struct Asked<'t> {
    pub command: Option<&'t Command>,
    pub operands: Vec<OsString>,
    flags: Vec<(&'t Flag, Option<OsString>)>,
}

impl Asked<'_> {
    /// Whether the flag was given.
    pub fn has(&self, flag: &Flag) -> bool {
        self.flags.iter().any(|(given, _)| given.name == flag.name)
    }

    /// The value that was given with the flag. `None`: the flag was not given.
    pub fn value(&self, flag: &Flag) -> Option<&OsStr> {
        let given = self.flags.iter().find(|(given, _)| given.name == flag.name);
        given.and_then(|(_, value)| value.as_deref())
    }
}

/// A command line that was not understood. Nothing is done about such a line: it is refused
/// in one line, which says what to write instead.
#[derive(Debug)]
pub enum Misuse<'t> {
    /// Nothing came after `evid`, or only flags that ask for nothing.
    NothingAsked,
    /// The first word that is not a flag is no command of the table.
    NotACommand(OsString),
    /// A word that begins with a dash is no flag of the table at this place.
    NotAFlag { word: OsString, after: Option<&'t Command> },
    /// A flag and its value in one word, `--name=VALUE`.
    Joined { word: OsString, flag: &'t Flag, value: &'static str },
    /// A flag that takes a value was the last word.
    NoValue { flag: &'t Flag, value: &'static str },
    /// The same flag a second time.
    Twice(&'t Flag),
}

impl Misuse<'_> {
    /// The one line of the refusal: what was not understood, and what to write instead.
    pub fn line(&self, surface: &Surface) -> String {
        let (what, instead) = match self {
            Misuse::NothingAsked => ("nothing was asked".to_owned(), "evid --help".to_owned()),
            Misuse::NotACommand(word) => {
                let commands: Vec<&str> =
                    surface.commands.iter().map(|command| command.name).collect();
                if commands.is_empty() {
                    let what = format!("{word:?} is not understood, there are no commands yet");
                    (what, "evid --help".to_owned())
                } else {
                    (
                        format!("{word:?} is not a command"),
                        format!("one of {}", commands.join(", ")),
                    )
                }
            }
            Misuse::NotAFlag { word, after } => {
                let flags: Vec<&str> = flags_at(surface, *after).map(|flag| flag.name).collect();
                // Only after a command can a word be a name, and a name can begin with a dash.
                let or_a_name = after.map_or("", |_| ", or -- before it if it is a name");
                let instead = format!("one of {}{or_a_name}", flags.join(", "));
                (format!("{word:?} is not understood"), instead)
            }
            Misuse::Joined { word, flag, value } => (
                format!("{word:?} is not understood"),
                format!("{} {value} as two words", flag.name),
            ),
            Misuse::NoValue { flag, value } => {
                (format!("{} needs a value", flag.name), format!("{} {value}", flag.name))
            }
            Misuse::Twice(flag) => (format!("{} was given twice", flag.name), "it once".to_owned()),
        };
        format!("{what}: write {instead}")
    }
}

/// Reads the words that follow the program's own name.
pub fn parse<'t>(
    surface: &'t Surface,
    words: impl IntoIterator<Item = OsString>,
) -> Result<Asked<'t>, Misuse<'t>> {
    let mut asked = Asked { command: None, operands: Vec::new(), flags: Vec::new() };
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        if asked.command.is_some() && word == "--" {
            asked.operands.extend(words.by_ref());
        } else if begins_with_a_dash(&word) {
            let flag = flag_named(surface, asked.command, word)?;
            if asked.has(flag) {
                return Err(Misuse::Twice(flag));
            }
            let value = match flag.takes {
                None => None,
                Some(value) => Some(words.next().ok_or(Misuse::NoValue { flag, value })?),
            };
            asked.flags.push((flag, value));
        } else if asked.command.is_some() {
            asked.operands.push(word);
        } else {
            asked.command = Some(command_named(surface, word)?);
        }
    }
    Ok(asked)
}

/// The flags that are understood at a place: those of the command, then those of evid.
pub(crate) fn flags_at<'t>(
    surface: &'t Surface,
    after: Option<&'t Command>,
) -> impl Iterator<Item = &'t Flag> {
    let of_the_command: &[Flag] = after.map_or(&[], |command| command.flags);
    of_the_command.iter().chain(surface.flags)
}

/// A dash and something after it. A dash alone is a word like any other.
fn begins_with_a_dash(word: &OsStr) -> bool {
    let bytes = word.as_encoded_bytes();
    bytes.len() > 1 && bytes.starts_with(b"-")
}

fn flag_named<'t>(
    surface: &'t Surface,
    after: Option<&'t Command>,
    word: OsString,
) -> Result<&'t Flag, Misuse<'t>> {
    if let Some(flag) = flags_at(surface, after).find(|flag| word == flag.name) {
        return Ok(flag);
    }
    // `--name=VALUE` is the other spelling people reach for: say exactly what to write.
    if let Some((name, _)) = word.to_str().and_then(|word| word.split_once('='))
        && let Some(flag) = flags_at(surface, after).find(|flag| flag.name == name)
        && let Some(value) = flag.takes
    {
        return Err(Misuse::Joined { word, flag, value });
    }
    Err(Misuse::NotAFlag { word, after })
}

fn command_named(surface: &Surface, word: OsString) -> Result<&Command, Misuse<'_>> {
    match surface.commands.iter().find(|command| word == command.name) {
        Some(command) => Ok(command),
        None => Err(Misuse::NotACommand(word)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Exit;

    fn nothing(_: &Asked<'_>) -> Exit {
        Exit::Answered
    }

    const LOUD: Flag = Flag { name: "--loud", takes: None, help: "say more" };
    const NAME: Flag = Flag { name: "--name", takes: Some("NAME"), help: "call it so" };
    const DRY: Flag = Flag { name: "--dry", takes: None, help: "only say what would be done" };

    /// An invented surface. evid has no commands yet, and the parser must not know any.
    static INVENTED: Surface = Surface {
        flags: &[LOUD],
        commands: &[
            Command { name: "store", help: "store a thing", flags: &[NAME, DRY], run: nothing },
            Command { name: "show", help: "show a thing", flags: &[], run: nothing },
        ],
    };

    fn words(line: &[&str]) -> Vec<OsString> {
        line.iter().map(OsString::from).collect()
    }

    fn understood(line: &[&str]) -> Asked<'static> {
        parse(&INVENTED, words(line)).unwrap()
    }

    fn refused(line: &[&str]) -> String {
        parse(&INVENTED, words(line)).unwrap_err().line(&INVENTED)
    }

    #[test]
    fn the_first_word_names_the_command_and_the_rest_are_its_operands() {
        let asked = understood(&["store", "a", "show"]);
        assert_eq!(asked.command.map(|command| command.name), Some("store"));
        assert_eq!(asked.operands, words(&["a", "show"]));
    }

    #[test]
    fn nothing_at_all_is_understood_and_asks_for_nothing() {
        let asked = understood(&[]);
        assert!(asked.command.is_none() && asked.operands.is_empty() && !asked.has(&LOUD));
    }

    #[test]
    fn flags_stand_anywhere_and_a_value_is_the_next_word_whatever_it_looks_like() {
        let asked = understood(&["--loud", "store", "a", "--name", "--dry", "b"]);
        assert!(asked.has(&LOUD) && asked.has(&NAME) && !asked.has(&DRY));
        assert_eq!(asked.value(&NAME), Some(OsStr::new("--dry")));
        assert_eq!(asked.value(&LOUD), None);
        assert_eq!(asked.operands, words(&["a", "b"]));
    }

    #[test]
    fn after_two_dashes_every_word_is_an_operand() {
        let asked = understood(&["store", "--dry", "--", "--name", "-x", "--"]);
        assert!(asked.has(&DRY) && !asked.has(&NAME));
        assert_eq!(asked.operands, words(&["--name", "-x", "--"]));
    }

    #[test]
    fn a_dash_alone_and_an_empty_word_are_operands() {
        assert_eq!(understood(&["store", "-", ""]).operands, words(&["-", ""]));
    }

    #[test]
    fn given_empty_is_not_the_same_as_not_given() {
        assert_eq!(understood(&["store", "--name", ""]).value(&NAME), Some(OsStr::new("")));
        assert_eq!(understood(&["store"]).value(&NAME), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_word_that_is_not_utf8_stays_as_it_came_and_is_shown_without_harm() {
        use std::os::unix::ffi::OsStringExt;
        let odd = OsString::from_vec(vec![b'a', 0xff, b'\n']);
        let line =
            ["store", "--name"].map(OsString::from).into_iter().chain([odd.clone(), odd.clone()]);
        let asked = parse(&INVENTED, line).unwrap();
        assert_eq!(asked.value(&NAME), Some(odd.as_os_str()));
        assert_eq!(asked.operands, std::slice::from_ref(&odd));

        let refusal = parse(&INVENTED, [odd]).unwrap_err().line(&INVENTED);
        assert_eq!(refusal, r#""a\xFF\n" is not a command: write one of store, show"#);
    }

    #[test]
    fn at_a_command_its_own_flags_are_understood_and_then_those_of_evid() {
        let names = |after| flags_at(&INVENTED, after).map(|flag| flag.name).collect::<Vec<_>>();
        assert_eq!(names(INVENTED.commands.first()), ["--name", "--dry", "--loud"]);
        assert_eq!(names(None), ["--loud"]);
    }

    #[test]
    fn every_refusal_is_one_line_that_says_what_to_write_instead() {
        let cases: [(&[&str], &str); 12] = [
            (&["frob"], r#""frob" is not a command: write one of store, show"#),
            (&[""], r#""" is not a command: write one of store, show"#),
            (&["--frob"], r#""--frob" is not understood: write one of --loud"#),
            (&["-l"], r#""-l" is not understood: write one of --loud"#),
            (&["--"], r#""--" is not understood: write one of --loud"#),
            (&["--dry", "store"], r#""--dry" is not understood: write one of --loud"#),
            (&["--name=x"], r#""--name=x" is not understood: write one of --loud"#),
            (
                &["show", "-x"],
                r#""-x" is not understood: write one of --loud, or -- before it if it is a name"#,
            ),
            (
                &["store", "--name=x"],
                r#""--name=x" is not understood: write --name NAME as two words"#,
            ),
            (&["store", "--name"], "--name needs a value: write --name NAME"),
            (&["store", "--dry", "a", "--dry"], "--dry was given twice: write it once"),
            (&["--loud", "store", "--loud"], "--loud was given twice: write it once"),
        ];
        for (line, refusal) in cases {
            assert_eq!(refused(line), refusal, "{line:?}");
        }
        assert_eq!(Misuse::NothingAsked.line(&INVENTED), "nothing was asked: write evid --help");
    }
}
