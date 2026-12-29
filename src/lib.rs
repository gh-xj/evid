//! evid keeps what reaches an agent from outside exactly as it came, so that it can be found
//! again, cited in one line and checked later. It is not ready: there are no commands yet.
//!
//! This library is the inside of the program `evid`. It is no interface for other programs
//! and promises them nothing.

pub mod args;
pub mod bytes;
mod help;
mod print;
pub mod surface;

use std::ffi::OsString;
use std::process::ExitCode;

use args::Misuse;
use surface::Surface;

/// How the program ends. Scripts read these numbers: a number never changes its meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// What was asked has been answered.
    Answered = 0,
    /// It could not be done, for a reason that is not in the command line.
    Failed = 1,
    /// The command line was not understood, and nothing was done.
    NotUnderstood = 2,
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> ExitCode {
        ExitCode::from(exit as u8)
    }
}

/// Runs a command line as the system hands it over: the first word is the program's own name.
pub fn run(words: impl IntoIterator<Item = OsString>) -> ExitCode {
    run_on(&surface::SURFACE, words.into_iter().skip(1)).into()
}

fn run_on(surface: &Surface, words: impl Iterator<Item = OsString>) -> Exit {
    let asked = match args::parse(surface, words) {
        Ok(asked) => asked,
        Err(misuse) => return print::refuse(&misuse.line(surface)),
    };
    if asked.has(&surface::HELP) {
        print::answer(&help::page(surface, asked.command))
    } else if asked.has(&surface::VERSION) {
        print::answer(concat!("evid ", env!("CARGO_PKG_VERSION"), "\n"))
    } else if let Some(command) = asked.command {
        (command.run)(&asked)
    } else {
        print::refuse(&Misuse::NothingAsked.line(surface))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Asked;
    use crate::surface::Command;

    fn fails(_: &Asked<'_>) -> Exit {
        Exit::Failed
    }

    static INVENTED: Surface = Surface {
        flags: &[],
        commands: &[Command { name: "fail", help: "end as a failure", flags: &[], run: fails }],
    };

    #[test]
    fn a_command_is_run_by_the_row_that_names_it() {
        let words = ["fail", "now"].map(OsString::from).into_iter();
        assert_eq!(run_on(&INVENTED, words), Exit::Failed);
    }

    #[test]
    fn each_way_to_end_has_its_own_number() {
        assert_eq!(
            [Exit::Answered as u8, Exit::Failed as u8, Exit::NotUnderstood as u8],
            [0, 1, 2]
        );
    }
}
