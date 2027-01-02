//! The emulator for the page: moves the machine of the open file, and shows what it knows.

use std::cell::Cell as Counter;
use std::time::{Duration, Instant};

use odin_eye::analysis::{Program, names_of};
use odin_eye::emulator::{Access, Argument, Fault, Machine, Owner, Reason, Registers, Stop};
use odin_eye::pe::Kind;
use serde::{Deserialize, Serialize};

use crate::session::Session;
use crate::values::{
    Cell, LONGEST_NOTE, MOST_LOOKED_AT, MemoryRow, SHOWN_STACK, address_of, decimal_cells, flags,
    number_text, plain, register_names, rows, text_in,
};
use crate::views::name_at;

/// The window must not wait longer. The user can press the button again.
const LONGEST_RUN: Duration = Duration::from_millis(1500);
const STEPS_BETWEEN_LOOKS: u32 = 1024;
const MOST_ARGUMENTS: usize = 16;
const LONGEST_ARGUMENT: usize = 4096;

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
    let address = address_of(place, &registers(machine, program))?;
    let bytes = machine.look(program, address, MOST_LOOKED_AT);
    Ok(rows(address, &bytes))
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
    values.extend(decimal_cells(
        &machine.registers.decimals,
        &running.before.decimals,
    ));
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

fn registers(machine: &Machine, program: &Program) -> Vec<(String, u64)> {
    let names = register_names(program.header.kind == Kind::Bits64).into_iter();
    let values = machine.registers.general.iter();
    names
        .zip(values.map(|&value| cut(program, value)))
        .collect()
}

fn cut(program: &Program, value: u64) -> u64 {
    match program.header.kind {
        Kind::Bits32 => value & u64::from(u32::MAX),
        Kind::Bits64 => value,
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
    let size = program.header.kind.address_size();
    let Some(owner) = machine.owner_of(value) else {
        return plain(size, value);
    };
    if let Some(text) = text_in(&machine.look(program, value, LONGEST_NOTE * 2)) {
        return Some(format!("\"{text}\""));
    }
    (owner == Owner::File).then(|| {
        machine
            .place_in_file(value)
            .map(|place| name_at(session, place))
    })?
}
