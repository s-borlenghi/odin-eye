//! Reads the code of Intel and AMD processors: follows it, and searches the gaps.

use std::collections::{HashMap, HashSet};

use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::*;
use crate::pe::bytes::{read_u16, read_u32, read_u64};
use crate::pe::{Contents, Kind, Layout};

/// How far back from a jump the instructions are kept that prepare it.
const KEPT: usize = 16;
/// So many good instructions in a row are code, also without an end.
const ENOUGH_INSTRUCTIONS: usize = 200;

pub fn read_intel_code(bytes: &[u8], contents: &Contents) -> Code {
    let header = &contents.header;
    let mut reader = Reader::new(bytes, contents);

    let table = &contents.functions;
    reader.known = table.iter().map(|entry| entry.start).collect();
    reader.table = table
        .iter()
        .filter(|entry| find_range(&reader.ranges, entry.start).is_some())
        .map(|entry| Function {
            start: entry.start,
            end: entry.end,
            is_part: entry.is_part,
        })
        .collect();
    for place in 0..reader.table.len() {
        let function = reader.table[place];
        reader.read_all(function.start, function.end);
    }

    if header.start_address != 0 {
        reader.open.push(header.start_address);
    }
    let exports = contents.exports.iter();
    for export in exports.filter(|export| export.forward.is_none()) {
        reader.open.push(export.address);
    }
    for &address in &contents.starts {
        if !reader.is_inside_table(address) && find_range(&reader.ranges, address).is_some() {
            reader.open.push(address);
        }
    }
    for &(from, to) in &contents.addresses {
        reader.note_address_in_data(from, to);
    }
    reader.follow_open();
    reader.search_gaps();
    let jumps = contents.extra.jumps.iter();
    reader.references.extend(jumps.map(|&(from, to)| Reference {
        to,
        from,
        kind: ReferenceKind::Jump,
    }));

    let code = Code {
        functions: reader.table,
        to_order: reader.references,
        from_order: Vec::new(),
        switches: reader.switches,
        returns: reader.returns,
        ranges: reader.ranges,
    };
    finish(code, &reader.starts, bytes, header)
}

/// How many bytes of arguments a `ret` removes.
pub(in crate::analysis) fn removed_by(instruction: &Instruction) -> u16 {
    match instruction.op_count() {
        1 => instruction.immediate16(),
        _ => 0,
    }
}

/// Whether the program never goes on with the next instruction.
pub(in crate::analysis) fn ends_way(instruction: &Instruction) -> bool {
    match instruction.flow_control() {
        FlowControl::UnconditionalBranch
        | FlowControl::IndirectBranch
        | FlowControl::Return
        | FlowControl::Exception => true,
        // `int3` stands behind calls that never come back, and `int 0x29` ends the program.
        FlowControl::Interrupt => {
            instruction.mnemonic() == Mnemonic::Int3
                || instruction.mnemonic() == Mnemonic::Int && instruction.immediate8() == 0x29
        }
        _ => false,
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    layout: &'a Layout,
    /// What stands in places that the program cannot change.
    pointers: &'a HashMap<u32, u32>,
    kind: Kind,
    image_base: u64,
    ranges: Vec<Range>,
    references: Vec<Reference>,
    /// The functions of the table, sorted.
    table: Vec<Function>,
    /// The other functions.
    starts: Vec<u32>,
    /// Where functions seem to start, still to be read.
    open: Vec<u32>,
    known: HashSet<u32>,
    /// Code whose address is taken, but that does not look like a function.
    pointed: HashSet<u32>,
    switches: Vec<Switch>,
    returns: Vec<(u32, u16)>,
    table_entries: usize,
}

/// The cases of a `switch`.
struct Cases {
    targets: Vec<u32>,
    switch: Switch,
    /// The tables that stand between the code: where, and how many bytes.
    tables: Vec<(u32, usize)>,
}

/// The last instructions before the current one.
struct Recent {
    instructions: [Instruction; KEPT],
    count: usize,
    /// The last fixed address that the function has put into each register, also long before.
    /// Something else may be there now, so this is only an idea.
    addresses: [Option<u64>; 16],
}

impl Recent {
    fn new() -> Recent {
        Recent {
            instructions: [Instruction::default(); KEPT],
            count: 0,
            addresses: [None; 16],
        }
    }

    fn add(&mut self, instruction: Instruction) {
        if instruction.mnemonic() == Mnemonic::Lea && instruction.is_ip_rel_memory_operand() {
            let place = instruction.op0_register().number();
            if let Some(address) = self.addresses.get_mut(place) {
                *address = Some(instruction.memory_displacement64());
            }
        }
        self.instructions[self.count % KEPT] = instruction;
        self.count += 1;
    }

    /// The instructions that write a register, the nearest one first.
    fn writers(&self, register: Register) -> impl Iterator<Item = &Instruction> {
        self.back().filter(move |i| writes(i, register))
    }

    /// The nearest one first.
    fn back(&self) -> impl Iterator<Item = &Instruction> + Clone {
        let places = self.count.saturating_sub(KEPT)..self.count;
        places.rev().map(|place| &self.instructions[place % KEPT])
    }
}

fn writes(instruction: &Instruction, register: Register) -> bool {
    instruction.op0_kind() == OpKind::Register
        && instruction.op0_register().full_register() == register
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], contents: &'a Contents) -> Self {
        Reader {
            bytes,
            layout: &contents.layout,
            pointers: &contents.extra.pointers,
            kind: contents.header.kind,
            image_base: contents.header.image_base,
            ranges: ranges_of(bytes, contents),
            references: Vec::new(),
            table: Vec::new(),
            starts: Vec::new(),
            open: Vec::new(),
            known: HashSet::new(),
            pointed: HashSet::new(),
            switches: Vec::new(),
            returns: Vec::new(),
            table_entries: 0,
        }
    }

    /// Reads one instruction after the other, without the tables between them.
    fn read_all(&mut self, start: u32, end: u32) {
        let Some(place) = find_range(&self.ranges, start) else {
            return;
        };
        let mut decoder = self.decoder_at(place, start);
        let mut recent = Recent::new();
        let mut tables: Vec<(u32, usize)> = Vec::new();
        let mut address = start;
        while address < end && decoder.can_decode() {
            let table = tables.iter().find(|&&(table, _)| table == address);
            if let Some(&(_, size)) = table {
                let Some(next) = address.checked_add(size as u32) else {
                    break;
                };
                if next >= end.min(self.ranges[place].end()) {
                    break;
                }
                address = next;
                decoder = self.decoder_at(place, address);
                continue;
            }
            let instruction = decoder.decode();
            let size = instruction.len();
            if !instruction.is_invalid() && self.ranges[place].mark(address, size) {
                self.note(address, &instruction);
                if instruction.flow_control() == FlowControl::IndirectBranch
                    && let Some(cases) = self.read_cases(&instruction, &recent, (start, end))
                {
                    tables.extend(self.note_cases(cases).1);
                }
            }
            recent.add(instruction);
            address += size as u32;
        }
    }

    /// Reads all functions that are waiting, and those that they lead to.
    fn follow_open(&mut self) {
        while let Some(start) = self.open.pop() {
            let in_table = self.table.partition_point(|f| f.start <= start);
            let in_table = self.table[..in_table].last();
            if in_table.is_some_and(|f| start < f.end)
                || find_range(&self.ranges, start).is_none()
                || !self.known.insert(start)
            {
                continue;
            }
            if self.starts.len() + self.table.len() >= MOST_FUNCTIONS {
                self.open.clear();
                break;
            }
            self.starts.push(start);
            self.follow(start);
        }
    }

    /// Reads a function by following its jumps.
    fn follow(&mut self, start: u32) {
        let mut branches = vec![start];
        let mut addresses = [None; 16];
        while let Some(branch) = branches.pop() {
            let Some(place) = find_range(&self.ranges, branch) else {
                continue;
            };
            let mut decoder = self.decoder_at(place, branch);
            let mut recent = Recent::new();
            recent.addresses = addresses;
            let mut address = branch;
            while decoder.can_decode() {
                let instruction = decoder.decode();
                let size = instruction.len();
                if instruction.is_invalid() || !self.ranges[place].mark(address, size) {
                    break;
                }
                self.note(address, &instruction);

                let target = near_target(&instruction)
                    .and_then(|target| to_address(target, self.image_base, self.kind));
                match instruction.flow_control() {
                    FlowControl::ConditionalBranch => branches.extend(target),
                    FlowControl::UnconditionalBranch => {
                        // A jump to another function is a call without a way back.
                        branches.extend(target.filter(|target| !self.known.contains(target)));
                    }
                    FlowControl::IndirectBranch => {
                        let all = (0, u32::MAX);
                        if let Some(cases) = self.read_cases(&instruction, &recent, all) {
                            branches.extend(self.note_cases(cases).0);
                        }
                    }
                    _ => {}
                }
                if ends_way(&instruction) {
                    break;
                }
                recent.add(instruction);
                address += size as u32;
            }
            addresses = recent.addresses;
        }
    }

    fn decoder_at(&self, place: usize, address: u32) -> Decoder<'a> {
        decoder_at(
            self.bytes,
            self.kind,
            self.image_base,
            &self.ranges[place],
            address,
        )
    }

    /// Remembers them, and gives back the targets and the tables.
    fn note_cases(&mut self, cases: Cases) -> (Vec<u32>, Vec<(u32, usize)>) {
        let references = cases.targets.iter().map(|&to| Reference {
            to,
            from: cases.switch.jump,
            kind: ReferenceKind::Jump,
        });
        self.references.extend(references);
        for &(table, size) in &cases.tables {
            if let Some(place) = find_range(&self.ranges, table) {
                self.ranges[place].mark_known(table, size);
            }
        }
        self.switches.push(cases.switch);
        (cases.targets, cases.tables)
    }

    /// Reads the table of a `switch`. Its entries are addresses, or distances from a place that an
    /// earlier instruction has put into a register. `function` is where the cases must be if it is
    /// not known how many there are.
    fn read_cases(
        &mut self,
        jump: &Instruction,
        recent: &Recent,
        function: (u32, u32),
    ) -> Option<Cases> {
        // An address from long before can be wrong, so it is only the second idea.
        let cases = self.try_cases(jump, recent, function, false);
        cases.or_else(|| self.try_cases(jump, recent, function, true))
    }

    fn try_cases(
        &mut self,
        jump: &Instruction,
        recent: &Recent,
        function: (u32, u32),
        is_far: bool,
    ) -> Option<Cases> {
        // The instruction that reads the table, and where the distances are counted from.
        let (load, distance_from) = if jump.op0_kind() == OpKind::Memory {
            (*jump, None)
        } else {
            let target = jump.op0_register().full_register();
            let mut writers = recent.writers(target);
            let last = writers.next()?;
            if last.mnemonic() == Mnemonic::Add && last.op1_kind() == OpKind::Register {
                let other = last.op1_register().full_register();
                let has_table = |i: &&Instruction| {
                    i.op1_kind() == OpKind::Memory && i.memory_index() != Register::None
                };
                // The distance can be on both sides.
                let (load, base) = match writers.next().filter(has_table) {
                    Some(load) => (load, other),
                    None => {
                        let before = recent.back().skip_while(|i| i.ip() != last.ip());
                        let mut before = before.filter(|i| writes(i, other));
                        (before.next()?, target)
                    }
                };
                (*load, Some(self.fixed_value(recent, base, is_far)))
            } else {
                (*last, None)
            }
        };
        let is_load = matches!(
            load.mnemonic(),
            Mnemonic::Jmp | Mnemonic::Mov | Mnemonic::Movsxd
        );
        let entry_size = match (self.kind, distance_from) {
            (Kind::Bits64, None) => 8,
            _ => 4,
        };
        if !is_load
            || load.memory_index() == Register::None
            || load.memory_index_scale() != entry_size
        {
            return None;
        }
        let table = self.place_of_table(&load, recent, is_far)?;
        let position = self.layout.position_of(table)?;

        let index = load.memory_index().full_register();
        // Several values can share a case. Then a table of bytes says which one it is.
        let numbers = recent.back().find(|i| {
            i.op0_kind() == OpKind::Register && i.op0_register().full_register() == index
        });
        let numbers = numbers.filter(|i| {
            i.mnemonic() == Mnemonic::Movzx
                && i.op1_kind() == OpKind::Memory
                && i.memory_displacement64() != 0
        });
        let asked = numbers.map_or(index, |i| {
            let base = i.memory_base().full_register();
            let index = i.memory_index().full_register();
            if index == Register::None { base } else { index }
        });
        let asks = numbers.unwrap_or(&load).ip();
        let count = count_of_cases(recent, asks, asked);
        let mut tables = Vec::new();
        // For each number the entry of the second table, if there are two.
        let mut entry_of: Option<Vec<usize>> = None;
        if let (Some(numbers), Some(count)) = (numbers, count)
            && let Some(table) = self.place_of_table(numbers, recent, is_far)
        {
            let size = numbers.memory_size().size();
            tables.push((table, count * size));
            entry_of = self.layout.position_of(table).and_then(|first| {
                let count = count.min(LONGEST_JUMP_TABLE);
                let entry = |number| match size {
                    1 => self
                        .bytes
                        .get(first + number)
                        .map(|&entry| usize::from(entry)),
                    2 => read_u16(self.bytes, first + number * 2).map(usize::from),
                    _ => None,
                };
                (0..count).map(entry).collect()
            });
        }

        let most = match (numbers, count) {
            (None, Some(count)) => count,
            _ => LONGEST_JUMP_TABLE,
        };
        let is_exact = numbers.is_none() && count.is_some();
        let mut targets = Vec::new();
        let mut entries = 0;
        while entries < most.min(LONGEST_JUMP_TABLE) && self.table_entries < MOST_TABLE_ENTRIES {
            let place = position + entries * entry_size as usize;
            let target = match distance_from {
                None if entry_size == 8 => read_u64(self.bytes, place)
                    .and_then(|target| to_address(target, self.image_base, self.kind)),
                None => read_u32(self.bytes, place)
                    .and_then(|target| to_address(target.into(), self.image_base, self.kind)),
                Some(from) => {
                    read_u32(self.bytes, place).map(|distance| from.wrapping_add(distance))
                }
            };
            let target = target.filter(|&target| {
                find_range(&self.ranges, target).is_some()
                    && (is_exact || (function.0..function.1).contains(&target))
            });
            let Some(target) = target else { break };
            entries += 1;
            self.table_entries += 1;
            targets.push(target);
        }
        if targets.is_empty() {
            return None;
        }
        let case = |(number, target): (usize, Option<&u32>)| Some((number as u32, *target?));
        let cases = match (&entry_of, numbers) {
            (Some(entries), _) => {
                let found = entries.iter().map(|&entry| targets.get(entry)).enumerate();
                found.map(case).collect::<Option<Vec<_>>>()
            }
            (None, None) => targets.iter().map(Some).enumerate().map(case).collect(),
            (None, Some(_)) => None,
        };
        let switch = Switch {
            jump: to_address(jump.ip(), self.image_base, self.kind)?,
            asks: to_address(asks, self.image_base, self.kind)?,
            number: Holder::Intel(asked),
            cases: cases.unwrap_or_default(),
        };
        targets.sort_unstable();
        targets.dedup();
        tables.push((table, entries * entry_size as usize));
        Some(Cases {
            targets,
            switch,
            tables,
        })
    }

    /// Where a table starts that an instruction reads with an index.
    fn place_of_table(&self, load: &Instruction, recent: &Recent, is_far: bool) -> Option<u32> {
        let fixed = load.memory_displacement64();
        if self.kind == Kind::Bits32 {
            return to_address(fixed, self.image_base, self.kind);
        }
        if load.memory_base() == Register::None {
            return to_address(fixed, self.image_base, self.kind);
        }
        let base = self.fixed_value(recent, load.memory_base().full_register(), is_far);
        Some(base.wrapping_add(fixed as u32))
    }

    /// The address in a register. Compilers from Microsoft count from the image base, and put it
    /// into the register long before: that is 0. Others do the same with the address of the table,
    /// which `is_far` looks for.
    fn fixed_value(&self, recent: &Recent, register: Register, is_far: bool) -> u32 {
        let lea = recent
            .writers(register)
            .find(|i| i.mnemonic() == Mnemonic::Lea && i.is_ip_rel_memory_operand());
        let far = recent.addresses.get(register.number()).copied().flatten();
        lea.map(|lea| lea.memory_displacement64())
            .or(far.filter(|_| is_far))
            .and_then(|address| to_address(address, self.image_base, self.kind))
            .unwrap_or(0)
    }

    /// Looks for functions in the code that nothing led to.
    fn search_gaps(&mut self) {
        for place in 0..self.ranges.len() {
            let (first, end) = (self.ranges[place].address, self.ranges[place].end());
            let (mut hits, mut misses) = (0, 0);
            let mut address = first;
            while address < end && misses < MOST_MISSES.max(hits) {
                let range = &self.ranges[place];
                if range.known[(address - first) as usize / 64] == u64::MAX {
                    address = first + ((address - first) / 64 + 1) * 64;
                    continue;
                }
                let byte = self.bytes[range.position + (address - first) as usize];
                // Between functions. But some helpers of the compiler start with `nop`.
                let is_filling =
                    matches!(byte, 0xCC | 0x90 | 0x00) && !self.pointed.contains(&address);
                if range.is_known(address) || is_filling {
                    address += 1;
                    continue;
                }
                let instruction = self.decoder_at(place, address).decode();
                if instruction.mnemonic() == Mnemonic::Nop && !self.pointed.contains(&address) {
                    address += instruction.len() as u32;
                    continue;
                }
                match self.looks_like_code(place, address) {
                    Ok(()) => {
                        hits += 1;
                        self.open.push(address);
                        self.follow_open();
                        // Also if it was refused: always go on.
                        address += 1;
                    }
                    Err(after) => {
                        misses += 1;
                        // Functions often start at round addresses.
                        address = after.max(address + 1).next_multiple_of(16);
                    }
                }
            }
        }
    }

    /// Whether these bytes can be a function. If not, where the first wrong one is.
    fn looks_like_code(&self, place: usize, start: u32) -> Result<(), u32> {
        let range = &self.ranges[place];
        let mut decoder = self.decoder_at(place, start);
        let mut address = start;
        for _ in 0..ENOUGH_INSTRUCTIONS {
            // Code does not run into something else that is known.
            if !decoder.can_decode() || range.is_known(address) {
                return Err(address);
            }
            let instruction = decoder.decode();
            let target = near_target(&instruction);
            let is_outside = target.is_some_and(|target| {
                let target = to_address(target, self.image_base, self.kind);
                target.is_none_or(|target| find_range(&self.ranges, target).is_none())
            });
            if instruction.is_invalid() || is_outside || is_unusual(&instruction) {
                return Err(address);
            }
            // Bytes that are no code can look like a jump, but not like one to good code.
            let target = target.and_then(|t| to_address(t, self.image_base, self.kind));
            let next = target.and_then(|target| {
                let place = find_range(&self.ranges, target)?;
                Some(self.decoder_at(place, target).decode())
            });
            if next.is_some_and(|next| next.is_invalid() || is_unusual(&next)) {
                return Err(address);
            }
            if ends_way(&instruction) {
                return Ok(());
            }
            address += instruction.len() as u32;
        }
        Ok(())
    }

    /// Remembers what an instruction refers to.
    fn note(&mut self, from: u32, instruction: &Instruction) {
        if self.kind == Kind::Bits32 && instruction.mnemonic() == Mnemonic::Ret {
            self.returns.push((from, removed_by(instruction)));
        }
        for (to, kind) in targets(instruction, self.image_base, self.kind) {
            self.references.push(Reference { to, from, kind });
            // It uses what stands there, for example the address of a function.
            if kind != ReferenceKind::Address
                && let Some(&to) = self.pointers.get(&to)
            {
                let kind = match kind {
                    ReferenceKind::Data => ReferenceKind::Address,
                    kind => kind,
                };
                self.references.push(Reference { to, from, kind });
                self.open.push(to);
            }
            let starts_function = match kind {
                // Otherwise the address of the function is read from there, as for imports.
                ReferenceKind::Call => near_target(instruction).is_some(),
                ReferenceKind::Address => self.looks_like_a_start(to),
                ReferenceKind::Jump | ReferenceKind::Data => false,
            };
            if kind == ReferenceKind::Address && !starts_function {
                self.pointed.insert(to);
            }
            if starts_function
                && !self.known.contains(&to)
                && find_range(&self.ranges, to).is_some()
            {
                self.open.push(to);
            }
        }
    }

    /// Whether it is in a function of the table, but not at its start. O(log n).
    fn is_inside_table(&self, address: u32) -> bool {
        let after = self.table.partition_point(|f| f.start < address);
        let before = self.table[..after].last();
        before.is_some_and(|function| address < function.end) && !self.known.contains(&address)
    }

    /// A place outside of the code that holds an address, for example in a list of functions.
    fn note_address_in_data(&mut self, from: u32, to: u32) {
        if find_range(&self.ranges, from).is_some() {
            return;
        }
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
    /// Functions start at a round address, or after the filling or end of the one before. Some
    /// programs also have texts and tables between their functions.
    fn looks_like_a_start(&self, address: u32) -> bool {
        let Some(place) = find_range(&self.ranges, address) else {
            return false;
        };
        let range = &self.ranges[place];
        let position = range.position + (address - range.address) as usize;
        let is_start = match self.bytes.get(position.saturating_sub(3)..position) {
            // Filling, or the end of a function that also removes its arguments.
            Some([_, _, 0xCC | 0x90] | [0xC2, _, _]) => true,
            Some([_, _, 0xC3 | 0x00]) => address % 16 == 0,
            _ => false,
        };
        is_start && (range.is_start(address) || self.looks_like_code(place, address).is_ok())
    }
}

pub fn decoder_at<'a>(
    bytes: &'a [u8],
    kind: Kind,
    image_base: u64,
    range: &Range,
    address: u32,
) -> Decoder<'a> {
    let end = range.position + range.size as usize;
    decoder(
        &bytes[decoder_start(range, address)..end],
        kind,
        image_base,
        address,
    )
}

pub fn decoder_start(range: &Range, address: u32) -> usize {
    range.position + (address - range.address) as usize
}

pub(in crate::analysis) fn decoder(
    bytes: &[u8],
    kind: Kind,
    image_base: u64,
    address: u32,
) -> Decoder<'_> {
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

/// How many cases a `switch` has: before the number is used at `asks`, the program checks that it is
/// not too big.
fn count_of_cases(recent: &Recent, asks: u64, mut number: Register) -> Option<usize> {
    let mut later = None;
    for instruction in recent.back().skip_while(|i| i.ip() >= asks) {
        let is_check = instruction.mnemonic() == Mnemonic::Cmp
            && instruction.op0_kind() == OpKind::Register
            && instruction.op0_register().full_register() == number
            && instruction.op1_kind() != OpKind::Register
            && instruction.op1_kind() != OpKind::Memory;
        if is_check {
            let last = usize::try_from(instruction.immediate(1)).ok()?;
            return match later {
                Some(Mnemonic::Ja) => last.checked_add(1),
                Some(Mnemonic::Jae) => Some(last),
                _ => None,
            };
        }
        let is_written = instruction.op0_kind() == OpKind::Register
            && instruction.op0_register().full_register() == number;
        match instruction.mnemonic() {
            // The number was copied after the check.
            Mnemonic::Mov | Mnemonic::Movsxd
                if is_written && instruction.op1_kind() == OpKind::Register =>
            {
                number = instruction.op1_register().full_register();
            }
            Mnemonic::Test => {}
            _ if is_written => return None,
            _ => {}
        }
        later = Some(instruction.mnemonic());
    }
    None
}

/// Instructions that compilers do not write. Data that is read as code is full of them.
fn is_unusual(instruction: &Instruction) -> bool {
    use Mnemonic as M;
    let is_zeros = instruction.mnemonic() == M::Add
        && instruction.len() == 2
        && instruction.op0_kind() == OpKind::Memory
        && instruction.op1_register() == Register::AL;
    is_zeros
        || matches!(
            instruction.mnemonic(),
            M::In
                | M::Out
                | M::Insb
                | M::Insd
                | M::Insw
                | M::Outsb
                | M::Outsd
                | M::Outsw
                | M::Hlt
                | M::Cli
                | M::Sti
                | M::Arpl
                | M::Bound
                | M::Into
                | M::Les
                | M::Lds
                | M::Iret
                | M::Iretd
                | M::Iretq
                | M::Retf
                | M::Aaa
                | M::Aas
                | M::Aad
                | M::Aam
                | M::Daa
                | M::Das
                | M::Salc
                | M::Xlatb
                | M::Enter
                | M::Popa
                | M::Popad
                | M::Pusha
                | M::Pushad
                | M::Cmc
                | M::Lahf
        )
}

fn near_target(instruction: &Instruction) -> Option<u64> {
    let is_near = matches!(
        instruction.op0_kind(),
        OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64
    );
    (instruction.op_count() > 0 && is_near).then(|| instruction.near_branch_target())
}

/// The addresses that an instruction refers to. They need not be in the file.
pub(in crate::analysis) fn targets(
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
    fn follows_the_cases_of_a_switch_in_64_bit_programs() {
        let mut code = vec![
            0x83, 0xF9, 0x02, // 1100: cmp ecx, 2
            0x77, 0x13, // 1103: ja 1118
            0x48, 0x8D, 0x15, 0xF4, 0xEE, 0xFF, 0xFF, // 1105: lea rdx, [image base]
            0x8B, 0x84, 0x8A, 0x1C, 0x11, 0, 0, // 110C: mov eax, [rdx+rcx*4+111C]
            0x48, 0x01, 0xD0, // 1113: add rax, rdx
            0xFF, 0xE0, // 1116: jmp rax
            0xC3, 0xC3, 0xC3, 0xCC, // 1118
        ];
        for target in [0x1119_u32, 0x111A, 0x1119, 0x1118] {
            code.extend(target.to_le_bytes());
        }
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();

        // The fourth entry is behind the end of the table.
        let cases: Vec<u32> = program.code.jumps_from(0x1116).collect();
        assert_eq!(cases, [0x1119, 0x111A]);
        assert_eq!(starts(&program), [(0x1100, 0x111B)]);
    }

    #[test]
    fn finds_the_table_of_a_switch_in_a_loop() {
        // The distance is the first part of the sum, or the second one.
        for (load, add) in [([0x04, 0x82], [0x01, 0xD0]), ([0x0C, 0x82], [0x01, 0xCA])] {
            let jump = if add == [0x01, 0xD0] { 0xE0 } else { 0xE2 };
            // 1100: lea rdx, [table at 1140]
            let mut code = vec![0x48, 0x8D, 0x15, 0x39, 0, 0, 0];
            code.extend([0x90; 20]);
            code.extend([0x83, 0xF8, 0x01, 0x77, 0x09]); // cmp eax, 1; ja 1129
            code.extend([0x48, 0x63, load[0], load[1]]); // movsxd rax or rcx, [rdx+rax*4]
            code.extend([0x48, add[0], add[1], 0xFF, jump]); // add; jmp
            code.extend([0xC3, 0xC3, 0xC3]); // 1129
            code.resize(0x40, 0xCC);
            for target in [0x112A_i32, 0x112B] {
                code.extend((target - 0x1140).to_le_bytes());
            }
            let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
            assert!(program.code.is_instruction(0x112A), "{load:x?}");
            assert!(program.code.is_instruction(0x112B), "{load:x?}");
            assert_eq!(starts(&program), [(0x1100, 0x112C)]);
        }
    }

    #[test]
    fn several_numbers_can_share_a_case() {
        let mut code = vec![
            0x83, 0xF8, 0x03, // 1100: cmp eax, 3
            0x77, 0x0E, // 1103: ja 1113
            0x0F, 0xB6, 0x80, 0x28, 0x11, 0x40, 0, // 1105: movzx eax, [eax+401128]
            0xFF, 0x24, 0x85, 0x20, 0x11, 0x40, 0, // 110C: jmp [eax*4+401120]
            0xC3, 0xC3, 0xC3, // 1113
        ];
        code.resize(0x20, 0xCC);
        code.extend([0x14, 0x11, 0x40, 0, 0x15, 0x11, 0x40, 0]);
        code.extend([0, 1, 1, 0]);
        code.resize(0x100, 0xCC);
        let program = Program::read(code_file(Kind::Bits32, &code)).unwrap();

        let switch = program.code.switch_at(0x110C).unwrap();
        assert_eq!(switch.asks, 0x1105);
        assert_eq!(
            switch.cases,
            [(0, 0x1114), (1, 0x1115), (2, 0x1115), (3, 0x1114)]
        );
        // The tables are no functions.
        assert_eq!(starts(&program), [(0x1100, 0x1116)]);
    }

    #[test]
    fn a_jump_to_another_function_does_not_join_them() {
        let mut code = vec![0xEB, 0x1E]; // 1100: jmp 1120
        code.resize(0x10, 0xCC);
        code.push(0xC3); // 1110: nothing leads here
        code.resize(0x20, 0xCC);
        code.push(0xC3); // 1120: ret
        code.resize(0x100, 0xCC);
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        assert_eq!(
            starts(&program),
            [(0x1100, 0x1102), (0x1110, 0x1111), (0x1120, 0x1121)]
        );
    }

    #[test]
    fn a_text_whose_address_is_used_is_no_code() {
        let mut code = vec![0x48, 0x8D, 0x0D, 0x09, 0, 0, 0, 0xC3]; // lea rcx, [1110]; ret
        code.resize(0x10, 0xCC);
        code.extend(*b"outside of it\0");
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();

        assert_eq!(starts(&program), [(0x1100, 0x1108)]);
    }

    #[test]
    fn a_jump_into_text_is_no_code() {
        let mut code = vec![0xC3]; // ret
        code.resize(0x10, 0xCC);
        code.extend([0xEB, 0x0E]); // 1110: jmp 1120
        code.resize(0x20, 0xFF);
        code.extend(*b"outside of it\0");
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();

        assert_eq!(starts(&program), [(0x1100, 0x1101)]);
    }

    #[test]
    fn data_in_the_gaps_is_no_code() {
        let mut code = vec![0xC3];
        code.resize(0x10, 0xCC);
        code.extend(b"\x06\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
        code.resize(0x100, 0xCC);
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        assert_eq!(starts(&program), [(0x1100, 0x1101)]);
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
