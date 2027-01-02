//! The command line program: reads the options, asks the library, prints the result.

mod cli;

use std::io::{self, BufWriter, ErrorKind, Write};
use std::path::Path;
use std::process::ExitCode;

use cli::options::{Command, HELP, Options};
use cli::{json, options, report};
use odin_eye::analysis::{Program, compare};

const FILE_PROBLEM: u8 = 1;
const WRONG_OPTIONS: u8 = 2;

fn main() -> ExitCode {
    let result = match options::read(std::env::args_os().skip(1)) {
        Ok(Command::Inspect(options)) => inspect(&options),
        Ok(Command::Compare { old, new, json }) => compare_files(&old, &new, json),
        Ok(Command::Help) => return finish(print(HELP)),
        Ok(Command::Version) => {
            return finish(print(concat!("odin-eye ", env!("CARGO_PKG_VERSION"), "\n")));
        }
        Err(reason) => {
            eprintln!("odin-eye: {reason}\n\n{HELP}");
            return ExitCode::from(WRONG_OPTIONS);
        }
    };

    match result {
        Ok(text) => finish(print(&text)),
        Err(reason) => {
            eprintln!("odin-eye: {reason}");
            ExitCode::from(FILE_PROBLEM)
        }
    }
}

/// Reads everything first, so that a damaged file gives an error and not half a report.
fn inspect(options: &Options) -> Result<String, String> {
    let result = read(&options.path).and_then(|bytes| {
        let text = match options.json {
            true => json::write(bytes, options),
            false => report::write(bytes, options),
        };
        text.map_err(|error| error.to_string())
    });
    result.map_err(|reason| format!("{}: {reason}", options.path.display()))
}

fn compare_files(old: &Path, new: &Path, json: bool) -> Result<String, String> {
    let open = |path: &Path| {
        let program =
            read(path).and_then(|bytes| Program::read(bytes).map_err(|error| error.to_string()));
        program.map_err(|reason| format!("{}: {reason}", path.display()))
    };
    let (old, new) = (open(old)?, open(new)?);
    let comparison = compare(&old, &new)?;
    Ok(match json {
        true => json::write_comparison(&comparison, &old, &new),
        false => report::write_comparison(&comparison, &old, &new),
    })
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| error.to_string())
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
