//! The whole command surface of evid in one table: every command, every flag, and one line of
//! help for each. The parser, the help page and the ceilings in tests/ceilings.rs read this
//! table and nothing else, so what evid understands, what it says it understands and what is
//! counted cannot drift apart. The surface grows by a row here, and in no other way.

use crate::Exit;
use crate::args::Asked;

/// All that can be written after `evid`.
#[derive(Debug)]
pub struct Surface {
    /// Flags that are understood everywhere, before a command and after it.
    pub flags: &'static [Flag],
    pub commands: &'static [Command],
}

#[derive(Debug)]
pub struct Command {
    /// The word that names it on the command line.
    pub name: &'static str,
    /// One line that says what it does.
    pub help: &'static str,
    /// Flags that are understood only after this command.
    pub flags: &'static [Flag],
    /// What it does, once the whole command line was understood.
    pub run: fn(&Asked<'_>) -> Exit,
}

#[derive(Debug)]
pub struct Flag {
    /// As it is written, with its two dashes.
    pub name: &'static str,
    /// The name of the value that follows it, as help shows it. `None`: it stands alone.
    pub takes: Option<&'static str>,
    /// One line that says what it does.
    pub help: &'static str,
}

pub const HELP: Flag = Flag { name: "--help", takes: None, help: "show this page" };
pub const VERSION: Flag = Flag { name: "--version", takes: None, help: "show which evid this is" };

/// The table. evid has no commands yet.
pub static SURFACE: Surface = Surface { flags: &[HELP, VERSION], commands: &[] };

#[cfg(test)]
mod tests {
    use super::*;

    /// What the parser and the help page take for granted about every row.
    #[test]
    fn the_table_is_well_formed() {
        let everywhere: Vec<&str> = SURFACE.flags.iter().map(|flag| flag.name).collect();
        well_formed_flags(SURFACE.flags, &[]);
        let mut seen = Vec::new();
        for command in SURFACE.commands {
            let name = command.name;
            assert!(is_lowercase_words(name), "{name:?}: a command is lowercase letters");
            assert!(!seen.contains(&name), "two commands are called {name}");
            seen.push(name);
            one_line(name, command.help);
            well_formed_flags(command.flags, &everywhere);
        }
    }

    fn well_formed_flags(flags: &[Flag], taken: &[&str]) {
        let mut seen = taken.to_vec();
        for flag in flags {
            let name = flag.name;
            let word = name.strip_prefix("--").unwrap_or("");
            assert!(is_lowercase_words(word), "{name:?}: a flag is -- and lowercase letters");
            assert!(!seen.contains(&name), "{name} would mean two things in one place");
            seen.push(name);
            one_line(name, flag.help);
            if let Some(value) = flag.takes {
                let shouted = !value.is_empty() && value.chars().all(|c| c.is_ascii_uppercase());
                assert!(shouted, "{name} {value:?}: the name of a value is capital letters");
            }
        }
    }

    /// Lowercase ASCII letters, in several words joined by single dashes.
    fn is_lowercase_words(name: &str) -> bool {
        name.split('-').all(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase()))
    }

    fn one_line(name: &str, help: &str) {
        assert!(!help.is_empty() && !help.contains('\n'), "{name}: its help is one line");
    }
}
