//! Reads the words of the command line.

use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Looks inside Windows program files (.exe, .dll, .sys). Nothing in them is run.

Usage: odin-eye [options] <file>

Options:
  --header     show only the header
  --sections   show only the sections
  --imports    show only the libraries and functions the program asks for
  --exports    show only the functions the file offers to others
  --signs      show only what is unusual about the file
  --json       write the result as JSON, for other programs
  --help       show this text
  --version    show the version

The first five can be combined. Without them, everything is shown.
Exit codes: 0 fine, 1 the file cannot be read, 2 wrong options.
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Inspect(Options),
    Help,
    Version,
}

#[derive(Debug, PartialEq)]
pub struct Options {
    pub path: PathBuf,
    pub header: bool,
    pub sections: bool,
    pub imports: bool,
    pub exports: bool,
    pub signs: bool,
    pub json: bool,
}

pub fn read(words: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let (mut header, mut sections, mut imports) = (false, false, false);
    let (mut exports, mut signs, mut json) = (false, false, false);
    let mut path = None;

    for word in words {
        match word.to_str() {
            Some("--help" | "-h") => return Ok(Command::Help),
            Some("--version" | "-V") => return Ok(Command::Version),
            Some("--header") => header = true,
            Some("--sections") => sections = true,
            Some("--imports") => imports = true,
            Some("--exports") => exports = true,
            Some("--signs") => signs = true,
            Some("--json") => json = true,
            Some(other) if other.starts_with('-') => {
                return Err(format!("unknown option {other}"));
            }
            _ if path.is_some() => return Err("only one file at a time".to_string()),
            _ => path = Some(PathBuf::from(word)),
        }
    }

    let everything = !(header || sections || imports || exports || signs);
    Ok(Command::Inspect(Options {
        path: path.ok_or("no file was given")?,
        header: header || everything,
        sections: sections || everything,
        imports: imports || everything,
        exports: exports || everything,
        signs: signs || everything,
        json,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_words(words: &[&str]) -> Result<Command, String> {
        read(words.iter().map(OsString::from))
    }

    #[test]
    fn shows_everything_without_options() {
        let expected = Options {
            path: "a.exe".into(),
            header: true,
            sections: true,
            imports: true,
            exports: true,
            signs: true,
            json: false,
        };
        assert_eq!(read_words(&["a.exe"]), Ok(Command::Inspect(expected)));
    }

    #[test]
    fn shows_only_what_was_asked_for() {
        let expected = Options {
            path: "a.exe".into(),
            header: false,
            sections: false,
            imports: true,
            exports: false,
            signs: false,
            json: true,
        };
        let command = read_words(&["--imports", "--json", "a.exe"]);
        assert_eq!(command, Ok(Command::Inspect(expected)));
    }

    #[test]
    fn refuses_wrong_words() {
        assert!(read_words(&[]).is_err());
        assert!(read_words(&["--what", "a.exe"]).is_err());
        assert!(read_words(&["a.exe", "b.exe"]).is_err());
    }
}
