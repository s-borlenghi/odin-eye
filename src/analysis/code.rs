//! Finds the functions and everything that machine code refers to.
//!
//! 64-bit programs have a table of their functions. Everything else is found by following the
//! code: from the start address, the exports, the addresses that stand in data, and each call that
//! is seen on the way. A map with one bit for each byte of code remembers what was read, so no
//! instruction is read twice: O(n).

use std::collections::HashSet;

use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic, OpKind, Register};

use crate::pe::bytes::{read_u32, read_u64};
use crate::pe::{
    Export, Header, Kind, Layout, Machine, Section, read_function_table, read_relocations,
};

const MOST_FUNCTIONS: usize = 1_000_000;

// Limits for the address tables of `switch`: for one of them, and for the whole file.
const LONGEST_JUMP_TABLE: usize = 1024;
const MOST_TABLE_ENTRIES: usize = 4_000_000;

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
    to_order: Vec<Reference>,
    /// The same, sorted by `from`.
    from_order: Vec<Reference>,
    ranges: Vec<Range>,
}

/// A section with code, and which of its bytes are the start of an instruction.
#[derive(Debug)]
struct Range {
    address: u32,
    position: usize,
    size: u32,
    starts: Vec<u64>,
}

impl Range {
    fn is_start(&self, address: u32) -> bool {
        let place = (address - self.address) as usize;
        self.starts[place / 64] >> (place % 64) & 1 == 1
    }

    /// Marks a start. `false` if it was marked before.
    fn mark(&mut self, address: u32) -> bool {
        let place = (address - self.address) as usize;
        let bit = 1 << (place % 64);
        let is_new = self.starts[place / 64] & bit == 0;
        self.starts[place / 64] |= bit;
        is_new
    }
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

    /// Whether an instruction was found that starts here.
    pub fn is_instruction(&self, address: u32) -> bool {
        find_range(&self.ranges, address).is_some_and(|place| self.ranges[place].is_start(address))
    }

    /// Whether an instruction starts in these bytes.
    pub fn has_instructions(&self, address: u32, size: u32) -> bool {
        (address..address.saturating_add(size)).any(|address| self.is_instruction(address))
    }
}

fn find_range(ranges: &[Range], address: u32) -> Option<usize> {
    let place = ranges.partition_point(|range| range.address <= address);
    let range = ranges[..place].last()?;
    (address - range.address < range.size).then_some(place - 1)
}

/// Whether the machine code can be read. Only the processors of Intel and AMD are known.
pub fn is_readable(header: &Header) -> bool {
    matches!(header.machine, Machine::X86 | Machine::X64)
}

pub fn read_code(
    bytes: &[u8],
    header: &Header,
    sections: &[Section],
    layout: &Layout,
    exports: &[Export],
) -> Code {
    if !is_readable(header) {
        return Code::default();
    }
    let mut reader = Reader::new(bytes, header, sections);

    let table = read_function_table(bytes, header, layout);
    reader.known = table.iter().map(|entry| entry.start).collect();
    let mut functions: Vec<Function> = table
        .iter()
        .filter(|entry| find_range(&reader.ranges, entry.start).is_some())
        .map(|entry| Function {
            start: entry.start,
            end: entry.end,
            is_part: entry.is_part,
        })
        .collect();
    let table = functions.clone();
    for function in &table {
        reader.read_all(function.start, function.end);
    }

    if header.start_address != 0 {
        reader.open.push(header.start_address);
    }
    for export in exports.iter().filter(|export| export.forward.is_none()) {
        reader.open.push(export.address);
    }
    for place in read_relocations(bytes, header, layout) {
        reader.note_address_in_data(place, layout);
    }

    while let Some(start) = reader.open.pop() {
        let in_table = table.partition_point(|f| f.start <= start);
        let in_table = table[..in_table].last().is_some_and(|f| start < f.end);
        if in_table || find_range(&reader.ranges, start).is_none() || !reader.known.insert(start) {
            continue;
        }
        if functions.len() == MOST_FUNCTIONS {
            break;
        }
        functions.push(Function {
            start,
            end: reader.follow(start),
            is_part: false,
        });
    }

    functions.sort_by_key(|function| function.start);
    end_before_the_next(&mut functions);

    let mut to_order = reader.references;
    let mut from_order = to_order.clone();
    to_order.sort_unstable();
    from_order.sort_unstable_by_key(|reference| (reference.from, reference.to));
    Code {
        functions,
        to_order,
        from_order,
        ranges: reader.ranges,
    }
}

/// Followed code can run into the next function. A function that starts in the middle of another
/// one gets the rest of it.
fn end_before_the_next(functions: &mut [Function]) {
    let mut reached = 0;
    for place in 0..functions.len() {
        let next = functions.get(place + 1).map_or(u32::MAX, |f| f.start);
        let function = &mut functions[place];
        reached = reached.max(function.end);
        function.end = reached.min(next).max(function.start + 1);
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    kind: Kind,
    image_base: u64,
    ranges: Vec<Range>,
    references: Vec<Reference>,
    /// Where functions seem to start, still to be read.
    open: Vec<u32>,
    known: HashSet<u32>,
    table_entries: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], header: &Header, sections: &[Section]) -> Self {
        let mut ranges = Vec::new();
        // Real sections do not share their bytes. Many that do would mean reading them each time.
        let mut left = bytes.len();
        for section in sections.iter().filter(|section| section.can_run()) {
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
            });
        }
        ranges.sort_by_key(|range| range.address);
        // Where sections overlap in memory, the later one wins.
        for place in 1..ranges.len() {
            let next = ranges[place].address;
            let range = &mut ranges[place - 1];
            range.size = range.size.min(next - range.address);
        }

        Reader {
            bytes,
            kind: header.kind,
            image_base: header.image_base,
            ranges,
            references: Vec::new(),
            open: Vec::new(),
            known: HashSet::new(),
            table_entries: 0,
        }
    }

    /// Reads one instruction after the other.
    fn read_all(&mut self, start: u32, end: u32) {
        let Some(place) = find_range(&self.ranges, start) else {
            return;
        };
        let mut decoder = decoder_at(
            self.bytes,
            self.kind,
            self.image_base,
            &self.ranges[place],
            start,
        );
        let mut address = start;
        while address < end && decoder.can_decode() {
            let instruction = decoder.decode();
            if !instruction.is_invalid() && self.ranges[place].mark(address) {
                self.note(address, &instruction);
            }
            address += instruction.len() as u32;
        }
    }

    /// Reads a function by following its jumps. Returns the end of the code that was reached.
    fn follow(&mut self, start: u32) -> u32 {
        let mut reached = start + 1;
        let mut branches = vec![start];
        while let Some(branch) = branches.pop() {
            let Some(place) = find_range(&self.ranges, branch) else {
                continue;
            };
            let mut decoder = decoder_at(
                self.bytes,
                self.kind,
                self.image_base,
                &self.ranges[place],
                branch,
            );
            let mut address = branch;
            while decoder.can_decode() {
                let instruction = decoder.decode();
                if instruction.is_invalid() || !self.ranges[place].mark(address) {
                    break;
                }
                self.note(address, &instruction);
                address += instruction.len() as u32;
                reached = reached.max(address);

                let target = near_target(&instruction)
                    .and_then(|target| to_address(target, self.image_base, self.kind));
                match instruction.flow_control() {
                    FlowControl::ConditionalBranch => branches.extend(target),
                    FlowControl::UnconditionalBranch => {
                        // A jump to another function is a call without a way back.
                        branches.extend(target.filter(|target| !self.known.contains(target)));
                        break;
                    }
                    FlowControl::IndirectBranch => {
                        self.read_jump_table(&instruction, &mut branches);
                        break;
                    }
                    FlowControl::Return | FlowControl::Exception => break,
                    FlowControl::Interrupt if instruction.mnemonic() == Mnemonic::Int3 => break,
                    _ => {}
                }
            }
        }
        reached
    }

    /// `switch` in 32-bit programs: the addresses of its cases stand one after the other.
    fn read_jump_table(&mut self, instruction: &Instruction, branches: &mut Vec<u32>) {
        if self.kind != Kind::Bits32
            || instruction.op0_kind() != OpKind::Memory
            || instruction.memory_index() == Register::None
            || instruction.memory_index_scale() != 4
        {
            return;
        }
        let table = instruction.memory_displacement64();
        let Some(table) = to_address(table, self.image_base, self.kind) else {
            return;
        };
        let Some(place) = find_range(&self.ranges, table) else {
            return;
        };
        let range = &self.ranges[place];
        let position = range.position + (table - range.address) as usize;
        for entry in 0..LONGEST_JUMP_TABLE {
            let target = read_u32(self.bytes, position + entry * 4)
                .and_then(|target| to_address(target.into(), self.image_base, self.kind))
                .filter(|&target| find_range(&self.ranges, target).is_some());
            let Some(target) = target else { break };
            if self.table_entries == MOST_TABLE_ENTRIES {
                break;
            }
            self.table_entries += 1;
            branches.push(target);
        }
    }

    /// Remembers what an instruction refers to.
    fn note(&mut self, from: u32, instruction: &Instruction) {
        for (to, kind) in targets(instruction, self.image_base, self.kind) {
            self.references.push(Reference { to, from, kind });
            let starts_function = match kind {
                // Otherwise the address of the function is read from there, as for imports.
                ReferenceKind::Call => near_target(instruction).is_some(),
                ReferenceKind::Address => self.looks_like_a_start(to),
                ReferenceKind::Jump | ReferenceKind::Data => false,
            };
            if starts_function
                && !self.known.contains(&to)
                && find_range(&self.ranges, to).is_some()
            {
                self.open.push(to);
            }
        }
    }

    /// A place outside of the code that holds an address, for example in a list of functions.
    fn note_address_in_data(&mut self, from: u32, layout: &Layout) {
        if find_range(&self.ranges, from).is_some() {
            return;
        }
        let value = layout
            .position_of(from)
            .and_then(|position| match self.kind {
                Kind::Bits32 => read_u32(self.bytes, position).map(u64::from),
                Kind::Bits64 => read_u64(self.bytes, position),
            });
        let Some(to) = value.and_then(|value| to_address(value, self.image_base, self.kind)) else {
            return;
        };
        self.references.push(Reference {
            to,
            from,
            kind: ReferenceKind::Address,
        });
        if self.looks_like_a_start(to) {
            self.open.push(to);
        }
    }

    /// Code whose address is only taken, for example to give it to Windows: is it a function?
    /// Functions start at a round address, or after the filling or end of the one before.
    fn looks_like_a_start(&self, address: u32) -> bool {
        let Some(place) = find_range(&self.ranges, address) else {
            return false;
        };
        let range = &self.ranges[place];
        let position = range.position + (address - range.address) as usize;
        match self.bytes.get(position.saturating_sub(3)..position) {
            // Filling, or the end of a function that also removes its arguments.
            Some([_, _, 0xCC | 0x90] | [0xC2, _, _]) => true,
            Some([_, _, 0xC3 | 0x00]) => address % 16 == 0,
            _ => false,
        }
    }
}

fn decoder_at<'a>(
    bytes: &'a [u8],
    kind: Kind,
    image_base: u64,
    range: &Range,
    address: u32,
) -> Decoder<'a> {
    let start = range.position + (address - range.address) as usize;
    let end = range.position + range.size as usize;
    decoder(&bytes[start..end], kind, image_base, address)
}

pub(super) fn decoder(bytes: &[u8], kind: Kind, image_base: u64, address: u32) -> Decoder<'_> {
    let bits = kind.address_size() as u32 * 8;
    let place = image_base.wrapping_add(address.into());
    Decoder::with_ip(bits, bytes, place, DecoderOptions::NONE)
}

/// Turns an address of the running program into one that is counted from the image base.
fn to_address(place: u64, image_base: u64, kind: Kind) -> Option<u32> {
    match kind {
        Kind::Bits32 => Some((place as u32).wrapping_sub(image_base as u32)),
        Kind::Bits64 => place.wrapping_sub(image_base).try_into().ok(),
    }
}

fn near_target(instruction: &Instruction) -> Option<u64> {
    let is_near = matches!(
        instruction.op0_kind(),
        OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
    );
    (instruction.op_count() > 0 && is_near).then(|| instruction.near_branch_target())
}

/// The addresses that an instruction refers to. They need not be in the file.
pub(super) fn targets(
    instruction: &Instruction,
    image_base: u64,
    kind: Kind,
) -> impl Iterator<Item = (u32, ReferenceKind)> {
    let is_call = matches!(
        instruction.flow_control(),
        FlowControl::Call | FlowControl::IndirectCall
    );
    let is_jump = matches!(
        instruction.flow_control(),
        FlowControl::ConditionalBranch
            | FlowControl::UnconditionalBranch
            | FlowControl::IndirectBranch
    );
    let flow = if is_call {
        ReferenceKind::Call
    } else if is_jump {
        ReferenceKind::Jump
    } else if instruction.mnemonic() == Mnemonic::Lea {
        ReferenceKind::Address
    } else {
        ReferenceKind::Data
    };

    let mut found = [None; 2];
    if let Some(target) = near_target(instruction) {
        found[0] = Some((target, flow));
    } else {
        for operand in 0..instruction.op_count() {
            match instruction.op_kind(operand) {
                OpKind::Memory => {
                    let is_fixed = instruction.is_ip_rel_memory_operand()
                        || (kind == Kind::Bits32 && instruction.memory_base() == Register::None);
                    // With an index it is a table, not the function that is called.
                    let is_table = instruction.memory_index() != Register::None;
                    let kind = if is_table { ReferenceKind::Data } else { flow };
                    if is_fixed && instruction.segment_prefix() == Register::None {
                        found[0] = Some((instruction.memory_displacement64(), kind));
                    }
                }
                OpKind::Immediate32 if kind == Kind::Bits32 => {
                    found[1] = Some((instruction.immediate32().into(), ReferenceKind::Address));
                }
                OpKind::Immediate64 => {
                    found[1] = Some((instruction.immediate64(), ReferenceKind::Address));
                }
                _ => {}
            }
        }
    }
    found
        .into_iter()
        .flatten()
        .filter_map(move |(place, reference)| {
            let address = to_address(place, image_base, kind)?;
            Some((address, reference))
        })
}

#[cfg(test)]
pub(super) mod testing {
    use crate::pe::Kind;
    use crate::pe::bytes::testing::{put, small_file};

    /// The small file with machine code at 0x1100, where it also starts.
    pub fn code_file(kind: Kind, code: &[u8]) -> Vec<u8> {
        let mut bytes = small_file(kind);
        let optional = 0x40 + 24;
        let section = optional + if kind == Kind::Bits64 { 240 } else { 224 };
        put(&mut bytes, optional + 16, &0x1100_u32.to_le_bytes());
        put(&mut bytes, section + 36, &0x6000_0020_u32.to_le_bytes());
        put(&mut bytes, 0x300, code);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::testing::code_file;
    use super::*;
    use crate::analysis::Program;

    fn starts(program: &Program) -> Vec<(u32, u32)> {
        let functions = program.code.functions.iter();
        functions.map(|f| (f.start, f.end)).collect()
    }

    #[test]
    fn follows_calls_and_jumps() {
        let code = [
            0xE8, 0x0B, 0, 0, 0, // 1100: call 1110
            0x74, 0x02, // 1105: je 1109
            0xEB, 0x01, // 1107: jmp 110A
            0xC3, // 1109: ret
            0xC3, // 110A: ret
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, //
            0xC3, // 1110: ret
        ];
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();

        assert_eq!(starts(&program), [(0x1100, 0x110B), (0x1110, 0x1111)]);
        assert_eq!(
            program.code.references_to(0x1110),
            [Reference {
                to: 0x1110,
                from: 0x1100,
                kind: ReferenceKind::Call
            }]
        );
        assert_eq!(program.code.references_from(0x1100, 0x110B).len(), 3);
        assert_eq!(program.code.function_at(0x1105).unwrap().start, 0x1100);
        assert_eq!(program.code.function_at(0x110C), None);
        assert!(program.code.is_instruction(0x1109));
        assert!(!program.code.is_instruction(0x1101));
    }

    #[test]
    fn finds_calls_of_imports() {
        // call [rip+...] of the first import, whose address stands at 0x1080.
        let code = [0xFF, 0x15, 0x7A, 0xFF, 0xFF, 0xFF, 0xC3];
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        let references = program.code.references_to(0x1080);

        assert_eq!(references.len(), 1);
        assert_eq!(references[0].kind, ReferenceKind::Call);
    }

    #[test]
    fn follows_the_cases_of_a_switch() {
        let mut code = vec![0xFF, 0x24, 0x85, 0x10, 0x11, 0x40, 0]; // jmp [eax*4+401110]
        code.resize(0x10, 0xCC);
        code.extend(0x40_1120_u32.to_le_bytes());
        code.extend(0x40_1121_u32.to_le_bytes());
        code.resize(0x20, 0);
        code.extend([0xC3, 0xC3]);
        let program = Program::read(code_file(Kind::Bits32, &code)).unwrap();

        assert!(program.code.is_instruction(0x1120));
        assert!(program.code.is_instruction(0x1121));
        assert_eq!(starts(&program), [(0x1100, 0x1122)]);
    }

    #[test]
    fn any_code_can_be_read() {
        // Simple invented numbers, the same in each run.
        let mut number = 1_u32;
        for _ in 0..500 {
            let code: Vec<u8> = (0..0x100)
                .map(|_| {
                    number = number.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    (number >> 16) as u8
                })
                .collect();
            for kind in [Kind::Bits32, Kind::Bits64] {
                let program = Program::read(code_file(kind, &code)).unwrap();
                for function in &program.code.functions {
                    assert!(function.start < function.end);
                    let _ = crate::analysis::list_function(&program, *function);
                }
            }
        }
    }
}
