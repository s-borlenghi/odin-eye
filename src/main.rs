//! The command line program: reads the options, asks the library, prints the result.

mod json;
mod options;
mod report;

use std::io::{self, BufWriter, ErrorKind, Write};
use std::process::ExitCode;

use options::{Command, HELP, Options};

const FILE_PROBLEM: u8 = 1;
const WRONG_OPTIONS: u8 = 2;

fn main() -> ExitCode {
    let options = match options::read(std::env::args_os().skip(1)) {
        Ok(Command::Inspect(options)) => options,
        Ok(Command::Help) => return finish(print(HELP)),
        Ok(Command::Version) => {
            return finish(print(concat!("odin-eye ", env!("CARGO_PKG_VERSION"), "\n")));
        }
        Err(reason) => {
            eprintln!("odin-eye: {reason}\n\n{HELP}");
            return ExitCode::from(WRONG_OPTIONS);
        }
    };

    match inspect(&options) {
        Ok(text) => finish(print(&text)),
        Err(reason) => {
            eprintln!("odin-eye: {}: {reason}", options.path.display());
            ExitCode::from(FILE_PROBLEM)
        }
    }
}

/// Reads everything first, so that a damaged file gives an error and not half a report.
fn inspect(options: &Options) -> Result<String, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(&options.path)?;
    Ok(match options.json {
        true => json::write(bytes, options)?,
        false => report::write(bytes, options)?,
    })
}

fn print(text: &str) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    out.write_all(text.as_bytes())?;
    out.flush()
}

fn finish(result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // The reader has seen enough, for example `odin-eye file | head`.
        Err(error) if error.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("odin-eye: cannot write the result: {error}");
            ExitCode::from(FILE_PROBLEM)
        }
    }
}
