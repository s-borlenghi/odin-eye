//! The debugger for the page. It runs the open program for real, so nothing here happens before
//! the user has agreed.
//!
//! Windows loads a program at another address each time. The page shows the addresses of the file,
//! and everything is translated here.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use odin_eye::analysis::names_of;
use odin_eye::pe::{Format, Kind};
use odin_eye_debugger::condition::Condition;
use odin_eye_debugger::lines::{Called, called, write_lines};
use odin_eye_debugger::{
    Access, Debugger, Event, IS_SUPPORTED, Module, Move, Registers, Snapshot, Start, State, Watch,
    Why,
};
use serde::{Deserialize, Serialize};

use crate::memory::{self, Hunt};
use crate::session::{Session, is_same_file};
use crate::values::{
    Cell, LONGEST_NOTE, MOST_LOOKED_AT, MemoryRow, SHOWN_STACK, address_of, decimal_cells, flags,
    number_text, plain, register_names, rows, text_in,
};
use crate::views::{file_name, name_at};

/// Loading many libraries takes a moment.
const LONGEST_START: Duration = Duration::from_secs(10);
/// A step is done much earlier. Everything longer is shown as running.
const LONGEST_MOVE: Duration = Duration::from_millis(150);
const LONGEST_ARGUMENTS: usize = 30_000;
const SHOWN_LINES: usize = 24;
const SHOWN_EVENTS: usize = 200;
const LONGEST_INSTRUCTION: usize = 15;
/// Code further behind a name probably belongs to a function without one.
const FURTHEST_FROM_NAME: u32 = 0x1000;
/// Short pieces of code often look like texts.
const SHORTEST_TEXT_IN_LIBRARY: usize = 6;
/// More than that are no arguments.
const MOST_ARGUMENTS: usize = 16;

/// Places and names of the functions that a library offers, in the order of their places.
type Names = Vec<(u32, String)>;

/// The running program, and what the page needs to remember about it.
pub struct Debugging {
    pub debugger: Debugger,
    arguments: String,
    /// It ran before the debugger came, and goes on when it is gone.
    is_joined: bool,
    /// The values before the last command, to show what has changed.
    before: Registers,
    /// How many libraries there were when the breakpoints were set.
    libraries: usize,
    /// The names in the libraries that were needed already.
    names: Mutex<BTreeMap<u64, Names>>,
    pub hunt: Mutex<Hunt>,
}

/// Where the program stops.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Breakpoint {
    /// An address of the file.
    File(u32),
    /// A function of a library.
    Function(String),
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DebugMove {
    Step,
    Over,
    Out,
    To,
    Run,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugView {
    state: StateView,
    arguments: String,
    is_joined: bool,
    process: u32,
    /// Where the program is in memory.
    base: String,
    /// The next instruction, if it belongs to the file.
    address: Option<u32>,
    /// Name of the function or library where the program is.
    place: String,
    /// The next instructions, as they are in memory.
    lines: Vec<LineView>,
    call: Option<CallView>,
    registers: Vec<Cell>,
    stack: Vec<Cell>,
    frames: Vec<FrameView>,
    threads: Vec<u32>,
    thread: u32,
    modules: Vec<ModuleView>,
    /// The places in memory where it stops when they are used.
    watched: Vec<WatchView>,
    /// The newest first.
    events: Vec<EventView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WatchView {
    address: String,
    name: String,
    size: u8,
    is_read_too: bool,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum StateView {
    Running,
    Left,
    Paused {
        why: &'static str,
    },
    /// The program used a place that is watched. Both values are the same if it only read.
    Watched {
        name: String,
        old: String,
        new: String,
    },
    Error {
        code: String,
        access: Option<&'static str>,
        address: Option<String>,
        /// The program did not handle it.
        is_last: bool,
    },
    Ended {
        code: String,
    },
}

#[derive(Serialize)]
struct LineView {
    address: String,
    text: String,
}

/// A function that is called next, or that has just been called.
#[derive(Serialize)]
struct CallView {
    name: String,
    arguments: Vec<Cell>,
}

#[derive(Serialize)]
struct FrameView {
    name: String,
    address: Option<u32>,
}

#[derive(Serialize)]
struct ModuleView {
    name: String,
    path: String,
    base: String,
}

#[derive(Serialize)]
pub struct BreakpointView {
    name: String,
    address: Option<u32>,
    /// It only stops if this is true. Empty: always.
    condition: String,
}

/// A program that runs now.
#[derive(Serialize)]
pub struct ProcessView {
    id: u32,
    name: String,
    path: String,
}

#[derive(Serialize)]
struct EventView {
    kind: &'static str,
    text: String,
}

/// Starts the program. `has_no_window` is for tests.
pub fn start(
    session: &mut Session,
    arguments: &str,
    is_hidden: bool,
    has_no_window: bool,
) -> Result<DebugView, String> {
    if let Some(problem) = why_not(session) {
        return Err(problem.to_string());
    }
    if arguments.len() > LONGEST_ARGUMENTS || arguments.contains('\0') {
        return Err("The arguments are too long.".to_string());
    }
    // Only one at a time. Dropping the old one ends it.
    session.debugging = None;
    if !is_same_file(session)? {
        return Err("The file has changed on the disk. Open it again first.".to_string());
    }
    let start = Start {
        path: session.path.clone(),
        arguments: arguments.to_string(),
        is_hidden,
        has_no_window,
        joined: None,
    };
    begin(session, start)
}

fn begin(session: &mut Session, start: Start) -> Result<DebugView, String> {
    let (arguments, is_joined) = (start.arguments.clone(), start.joined.is_some());
    let debugger = Debugger::start(start)?;
    let now = debugger.wait(LONGEST_START);
    let debugging = Debugging {
        debugger,
        arguments,
        is_joined,
        before: now.registers.clone(),
        libraries: now.modules.len(),
        names: Mutex::default(),
        hunt: Mutex::default(),
    };
    session.debugging = Some(debugging);
    for breakpoint in session.breakpoints.keys() {
        // A library that is not loaded yet is no reason not to start.
        let _ = switch(session, breakpoint, true);
    }
    view(session).ok_or_else(not_started)
}

/// Becomes the debugger of a program that runs already. It must come from the open file.
pub fn join(session: &mut Session, id: u32, is_hidden: bool) -> Result<DebugView, String> {
    if let Some(problem) = why_not(session) {
        return Err(problem.to_string());
    }
    // The number can belong to another program by now.
    if !copies(session).iter().any(|copy| copy.id == id) {
        return Err("This program does not run any more.".to_string());
    }
    session.debugging = None;
    if !is_same_file(session)? {
        return Err("The file has changed on the disk. Open it again first.".to_string());
    }
    let start = Start {
        path: session.path.clone(),
        is_hidden,
        joined: Some(id),
        ..Start::default()
    };
    begin(session, start)
}

/// Lets a program that was joined go on alone.
pub fn leave(session: &mut Session) -> Result<DebugView, String> {
    let debugging = debugging(session)?;
    debugging.debugger.leave();
    debugging.debugger.settle();
    view(session).ok_or_else(not_started)
}

/// The programs that run now, in the order of their names.
pub fn processes() -> Vec<ProcessView> {
    let all = odin_eye_debugger::processes().into_iter();
    let mut all: Vec<_> = all
        .map(|process| ProcessView {
            id: process.id,
            name: file_name(&process.path),
            path: process.path.display().to_string(),
        })
        .collect();
    all.sort_by_cached_key(|process| (process.name.to_lowercase(), process.id));
    all
}

/// Those that were started from the open file.
pub fn copies(session: &Session) -> Vec<ProcessView> {
    // One file can be written in several ways, for example with a short name.
    let real = |path: &std::path::Path| std::fs::canonicalize(path).ok();
    let open = real(&session.path);
    let mut all = processes();
    all.retain(|process| {
        session.path.file_name().is_some_and(|name| {
            let name = name.to_string_lossy().to_lowercase();
            name == process.name.to_lowercase()
        }) && open.is_some()
            && real(process.path.as_ref()) == open
    });
    all
}

/// Why this file cannot be debugged here.
fn why_not(session: &Session) -> Option<&'static str> {
    let header = &session.program.header;
    if !IS_SUPPORTED {
        return Some("Programs can only be debugged on Windows.");
    }
    if header.format == Format::Linux {
        return Some("This is a program for Linux. Only programs for Windows can be debugged.");
    }
    if session.program.has_arm_code() {
        return Some("The debugger only knows the processors of Intel and AMD.");
    }
    if header.is_library {
        return Some("A library does not run alone. Open the program that uses it.");
    }
    if !session.path.is_absolute() {
        return Some("The program of the tutorial is only inside of the app and cannot be run.");
    }
    None
}

pub fn not_started() -> String {
    "The program is not running.".to_string()
}

pub fn debugging(session: &Session) -> Result<&Debugging, String> {
    session.debugging.as_ref().ok_or_else(not_started)
}

/// Lets the program go on, and waits a moment for it.
pub fn go(session: &mut Session, how: DebugMove, to: Option<u32>) -> Result<DebugView, String> {
    look_at_new_libraries(session);
    let debugging = session.debugging.as_mut().ok_or_else(not_started)?;
    let now = debugging.debugger.look();
    let how = match (how, to) {
        (DebugMove::Step, _) => Move::Step,
        (DebugMove::Over, _) => Move::Over,
        (DebugMove::Out, _) => Move::Out,
        (DebugMove::Run, _) => Move::Run,
        (DebugMove::To, Some(to)) => Move::To(now.base + u64::from(to)),
        (DebugMove::To, None) => return Err("Choose a line first.".to_string()),
    };
    debugging.before = now.registers;
    debugging.debugger.go(how);
    debugging.debugger.wait(LONGEST_MOVE);
    view(session).ok_or_else(not_started)
}

pub fn pause(session: &Session) -> Result<DebugView, String> {
    let debugger = &debugging(session)?.debugger;
    debugger.pause();
    debugger.wait(LONGEST_MOVE);
    view(session).ok_or_else(not_started)
}

pub fn show_thread(session: &mut Session, id: u32) -> Result<DebugView, String> {
    let debugging = session.debugging.as_mut().ok_or_else(not_started)?;
    debugging.debugger.show_thread(id);
    debugging.debugger.settle();
    // The values of two threads have nothing to do with each other.
    debugging.before = debugging.debugger.look().registers;
    view(session).ok_or_else(not_started)
}

pub fn set_register(session: &mut Session, name: &str, value: &str) -> Result<DebugView, String> {
    let is_64_bit = session.program.header.kind == Kind::Bits64;
    let debugging = session.debugging.as_mut().ok_or_else(not_started)?;
    let now = debugging.debugger.look();
    if !matches!(now.state, State::Paused(_)) {
        return Err("Values can only be changed while the program is paused.".to_string());
    }
    let value = value.trim().to_ascii_lowercase();
    let number = match value.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16).ok(),
        None => value.parse().ok().or_else(|| {
            let negative: i64 = value.parse().ok()?;
            Some(negative as u64)
        }),
    };
    let number = number.ok_or("This is no number, for example 5 or 0x1f.")?;
    let names = register_names(is_64_bit);
    let place = names.iter().position(|known| known == name);
    let place = place.ok_or("This register cannot be changed.")?;
    let number = match is_64_bit {
        true => number,
        false => number & u64::from(u32::MAX),
    };
    debugging.before = now.registers;
    debugging.debugger.set_register(place, number);
    debugging.debugger.settle();
    view(session).ok_or_else(not_started)
}

/// The breakpoints, also while nothing runs.
pub fn breakpoints(session: &Session) -> Vec<BreakpointView> {
    let all = session
        .breakpoints
        .iter()
        .map(|(place, condition)| match place {
            Breakpoint::File(address) => BreakpointView {
                name: name_at(session, *address),
                address: Some(*address),
                condition: condition.clone(),
            },
            Breakpoint::Function(name) => BreakpointView {
                name: name.clone(),
                address: None,
                condition: condition.clone(),
            },
        });
    all.collect()
}

/// Sets a breakpoint or takes it away. Without a running program it is only remembered.
pub fn set_breakpoint(
    session: &mut Session,
    place: &str,
    is_on: bool,
) -> Result<Vec<BreakpointView>, String> {
    let breakpoint = breakpoint_at(session, place, is_on)?;
    if is_on {
        // Setting it once more changes nothing.
        session.breakpoints.entry(breakpoint.clone()).or_default();
    }
    if session.debugging.is_some()
        && let Err(problem) = switch(session, &breakpoint, is_on)
    {
        session.breakpoints.remove(&breakpoint);
        return Err(problem);
    }
    if !is_on {
        session.breakpoints.remove(&breakpoint);
    }
    Ok(breakpoints(session))
}

/// Lets a breakpoint stop only if something is true. An empty text: it always stops.
pub fn set_condition(
    session: &mut Session,
    place: &str,
    condition: &str,
) -> Result<Vec<BreakpointView>, String> {
    let breakpoint = breakpoint_at(session, place, false)?;
    let condition = condition.trim();
    if !condition.is_empty() {
        let is_64_bit = session.program.header.kind == Kind::Bits64;
        Condition::parse(condition, is_64_bit, |place| place)
            .ok_or("This is no condition, for example rcx == 5 or u32[rsp+8] > 100.")?;
    }
    if let Some(old) = session.breakpoints.get_mut(&breakpoint) {
        *old = condition.to_string();
        if session.debugging.is_some() {
            switch(session, &breakpoint, true)?;
        }
    }
    Ok(breakpoints(session))
}

/// Stops when the program uses this place in memory. Without a size, as much as fits there.
pub fn watch(
    session: &Session,
    place: &str,
    size: Option<u8>,
    is_read_too: bool,
    is_on: bool,
) -> Result<DebugView, String> {
    let (address, bytes) = find_memory(session, place)?;
    let debugger = &debugging(session)?.debugger;
    let fits = |size: &u8| address.is_multiple_of(u64::from(*size));
    let size = size.filter(|size| matches!(size, 1 | 2 | 4 | 8) && fits(size));
    let size = size.or([4, 2].into_iter().find(fits)).unwrap_or(1);
    if is_on && bytes.is_empty() {
        return Err("Nothing is there.".to_string());
    }
    let watch = Watch {
        address,
        size,
        is_read_too,
    };
    debugger.watch(watch, is_on);
    debugger.settle();
    if is_on && !debugger.look().watched.contains(&watch) {
        return Err("The processor can watch only four places at a time.".to_string());
    }
    view(session).ok_or_else(not_started)
}

/// What the user means: an address of the file or the name of a function of the system.
fn breakpoint_at(session: &Session, place: &str, is_new: bool) -> Result<Breakpoint, String> {
    let place = place.trim();
    let image_base = session.program.header.image_base;
    let size = end_of(session);
    let address = place
        .strip_prefix("0x")
        .and_then(|digits| u64::from_str_radix(digits, 16).ok())
        .and_then(|address| {
            let address = address.checked_sub(image_base).unwrap_or(address);
            u32::try_from(address)
                .ok()
                .filter(|&address| address < size)
        });
    match address {
        // Written into data, it would only change the data.
        Some(address) if is_new && !is_code(session, address) => {
            Err("There is no code at this address.".to_string())
        }
        Some(address) => Ok(Breakpoint::File(address)),
        None if is_function_name(place) => Ok(Breakpoint::Function(place.to_string())),
        None => {
            Err(
                "Write an address of the program or the name of a function of the system, for example CreateFileW."
                    .to_string(),
            )
        }
    }
}

/// Where the last section ends in memory.
fn end_of(session: &Session) -> u32 {
    let sections = session.program.sections.iter();
    let ends = sections.map(|section| section.address.saturating_add(section.memory_size));
    ends.max().unwrap_or(0)
}

fn is_code(session: &Session, address: u32) -> bool {
    let mut sections = session.program.sections.iter();
    sections.any(|section| {
        let distance = address.checked_sub(section.address);
        section.can_run() && distance.is_some_and(|distance| distance < section.memory_size)
    })
}

fn is_function_name(text: &str) -> bool {
    let is_letter = |letter: char| letter.is_ascii_alphanumeric() || "_@?$.".contains(letter);
    (1..=200).contains(&text.len())
        && !text.starts_with(|letter: char| letter.is_ascii_digit())
        && text.chars().all(is_letter)
}

/// Writes a breakpoint into the running program, or takes it away.
fn switch(session: &Session, breakpoint: &Breakpoint, is_on: bool) -> Result<(), String> {
    let debugging = debugging(session)?;
    let now = debugging.debugger.look();
    let places = match breakpoint {
        Breakpoint::File(address) => vec![now.base + u64::from(*address)],
        Breakpoint::Function(name) => find_function(debugging, &now, name),
    };
    let text = session.breakpoints.get(breakpoint);
    let image_base = session.program.header.image_base;
    let end = u64::from(end_of(session));
    // An address of the file in a condition means the same place as on the page.
    let condition = text.and_then(|text| {
        Condition::parse(text, now.is_64_bit, |place| {
            let in_file = place.checked_sub(image_base).filter(|&place| place < end);
            in_file.map_or(place, |place| now.base + place)
        })
    });
    if places.is_empty() && is_on {
        return Err("No library that is loaded now has this function.".to_string());
    }
    for &place in &places {
        debugging.debugger.set_breakpoint(place, is_on);
        if is_on {
            let condition = condition.clone();
            debugging.debugger.set_condition(place, condition);
        }
    }
    debugging.debugger.settle();
    let now = debugging.debugger.look();
    let is_missing = places.iter().any(|place| !now.breakpoints.contains(place));
    match is_on && is_missing && !matches!(now.state, State::Ended { .. } | State::Left) {
        true => Err("No breakpoint can be set here.".to_string()),
        false => Ok(()),
    }
}

/// Where the functions with this name are. Windows has many of them in several libraries, but most
/// only jump to the real one. Those are left out, or the program would stop twice.
fn find_function(debugging: &Debugging, now: &Snapshot, name: &str) -> Vec<u64> {
    let libraries = now.modules.iter().filter(|module| module.base != now.base);
    let all = libraries.filter_map(|module| {
        let place = with_names(debugging, module, |names| {
            let found = names.iter().find(|(_, known)| known == name);
            found.map(|&(place, _)| place)
        });
        Some(module.base + u64::from(place?))
    });
    let all: Vec<u64> = all.collect();
    let only_jumps = |&&place: &&u64| {
        let bytes = debugging.debugger.read(place, LONGEST_INSTRUCTION);
        let first = write_lines(&bytes, place, now.is_64_bit, 1);
        first
            .first()
            .is_some_and(|line| line.text.starts_with("jmp"))
    };
    let real: Vec<u64> = all
        .iter()
        .filter(|place| !only_jumps(place))
        .copied()
        .collect();
    if real.is_empty() { all } else { real }
}

/// Libraries that came after the last look can have functions where the program should stop.
fn look_at_new_libraries(session: &mut Session) {
    let Some(debugging) = &mut session.debugging else {
        return;
    };
    let now = debugging.debugger.look();
    let count = now.modules.len();
    if count == std::mem::replace(&mut debugging.libraries, count) {
        return;
    }
    let all = session.breakpoints.keys();
    let functions = all.filter(|place| matches!(place, Breakpoint::Function(_)));
    for place in functions.cloned().collect::<Vec<_>>() {
        // Not finding one is no mistake: it can come later.
        let _ = switch(session, &place, true);
    }
}

/// Reads the names of a library once, and uses them.
fn with_names<T>(debugging: &Debugging, module: &Module, use_it: impl FnOnce(&Names) -> T) -> T {
    let mut all = debugging
        .names
        .lock()
        .unwrap_or_else(|broken| broken.into_inner());
    let names = all.entry(module.base).or_insert_with(|| {
        let bytes = std::fs::read(&module.path).unwrap_or_default();
        let contents = odin_eye::read_contents(&bytes);
        let exports = contents.map(|contents| contents.exports);
        let exports = exports.unwrap_or_default().into_iter();
        let mut names: Names = exports
            .filter(|export| export.forward.is_none())
            .filter_map(|export| Some((export.address, export.name?)))
            .collect();
        // One place can have several names. The last one is shown: one with known arguments.
        names.sort_by_cached_key(|(place, name)| {
            (*place, names_of(Format::Windows, name).is_some())
        });
        names
    });
    use_it(names)
}

/// The bytes at an address of the program, in rows of 16. The address can be a register.
pub fn look(session: &Session, place: &str) -> Result<Vec<MemoryRow>, String> {
    let (address, bytes) = find_memory(session, place)?;
    Ok(rows(address, &bytes))
}

pub fn write(session: &Session, place: &str, bytes: &str) -> Result<DebugView, String> {
    let (address, _) = find_memory(session, place)?;
    let digits: String = bytes.split_whitespace().collect();
    let pairs = digits.as_bytes().chunks(2);
    let values = pairs.map(|pair| match pair {
        [_, _] => u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok(),
        _ => None,
    });
    let values: Option<Vec<u8>> = values.collect();
    let values = values.filter(|values| (1..=MOST_LOOKED_AT).contains(&values.len()));
    let values = values.ok_or("Write bytes like this: 90 90 c3")?;
    match debugging(session)?.debugger.write(address, &values) {
        true => view(session).ok_or_else(not_started),
        false => Err("This memory cannot be changed.".to_string()),
    }
}

/// Addresses as they are in the file are also understood.
fn find_memory(session: &Session, place: &str) -> Result<(u64, Vec<u8>), String> {
    let debugger = &debugging(session)?.debugger;
    let now = debugger.look();
    let names = register_names(now.is_64_bit).into_iter();
    let registers: Vec<_> = names.zip(now.registers.general).collect();
    let address = address_of(place, &registers)?;
    let bytes = debugger.read(address, MOST_LOOKED_AT);
    let in_file = address.checked_sub(session.program.header.image_base);
    let in_file = in_file.filter(|&place| place < u64::from(end_of(session)));
    match in_file {
        Some(place) if bytes.is_empty() => {
            let address = now.base + place;
            Ok((address, debugger.read(address, MOST_LOOKED_AT)))
        }
        _ => Ok((address, bytes)),
    }
}

/// What the page shows. Nothing if the program was not started.
pub fn view(session: &Session) -> Option<DebugView> {
    let debugging = session.debugging.as_ref()?;
    let now = debugging.debugger.look();
    let look = Look {
        session,
        debugging,
        now: &now,
    };
    let is_paused = matches!(now.state, State::Paused(_));
    let (next, registers) = (now.registers.next, &now.registers);
    let mut cells = Vec::new();
    let mut lines = Vec::new();
    if is_paused {
        let names = register_names(now.is_64_bit).into_iter();
        let values = registers.general.iter().zip(debugging.before.general);
        cells.extend(names.zip(values).map(|(name, (&value, before))| Cell {
            is_changed: value != before,
            ..look.cell(name, value)
        }));
        cells.extend(decimal_cells(
            &registers.decimals,
            &debugging.before.decimals,
        ));
        cells.push(Cell {
            name: "flags".to_string(),
            value: flags(registers.flags),
            note: None,
            is_changed: registers.flags != debugging.before.flags,
        });
        let bytes = debugging
            .debugger
            .read(next, SHOWN_LINES * LONGEST_INSTRUCTION);
        lines = write_lines(&bytes, next, now.is_64_bit, SHOWN_LINES);
    }
    let lines = lines.into_iter().map(|line| LineView {
        address: number_text(line.address),
        text: line.text,
    });
    let events = now.events.iter().rev().take(SHOWN_EVENTS);
    Some(DebugView {
        state: look.state(),
        arguments: debugging.arguments.clone(),
        is_joined: debugging.is_joined,
        process: now.process,
        base: number_text(now.base),
        address: is_paused.then(|| look.place_in_file(next)).flatten(),
        place: if is_paused {
            look.name(next)
        } else {
            String::new()
        },
        lines: lines.collect(),
        call: is_paused.then(|| look.call()).flatten(),
        registers: cells,
        stack: if is_paused { look.stack() } else { Vec::new() },
        frames: now
            .frames
            .iter()
            .map(|frame| FrameView {
                name: look.name(frame.next),
                address: look.place_in_file(frame.next),
            })
            .collect(),
        threads: now.threads.clone(),
        thread: now.thread,
        modules: now
            .modules
            .iter()
            .map(|module| ModuleView {
                name: file_name(&module.path),
                path: module.path.display().to_string(),
                base: number_text(module.base),
            })
            .collect(),
        watched: now
            .watched
            .iter()
            .map(|watch| WatchView {
                address: number_text(watch.address),
                name: look.name(watch.address),
                size: watch.size,
                is_read_too: watch.is_read_too,
            })
            .collect(),
        events: events.map(|event| look.event(event)).collect(),
    })
}

fn state_view(state: State) -> StateView {
    let why = match state {
        State::Running => return StateView::Running,
        State::Left => return StateView::Left,
        State::Ended { code } => {
            return StateView::Ended {
                code: number_text(code.into()),
            };
        }
        State::Paused(why) => why,
    };
    let why = match why {
        Why::Start => "start",
        Why::Joined => "joined",
        Why::Early => "early",
        Why::Breakpoint => "breakpoint",
        Why::OwnBreakpoint => "ownBreakpoint",
        Why::Step => "step",
        Why::Asked => "asked",
        // `Look::state` has done it.
        Why::Watched { .. } => "asked",
        Why::Error {
            code,
            access,
            is_last,
        } => {
            return StateView::Error {
                code: number_text(code.into()),
                access: access.map(|(access, _)| match access {
                    Access::Read => "read",
                    Access::Write => "write",
                    Access::Run => "run",
                }),
                address: access.map(|(_, address)| number_text(address)),
                is_last,
            };
        }
    };
    StateView::Paused { why }
}

/// Finds out what addresses and values mean, at one moment.
pub struct Look<'a> {
    pub session: &'a Session,
    pub debugging: &'a Debugging,
    pub now: &'a Snapshot,
}

impl Look<'_> {
    fn state(&self) -> StateView {
        let State::Paused(Why::Watched { address, old, new }) = self.now.state else {
            return state_view(self.now.state);
        };
        let mut all = self.now.watched.iter();
        let watch = all.find(|watch| watch.address == address);
        let size = watch.map_or(8, |watch| watch.size);
        StateView::Watched {
            name: self.name(address),
            old: memory::text_at(self.debugging, address, size, old),
            new: memory::text_at(self.debugging, address, size, new),
        }
    }

    fn size(&self) -> usize {
        if self.now.is_64_bit { 8 } else { 4 }
    }

    pub fn module_around(&self, address: u64) -> Option<&Module> {
        let mut modules = self.now.modules.iter();
        modules.find(|module| {
            address
                .checked_sub(module.base)
                .is_some_and(|distance| distance < u64::from(module.size))
        })
    }

    fn place_in_file(&self, address: u64) -> Option<u32> {
        let module = self.module_around(address)?;
        (module.base == self.now.base).then(|| (address - module.base) as u32)
    }

    pub fn name(&self, address: u64) -> String {
        if let Some(place) = self.place_in_file(address) {
            return name_at(self.session, place);
        }
        let Some(module) = self.module_around(address) else {
            return number_text(address);
        };
        let place = (address - module.base) as u32;
        let library = file_name(&module.path);
        with_names(self.debugging, module, |names| {
            let after = names.partition_point(|(start, _)| *start <= place);
            let near = names[..after].last();
            match near.filter(|(start, _)| place - start < FURTHEST_FROM_NAME) {
                Some((start, name)) if *start == place => name.clone(),
                Some((start, name)) => format!("{name}+{:#x}", place - start),
                None => format!("{library}+{place:#x}"),
            }
        })
    }

    fn number(&self, address: u64) -> Option<u64> {
        let bytes = self.debugging.debugger.read(address, self.size());
        let mut value = [0; 8];
        value.get_mut(..bytes.len())?.copy_from_slice(&bytes);
        (bytes.len() == self.size()).then(|| u64::from_le_bytes(value))
    }

    fn cell(&self, name: String, value: u64) -> Cell {
        Cell {
            name,
            value: number_text(value),
            note: self.note(value),
            is_changed: false,
        }
    }

    /// What a value could mean: a text, a function, or a number that is easier to read.
    fn note(&self, value: u64) -> Option<String> {
        let bytes = self.debugging.debugger.read(value, LONGEST_NOTE * 2);
        if bytes.is_empty() {
            return plain(self.size(), value);
        }
        let text = text_in(&bytes);
        let quoted = |text: String| format!("\"{text}\"");
        if let Some(place) = self.place_in_file(value) {
            let is_code = self.session.program.code.function_at(place).is_some();
            let text = text.filter(|_| !is_code);
            return text
                .map(quoted)
                .or_else(|| Some(name_at(self.session, place)));
        }
        if self.module_around(value).is_some() {
            let text = text.filter(|text| text.len() >= SHORTEST_TEXT_IN_LIBRARY);
            return text.map(quoted).or_else(|| Some(self.name(value)));
        }
        text.map(quoted)
    }

    fn stack(&self) -> Vec<Cell> {
        let (size, first) = (self.size() as u64, self.now.registers.general[4]);
        let places = (0..SHOWN_STACK).map_while(|place| {
            let distance = place * size;
            let value = self.number(first.checked_add(distance)?)?;
            Some(self.cell(format!("+{distance:x}"), value))
        });
        places.collect()
    }

    /// The function that the program calls now, or whose first instruction comes next.
    fn call(&self) -> Option<CallView> {
        let registers = &self.now.registers;
        let read = |address, size| self.debugging.debugger.read(address, size);
        let bytes = read(registers.next, LONGEST_INSTRUCTION);
        let next = called(&bytes, registers, self.now.is_64_bit);
        let (target, is_inside) = match next {
            Some(Called::Function(target)) => (target, false),
            Some(Called::Slot(slot)) => (self.number(slot)?, false),
            None if self.place_in_file(registers.next).is_none() => (registers.next, true),
            None => return None,
        };
        let name = self.name(target);
        if is_inside && (name.contains('+') || self.module_around(target).is_none()) {
            return None;
        }
        // Functions of the system have known arguments. The address to go back to stands before
        // them if the function is called already.
        let names = names_of(Format::Windows, &name);
        let names = names.filter(|_| self.place_in_file(target).is_none());
        let names = names.map_or(&[][..], |names| &names.arguments);
        let stack = registers.general[4] + if is_inside { self.size() as u64 } else { 0 };
        let on_stack = |place: usize| self.number(stack.checked_add((place * self.size()) as u64)?);
        let arguments = names.iter().take(MOST_ARGUMENTS).enumerate();
        let arguments = arguments.map_while(|(place, name)| {
            let value = match (self.now.is_64_bit, place) {
                (true, 0) => registers.general[1],
                (true, 1) => registers.general[2],
                (true, 2) => registers.general[8],
                (true, 3) => registers.general[9],
                _ => on_stack(place)?,
            };
            Some(self.cell(name.to_string(), value))
        });
        Some(CallView {
            arguments: arguments.collect(),
            name,
        })
    }

    fn event(&self, event: &Event) -> EventView {
        let (kind, text) = match event {
            Event::Library { base } => {
                let mut modules = self.now.modules.iter();
                let module = modules.find(|module| module.base == *base);
                let name = module.map(|module| file_name(&module.path));
                ("library", name.unwrap_or_else(|| number_text(*base)))
            }
            Event::Thread { id } => ("thread", id.to_string()),
            Event::ThreadEnd { id } => ("threadEnd", id.to_string()),
            Event::Text(text) => ("text", text.clone()),
            Event::Passed { code, address } => {
                let place = self.name(*address);
                (
                    "passed",
                    format!("{} · {place}", number_text((*code).into())),
                )
            }
        };
        EventView { kind, text }
    }
}
