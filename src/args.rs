//! Reads a command line against the table in `surface`. Nothing in here knows a command or a
//! flag by its name: what the table does not hold is not understood, and nothing is done.
//!
//! ```text
//! evid [FLAG]... [COMMAND [FLAG | WORD]... [-- WORD...]]
//! ```
//!
//! - A flag is written in full. Its value is the next word, or stands behind `=`; it is not
//!   empty, and if it looks like a flag of evid it has to stand behind `=`.
//! - Any other word that begins with a dash is refused, never taken for a name. What follows
//!   `--` is a command to run, or names that begin with a dash: the command says.
//! - No flag is given twice, unless the table says that it may be.

use std::ffi::OsString;

use crate::surface::{Command, Flag, Surface, Takes};

/// What a command line asks for, once every word of it was understood.
#[derive(Debug)]
pub struct Asked<'t> {
    pub command: Option<&'t Command>,
    pub words: Vec<String>,
    /// The words behind `--`, if it was written.
    pub behind: Option<Vec<String>>,
    flags: Vec<(&'t Flag, String)>,
}

impl Asked<'_> {
    pub fn has(&self, flag: &Flag) -> bool {
        self.flags.iter().any(|(given, _)| given.name == flag.name)
    }

    /// The value that was given with the flag. Empty: it was not given.
    pub fn value(&self, flag: &Flag) -> &str {
        self.values(flag).next().unwrap_or_default()
    }

    pub fn values(&self, flag: &Flag) -> impl Iterator<Item = &str> {
        let given = self.flags.iter().filter(|(given, _)| given.name == flag.name);
        given.map(|(_, value)| value.as_str())
    }

    /// All words, for a command to which nothing is handed over behind `--`.
    pub fn all(&self) -> Vec<&str> {
        self.words.iter().chain(self.behind.iter().flatten()).map(String::as_str).collect()
    }
}

/// Reads the words that follow the program's own name; or says, in one line, what was not
/// understood, and what to write instead.
pub fn parse(
    surface: &Surface,
    words: impl IntoIterator<Item = OsString>,
) -> Result<Asked<'_>, String> {
    let words = words.into_iter().map(OsString::into_string).collect::<Result<Vec<_>, _>>();
    let words = words.map_err(|word| format!("{word:?} is no text: give it another name"))?;
    let mut asked = Asked { command: None, words: Vec::new(), behind: None, flags: Vec::new() };
    let mut words = words.into_iter().peekable();
    while let Some(word) = words.next() {
        if asked.command.is_some() && word == "--" {
            asked.behind = Some(words.by_ref().collect());
        } else if word.len() > 1 && word.starts_with('-') {
            let (name, joined) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (word.as_str(), None),
            };
            let flags = flags_at(surface, asked.command);
            let Some(flag) = flags.iter().find(|flag| flag.name == name).copied() else {
                return Err(unknown(&word, &flags_in_words(&word, &flags, asked.command)));
            };
            let is_flag = |next: &String| flags.iter().any(|flag| flag.name == next);
            let value = match (flag.takes, joined) {
                (Takes::Nothing, None) => String::new(),
                (Takes::Nothing, Some(_)) => return Err(unknown(&word, flag.name)),
                (Takes::One(value) | Takes::Many(value), joined) => {
                    let given = joined.or_else(|| words.next_if(|next| !is_flag(next)));
                    let given = given.filter(|given| !given.trim().is_empty());
                    given.ok_or(format!("{name} needs a value: write {name} {value}"))?
                }
            };
            if asked.has(flag) && !matches!(flag.takes, Takes::Many(_)) {
                return Err(format!("{name} was given twice: write it once"));
            }
            asked.flags.push((flag, value));
        } else if word.trim().is_empty() {
            let why = "a word is empty, as of a variable that is not set";
            return Err(format!("{why}: write {}", forms(surface, asked.command)));
        } else if asked.command.is_some() {
            asked.words.push(word);
        } else {
            asked.command = Some(command_named(surface, &word)?);
        }
    }
    Ok(asked)
}

/// The flags that are understood at a place: those of the command, then those of evid.
fn flags_at<'t>(surface: &'t Surface, after: Option<&'t Command>) -> Vec<&'t Flag> {
    let of_the_command: &[Flag] = after.map_or(&[], |command| command.flags);
    of_the_command.iter().chain(surface.flags).collect()
}

/// What to write instead of a word that begins as a flag does, and is none.
fn flags_in_words(word: &str, flags: &[&Flag], after: Option<&Command>) -> String {
    // zsh hands `${x:+--quote "$x"}` over as one word.
    let is_joined = |flag: &&&Flag| {
        let rest = word.strip_prefix(flag.name);
        rest.is_some_and(|rest| rest.starts_with(char::is_whitespace))
    };
    if let Some(Flag { name, .. }) = flags.iter().find(is_joined) {
        return format!("{name} and its value as two words, or as one with {name}= before it");
    }
    let flags: Vec<&str> = flags.iter().map(|flag| flag.name).collect();
    // Only after a command can a word be a name, and a name can begin with a dash.
    let or_a_name = after.map_or("", |_| ", or -- before it if it is a name");
    format!("one of {}{or_a_name}", flags.join(", "))
}

fn command_named<'t>(surface: &'t Surface, word: &str) -> Result<&'t Command, String> {
    let commands = surface.commands.iter();
    if let Some(command) = commands.clone().find(|command| word == command.name) {
        return Ok(command);
    }
    let meant = commands.clone().find(|command| command.also.split(' ').any(|also| also == word));
    Err(unknown(word, &forms(surface, meant)))
}

/// The form that works: of a command, or of each.
fn forms(surface: &Surface, of: Option<&Command>) -> String {
    let all = surface.commands.iter().filter(|command| of.is_none_or(|of| of.name == command.name));
    all.map(|command| command.form).collect::<Vec<_>>().join(" | ")
}

fn unknown(word: &str, instead: &str) -> String {
    format!("{word:?}: write {instead}")
}
