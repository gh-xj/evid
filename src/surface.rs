//! The whole command surface of evid in one table: every command and every flag. The parser
//! and the ceilings read this table, and a test holds docs/help.txt against it, so what evid
//! understands and what it says it understands cannot drift apart.

use crate::answer::Answer;
use crate::args::Asked;
use crate::{add, cat, check, ls, search};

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
    /// The form that works, for whoever wrote another.
    pub form: &'static str,
    /// Words that others use for it: they are answered with the form, and nothing is done.
    pub also: &'static str,
    /// Flags that are understood only after this command.
    pub flags: &'static [Flag],
    /// What it does, once the whole command line was understood.
    pub run: fn(&Asked<'_>) -> Answer,
    /// The case that goes red without it: its number in docs/exam.jsonl.
    pub case: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Flag {
    /// As it is written, with its two dashes.
    pub name: &'static str,
    pub takes: Takes,
    pub case: &'static str,
}

/// The value that follows a flag, by its name in the help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    One(&'static str),
    /// It may be given again and again.
    Many(&'static str),
}

const fn flag(name: &'static str, takes: Takes, case: &'static str) -> Flag {
    Flag { name, takes, case }
}

pub const HELP: Flag = flag("--help", Takes::Nothing, "E-203");
pub const VERSION: Flag = flag("--version", Takes::Nothing, "E-168");
pub const JSON: Flag = flag("--json", Takes::Nothing, "E-094");
pub const DRY_RUN: Flag = flag("--dry-run", Takes::Nothing, "E-186");
pub const IN: Flag = flag("--in", Takes::One("PLACE"), "E-140");
pub const FROM: Flag = flag("--from", Takes::One("TEXT"), "E-025");
pub const QUOTE: Flag = flag("--quote", Takes::Many("WORDS"), "E-003");
pub const WHEN: Flag = flag("--when", Takes::One("DAY"), "E-034");
pub const NAME: Flag = flag("--name", Takes::One("NAME"), "E-008");
pub const WRONG: Flag = flag("--wrong", Takes::One("WHY"), "E-026");
pub const EVERY: Flag = flag("--every", Takes::One("SPAN"), "E-118");
pub const TEXT: Flag = flag("--text", Takes::Nothing, "E-079");

pub static SURFACE: Surface = Surface {
    flags: &[HELP, VERSION, JSON],
    commands: &[
        Command {
            name: "add",
            form: "evid add THING --in PLACE",
            also: "store save put keep import capture new",
            flags: &[IN, FROM, QUOTE, WHEN, NAME, WRONG, DRY_RUN],
            run: add::run,
            case: "E-009",
        },
        Command {
            name: "ls",
            form: "evid ls WHAT",
            also: "list places status show info log history",
            flags: &[],
            run: ls::run,
            case: "E-139",
        },
        Command {
            name: "cat",
            form: "evid cat WHAT",
            also: "get read open print view export",
            flags: &[TEXT],
            run: cat::run,
            case: "E-057",
        },
        Command {
            name: "search",
            form: "evid search WORDS",
            also: "find grep query rg",
            flags: &[IN, FROM, WHEN],
            run: search::run,
            case: "E-066",
        },
        Command {
            name: "check",
            form: "evid check TEXT",
            also: "verify audit cite doctor",
            flags: &[IN, EVERY, TEXT],
            run: check::run,
            case: "E-083",
        },
    ],
};
