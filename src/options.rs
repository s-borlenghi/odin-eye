//! Reads the words of the command line.

use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Looks inside programs for Windows (.exe, .dll, .sys) and Linux. Nothing in them is run.

Usage: odin-eye [options] <file>
       odin-eye --compare [--json] <old file> <new file>

Options:
  --header     show only the header
  --sections   show only the sections
  --imports    show only the libraries and functions the program asks for
  --exports    show only the functions the file offers to others
  --signs      show only what is unusual about the file
  --compare    show what is different in two versions of a program
  --json       write the result as JSON, for other programs
  --help       show this text
  --version    show the version

The first five can be combined. Without them, everything is shown.
Exit codes: 0 fine, 1 the file cannot be read, 2 wrong options.
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Inspect(Options),
    Compare {
        old: PathBuf,
        new: PathBuf,
        json: bool,
    },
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
    let mut compare = false;
    let mut paths = Vec::new();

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
            Some("--compare") => compare = true,
            Some(other) if other.starts_with('-') => {
                return Err(format!("unknown option {other}"));
            }
            _ => paths.push(PathBuf::from(word)),
        }
    }

    let everything = !(header || sections || imports || exports || signs);
    let mut paths = paths.into_iter();
    if compare {
        if !everything {
            return Err("--compare goes only with --json".to_string());
        }
        let (Some(old), Some(new), None) = (paths.next(), paths.next(), paths.next()) else {
            return Err("--compare needs two files, the old one first".to_string());
        };
        return Ok(Command::Compare { old, new, json });
    }
    let path = paths.next().ok_or("no file was given")?;
    if paths.next().is_some() {
        return Err("only one file at a time".to_string());
    }
    Ok(Command::Inspect(Options {
        path,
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
    fn compares_two_files() {
        let expected = Command::Compare {
            old: "a.exe".into(),
            new: "b.exe".into(),
            json: false,
        };
        assert_eq!(read_words(&["--compare", "a.exe", "b.exe"]), Ok(expected));
        assert!(read_words(&["--compare", "a.exe"]).is_err());
        assert!(read_words(&["--compare", "a.exe", "b.exe", "c.exe"]).is_err());
        assert!(read_words(&["--compare", "--signs", "a.exe", "b.exe"]).is_err());
    }

    #[test]
    fn refuses_wrong_words() {
        assert!(read_words(&[]).is_err());
        assert!(read_words(&["--what", "a.exe"]).is_err());
        assert!(read_words(&["a.exe", "b.exe"]).is_err());
    }
}
