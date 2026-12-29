//! The program `evid`. All it does is in the library beside it.

use std::process::ExitCode;

fn main() -> ExitCode {
    evid::run(std::env::args_os())
}
