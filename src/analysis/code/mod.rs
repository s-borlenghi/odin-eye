//! Finds the functions and everything that machine code refers to.
//!
//! 64-bit programs have a table of their functions. Everything else is found by following the
//! code: from the start address, the exports, the addresses that stand in data, and each call that
//! is seen on the way. Then the gaps are searched for code that only unusual ways lead to. Maps with
//! one bit for each byte of code remember what was read, so no instruction is followed twice: O(n).

pub(super) mod arm;
mod ends;
mod intel;
pub(super) mod listing;
mod pieces;
pub(super) mod start;
#[cfg(test)]
pub(crate) mod testing;

use iced_x86::Register;

use crate::pe::{Contents, Header, Machine};
use ends::Measurer;
pub(super) use intel::{decoder, ends_way, removed_by, targets};

pub(super) const MOST_FUNCTIONS: usize = 1_000_000;

// Limits for the address tables of `switch`: for one of them, and for the whole file.
pub(super) const LONGEST_JUMP_TABLE: usize = 1024;
pub(super) const MOST_TABLE_ENTRIES: usize = 4_000_000;

/// A section where so many places in the gaps are no code is probably packed.
pub(super) const MOST_MISSES: usize = 32;

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Function {
    pub start: u32,
    /// The first address after it.
    pub end: u32,
    /// Rarely used code that the compiler moved away from its function.
    pub is_part: bool,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub enum ReferenceKind {
    Call,
    Jump,
    /// Takes the address, for example to give it to another function.
    Address,
    /// Reads or writes what is there.
    Data,
}

/// An instruction that refers to an address.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub struct Reference {
    pub to: u32,
    pub from: u32,
    pub kind: ReferenceKind,
}

#[derive(Debug, Default)]
pub struct Code {
    /// Sorted by their start.
    pub functions: Vec<Function>,
    /// Sorted by `to`, then by `from`.
    pub(super) to_order: Vec<Reference>,
    /// The same, sorted by `from`.
    pub(super) from_order: Vec<Reference>,
    /// Sorted by their jump.
    pub(super) switches: Vec<Switch>,
    /// Each `ret` of a 32-bit program, and how many bytes of arguments it removes. Sorted.
    pub(super) returns: Vec<(u32, u16)>,
    pub(super) ranges: Vec<Range>,
}

/// A jump through a table that was understood.
#[derive(Debug)]
pub(super) struct Switch {
    pub jump: u32,
    /// The instruction that uses the number, and the register that it is in.
    pub asks: u32,
    pub number: Holder,
    /// Each number and where it leads. Empty if only the targets are known.
    pub cases: Vec<(u32, u32)>,
}

/// A register of one of the processors.
#[derive(Debug, Clone, Copy)]
pub(super) enum Holder {
    Intel(Register),
    Arm(u8),
}

/// A section with code. The maps have one bit for each byte.
#[derive(Debug)]
pub(super) struct Range {
    pub address: u32,
    pub position: usize,
    pub size: u32,
    /// The first bytes of instructions.
    starts: Vec<u64>,
    /// All bytes that are known: instructions and tables.
    known: Vec<u64>,
}

impl Range {
    pub fn end(&self) -> u32 {
        self.address + self.size
    }

    pub fn is_start(&self, address: u32) -> bool {
        has_bit(&self.starts, address - self.address)
    }

    pub fn is_known(&self, address: u32) -> bool {
        has_bit(&self.known, address - self.address)
    }

    /// Marks an instruction. `false` if it was marked before.
    pub fn mark(&mut self, address: u32, size: usize) -> bool {
        if self.is_start(address) {
            return false;
        }
        let place = (address - self.address) as usize;
        self.starts[place / 64] |= 1 << (place % 64);
        self.mark_known(address, size);
        true
    }

    pub fn mark_known(&mut self, address: u32, size: usize) {
        let first = (address - self.address) as usize;
        for place in first..(first + size).min(self.size as usize) {
            self.known[place / 64] |= 1 << (place % 64);
        }
    }
}

fn has_bit(map: &[u64], place: u32) -> bool {
    map[place as usize / 64] >> (place % 64) & 1 == 1
}

impl Code {
    /// The function that an address is in.
    pub fn function_at(&self, address: u32) -> Option<Function> {
        let after = self.functions.partition_point(|f| f.start <= address);
        let function = *self.functions[..after].last()?;
        (address < function.end).then_some(function)
    }

    /// Everything that refers to an address.
    pub fn references_to(&self, address: u32) -> &[Reference] {
        let first = self.to_order.partition_point(|r| r.to < address);
        let after = self.to_order.partition_point(|r| r.to <= address);
        &self.to_order[first..after]
    }

    /// Everything that the code between two addresses refers to.
    pub fn references_from(&self, start: u32, end: u32) -> &[Reference] {
        let first = self.from_order.partition_point(|r| r.from < start);
        let after = self.from_order.partition_point(|r| r.from < end);
        &self.from_order[first..after.max(first)]
    }

    /// Where a jump can lead. For a `switch` these are all of its cases that were found.
    pub fn jumps_from(&self, address: u32) -> impl Iterator<Item = u32> {
        let references = self.references_from(address, address.saturating_add(1));
        let jumps = references.iter();
        let jumps = jumps.filter(|reference| reference.kind == ReferenceKind::Jump);
        jumps.map(|reference| reference.to)
    }

    /// The functions that jump into another one.
    pub(super) fn jumps_into(&self, function: Function) -> impl Iterator<Item = Function> {
        let first = self.to_order.partition_point(|r| r.to < function.start);
        let ways = self.to_order[first..].iter();
        let ways = ways.take_while(move |reference| reference.to < function.end);
        let jumps = ways.filter(|reference| reference.kind == ReferenceKind::Jump);
        let from = jumps.filter_map(|jump| self.function_at(jump.from));
        from.filter(move |from| from.start != function.start)
    }

    /// How many bytes of arguments a function of a 32-bit program removes. Nothing if it never
    /// returns itself.
    pub(super) fn cleaned_by(&self, function: Function) -> Option<u16> {
        let first = self.returns.partition_point(|r| r.0 < function.start);
        let &(address, removed) = self.returns.get(first)?;
        (address < function.end).then_some(removed)
    }

    pub(super) fn switch_at(&self, jump: u32) -> Option<&Switch> {
        let place = self.switches.binary_search_by_key(&jump, |s| s.jump).ok()?;
        Some(&self.switches[place])
    }

    /// Whether an instruction was found that starts here.
    pub fn is_instruction(&self, address: u32) -> bool {
        find_range(&self.ranges, address).is_some_and(|place| self.ranges[place].is_start(address))
    }

    /// Whether an instruction starts in these bytes.
    pub fn has_instructions(&self, address: u32, size: u32) -> bool {
        (address..address.saturating_add(size)).any(|address| self.is_instruction(address))
    }
}

pub(super) fn find_range(ranges: &[Range], address: u32) -> Option<usize> {
    let place = ranges.partition_point(|range| range.address <= address);
    let range = ranges[..place].last()?;
    (address - range.address < range.size).then_some(place - 1)
}

/// Whether the machine code can be read.
pub fn is_readable(header: &Header) -> bool {
    matches!(header.machine, Machine::X86 | Machine::X64 | Machine::Arm64)
}

pub fn read_code(bytes: &[u8], contents: &Contents) -> Code {
    let header = &contents.header;
    if !is_readable(header) {
        return Code::default();
    }
    match header.machine {
        Machine::Arm64 => arm::read_arm_code(bytes, contents),
        _ => intel::read_intel_code(bytes, contents),
    }
}

/// Sorts everything that was found, and measures the functions that are in no table: `starts`.
pub(super) fn finish(mut code: Code, starts: &[u32], bytes: &[u8], header: &Header) -> Code {
    code.switches.sort_by_key(|switch| switch.jump);
    code.returns.sort_unstable();
    code.to_order.sort_unstable();
    code.to_order.dedup();
    code.from_order = code.to_order.clone();
    code.from_order
        .sort_unstable_by_key(|reference| (reference.from, reference.to));
    let measurer = Measurer {
        bytes,
        kind: header.kind,
        image_base: header.image_base,
        is_arm: header.machine == Machine::Arm64,
    };
    code.functions = measurer.find_ends(&code, starts);
    code
}

/// The sections with code.
pub(super) fn ranges_of(bytes: &[u8], contents: &Contents) -> Vec<Range> {
    let sections = contents.sections.iter();
    let mut ranges = Vec::new();
    // Real sections do not share their bytes. Many that do would mean reading them each time.
    let mut left = bytes.len();
    for section in sections.filter(|section| section.can_run()) {
        let position = section.file_position as usize;
        let size = bytes.len().saturating_sub(position);
        let size = size.min(section.file_size as usize).min(left);
        let size = size.min((u32::MAX - section.address) as usize);
        if size == 0 {
            continue;
        }
        left -= size;
        ranges.push(Range {
            address: section.address,
            position,
            size: size as u32,
            starts: vec![0; size.div_ceil(64)],
            known: vec![0; size.div_ceil(64)],
        });
    }
    ranges.sort_by_key(|range| range.address);
    // Where sections overlap in memory, the later one wins.
    for place in 1..ranges.len() {
        let next = ranges[place].address;
        let range = &mut ranges[place - 1];
        range.size = range.size.min(next - range.address);
    }
    ranges
}
