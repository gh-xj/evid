//! Puts a help page together: the words of docs/help.txt, then one line for each row of the
//! table in `surface`. No line of help is written anywhere else.

use crate::args::flags_at;
use crate::surface::{Command, Flag, Surface};

/// What evid is, in words. Compiled in, so that the page needs no file at run time.
const WORDS: &str = include_str!("../docs/help.txt");

/// The page of evid itself, or of one command.
pub(crate) fn page(surface: &Surface, command: Option<&Command>) -> String {
    let mut page = String::new();
    let mut rows: Vec<(String, &str)> = Vec::new();
    match command {
        None => {
            page.push_str(WORDS.trim_end());
            rows.extend(
                surface.commands.iter().map(|command| (command.name.to_owned(), command.help)),
            );
        }
        Some(command) => page.push_str(&format!("evid {}: {}", command.name, command.help)),
    }
    rows.extend(flags_at(surface, command).map(row));
    let width = rows.iter().map(|(usage, _)| usage.len()).max().unwrap_or(0);
    page.push_str("\n\n");
    for (usage, help) in rows {
        page.push_str(&format!("  {usage:width$}  {help}\n"));
    }
    page
}

/// A flag as it is written, and what it does.
fn row(flag: &Flag) -> (String, &'static str) {
    match flag.takes {
        None => (flag.name.to_owned(), flag.help),
        Some(value) => (format!("{} {value}", flag.name), flag.help),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Exit;
    use crate::args::Asked;
    use crate::surface::SURFACE;

    fn nothing(_: &Asked<'_>) -> Exit {
        Exit::Answered
    }

    static INVENTED: Surface = Surface {
        flags: &[Flag { name: "--loud", takes: None, help: "say more" }],
        commands: &[Command {
            name: "store",
            help: "store a thing",
            flags: &[Flag { name: "--name", takes: Some("NAME"), help: "call it so" }],
            run: nothing,
        }],
    };

    #[test]
    fn the_page_of_evid_is_the_words_and_then_a_line_for_each_command_and_flag() {
        let rows = "\n\n  store   store a thing\n  --loud  say more\n";
        assert_eq!(page(&INVENTED, None), format!("{}{rows}", WORDS.trim_end()));
    }

    #[test]
    fn the_page_of_a_command_is_its_line_and_then_its_flags_and_those_of_evid() {
        let rows = "\n\n  --name NAME  call it so\n  --loud       say more\n";
        let store = INVENTED.commands.first();
        assert_eq!(page(&INVENTED, store), format!("evid store: store a thing{rows}"));
    }

    #[test]
    fn the_words_promise_no_flag_that_the_table_does_not_have() {
        let in_the_table = |name: &str| {
            let of_commands = SURFACE.commands.iter().flat_map(|command| command.flags);
            SURFACE.flags.iter().chain(of_commands).any(|flag| flag.name == name)
        };
        for word in WORDS.split_whitespace().filter(|word| word.starts_with("--")) {
            let name = word.trim_end_matches(|c: char| !c.is_ascii_lowercase());
            assert!(
                in_the_table(name),
                "docs/help.txt names {name}, which the table does not have"
            );
        }
    }
}
