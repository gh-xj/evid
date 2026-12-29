//! The one place that writes to the terminal. Whoever has something to say hands the words to
//! `answer` or to `refuse`, and gets back how the program is to end.
//!
//! `println!` and its kin are forbidden everywhere, because they panic when the reader has
//! gone. tests/ceilings.rs sees to it that this is the only file that names the two streams.

use std::io::{self, Write};

use crate::Exit;

/// Writes an answer to standard output.
pub(crate) fn answer(text: &str) -> Exit {
    answer_to(&mut io::stdout().lock(), &mut io::stderr().lock(), text)
}

/// Writes to standard error, in one line, why nothing was done.
pub(crate) fn refuse(line: &str) -> Exit {
    complain(&mut io::stderr().lock(), line);
    Exit::NotUnderstood
}

fn answer_to(out: &mut dyn Write, err: &mut dyn Write, text: &str) -> Exit {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => Exit::Answered,
        // The reader took what it wanted and left (`evid ... | head`): that is no failure.
        Err(gone) if gone.kind() == io::ErrorKind::BrokenPipe => Exit::Answered,
        Err(other) => {
            complain(err, &format!("the answer could not be written: {other}"));
            Exit::Failed
        }
    }
}

fn complain(err: &mut dyn Write, line: &str) {
    // If even this cannot be written, nobody is left to tell. The exit code still says it.
    drop(writeln!(err, "evid: {line}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something to write to that fails: at the first byte, or only when all is handed over.
    enum Fails {
        AtOnce(io::ErrorKind),
        AtTheEnd(io::ErrorKind),
    }

    impl Write for Fails {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            match self {
                Fails::AtOnce(kind) => Err((*kind).into()),
                Fails::AtTheEnd(_) => Ok(bytes.len()),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            match self {
                Fails::AtOnce(kind) | Fails::AtTheEnd(kind) => Err((*kind).into()),
            }
        }
    }

    const FULL: io::ErrorKind = io::ErrorKind::StorageFull;

    #[test]
    fn what_was_written_is_an_answer() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(answer_to(&mut out, &mut err, "yes\n"), Exit::Answered);
        assert_eq!((out, err), (b"yes\n".to_vec(), Vec::new()));
    }

    #[test]
    fn a_reader_that_has_gone_is_no_failure_and_hears_no_complaint() {
        let mut gone = Fails::AtOnce(io::ErrorKind::BrokenPipe);
        let mut err = Vec::new();
        assert_eq!(answer_to(&mut gone, &mut err, "yes\n"), Exit::Answered);
        assert_eq!(err, Vec::new());
    }

    #[test]
    fn an_answer_that_could_not_be_written_is_a_failure_and_says_so_in_one_line() {
        for mut full in [Fails::AtOnce(FULL), Fails::AtTheEnd(FULL)] {
            let mut err = Vec::new();
            assert_eq!(answer_to(&mut full, &mut err, "yes\n"), Exit::Failed);
            let said = String::from_utf8(err).unwrap();
            assert!(said.starts_with("evid: the answer could not be written: "), "{said}");
            assert_eq!(said.matches('\n').count(), 1, "{said}");
        }
    }

    #[test]
    fn when_nothing_at_all_can_be_written_the_exit_code_still_says_it() {
        let (mut out, mut err) = (Fails::AtOnce(FULL), Fails::AtOnce(FULL));
        assert_eq!(answer_to(&mut out, &mut err, "yes\n"), Exit::Failed);
    }
}
