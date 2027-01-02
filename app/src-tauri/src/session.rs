//! The file that is open now.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use odin_eye::analysis::Program;
use sha2::{Digest, Sha256};

use crate::debug::{Breakpoint, Debugging};
use crate::machine::Running;
use crate::notes::Notes;
use crate::versions::Older;

const BIGGEST_FILE: u64 = 1 << 30;

/// What all commands share. Reading is possible at the same time, changing is not.
#[derive(Default)]
pub struct State(RwLock<Option<Session>>);

pub struct Session {
    pub path: PathBuf,
    /// The fingerprint of the file. Notes belong to it, wherever the file is.
    pub sha256: String,
    pub program: Program,
    pub notes: Notes,
    /// The emulator, if the user has started it.
    pub running: Option<Running>,
    /// The running program, if the user debugs it. It ends when another file is opened.
    pub debugging: Option<Debugging>,
    /// They stay when the program is started again.
    pub breakpoints: BTreeMap<Breakpoint, String>,
    /// An older version that it is compared with.
    pub older: Option<Older>,
    /// Library and function of each import, so that they have one number.
    pub imports: Vec<(u32, u32)>,
}

impl State {
    pub fn read<T>(&self, use_it: impl FnOnce(&Session) -> Result<T, String>) -> Result<T, String> {
        let session = self.0.read().unwrap_or_else(|broken| broken.into_inner());
        use_it(session.as_ref().ok_or("No file is open.")?)
    }

    pub fn change<T>(
        &self,
        use_it: impl FnOnce(&mut Session) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut session = self.0.write().unwrap_or_else(|broken| broken.into_inner());
        use_it(session.as_mut().ok_or("No file is open.")?)
    }

    /// A program that was joined must be as before when the app ends.
    pub fn close(&self) {
        *self.0.write().unwrap_or_else(|broken| broken.into_inner()) = None;
    }

    pub fn replace(&self, session: Session) {
        *self.0.write().unwrap_or_else(|broken| broken.into_inner()) = Some(session);
    }
}

impl Session {
    pub fn open(path: &Path, notes_folder: &Path) -> Result<Session, String> {
        Session::read(path, read_file(path)?, notes_folder)
    }

    pub fn read(path: &Path, bytes: Vec<u8>, notes_folder: &Path) -> Result<Session, String> {
        let (sha256, program) = as_program(bytes)?;
        let notes = Notes::load(notes_folder, &sha256)?;
        let mut imports = Vec::new();
        for (library, entry) in program.imports.iter().enumerate() {
            imports.extend((0..entry.functions.len()).map(|place| (library as u32, place as u32)));
        }
        let mut session = Session {
            path: path.to_path_buf(),
            sha256,
            program,
            notes,
            running: None,
            debugging: None,
            breakpoints: BTreeMap::new(),
            older: None,
            imports,
        };
        session.show_names();
        Ok(session)
    }

    /// Uses all names of the notes, after some were added.
    pub fn show_names(&mut self) {
        for (&address, name) in &self.notes.names {
            self.program.set_name(address, Some(name.clone()));
            if let Some(older) = &mut self.older {
                older.rename(&self.program, address);
            }
        }
    }
}

/// Whether the file on the disk is still the one that was opened.
pub fn is_same_file(session: &Session) -> Result<bool, String> {
    let bytes = read_file(&session.path)?;
    Ok(format!("{:x}", Sha256::digest(&bytes)) == session.sha256)
}

/// Reads a program and its fingerprint.
pub fn read_program(path: &Path) -> Result<(String, Program), String> {
    as_program(read_file(path)?)
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let about = std::fs::metadata(path).map_err(|error| why_unreadable(&error))?;
    if about.is_dir() {
        return Err("This is a folder, not a file.".to_string());
    }
    if about.len() > BIGGEST_FILE {
        return Err("The file is bigger than 1 GB.".to_string());
    }
    std::fs::read(path).map_err(|error| why_unreadable(&error))
}

/// The common reasons in words that the page can translate. The system writes them in its own
/// language, with a number.
fn why_unreadable(error: &std::io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => {
            "The file is not there any more. It was moved, renamed or deleted.".to_string()
        }
        ErrorKind::PermissionDenied => "You are not allowed to read this file.".to_string(),
        _ => error.to_string(),
    }
}

fn as_program(bytes: Vec<u8>) -> Result<(String, Program), String> {
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let program = Program::read(bytes).map_err(|error| error.to_string())?;
    Ok((sha256, program))
}
