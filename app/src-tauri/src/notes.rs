//! The names and comments that the user gives. They are stored apart from the inspected file,
//! which is never changed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const LONGEST_NAME: usize = 200;
const LONGEST_COMMENT: usize = 2000;

#[derive(Default, Serialize, Deserialize)]
pub struct Notes {
    #[serde(default)]
    pub names: BTreeMap<u32, String>,
    #[serde(default)]
    pub comments: BTreeMap<u32, String>,
    #[serde(skip)]
    file: PathBuf,
}

impl Notes {
    pub fn load(folder: &Path, sha256: &str) -> Result<Notes, String> {
        let file = folder.join(format!("{sha256}.json"));
        let mut notes = match fs::read(&file) {
            // Starting with empty notes here would later overwrite the damaged ones.
            Ok(text) => serde_json::from_slice(&text)
                .map_err(|error| format!("The notes in {} are damaged: {error}", file.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Notes::default(),
            Err(error) => return Err(format!("The notes cannot be read: {error}")),
        };
        notes.file = file;
        Ok(notes)
    }

    /// Gives a name. An empty one takes it away. Returns the name as it was stored.
    pub fn set_name(&mut self, address: u32, name: &str) -> Result<Option<String>, String> {
        set(&mut self.names, address, name, LONGEST_NAME);
        self.save()?;
        Ok(self.names.get(&address).cloned())
    }

    pub fn set_comment(&mut self, address: u32, comment: &str) -> Result<(), String> {
        set(&mut self.comments, address, comment, LONGEST_COMMENT);
        self.save()
    }

    /// Writes a new file first, so that a crash cannot leave half of the notes.
    fn save(&self) -> Result<(), String> {
        let save = || {
            fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")))?;
            let new = self.file.with_extension("new");
            fs::write(&new, serde_json::to_vec_pretty(self)?)?;
            fs::rename(&new, &self.file)
        };
        save().map_err(|error| format!("The notes cannot be saved: {error}"))
    }
}

fn set(notes: &mut BTreeMap<u32, String>, address: u32, text: &str, longest: usize) {
    let text: String = text
        .chars()
        .filter(|letter| !letter.is_control())
        .take(longest)
        .collect();
    if text.trim().is_empty() {
        notes.remove(&address);
    } else {
        notes.insert(address, text.trim().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_notes_and_does_not_replace_damaged_ones() {
        let folder = std::env::temp_dir().join(format!("odin-eye-notes-{}", std::process::id()));
        let mut notes = Notes::load(&folder, "a").unwrap();
        notes.set_name(16, " main\n").unwrap();
        notes.set_comment(16, "starts here").unwrap();
        notes.set_comment(32, "gone").unwrap();
        notes.set_comment(32, " ").unwrap();

        let again = Notes::load(&folder, "a").unwrap();
        assert_eq!(again.names[&16], "main");
        assert_eq!(again.comments.len(), 1);

        fs::write(folder.join("b.json"), "{").unwrap();
        assert!(Notes::load(&folder, "b").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
