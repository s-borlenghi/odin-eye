//! An older version beside the open file: what is different, and which notes can move.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use odin_eye::analysis::{
    Change, Comparison, Known, Only, Pair, Program, compare, show_difference, write_named_rust,
};
use serde::{Deserialize, Serialize};

use crate::notes::{Added, Notes};
use crate::session::{Session, read_program};

/// More rows than this are of no use. The filter finds the others.
const MOST_ROWS: usize = 5000;

pub struct Older {
    path: PathBuf,
    sha256: String,
    /// Its functions have the names from the open file, so that the same one is called the same.
    program: Program,
    notes: Notes,
    comparison: Comparison,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonView {
    name: String,
    /// It is the same file.
    is_same: bool,
    image_base: String,
    same: usize,
    changed: usize,
    added: usize,
    removed: usize,
    imports: usize,
    exports: usize,
    texts: usize,
    /// How many names and comments the older version has.
    notes: usize,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Changed,
    Added,
    Removed,
    Imports,
    Exports,
    Texts,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DifferenceRow {
    /// Where it is in the older and in the open file.
    old: Option<u32>,
    new: Option<u32>,
    name: String,
    likeness: Option<u8>,
    /// Only the open file has it, or only the older one.
    is_new: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Differences {
    rows: Vec<DifferenceRow>,
    /// How many there are. Not all of them may be in `rows`.
    total: usize,
}

#[derive(Serialize, Debug)]
pub struct DifferentLine {
    /// "same", "removed" or "added".
    change: &'static str,
    depth: usize,
    text: String,
    address: Option<u32>,
}

/// Compares the open file with an older version of it.
pub fn open(session: &Session, path: &Path, notes_folder: &Path) -> Result<Older, String> {
    let (sha256, mut program) = read_program(path)?;
    let notes = Notes::load(notes_folder, &sha256)?;
    let comparison = compare(&program, &session.program)?;
    for &start in &comparison.removed {
        if let Some(name) = notes.names.get(&start) {
            program.set_name(start, Some(name.clone()));
        }
    }
    comparison.name_like_new(&mut program, &session.program);
    Ok(Older {
        path: path.to_path_buf(),
        sha256,
        program,
        notes,
        comparison,
    })
}

impl Older {
    /// The user gave a place of the open file another name.
    pub fn rename(&mut self, new: &Program, address: u32) {
        let comparison = &self.comparison;
        comparison.rename_like_new(&mut self.program, new, address);
    }
}

pub fn view(session: &Session) -> Option<ComparisonView> {
    let older = session.older.as_ref()?;
    let found = &older.comparison;
    let changed = found.pairs.iter().filter(|p| p.likeness < 100).count();
    let count = |only: &Only| only.added.len() + only.removed.len();
    let notes = &older.notes;
    let variables = notes.variables.values().map(HashMap::len).sum::<usize>();
    Some(ComparisonView {
        name: crate::views::file_name(&older.path),
        is_same: older.sha256 == session.sha256,
        image_base: format!("{:x}", older.program.header.image_base),
        same: found.pairs.len() - changed,
        changed,
        added: found.added.len(),
        removed: found.removed.len(),
        imports: count(&found.imports),
        exports: count(&found.exports),
        texts: count(&found.texts),
        notes: notes.names.len() + notes.comments.len() + variables + notes.structures.count(),
    })
}

/// The differences of one kind whose name contains `query`: changed functions with the biggest
/// change first, the others by their place or name. O(n log n).
pub fn find(session: &Session, kind: Kind, query: &str) -> Result<Differences, String> {
    let older = older(session)?;
    let found = &older.comparison;
    let (old, new) = (&older.program, &session.program);
    let name = |program: &Program, start| program.name_of(start).unwrap_or_default();
    let alone = |starts: &[u32], is_new: bool| {
        let rows = starts.iter().map(|&start| DifferenceRow {
            old: (!is_new).then_some(start),
            new: is_new.then_some(start),
            name: name(if is_new { new } else { old }, start),
            likeness: None,
            is_new,
        });
        rows.collect::<Vec<_>>()
    };
    let only = |only: &Only| {
        let added = only.added.iter().map(|name| (name, true));
        let all = added.chain(only.removed.iter().map(|name| (name, false)));
        let rows = all.map(|(name, is_new)| DifferenceRow {
            old: None,
            new: None,
            name: name.clone(),
            likeness: None,
            is_new,
        });
        rows.collect()
    };
    let mut rows = match kind {
        Kind::Changed => {
            let mut pairs: Vec<&Pair> = found.pairs.iter().filter(|p| p.likeness < 100).collect();
            pairs.sort_by_key(|pair| pair.likeness);
            let rows = pairs.into_iter().map(|pair| DifferenceRow {
                old: Some(pair.old),
                new: Some(pair.new),
                name: name(new, pair.new),
                likeness: Some(pair.likeness),
                is_new: false,
            });
            rows.collect()
        }
        Kind::Added => alone(&found.added, true),
        Kind::Removed => alone(&found.removed, false),
        Kind::Imports => only(&found.imports),
        Kind::Exports => only(&found.exports),
        Kind::Texts => only(&found.texts),
    };
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        rows.retain(|row: &DifferenceRow| row.name.to_lowercase().contains(&query));
    }
    let total = rows.len();
    rows.truncate(MOST_ROWS);
    Ok(Differences { rows, total })
}

/// A function in both versions, line by line. One that only one version has is shown completely.
pub fn read(
    session: &Session,
    old: Option<u32>,
    new: Option<u32>,
) -> Result<Vec<DifferentLine>, String> {
    let older = older(session)?;
    let none = HashMap::new();
    let names = |notes: &BTreeMap<u32, HashMap<String, String>>, start: u32| {
        notes.get(&start).cloned().unwrap_or_default()
    };
    if let Some(pair) = new.and_then(|start| older.comparison.pair_of_new(start)) {
        // Variables are called as in the open file where it is certain that they are the same.
        let mine = names(&session.notes.variables, pair.new);
        let lines = show_difference(
            &older.comparison,
            &older.program,
            &session.program,
            pair,
            [&none, &mine],
        );
        let lines = lines.into_iter().map(|line| DifferentLine {
            change: match line.change {
                Change::Same => "same",
                Change::Removed => "removed",
                Change::Added => "added",
            },
            depth: line.depth,
            text: line.text,
            address: line.address,
        });
        return Ok(lines.collect());
    }
    let (program, start, notes, change) = match (old, new) {
        (_, Some(start)) => (&session.program, start, &session.notes, "added"),
        (Some(start), None) => (&older.program, start, &older.notes, "removed"),
        (None, None) => return Ok(Vec::new()),
    };
    let Some(function) = program.code.function_at(start) else {
        return Ok(Vec::new());
    };
    let rust = write_named_rust(
        program,
        function,
        &names(&notes.variables, start),
        &notes.structures,
    );
    let lines = rust.lines.into_iter().map(|line| DifferentLine {
        change,
        depth: line.depth,
        text: line.text,
        address: line.address,
    });
    Ok(lines.collect())
}

/// Brings names, comments and variables of the older version to the same places in the open file.
pub fn take_notes(session: &mut Session) -> Result<Added, String> {
    let (notes, lost) = move_notes(older(session)?, &session.program);
    let mut result = session.notes.add(notes)?;
    result.lost = lost;
    session.show_names();
    Ok(result)
}

/// The notes with their places in the new version, and how many have none.
fn move_notes(older: &Older, new: &Program) -> (Notes, usize) {
    let notes = &older.notes;
    // The id of a variable has the address of an instruction behind an @.
    let address_in = |id: &str| u32::from_str_radix(id.split_once('@')?.1, 16).ok();
    let known = &notes.structures;
    let ids = notes.variables.values().flat_map(HashMap::keys);
    let ids = ids.chain(known.places.values().flat_map(BTreeMap::keys));
    let functions = notes.variables.keys().chain(known.places.keys());
    let functions = functions.chain(known.globals.keys()).copied();
    let addresses = notes.names.keys().chain(notes.comments.keys()).copied();
    let addresses = addresses
        .chain(functions)
        .chain(ids.filter_map(|id| address_in(id)));
    let places = older.comparison.find_places(&older.program, new, addresses);

    let mut moved = Notes::default();
    let mut lost = 0;
    for (from, to) in [
        (&notes.names, &mut moved.names),
        (&notes.comments, &mut moved.comments),
    ] {
        for (address, text) in from {
            match places.get(address) {
                Some(&place) => {
                    to.insert(place, text.clone());
                }
                None => lost += 1,
            }
        }
    }
    // The function in the new version, and what the same variable is called there.
    let find = |function: u32, id: &str| {
        let pair = older.comparison.pair_of_old(function)?;
        let id = match id.split_once('@') {
            Some((_, "start")) => id.to_string(),
            Some((place, _)) => {
                let address = places.get(&address_in(id)?)?;
                format!("{place}@{address:x}")
            }
            // Arguments and results stay where they are. Other places on the stack can move.
            None => {
                let is_sure = id.starts_with("arg_") || id == "result" || pair.is_same_code;
                is_sure.then(|| id.to_string())?
            }
        };
        Some((pair.new, id))
    };
    for (&function, names) in &notes.variables {
        for (id, name) in names {
            match find(function, id) {
                Some((function, id)) => {
                    let names = moved.variables.entry(function).or_default();
                    names.insert(id, name.clone());
                }
                None => lost += 1,
            }
        }
    }
    let mut structures = Known {
        structures: known.structures.clone(),
        ..Known::default()
    };
    for (&function, held) in &known.places {
        for (id, &number) in held {
            if let Some((function, id)) = find(function, id) {
                let held = structures.places.entry(function).or_default();
                held.insert(id, number);
            }
        }
    }
    let globals = known.globals.iter();
    structures.globals = globals
        .filter_map(|(place, &number)| Some((*places.get(place)?, number)))
        .collect();
    // Those that nothing uses in the new version are gone.
    moved.structures.add(structures);
    lost += known.count() - moved.structures.count();
    (moved, lost)
}

fn older(session: &Session) -> Result<&Older, String> {
    let older = session.older.as_ref();
    older.ok_or("No older version is open.".to_string())
}
