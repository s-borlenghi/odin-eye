//! Calculates code from a file step by step on an invented processor with invented memory.
//!
//! Nothing ever runs on the real processor, and the code cannot reach anything outside: no files,
//! no internet, no other programs. What a Windows function would answer is only known for a few
//! harmless ones. For the others the machine stops, and the user says what the answer is.
//!
//! Each step remembers what it changed, so that it can be taken back.

mod decimals;
mod integers;
mod memory;
mod registers;
mod windows;

use std::collections::{HashMap, VecDeque};

use iced_x86::{Decoder, DecoderOptions, Formatter, Instruction, IntelFormatter};

use crate::analysis::Program;
use crate::pe::{Format, Function, Kind};
pub use memory::{Access, Fault, NOT_FILLED, Owner, Reason};
use memory::{Change, Memory, Region};
pub use registers::Registers;

/// The steps that can be taken back, and how many changes of memory they may hold together.
const MOST_PAST: usize = 50_000;
const MOST_CHANGES: usize = 1_000_000;

const STACK_SIZE: u64 = 0x10_0000;
/// Everything that is not the file is in one place of this size.
const ARENA_SIZE: u64 = 0x2000_0000;
// Distances in this place.
const SYSTEM: u64 = 0x10_0000;
const STACK: u64 = 0x100_0000;
const FUNCTIONS: u64 = 0x200_0000;
const BLOCKS: u64 = 0x800_0000;
/// Each Windows function gets an address of its own.
const FUNCTION_STEP: u64 = 16;
/// The variables that each thread has for itself.
const MOST_THREAD_DATA: u64 = 0x80_0000;
/// On Linux, functions put this number on the stack and check at their end whether it is still
/// there. In a real program it is a different one each time.
const STACK_GUARD: u64 = 0x1122_3344_5566_7700;
const MOST_ANSWERED: usize = 64;

/// What the function gets when it is called.
#[derive(Debug, Clone, PartialEq)]
pub enum Argument {
    Number(u64),
    /// The address of this text, with one byte for each letter.
    Text(String),
    /// The address of this text, with two bytes for each letter.
    WideText(String),
}

/// Why the machine does not go on by itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// The function is at its end and gives this back.
    End { result: u64 },
    /// The program ends itself.
    Exit { code: u64 },
    /// A Windows function is called, and only the user can say what it answers.
    Question {
        name: String,
        /// The first ones, if it is not known how many there are.
        arguments: Vec<u64>,
        is_known: bool,
    },
    /// It would crash here.
    Crash {
        fault: Fault,
        /// The Windows function in which it happens.
        inside: Option<String>,
    },
}

/// What is needed to go back one step.
struct Past {
    registers: Registers,
    last: u64,
    depth: i64,
    stop: Option<Stop>,
    changes: Vec<Change>,
}

pub struct Machine {
    pub registers: Registers,
    /// The address of the last instruction that was calculated.
    pub last: u64,
    pub stop: Option<Stop>,
    /// How many steps were taken.
    pub steps: u64,
    /// How many calls deep it is. Less than 0 if the function that was started has gone back.
    depth: i64,
    memory: Memory,
    kind: Kind,
    format: Format,
    past: VecDeque<Past>,
    past_changes: usize,
    /// Where the invented parts are in memory.
    arena: u64,
    windows: HashMap<u64, String>,
    /// The stack before the first step.
    first_stack: u64,
}

impl Machine {
    /// A machine that is about to start the function at an address. `None` if the file leaves no
    /// room in memory, or has code for ARM. Takes O(n) steps for n imports.
    pub fn new(program: &Program, start: u32, arguments: &[Argument]) -> Option<Machine> {
        if program.has_arm_code() {
            return None;
        }
        let kind = program.header.kind;
        let mut memory = Memory::new(program);
        let places: &[u64] = match kind {
            Kind::Bits32 => &[0x6000_0000, 0x2000_0000, 0x4000_0000, 0xA000_0000],
            Kind::Bits64 => &[0x20_0000_0000, 0x40_0000_0000, 0x1000_0000_0000],
        };
        let mut places = places.iter();
        let arena = *places.find(|&&place| memory.is_free(place, ARENA_SIZE))?;
        let windows = connect_imports(program, &mut memory, arena).ok()?;
        let mut machine = Machine {
            registers: Registers::default(),
            last: 0,
            stop: None,
            steps: 0,
            depth: 0,
            memory,
            kind,
            format: program.header.format,
            past: VecDeque::new(),
            past_changes: 0,
            arena,
            windows,
            first_stack: 0,
        };
        machine.prepare(program, start, arguments).ok()?;
        // The beginning cannot be taken back.
        machine.memory.changes.clear();
        Some(machine)
    }

    fn prepare(
        &mut self,
        program: &Program,
        start: u32,
        arguments: &[Argument],
    ) -> Result<(), Fault> {
        let system = |size, fill| Region {
            size,
            owner: Owner::System,
            can_write: true,
            can_run: false,
            fill,
            is_given_back: false,
        };
        let stack = self.arena + STACK;
        let region = Region {
            owner: Owner::Stack,
            ..system(STACK_SIZE, NOT_FILLED)
        };
        self.memory.add_region(stack, region)?;

        let size = self.size();
        if self.format == Format::Linux {
            self.prepare_linux(program, system)?;
        } else {
            self.prepare_windows(program, system)?;
        }
        let word = size as u64;
        let top = stack + STACK_SIZE;
        let base = program.header.image_base;
        let mut values = Vec::new();
        for argument in arguments {
            let bytes = match argument {
                Argument::Number(number) => {
                    values.push(*number);
                    continue;
                }
                Argument::Text(text) => {
                    let letters = text
                        .chars()
                        .map(|letter| u8::try_from(letter).unwrap_or(b'?'));
                    letters.chain([0]).collect::<Vec<u8>>()
                }
                Argument::WideText(text) => {
                    let letters = text.encode_utf16().chain([0]);
                    letters.flat_map(u16::to_le_bytes).collect()
                }
            };
            let start = self.ask_for_memory(bytes.len() as u64, 0)?;
            self.memory.put(program, start, &bytes)?;
            values.push(start);
        }
        // As a call leaves it: the address to go back to, and behind it the other arguments.
        let places = values.len().max(4) + 1;
        let stack = (top - 0x100 - (places * size) as u64) & !15;
        let stack = stack - word;
        self.first_stack = stack;
        self.registers.set_stack(stack, size);
        self.memory
            .put(program, stack, &self.end().to_le_bytes()[..size])?;
        for (place, value) in values.into_iter().enumerate() {
            match self.place_of_argument(place) {
                Ok(register) => self.registers.general[register] = value,
                Err(distance) => {
                    let address = stack + distance;
                    self.memory
                        .put(program, address, &value.to_le_bytes()[..size])?;
                }
            }
        }
        self.registers.next = self.cut(base.wrapping_add(start.into()));
        self.last = self.registers.next;
        Ok(())
    }

    /// What each program for Windows finds about itself and its thread. The rest of it is zero.
    fn prepare_windows(
        &mut self,
        program: &Program,
        system: impl Fn(u64, u8) -> Region,
    ) -> Result<(), Fault> {
        let size = self.size();
        let thread = self.arena + SYSTEM;
        let stack = self.arena + STACK;
        let [process, slots, storage] = [1, 2, 3].map(|place| thread + place * 0x1_0000);
        for (start, size) in [
            (thread, 0x2000),
            (process, 0x1000),
            (slots, 0x1000),
            (storage, 0x1_0000),
        ] {
            self.memory.add_region(start, system(size, 0))?;
        }
        let word = size as u64;
        let top = stack + STACK_SIZE;
        let base = program.header.image_base;
        let is_64_bit = self.kind == Kind::Bits64;
        let (own_process, own_slots, image) = if is_64_bit {
            (0x60, 0x58, 0x10)
        } else {
            (0x30, 0x2C, 8)
        };
        let mut known = vec![
            (thread + word, top),
            (thread + 2 * word, stack),
            (thread + 6 * word, thread),
            (thread + own_process, process),
            (thread + own_slots, slots),
            (process + image, base),
        ];
        if !is_64_bit {
            // The end of the list of error handlers.
            known.push((thread, u64::MAX));
        }
        known.extend((0..0x1000 / word).map(|place| (slots + place * word, storage)));
        for (address, value) in known {
            self.memory
                .put(program, address, &value.to_le_bytes()[..size])?;
        }
        self.registers.thread = thread;
        Ok(())
    }

    /// The thread's own data on Linux: first the variables of the program, and then a few numbers
    /// of the C library, among them the one that protects the stack.
    fn prepare_linux(
        &mut self,
        program: &Program,
        system: impl Fn(u64, u8) -> Region,
    ) -> Result<(), Fault> {
        let data = program.thread_data.unwrap_or_default();
        let start = self.arena + SYSTEM;
        let room = u64::from(data.memory_size).next_multiple_of(data.align.max(16).into());
        if room > MOST_THREAD_DATA {
            return Err(Fault::TooMuchMemory);
        }
        let thread = start + room;
        self.memory.add_region(start, system(room + 0x1000, 0))?;
        let first = program.layout.position_of(data.address);
        let bytes =
            first.and_then(|first| program.bytes.get(first..)?.get(..data.file_size as usize));
        self.memory.put(program, start, bytes.unwrap_or(&[]))?;
        let size = self.size();
        let word = size as u64;
        let guard = 5 * word;
        for (place, value) in [(0, thread), (2 * word, thread), (guard, STACK_GUARD)] {
            self.memory
                .put(program, thread + place, &value.to_le_bytes()[..size])?;
        }
        self.registers.thread = thread;
        Ok(())
    }

    /// The size of an address in bytes.
    fn size(&self) -> usize {
        self.kind.address_size()
    }

    /// In 32-bit programs addresses start again at 0 behind the last one.
    fn cut(&self, address: u64) -> u64 {
        match self.kind {
            Kind::Bits32 => address & u64::from(u32::MAX),
            Kind::Bits64 => address,
        }
    }

    /// The first function goes back to this address when it is done. Nothing is there.
    fn end(&self) -> u64 {
        self.arena + FUNCTIONS - FUNCTION_STEP
    }

    /// Where an address is, counted from the image base, if it is in the file.
    pub fn place_in_file(&self, address: u64) -> Option<u32> {
        (self.memory.owner_of(address)? == Owner::File)
            .then(|| (address - self.memory.image_base) as u32)
    }

    /// Calculates one instruction. A Windows function that is known counts to the call.
    pub fn step(&mut self, program: &Program) {
        if self.stop.is_some() {
            return;
        }
        let before = self.registers.clone();
        let (last, depth, here) = (self.last, self.depth, self.registers.next);
        let done = self.calculate(program);
        let changes = std::mem::take(&mut self.memory.changes);
        self.stop = match done {
            Ok(stop) => {
                self.last = here;
                stop
            }
            Err((fault, inside)) => {
                // Nothing of it happens, so that the reason can still be seen.
                self.memory.undo(changes);
                self.registers = before;
                self.depth = depth;
                self.stop = Some(Stop::Crash { fault, inside });
                return;
            }
        };
        self.steps += 1;
        self.remember(Past {
            registers: before,
            last,
            depth,
            stop: None,
            changes,
        });
    }

    fn remember(&mut self, past: Past) {
        self.past_changes += past.changes.len();
        self.past.push_back(past);
        while self.past.len() > MOST_PAST || self.past_changes > MOST_CHANGES && self.past.len() > 1
        {
            let oldest = self.past.pop_front();
            self.past_changes -= oldest.map_or(0, |oldest| oldest.changes.len());
        }
    }

    /// Takes the last step back. `false` if there is none that is still remembered.
    pub fn back(&mut self) -> bool {
        if matches!(self.stop, Some(Stop::Crash { .. })) {
            // The step that crashed was never taken.
            self.stop = None;
        }
        let Some(past) = self.past.pop_back() else {
            return false;
        };
        self.past_changes -= past.changes.len();
        self.memory.undo(past.changes);
        self.registers = past.registers;
        self.last = past.last;
        self.depth = past.depth;
        self.stop = past.stop;
        self.steps -= 1;
        true
    }

    pub fn can_go_back(&self) -> bool {
        !self.past.is_empty()
    }

    /// Goes on until the machine stops or `is_enough` says so, but not more than `most` steps.
    pub fn run(&mut self, program: &Program, most: u64, is_enough: impl Fn(&Machine) -> bool) {
        for _ in 0..most {
            self.step(program);
            if self.stop.is_some() || is_enough(self) {
                return;
            }
        }
    }

    /// One step, but a call counts as one step together with everything that it does.
    pub fn step_over(
        &mut self,
        program: &Program,
        most: u64,
        is_enough: impl Fn(&Machine) -> bool,
    ) {
        let depth = self.depth;
        self.step(program);
        if self.stop.is_none() && self.depth > depth {
            self.run(program, most, |machine| {
                machine.depth <= depth || is_enough(machine)
            });
        }
    }

    /// Goes on until the function that is running now has gone back.
    pub fn step_out(&mut self, program: &Program, most: u64, is_enough: impl Fn(&Machine) -> bool) {
        let depth = self.depth;
        self.run(program, most, |machine| {
            machine.depth < depth || is_enough(machine)
        });
    }

    /// The answer of the Windows function that the machine asks about.
    pub fn answer(&mut self, program: &Program, result: u64) {
        let Some(Stop::Question { name, .. }) = &self.stop else {
            return;
        };
        let name = name.clone();
        let (stop, before) = (self.stop.take(), self.registers.clone());
        let (last, depth) = (self.last, self.depth);
        let left = self.go_back_from(program, &name, Some(result));
        let arrived = left.map_err(|fault| (fault, None));
        let arrived = arrived.and_then(|()| self.arrive(program));
        let changes = std::mem::take(&mut self.memory.changes);
        self.stop = arrived.unwrap_or_else(|(fault, inside)| Some(Stop::Crash { fault, inside }));
        self.steps += 1;
        self.remember(Past {
            registers: before,
            last,
            depth,
            stop,
            changes,
        });
    }

    /// The instruction that comes next, as text.
    pub fn next_line(&mut self, program: &Program) -> Option<String> {
        let instruction = self.decode(program).ok()?;
        let mut text = String::new();
        IntelFormatter::new().format(&instruction, &mut text);
        Some(text)
    }

    fn decode(&mut self, program: &Program) -> Result<Instruction, Fault> {
        let here = self.registers.next;
        let (bytes, count) = self.memory.read_code(program, here)?;
        let bits = self.size() as u32 * 8;
        let instruction =
            Decoder::with_ip(bits, &bytes[..count], here, DecoderOptions::NONE).decode();
        match instruction.is_invalid() {
            true => Err(Fault::Unknown),
            false => Ok(instruction),
        }
    }

    fn calculate(&mut self, program: &Program) -> Result<Option<Stop>, (Fault, Option<String>)> {
        let instruction = self.decode(program).map_err(|fault| (fault, None))?;
        self.registers.next = self.cut(instruction.next_ip());
        let mut step = Step {
            machine: self,
            program,
            instruction,
        };
        step.calculate().map_err(|fault| (fault, None))?;
        self.arrive(program)
    }

    /// Looks where the next instruction is: in the program, in Windows, or nowhere because the
    /// first function is at its end.
    fn arrive(&mut self, program: &Program) -> Result<Option<Stop>, (Fault, Option<String>)> {
        // A Windows function can jump to another one, but not forever.
        for _ in 0..MOST_ANSWERED {
            let here = self.registers.next;
            if here == self.end() {
                return Ok(Some(Stop::End {
                    result: self.cut(self.registers.general[0]),
                }));
            }
            let Some(name) = self.windows.get(&here).cloned() else {
                return Ok(None);
            };
            let inside = |fault| (fault, Some(name.clone()));
            match self.ask_windows(program, &name).map_err(inside)? {
                windows::Answer::Result(result) => {
                    self.go_back_from(program, &name, result).map_err(inside)?;
                }
                windows::Answer::Stop(stop) => return Ok(Some(stop)),
            }
        }
        Ok(None)
    }

    /// Leaves a Windows function as it would leave itself.
    fn go_back_from(
        &mut self,
        program: &Program,
        name: &str,
        result: Option<u64>,
    ) -> Result<(), Fault> {
        let size = self.size();
        let stack = self.registers.stack();
        let next = self.read_number(program, stack, size)?;
        let taken = match self.kind {
            Kind::Bits32 => windows::bytes_taken(self.format, name),
            Kind::Bits64 => 0,
        };
        self.registers.set_stack(stack + size as u64 + taken, size);
        self.registers.next = next;
        self.depth -= 1;
        if let Some(result) = result {
            self.registers.general[0] = self.cut(result);
        }
        Ok(())
    }

    fn read_number(&mut self, program: &Program, address: u64, size: usize) -> Result<u64, Fault> {
        let mut bytes = [0; 8];
        self.memory.read(program, address, &mut bytes[..size])?;
        Ok(u64::from_le_bytes(bytes))
    }

    /// The register with an argument, or how far it is from the top of the stack.
    fn place_of_argument(&self, place: usize) -> Result<usize, u64> {
        let (registers, distance) = match (self.kind, self.format) {
            (Kind::Bits32, _) => (&[][..], place),
            // There is also room for those in registers.
            (Kind::Bits64, Format::Windows) => (registers::ON_WINDOWS, place),
            (Kind::Bits64, Format::Linux) => {
                let all = registers::ON_LINUX;
                (all, place.saturating_sub(all.len()))
            }
        };
        let register = registers.get(place).copied();
        register.ok_or((distance as u64 + 1) * self.size() as u64)
    }

    /// An argument of the function that was just called.
    fn argument(&mut self, program: &Program, place: usize) -> Result<u64, Fault> {
        match self.place_of_argument(place) {
            Ok(register) => Ok(self.registers.general[register]),
            Err(distance) => {
                let address = self.registers.stack().wrapping_add(distance);
                self.read_number(program, address, self.size())
            }
        }
    }

    /// Which of the two old registers leads to the thread's own data.
    fn has_thread_in_fs(&self) -> bool {
        (self.kind == Kind::Bits64) == (self.format == Format::Linux)
    }

    /// New memory with an unused page behind it, so that the first byte too far is noticed.
    fn ask_for_memory(&mut self, size: u64, fill: u8) -> Result<u64, Fault> {
        let most = ARENA_SIZE - BLOCKS;
        let mut start = self.arena + BLOCKS;
        if let Some((last, region)) = self.memory.last_block(start, start + most) {
            start = (last + region + 0x1000).next_multiple_of(0x1000);
        }
        let end = self.arena + ARENA_SIZE;
        if size > most || start + size + 0x1000 > end {
            return Err(Fault::TooMuchMemory);
        }
        let region = Region {
            size: size.max(1),
            owner: Owner::Heap,
            can_write: true,
            can_run: false,
            fill,
            is_given_back: false,
        };
        self.memory.add_region(start, region)?;
        Ok(start)
    }

    /// For looking only: the bytes at an address, up to the first place where nothing is.
    pub fn look(&self, program: &Program, address: u64, count: usize) -> Vec<u8> {
        let places = (0..count as u64).map_while(|place| address.checked_add(place));
        places
            .map_while(|address| self.memory.look(program, address))
            .collect()
    }

    /// The name of the Windows function with this address.
    pub fn windows_function(&self, address: u64) -> Option<&str> {
        self.windows.get(&address).map(String::as_str)
    }

    pub fn owner_of(&self, address: u64) -> Option<Owner> {
        self.memory.owner_of(address)
    }

    /// The stack when the first function started. The address to go back to is there.
    pub fn first_stack(&self) -> u64 {
        self.first_stack
    }
}

/// Writes an invented address into the place of each import, as Windows writes the real ones.
fn connect_imports(
    program: &Program,
    memory: &mut Memory,
    arena: u64,
) -> Result<HashMap<u64, String>, Fault> {
    let kind = program.header.kind;
    let mut windows = HashMap::new();
    // The loader for Linux also writes the addresses that stand in data.
    if program.header.format == Format::Linux {
        for &(place, to) in &program.addresses {
            let [place, to] = [place, to].map(|a| program.header.image_base.wrapping_add(a.into()));
            if memory.owner_of(place) == Some(Owner::File) {
                memory.put(program, place, &to.to_le_bytes()[..kind.address_size()])?;
                memory.changes.clear();
            }
        }
    }
    let functions = program.imports.iter().flat_map(|library| {
        let places = library.places();
        places.map(move |(function, slot)| {
            let name = match function {
                Function::Name(name) => name.clone(),
                Function::Number(number) => format!("{}#{number}", library.name),
            };
            (name, slot)
        })
    });
    let others = program
        .other_slots
        .iter()
        .map(|(slot, name)| (name.clone(), *slot));
    for (number, (name, slot)) in functions.chain(others).enumerate() {
        let address = arena + FUNCTIONS + number as u64 * FUNCTION_STEP;
        if address >= arena + BLOCKS {
            return Err(Fault::TooMuchMemory);
        }
        let place = program.header.image_base.wrapping_add(slot.into());
        // A damaged list can lead outside of the file.
        if memory.owner_of(place) == Some(Owner::File) {
            memory.put(
                program,
                place,
                &address.to_le_bytes()[..kind.address_size()],
            )?;
            memory.changes.clear();
        }
        windows.insert(address, name);
    }
    Ok(windows)
}

/// One instruction, and all that it can change.
struct Step<'a> {
    machine: &'a mut Machine,
    program: &'a Program,
    instruction: Instruction,
}

#[cfg(test)]
mod tests;
