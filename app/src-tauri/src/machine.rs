//! The emulator for the page: moves the machine of the open file, and shows what it knows.

use std::cell::Cell as Counter;
use std::time::{Duration, Instant};

use odin_eye::analysis::{Program, names_of};
use odin_eye::emulator::{Access, Argument, Fault, Machine, Owner, Reason, Registers, Stop};
use odin_eye::pe::Kind;
use serde::{Deserialize, Serialize};

use crate::session::Session;
use crate::views::{hex, name_at};

/// The window must not wait longer. The user can press the button again.
const LONGEST_RUN: Duration = Duration::from_millis(1500);
const STEPS_BETWEEN_LOOKS: u32 = 1024;
const MOST_ARGUMENTS: usize = 16;
const LONGEST_ARGUMENT: usize = 4096;
const SHOWN_STACK: u64 = 24;
const MOST_LOOKED_AT: usize = 256;
const LONGEST_NOTE: usize = 48;
const SHORTEST_TEXT: usize = 3;

/// The machine, and what the page needs to remember about it.
pub struct Running {
    machine: Machine,
    start: u32,
    arguments: Vec<String>,
    /// The values before the last command, to show what has changed.
    before: Registers,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Move {
    Step,
    Over,
    Out,
    Run,
    /// Until a chosen line.
    To,
    Back,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineView {
    /// The function that was started, and with what.
    start: u32,
    name: String,
    arguments: Vec<String>,
    /// The instruction that comes next, or the one where the machine stopped.
    address: Option<u32>,
    /// The instruction, also if it is not in the file.
    line: Option<String>,
    steps: u64,
    can_go_back: bool,
    stop: Option<StopView>,
    registers: Vec<Cell>,
    stack: Vec<Cell>,
}

/// A name or place, its value, and what the value could mean.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Cell {
    name: String,
    value: String,
    note: Option<String>,
    is_changed: bool,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum StopView {
    End {
        result: Cell,
    },
    Exit {
        code: String,
    },
    Question {
        name: String,
        arguments: Vec<Cell>,
        is_known: bool,
    },
    Crash {
        reason: &'static str,
        access: Option<&'static str>,
        address: Option<String>,
        inside: Option<String>,
    },
}

#[derive(Serialize)]
pub struct MemoryRow {
    address: String,
    bytes: String,
    text: String,
}

pub fn start(
    session: &mut Session,
    address: u32,
    arguments: Vec<String>,
) -> Result<MachineView, String> {
    let given = arguments.len() <= MOST_ARGUMENTS
        && arguments.iter().all(|text| text.len() <= LONGEST_ARGUMENT);
    let wrong = || "This is neither a number nor a text in quotation marks.".to_string();
    if !given {
        return Err(wrong());
    }
    let read = arguments.iter().map(|text| match text.trim() {
        "" => Ok(Argument::Number(0)),
        text => text.parse().map_err(|()| wrong()),
    });
    let values = read.collect::<Result<Vec<_>, _>>()?;
    let program = &session.program;
    if program.has_arm_code() {
        return Err("The emulator only knows the processors of Intel and AMD.".to_string());
    }
    let function = program.code.function_at(address);
    let start = function.map_or(address, |function| function.start);
    let machine = Machine::new(program, start, &values);
    let machine = machine.ok_or("The program leaves no room in memory for the emulator.")?;
    session.running = Some(Running {
        before: machine.registers.clone(),
        machine,
        start,
        arguments,
    });
    view(session).ok_or_else(|| "The emulator is not started.".to_string())
}

/// Moves the machine, but not longer than the window can wait.
pub fn go(session: &mut Session, how: Move, to: Option<u32>) -> Result<MachineView, String> {
    let program = &session.program;
    let running = session
        .running
        .as_mut()
        .ok_or("The emulator is not started.")?;
    let machine = &mut running.machine;
    running.before = machine.registers.clone();

    let end = Instant::now() + LONGEST_RUN;
    let counter = Counter::new(0_u32);
    let is_late = |_: &Machine| {
        counter.set(counter.get() + 1);
        counter.get().is_multiple_of(STEPS_BETWEEN_LOOKS) && Instant::now() > end
    };
    match how {
        Move::Step => machine.step(program),
        Move::Over => machine.step_over(program, u64::MAX, is_late),
        Move::Out => machine.step_out(program, u64::MAX, is_late),
        Move::Run => machine.run(program, u64::MAX, is_late),
        Move::To => machine.run(program, u64::MAX, |machine| {
            to.is_some() && machine.place_in_file(machine.registers.next) == to || is_late(machine)
        }),
        Move::Back => {
            machine.back();
        }
    }
    view(session).ok_or_else(|| "The emulator is not started.".to_string())
}

pub fn answer(session: &mut Session, answer: &str) -> Result<MachineView, String> {
    let Ok(Argument::Number(result)) = answer.parse() else {
        return Err("The answer must be a number, for example 0 or 0x1f.".to_string());
    };
    let running = session
        .running
        .as_mut()
        .ok_or("The emulator is not started.")?;
    running.before = running.machine.registers.clone();
    running.machine.answer(&session.program, result);
    view(session).ok_or_else(|| "The emulator is not started.".to_string())
}

/// The bytes at an address of the machine, in rows of 16. The address can be a register.
pub fn look(session: &Session, place: &str) -> Result<Vec<MemoryRow>, String> {
    let running = session
        .running
        .as_ref()
        .ok_or("The emulator is not started.")?;
    let (machine, program) = (&running.machine, &session.program);
    let place = place.trim().to_ascii_lowercase();
    let register = registers(machine, program)
        .into_iter()
        .find(|(name, _)| *name == place);
    let digits = place.strip_prefix("0x").unwrap_or(&place);
    let address = register
        .map(|(_, value)| value)
        .or_else(|| u64::from_str_radix(digits, 16).ok());
    let address = address.ok_or("This is no address, for example 0x140001000 or rsp.")?;
    let bytes = machine.look(program, address, MOST_LOOKED_AT);
    let rows = bytes.chunks(16).enumerate();
    Ok(rows
        .map(|(number, bytes)| MemoryRow {
            address: number_text(address + number as u64 * 16),
            bytes: hex(bytes),
            text: bytes
                .iter()
                .map(|&byte| letter(byte).unwrap_or('.'))
                .collect(),
        })
        .collect())
}

/// Nothing if the machine was not started.
pub fn view(session: &mut Session) -> Option<MachineView> {
    let running = session.running.as_mut()?;
    let line = running.machine.next_line(&session.program);
    let running = session.running.as_ref()?;
    let (machine, program) = (&running.machine, &session.program);
    // A Windows function has no line, and an ended program neither: then the last one is shown.
    let here = match machine.stop {
        None | Some(Stop::Crash { .. }) => machine.registers.next,
        Some(_) => machine.last,
    };
    let old = |place: usize| running.before.general.get(place).copied();
    let cells = registers(machine, program).into_iter().enumerate();
    let mut values: Vec<Cell> = cells
        .map(|(place, (name, value))| Cell {
            is_changed: old(place).is_some_and(|old| cut(program, old) != value),
            ..cell(session, machine, name, value)
        })
        .collect();
    for (place, &value) in machine.registers.decimals.iter().enumerate() {
        let is_changed = running.before.decimals[place] != value;
        if value != 0 || is_changed {
            values.push(Cell {
                name: format!("xmm{place}"),
                value: format!("{value:#x}"),
                note: Some(decimals(value)),
                is_changed,
            });
        }
    }
    values.push(Cell {
        name: "flags".to_string(),
        value: flags(machine.registers.flags),
        note: None,
        is_changed: running.before.flags != machine.registers.flags,
    });

    Some(MachineView {
        start: running.start,
        name: name_at(session, running.start),
        arguments: running.arguments.clone(),
        address: machine.place_in_file(here),
        line,
        steps: machine.steps,
        can_go_back: machine.can_go_back(),
        stop: machine
            .stop
            .as_ref()
            .map(|stop| stop_view(session, machine, stop)),
        registers: values,
        stack: stack(session, machine),
    })
}

fn stack(session: &Session, machine: &Machine) -> Vec<Cell> {
    let size = session.program.header.kind.address_size();
    let first = machine.registers.stack();
    let places = (0..SHOWN_STACK).map_while(|place| {
        let distance = place * size as u64;
        let bytes = machine.look(&session.program, first.checked_add(distance)?, size);
        let mut value = [0; 8];
        (bytes.len() == size).then(|| value[..size].copy_from_slice(&bytes))?;
        Some(cell(
            session,
            machine,
            format!("+{distance:x}"),
            u64::from_le_bytes(value),
        ))
    });
    places.collect()
}

fn stop_view(session: &Session, machine: &Machine, stop: &Stop) -> StopView {
    match stop {
        Stop::End { result } => StopView::End {
            result: cell(session, machine, String::new(), *result),
        },
        Stop::Exit { code } => StopView::Exit {
            code: number_text(*code),
        },
        Stop::Question {
            name,
            arguments,
            is_known,
        } => {
            let names = names_of(session.program.header.format, name)
                .map_or(&[][..], |names| &names.arguments);
            let arguments = arguments.iter().enumerate().map(|(place, &value)| {
                let name = names
                    .get(place)
                    .map_or_else(|| (place + 1).to_string(), |name| name.to_string());
                cell(session, machine, name, value)
            });
            StopView::Question {
                name: name.clone(),
                arguments: arguments.collect(),
                is_known: *is_known,
            }
        }
        Stop::Crash { fault, inside } => {
            let (reason, access, address) = match *fault {
                Fault::Memory {
                    address,
                    access,
                    reason,
                } => (
                    match reason {
                        Reason::Null => "null",
                        Reason::GivenBack => "givenBack",
                        Reason::Behind => "behind",
                        Reason::StackFull => "stackFull",
                        Reason::OnlyReading => "onlyReading",
                        Reason::NoCode => "noCode",
                        Reason::Nothing => "nothing",
                    },
                    Some(match access {
                        Access::Read => "read",
                        Access::Write => "write",
                        Access::Run => "run",
                    }),
                    Some(address),
                ),
                Fault::Alignment { address } => ("alignment", None, Some(address)),
                Fault::Division => ("division", None, None),
                Fault::Interrupt { .. } => ("interrupt", None, None),
                Fault::Exception => ("exception", None, None),
                Fault::TooMuchMemory => ("tooMuchMemory", None, None),
                Fault::Unknown => ("unknown", None, None),
            };
            StopView::Crash {
                reason,
                access,
                address: address.map(number_text),
                inside: inside.clone(),
            }
        }
    }
}

const NAMES: [&str; 8] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];

fn registers(machine: &Machine, program: &Program) -> Vec<(String, u64)> {
    let (count, letter) = match program.header.kind {
        Kind::Bits32 => (8, 'e'),
        Kind::Bits64 => (16, 'r'),
    };
    let name = |place: usize| match NAMES.get(place) {
        Some(name) => format!("{letter}{name}"),
        None => format!("r{place}"),
    };
    let values = machine.registers.general.iter().take(count).enumerate();
    values
        .map(|(place, &value)| (name(place), cut(program, value)))
        .collect()
}

fn cut(program: &Program, value: u64) -> u64 {
    match program.header.kind {
        Kind::Bits32 => value & u64::from(u32::MAX),
        Kind::Bits64 => value,
    }
}

fn number_text(value: u64) -> String {
    match value {
        0..=9 => value.to_string(),
        _ => format!("{value:#x}"),
    }
}

fn cell(session: &Session, machine: &Machine, name: String, value: u64) -> Cell {
    Cell {
        name,
        value: number_text(value),
        note: note(session, machine, value),
        is_changed: false,
    }
}

/// What a value could mean: a text, a function, or a number that is easier to read.
fn note(session: &Session, machine: &Machine, value: u64) -> Option<String> {
    let program = &session.program;
    if let Some(name) = machine.windows_function(value) {
        return Some(name.to_string());
    }
    let size = program.header.kind.address_size() as u32;
    let Some(owner) = machine.owner_of(value) else {
        let signed = match (size, value >> 31) {
            (4, 1) | (8, 1) => i64::from(value as u32 as i32),
            _ => value as i64,
        };
        return matches!(signed, -1_000_000..=-1 | 10..=999_999_999).then(|| signed.to_string());
    };
    if let Some(text) = text_at(machine, program, value) {
        return Some(format!("\"{text}\""));
    }
    (owner == Owner::File).then(|| {
        machine
            .place_in_file(value)
            .map(|place| name_at(session, place))
    })?
}

/// A text that stands at an address now, with one or two bytes for each letter.
fn text_at(machine: &Machine, program: &Program, address: u64) -> Option<String> {
    let bytes = machine.look(program, address, LONGEST_NOTE * 2);
    let narrow: String = bytes
        .iter()
        .map_while(|&byte| letter(byte))
        .take(LONGEST_NOTE)
        .collect();
    if narrow.len() >= SHORTEST_TEXT {
        return Some(narrow);
    }
    let pairs = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    let wide: String = pairs
        .map_while(|pair| letter(u8::try_from(pair).ok()?))
        .collect();
    (wide.len() >= SHORTEST_TEXT).then_some(wide)
}

fn letter(byte: u8) -> Option<char> {
    matches!(byte, b' '..=b'~').then_some(byte as char)
}

/// The same bits can be one long number or two short ones. Only the one that looks sensible helps.
fn decimals(value: u128) -> String {
    let long = f64::from_bits(value as u64);
    let short = f32::from_bits(value as u32);
    let is_sensible = |number: f64| number == 0.0 || (1e-6..1e15).contains(&number.abs());
    match is_sensible(long) && value as u64 != 0 || value as u32 == 0 {
        true => format!("{long}"),
        false if is_sensible(short.into()) => format!("{short}"),
        false => format!("{long:e}"),
    }
}

/// The names of those that are on, as the processor's manual writes them.
fn flags(flags: u64) -> String {
    let names = [
        (0, "CF"),
        (2, "PF"),
        (4, "AF"),
        (6, "ZF"),
        (7, "SF"),
        (10, "DF"),
        (11, "OF"),
    ];
    let on = names.iter().filter(|(bit, _)| flags >> bit & 1 != 0);
    let on: Vec<&str> = on.map(|&(_, name)| name).collect();
    if on.is_empty() {
        "-".to_string()
    } else {
        on.join(" ")
    }
}
