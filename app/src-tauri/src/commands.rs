//! What the page can ask for. All of it runs beside the window, so the window never stands still.

use std::path::{Path, PathBuf};

use odin_eye::analysis::{Function, Pattern, ReferenceKind};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::debug::{self, BreakpointView, DebugMove, DebugView, ProcessView};
use crate::lists::{self, List, Order, Row};
use crate::machine::{self, MachineView, Move};
use crate::memory::{self, MemoryView};
use crate::notes::Added;
use crate::session::{Session, State};
use crate::values::MemoryRow;
use crate::versions::{self, ComparisonView, Differences, DifferentLine, Kind};
use crate::views::{FunctionView, Overview, RustView, hex, name_at};

const MOST_REFERENCES: usize = 2000;
const MOST_HITS: usize = 5000;
/// Made from `app/practice/practice.rs`.
const PRACTICE: &[u8] = include_bytes!("../../practice/practice.bin");
const MOST_BYTES: usize = 64 * 1024;

#[tauri::command(async)]
pub fn open_file(
    app: AppHandle,
    state: tauri::State<State>,
    path: &str,
) -> Result<Overview, String> {
    let session = Session::open(Path::new(path), &notes_folder(&app)?)?;
    let overview = Overview::new(&session);
    state.replace(session);
    Ok(overview)
}

/// The program of the tutorial. It is part of the app, so that nobody starts it by mistake.
#[tauri::command(async)]
pub fn open_practice(app: AppHandle, state: tauri::State<State>) -> Result<Overview, String> {
    let session = Session::read(
        Path::new("practice.exe"),
        PRACTICE.to_vec(),
        &notes_folder(&app)?,
    )?;
    let overview = Overview::new(&session);
    state.replace(session);
    Ok(overview)
}

fn notes_folder(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = app.path().app_data_dir();
    Ok(folder.map_err(|error| error.to_string())?.join("notes"))
}

#[tauri::command(async)]
pub fn find_rows(
    state: tauri::State<State>,
    list: List,
    query: &str,
    order: Order,
    backwards: bool,
    is_short: bool,
) -> Result<Vec<u32>, String> {
    state.read(|session| {
        Ok(lists::find(
            session, list, query, order, backwards, is_short,
        ))
    })
}

#[tauri::command(async)]
pub fn read_rows(
    state: tauri::State<State>,
    list: List,
    numbers: Vec<u32>,
) -> Result<Vec<Row>, String> {
    state.read(|session| Ok(lists::read(session, list, &numbers)))
}

/// The function around an address, or nothing if there is none.
#[tauri::command(async)]
pub fn read_function(
    state: tauri::State<State>,
    address: u32,
) -> Result<Option<FunctionView>, String> {
    state.read(|session| {
        let function = function_around(session, address);
        Ok(function.map(|function| FunctionView::new(session, function)))
    })
}

/// The same function as Rust, or nothing if there is none.
#[tauri::command(async)]
pub fn read_rust(state: tauri::State<State>, address: u32) -> Result<Option<RustView>, String> {
    state.read(|session| {
        let function = function_around(session, address);
        Ok(function.map(|function| RustView::new(session, function)))
    })
}

/// The function that an address is in, also if it stands in a part that was moved away.
fn function_around(session: &Session, address: u32) -> Option<Function> {
    let program = &session.program;
    Some(program.owner_of(program.code.function_at(address)?))
}

#[derive(Serialize)]
pub struct References {
    total: usize,
    rows: Vec<ReferenceRow>,
}

#[derive(Serialize)]
struct ReferenceRow {
    from: u32,
    name: String,
    kind: &'static str,
}

#[tauri::command(async)]
pub fn read_references(state: tauri::State<State>, address: u32) -> Result<References, String> {
    state.read(|session| {
        let references = || session.program.uses_of(address);
        let rows = references().take(MOST_REFERENCES);
        Ok(References {
            total: references().count(),
            rows: rows
                .map(|reference| ReferenceRow {
                    from: reference.from,
                    name: name_at(session, reference.from),
                    kind: match reference.kind {
                        ReferenceKind::Call => "call",
                        ReferenceKind::Jump => "jump",
                        ReferenceKind::Address => "address",
                        ReferenceKind::Data => "data",
                    },
                })
                .collect(),
        })
    })
}

#[derive(Serialize)]
pub struct ByteRow {
    position: u32,
    address: Option<u32>,
    bytes: String,
    text: String,
}

/// Rows with 16 bytes each.
#[tauri::command(async)]
pub fn read_bytes(
    state: tauri::State<State>,
    position: usize,
    count: usize,
) -> Result<Vec<ByteRow>, String> {
    state.read(|session| {
        let program = &session.program;
        let rest = program.bytes.get(position..).unwrap_or_default();
        let rows = rest[..rest.len().min(count).min(MOST_BYTES)].chunks(16);
        let row = |(number, bytes): (usize, &[u8])| {
            let position = (position + number * 16) as u32;
            let letter = |&byte: &u8| match byte {
                b' '..=b'~' => byte as char,
                _ => '.',
            };
            ByteRow {
                position,
                address: program.layout.address_of(position),
                bytes: hex(bytes),
                text: bytes.iter().map(letter).collect(),
            }
        };
        Ok(rows.enumerate().map(row).collect())
    })
}

/// A place in the file.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    position: Option<usize>,
    address: Option<u32>,
    /// The code there can be shown.
    is_code: bool,
}

/// Finds what the user typed: an address, with or without the image base, or a name.
#[tauri::command(async)]
pub fn go_to(state: tauri::State<State>, text: &str) -> Result<Place, String> {
    state.read(|session| {
        let program = &session.program;
        let text = text.trim();
        let digits = text.trim_start_matches("0x").trim_start_matches("0X");
        let number = u64::from_str_radix(digits, 16).ok();
        let from_number = number.and_then(|number| {
            let with_base = number.checked_sub(program.header.image_base);
            let candidates = [with_base, Some(number)].into_iter().flatten();
            candidates
                .filter_map(|address| u32::try_from(address).ok())
                .find(|&address| program.layout.position_of(address).is_some())
        });
        let address = find_name(session, text).or(from_number);
        let address = address.ok_or_else(|| format!("\"{text}\" is no name or address here."))?;
        Ok(Place {
            position: program.layout.position_of(address),
            address: Some(address),
            is_code: program.code.function_at(address).is_some(),
        })
    })
}

fn find_name(session: &Session, name: &str) -> Option<u32> {
    let program = &session.program;
    let given = session.notes.names.iter().find(|(_, given)| *given == name);
    if let Some((&address, _)) = given {
        return Some(address);
    }
    let functions = program.code.functions.iter().map(|function| function.start);
    let libraries = program.imports.iter();
    let imports = libraries.flat_map(|library| library.slots.iter().copied());
    functions
        .chain(imports)
        .find(|&address| program.name_of(address).as_deref() == Some(name))
}

/// What is searched for.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum SearchKind {
    Bytes,
    Text,
    Wide,
    Int8,
    Int16,
    Int32,
    Int64,
    Float,
    Double,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hits {
    rows: Vec<Hit>,
    /// There are more than are shown.
    is_cut: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Hit {
    position: u32,
    address: Option<u32>,
    name: String,
    bytes: String,
    is_code: bool,
}

#[tauri::command(async)]
pub fn search(state: tauri::State<State>, kind: SearchKind, query: &str) -> Result<Hits, String> {
    let pattern = match kind {
        SearchKind::Bytes => Pattern::from_hex(query),
        SearchKind::Text => Pattern::from_text(query, false),
        SearchKind::Wide => Pattern::from_text(query, true),
        SearchKind::Int8 => Pattern::from_number(query, 1),
        SearchKind::Int16 => Pattern::from_number(query, 2),
        SearchKind::Int32 => Pattern::from_number(query, 4),
        SearchKind::Int64 => Pattern::from_number(query, 8),
        SearchKind::Float => Pattern::from_decimal(query, 4),
        SearchKind::Double => Pattern::from_decimal(query, 8),
    };
    let pattern = pattern.map_err(|error| format!("Cannot search: {error}."))?;
    state.read(|session| {
        let program = &session.program;
        let mut found = pattern.find(&program.bytes, MOST_HITS + 1);
        let is_cut = found.len() > MOST_HITS;
        found.truncate(MOST_HITS);
        let hit = |&position: &u32| {
            let address = program.layout.address_of(position);
            let start = position as usize;
            let end = (start + pattern.length().max(16)).min(program.bytes.len());
            Hit {
                position,
                address,
                name: address.map_or(String::new(), |address| name_at(session, address)),
                bytes: hex(&program.bytes[start..end]),
                is_code: address.is_some_and(|a| program.code.function_at(a).is_some()),
            }
        };
        Ok(Hits {
            rows: found.iter().map(hit).collect(),
            is_cut,
        })
    })
}

#[tauri::command(async)]
pub fn set_name(state: tauri::State<State>, address: u32, name: &str) -> Result<(), String> {
    state.change(|session| {
        let name = session.notes.set_name(address, name)?;
        session.program.set_name(address, name);
        if let Some(older) = &mut session.older {
            older.rename(&session.program, address);
        }
        Ok(())
    })
}

/// Writes all names and comments into a file that the user chose.
#[tauri::command(async)]
pub fn export_notes(state: tauri::State<State>, path: &str) -> Result<(), String> {
    state.read(|session| session.notes.export(Path::new(path), &session.sha256))
}

/// Adds the names and comments of such a file.
#[tauri::command(async)]
pub fn import_notes(state: tauri::State<State>, path: &str) -> Result<Added, String> {
    state.change(|session| {
        let added = session.notes.import(Path::new(path), &session.sha256)?;
        session.show_names();
        Ok(added)
    })
}

/// Compares the open file with an older version of it.
#[tauri::command(async)]
pub fn open_older(
    app: AppHandle,
    state: tauri::State<State>,
    path: &str,
) -> Result<Option<ComparisonView>, String> {
    let folder = notes_folder(&app)?;
    // Under one lock: another file could be opened while this one is read.
    state.change(|session| {
        session.older = Some(versions::open(session, Path::new(path), &folder)?);
        Ok(versions::view(session))
    })
}

/// How the two versions compare, or nothing if there is no older one.
#[tauri::command(async)]
pub fn read_comparison(state: tauri::State<State>) -> Result<Option<ComparisonView>, String> {
    state.read(|session| Ok(versions::view(session)))
}

#[tauri::command(async)]
pub fn find_differences(
    state: tauri::State<State>,
    kind: Kind,
    query: &str,
) -> Result<Differences, String> {
    state.read(|session| versions::find(session, kind, query))
}

#[tauri::command(async)]
pub fn read_difference(
    state: tauri::State<State>,
    old: Option<u32>,
    new: Option<u32>,
) -> Result<Vec<DifferentLine>, String> {
    state.read(|session| versions::read(session, old, new))
}

/// Brings the names and comments of the older version to the open file.
#[tauri::command(async)]
pub fn take_notes(state: tauri::State<State>) -> Result<Added, String> {
    state.change(versions::take_notes)
}

#[tauri::command(async)]
pub fn set_comment(state: tauri::State<State>, address: u32, comment: &str) -> Result<(), String> {
    state.change(|session| session.notes.set_comment(address, comment))
}

/// Names a variable, a structure or a field in the Rust view of the function that starts at an
/// address. The name of a structure counts in all functions.
#[tauri::command(async)]
pub fn set_variable(
    state: tauri::State<State>,
    function: u32,
    id: &str,
    name: &str,
) -> Result<(), String> {
    state.change(|session| {
        let (notes, program) = (&mut session.notes, &session.program);
        if !["struct ", "field "]
            .iter()
            .any(|kind| id.starts_with(kind))
        {
            return notes.set_variable(function, id, name);
        }
        let function = program.code.function_at(function);
        function.map_or(Ok(()), |function| {
            notes.set_structure(program, function, id, name)
        })
    })
}

/// Says that an address in a function does not belong to the structure it is shown with.
#[tauri::command(async)]
pub fn take_out(state: tauri::State<State>, function: u32, id: &str) -> Result<(), String> {
    state.change(|session| {
        let function = session.program.code.function_at(function);
        function.map_or(Ok(()), |function| {
            session.notes.take_out(&session.program, function, id)
        })
    })
}

/// Puts a function into the emulator. Nothing of it runs on the real processor.
#[tauri::command(async)]
pub fn start_machine(
    state: tauri::State<State>,
    address: u32,
    arguments: Vec<String>,
) -> Result<MachineView, String> {
    state.change(|session| machine::start(session, address, arguments))
}

/// What the emulator knows now, or nothing if it was not started.
#[tauri::command(async)]
pub fn read_machine(state: tauri::State<State>) -> Result<Option<MachineView>, String> {
    state.change(|session| Ok(machine::view(session)))
}

#[tauri::command(async)]
pub fn move_machine(
    state: tauri::State<State>,
    how: Move,
    to: Option<u32>,
) -> Result<MachineView, String> {
    state.change(|session| machine::go(session, how, to))
}

#[tauri::command(async)]
pub fn answer_machine(state: tauri::State<State>, answer: &str) -> Result<MachineView, String> {
    state.change(|session| machine::answer(session, answer))
}

#[tauri::command(async)]
pub fn look_machine(state: tauri::State<State>, place: &str) -> Result<Vec<MemoryRow>, String> {
    state.read(|session| machine::look(session, place))
}

/// Runs the open program for real. The page asks the user before.
#[tauri::command(async)]
pub fn start_debugger(
    state: tauri::State<State>,
    arguments: &str,
    is_hidden: bool,
) -> Result<DebugView, String> {
    state.change(|session| debug::start(session, arguments, is_hidden, false))
}

#[tauri::command(async)]
pub fn read_debugger(state: tauri::State<State>) -> Result<Option<DebugView>, String> {
    state.read(|session| Ok(debug::view(session)))
}

#[tauri::command(async)]
pub fn move_debugger(
    state: tauri::State<State>,
    how: DebugMove,
    to: Option<u32>,
) -> Result<DebugView, String> {
    state.change(|session| debug::go(session, how, to))
}

#[tauri::command(async)]
pub fn pause_debugger(state: tauri::State<State>) -> Result<DebugView, String> {
    state.read(debug::pause)
}

#[tauri::command(async)]
pub fn stop_debugger(state: tauri::State<State>) -> Result<(), String> {
    state.change(|session| {
        session.debugging = None;
        Ok(())
    })
}

/// The programs that run now.
#[tauri::command(async)]
pub fn list_processes() -> Vec<ProcessView> {
    debug::processes()
}

/// The programs that run now and were started from the open file.
#[tauri::command(async)]
pub fn read_copies(state: tauri::State<State>) -> Result<Vec<ProcessView>, String> {
    state.read(|session| Ok(debug::copies(session)))
}

/// Becomes the debugger of a running program. The page asks the user before.
#[tauri::command(async)]
pub fn join_debugger(
    state: tauri::State<State>,
    id: u32,
    is_hidden: bool,
) -> Result<DebugView, String> {
    state.change(|session| debug::join(session, id, is_hidden))
}

/// A program that was joined goes on without the debugger.
#[tauri::command(async)]
pub fn leave_debugger(state: tauri::State<State>) -> Result<DebugView, String> {
    state.change(debug::leave)
}

/// `place`: an address of the file, or the name of a function of a library.
#[tauri::command(async)]
pub fn set_breakpoint(
    state: tauri::State<State>,
    place: &str,
    is_on: bool,
) -> Result<Vec<BreakpointView>, String> {
    state.change(|session| debug::set_breakpoint(session, place, is_on))
}

#[tauri::command(async)]
pub fn read_breakpoints(state: tauri::State<State>) -> Result<Vec<BreakpointView>, String> {
    state.read(|session| Ok(debug::breakpoints(session)))
}

#[tauri::command(async)]
pub fn show_thread(state: tauri::State<State>, id: u32) -> Result<DebugView, String> {
    state.change(|session| debug::show_thread(session, id))
}

#[tauri::command(async)]
pub fn set_register(
    state: tauri::State<State>,
    name: &str,
    value: &str,
) -> Result<DebugView, String> {
    state.change(|session| debug::set_register(session, name, value))
}

#[tauri::command(async)]
pub fn look_debugger(state: tauri::State<State>, place: &str) -> Result<Vec<MemoryRow>, String> {
    state.read(|session| debug::look(session, place))
}

#[tauri::command(async)]
pub fn write_debugger(
    state: tauri::State<State>,
    place: &str,
    bytes: &str,
) -> Result<DebugView, String> {
    state.read(|session| debug::write(session, place, bytes))
}

/// An empty condition: the breakpoint always stops.
#[tauri::command(async)]
pub fn set_condition(
    state: tauri::State<State>,
    place: &str,
    condition: &str,
) -> Result<Vec<BreakpointView>, String> {
    state.change(|session| debug::set_condition(session, place, condition))
}

/// Stops the program when it writes to a place in memory, or also when it reads there.
#[tauri::command(async)]
pub fn watch_memory(
    state: tauri::State<State>,
    place: &str,
    size: Option<u8>,
    is_read_too: bool,
    is_on: bool,
) -> Result<DebugView, String> {
    state.read(|session| debug::watch(session, place, size, is_read_too, is_on))
}

/// Searches the memory of the running program, or only in what was found before.
#[tauri::command(async)]
pub fn search_memory(
    state: tauri::State<State>,
    sort: memory::Sort,
    question: memory::Question,
    value: &str,
    is_new: bool,
) -> Result<MemoryView, String> {
    state.read(|session| memory::search(session, sort, question, value, is_new))
}

#[tauri::command(async)]
pub fn read_matches(state: tauri::State<State>) -> Result<MemoryView, String> {
    state.read(memory::view)
}

#[tauri::command(async)]
pub fn change_memory(
    state: tauri::State<State>,
    address: &str,
    value: &str,
) -> Result<MemoryView, String> {
    state.read(|session| memory::change(session, address, value))
}

#[tauri::command(async)]
pub fn hold_memory(
    state: tauri::State<State>,
    address: &str,
    is_held: bool,
) -> Result<MemoryView, String> {
    state.read(|session| memory::hold(session, address, is_held))
}

/// The web pages that the app can open. No address ever comes from the page or from a file.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    Project,
    Author,
}

/// The program that opens a web page in the browser.
const OPENER: &str = if cfg!(windows) {
    "explorer.exe"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// Opens a web page in the browser of the user.
#[tauri::command(async)]
pub fn open_site(site: Site) -> Result<(), String> {
    let address = match site {
        Site::Project => "https://github.com/s-borlenghi/odin-eye",
        Site::Author => "https://s-borlenghi.github.io/",
    };
    let opened = std::process::Command::new(OPENER).arg(address).spawn();
    let opened = opened.map(|_| ());
    opened.map_err(|error| format!("The browser could not be opened: {error}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use odin_eye::analysis::write_rust;

    /// The tutorial leads to fixed places of its program. Each one must still be there.
    #[test]
    fn the_tutorial_fits_its_program() {
        let tasks = include_str!("../../src/guide/practice.ts");
        let place = |name: &str| {
            let (_, rest) = tasks.split_once(&format!("  {name}: 0x")).unwrap();
            u32::from_str_radix(rest.split_once(',').unwrap().0, 16).unwrap()
        };
        let program = odin_eye::analysis::Program::read(PRACTICE.to_vec()).unwrap();
        for (name, line) in [
            ("start", "Which number am I thinking of? "),
            ("isRight", "return ecx == 0x520;"),
            ("remember", "\"Solved\""),
            ("uncover", "^ 0xa5"),
        ] {
            let function = program.code.function_at(place(name)).unwrap();
            assert_eq!(function.start, place(name));
            let lines = write_rust(&program, function);
            assert!(lines.iter().any(|l| l.text.contains(line)), "{name}");
        }
        // The app points to these two lines.
        for (name, start, line) in [
            ("compare", "isRight", "0x520"),
            ("write", "remember", "\"Solved\""),
        ] {
            let function = program.code.function_at(place(start)).unwrap();
            let lines = write_rust(&program, function);
            let found = lines.iter().find(|l| l.address == Some(place(name)));
            assert!(found.unwrap().text.contains(line), "{name}");
        }
        let text = program.text_at(place("wrongText")).unwrap();
        assert!(text.read(&program.bytes, 100).starts_with("Wrong number."));
        let import = program.name_of(place("registryImport"));
        assert_eq!(import.as_deref(), Some("RegSetKeyValueW"));
        assert_eq!(program.imports.len(), 2);
        let secret = |text: &odin_eye::analysis::Text| text.read(&program.bytes, 100);
        assert!(
            !program
                .texts
                .iter()
                .map(secret)
                .any(|t| t.contains("MIMIR"))
        );
    }
}
