//! The names and comments that the user gives. They are stored apart from the inspected file,
//! which is never changed.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use odin_eye::analysis::{Function, Known, Program};
use serde::{Deserialize, Serialize};

const LONGEST_NAME: usize = 200;
/// A variable can stand several times in one line.
pub const LONGEST_VARIABLE: usize = 40;
const LONGEST_COMMENT: usize = 2000;

/// What the exported file says about itself, so that other files are refused.
const FORMAT: &str = "odin-eye notes";
const VERSION: u32 = 1;
const BIGGEST_FILE: u64 = 64 << 20;

/// Notes in a file that the user can give to others. It does not say how the program is called
/// or where it is.
#[derive(Serialize, Deserialize)]
struct Shared {
    format: String,
    version: u32,
    /// The fingerprint of the program that they belong to.
    sha256: String,
    notes: Notes,
}

/// What happened to notes that were added.
#[derive(Default, Serialize, Debug, PartialEq)]
pub struct Added {
    pub added: usize,
    /// There was another name or comment already, and it stays.
    pub kept: usize,
    /// Their place does not exist in this program.
    pub lost: usize,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Notes {
    #[serde(default)]
    pub names: BTreeMap<u32, String>,
    #[serde(default)]
    pub comments: BTreeMap<u32, String>,
    /// The names of variables in the Rust view, for each function by its start.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<u32, HashMap<String, String>>,
    /// The names of structures and their fields, and where they are used.
    #[serde(
        default,
        skip_serializing_if = "is_unknown",
        with = "crate::structures"
    )]
    pub structures: Known,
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

    /// Names a variable of a function. An empty name takes it away.
    pub fn set_variable(&mut self, function: u32, id: &str, name: &str) -> Result<(), String> {
        let names = self.variables.entry(function).or_default();
        let id = cleaned(id, LONGEST_NAME);
        match cleaned(name, LONGEST_VARIABLE) {
            name if name.is_empty() => names.remove(&id),
            name => names.insert(id, name),
        };
        if names.is_empty() {
            self.variables.remove(&function);
        }
        self.save()
    }

    /// Names a structure or a field, or takes the name away, in all functions.
    pub fn set_structure(
        &mut self,
        program: &Program,
        function: Function,
        id: &str,
        name: &str,
    ) -> Result<(), String> {
        let name = cleaned(name, LONGEST_VARIABLE);
        self.structures.rename(program, function, id, &name);
        self.save()
    }

    /// Says that something in a function does not belong to the structure it is shown with.
    pub fn take_out(
        &mut self,
        program: &Program,
        function: Function,
        id: &str,
    ) -> Result<(), String> {
        self.structures.take_out(program, function, id);
        self.save()
    }

    /// Writes all notes into a file of the user's choice.
    pub fn export(&self, file: &Path, sha256: &str) -> Result<(), String> {
        let shared = Shared {
            format: FORMAT.to_string(),
            version: VERSION,
            sha256: sha256.to_string(),
            notes: Notes {
                names: self.names.clone(),
                comments: self.comments.clone(),
                variables: self.variables.clone(),
                structures: self.structures.clone(),
                file: PathBuf::new(),
            },
        };
        let text = serde_json::to_vec_pretty(&shared).map_err(|error| error.to_string())?;
        fs::write(file, text).map_err(|error| format!("The notes cannot be saved: {error}"))
    }

    /// Adds the notes from such a file, if they belong to the same program.
    pub fn import(&mut self, file: &Path, sha256: &str) -> Result<Added, String> {
        let unreadable = |error| format!("The notes cannot be read: {error}");
        if fs::metadata(file).map_err(unreadable)?.len() > BIGGEST_FILE {
            return Err("This file is too big for notes.".to_string());
        }
        let text = fs::read(file).map_err(unreadable)?;
        let shared = serde_json::from_slice::<Shared>(&text).ok();
        let shared = shared.filter(|shared| shared.format == FORMAT && shared.version == VERSION);
        let shared = shared.ok_or("This file has no notes of Odin Eye.")?;
        if !shared.sha256.eq_ignore_ascii_case(sha256) {
            return Err("These notes belong to another file. The page Compare moves notes to a new version.".to_string());
        }
        self.add(shared.notes)
    }

    /// Adds notes where there are none yet. Nothing of the user is replaced.
    pub fn add(&mut self, other: Notes) -> Result<Added, String> {
        let mut result = Added::default();
        for (mine, others, longest) in [
            (&mut self.names, other.names, LONGEST_NAME),
            (&mut self.comments, other.comments, LONGEST_COMMENT),
        ] {
            for (address, text) in others {
                add(mine.entry(address), &text, longest, &mut result);
            }
        }
        for (function, names) in other.variables {
            let mine = self.variables.entry(function).or_default();
            for (id, name) in names {
                add(
                    mine.entry(cleaned(&id, LONGEST_NAME)),
                    &name,
                    LONGEST_VARIABLE,
                    &mut result,
                );
            }
        }
        self.variables.retain(|_, names| !names.is_empty());
        let (added, kept) = self.structures.add(other.structures);
        result.added += added;
        result.kept += kept;
        self.save()?;
        Ok(result)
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

fn is_unknown(known: &Known) -> bool {
    *known == Known::default()
}

/// An entry of one of the two kinds of maps.
trait Place {
    /// What stands there after `text` was offered for an empty place.
    fn offer(self, text: String) -> String;
}

impl<K: Ord> Place for std::collections::btree_map::Entry<'_, K, String> {
    fn offer(self, text: String) -> String {
        self.or_insert(text).clone()
    }
}

impl<K: Eq + std::hash::Hash> Place for std::collections::hash_map::Entry<'_, K, String> {
    fn offer(self, text: String) -> String {
        self.or_insert(text).clone()
    }
}

fn add(place: impl Place, text: &str, longest: usize, result: &mut Added) {
    let text = cleaned(text, longest);
    if text.is_empty() {
        return;
    }
    match place.offer(text.clone()) == text {
        true => result.added += 1,
        false => result.kept += 1,
    }
}

fn set(notes: &mut BTreeMap<u32, String>, address: u32, text: &str, longest: usize) {
    match cleaned(text, longest) {
        text if text.is_empty() => notes.remove(&address),
        text => notes.insert(address, text),
    };
}

pub fn cleaned(text: &str, longest: usize) -> String {
    let letters = text.chars().filter(|letter| !letter.is_control());
    let text: String = letters.take(longest).collect();
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_can_be_given_to_others() {
        let folder = std::env::temp_dir().join(format!("odin-eye-shared-{}", std::process::id()));
        let mut mine = Notes::load(&folder, "a").unwrap();
        mine.set_name(16, "main").unwrap();
        mine.set_comment(16, "starts here").unwrap();
        mine.set_variable(16, "0@10", "file").unwrap();
        let file = folder.join("shared.json");
        mine.export(&file, "a").unwrap();

        // Someone else has another name for the same place, and keeps it.
        let mut other = Notes::load(&folder, "b").unwrap();
        other.set_name(16, "start").unwrap();
        assert!(other.import(&file, "b").is_err());
        let result = other.import(&file, "A").unwrap();
        assert_eq!((result.added, result.kept), (2, 1));
        assert_eq!(other.names[&16], "start");
        let again = Notes::load(&folder, "b").unwrap();
        assert_eq!(again.comments[&16], "starts here");
        assert_eq!(again.variables[&16]["0@10"], "file");

        // Structures, with names that are cleaned too.
        let mut with_structure: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        with_structure["notes"]["structures"] = serde_json::json!({
            "all": {
                "0": { "name": "none" },
                "1": { "name": "Play\u{1b}er", "fields": { "16": { "name": "health", "size": 255 } } },
            },
            "places": { "16": { "1@start": 1 } },
        });
        let other_file = folder.join("structures.json");
        fs::write(&other_file, with_structure.to_string()).unwrap();
        assert_eq!(other.import(&other_file, "b").unwrap_err().len() > 0, true);
        with_structure["sha256"] = "b".into();
        fs::write(&other_file, with_structure.to_string()).unwrap();
        assert_eq!(other.import(&other_file, "b").unwrap().added, 4);
        let again = Notes::load(&folder, "b").unwrap();
        let known = &again.structures.structures;
        assert_eq!((known.len(), known[&1].name.as_str()), (1, "Player"));
        assert_eq!(known[&1].fields[&16].size, 64);
        assert_eq!(again.structures, other.structures);

        // Texts from others are cleaned like those of the user, and other files are refused.
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text.replace("starts here", "a\\u001b[2Jb")).unwrap();
        let mut third = Notes::load(&folder, "c").unwrap();
        third.import(&file, "a").unwrap();
        assert_eq!(third.comments[&16], "a[2Jb");
        for wrong in ["{}", "", "[1]", r#"{"notes":{"names":{"16":"x"}}}"#] {
            fs::write(&file, wrong).unwrap();
            assert!(third.import(&file, "a").is_err(), "{wrong}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn keeps_notes_and_does_not_replace_damaged_ones() {
        let folder = std::env::temp_dir().join(format!("odin-eye-notes-{}", std::process::id()));
        let mut notes = Notes::load(&folder, "a").unwrap();
        notes.set_name(16, " main\n").unwrap();
        notes.set_comment(16, "starts here").unwrap();
        notes.set_comment(32, "gone").unwrap();
        notes.set_comment(32, " ").unwrap();

        notes.set_variable(16, "0@10", "file").unwrap();
        notes.set_variable(16, "1@10", "gone").unwrap();
        notes.set_variable(16, "1@10", "").unwrap();
        notes.set_variable(32, "1@10", " ").unwrap();

        let again = Notes::load(&folder, "a").unwrap();
        assert_eq!(again.variables.len(), 1);
        assert_eq!(
            again.variables[&16],
            HashMap::from([("0@10".to_string(), "file".to_string())])
        );
        assert_eq!(again.names[&16], "main");
        assert_eq!(again.comments.len(), 1);

        fs::write(folder.join("b.json"), "{").unwrap();
        assert!(Notes::load(&folder, "b").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
