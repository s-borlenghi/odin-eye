//! Finds the functions in code for ARM, and everything that they refer to.
//!
//! An instruction has too little room for an address, so most addresses are made in two steps: the
//! page, and then the place in it. That is why the reader remembers what each register holds. As
//! for other processors, each instruction is followed only once: O(n).

use std::collections::{HashMap, HashSet};

use super::{
    LAST, LINK, NOP, SIZE, Way, bits, is_filling, is_newer, is_unusual, is_valid, register_at,
    signed_bits, starts_function, way,
};
use crate::analysis::code::{
    Code, Function, Holder, LONGEST_JUMP_TABLE, MOST_FUNCTIONS, MOST_MISSES, MOST_TABLE_ENTRIES,
    Range, Reference, ReferenceKind, Switch, find_range, finish, ranges_of,
};
use crate::pe::bytes::{read_u16, read_u32, read_u64};
use crate::pe::{Contents, Layout};

/// How far back from a jump the instructions are kept that prepare it.
const KEPT: usize = 24;
const ENOUGH_INSTRUCTIONS: usize = 200;
/// For more open branches than this, nothing is remembered about the registers.
const MOST_REMEMBERED: usize = 4096;

/// What a register holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    /// An address that the instructions have calculated.
    Address(u64),
    /// What stands at a fixed place.
    Loaded(u64),
}

type Registers = [Held; 32];

/// An instruction that was read, and what its two registers held before it.
#[derive(Clone, Copy)]
struct Seen {
    word: u32,
    address: u32,
    n: Held,
    m: Held,
}

struct Reader<'a> {
    bytes: &'a [u8],
    layout: &'a Layout,
    pointers: &'a HashMap<u32, u32>,
    image_base: u64,
    /// Where the sections are, sorted.
    sections: Vec<(u32, u32)>,
    ranges: Vec<Range>,
    references: Vec<Reference>,
    table: Vec<Function>,
    starts: Vec<u32>,
    open: Vec<u32>,
    known: HashSet<u32>,
    /// The cases of a `switch`. Their address is taken, but they are no functions.
    cases: HashSet<u32>,
    switches: Vec<Switch>,
    table_entries: usize,
}

pub fn read_arm_code(bytes: &[u8], contents: &Contents) -> Code {
    let mut reader = Reader {
        bytes,
        layout: &contents.layout,
        pointers: &contents.extra.pointers,
        image_base: contents.header.image_base,
        sections: Vec::new(),
        ranges: ranges_of(bytes, contents),
        references: Vec::new(),
        table: Vec::new(),
        starts: Vec::new(),
        open: Vec::new(),
        known: HashSet::new(),
        cases: HashSet::new(),
        switches: Vec::new(),
        table_entries: 0,
    };
    let sections = contents.sections.iter();
    reader.sections = sections
        .map(|section| {
            let size = section.memory_size.max(section.file_size);
            (section.address, section.address.saturating_add(size))
        })
        .collect();
    reader.sections.sort_unstable();
    let table = contents.functions.iter();
    let table = table.filter(|entry| find_range(&reader.ranges, entry.start).is_some());
    reader.table = table
        .map(|entry| Function {
            start: entry.start,
            end: entry.end,
            is_part: entry.is_part,
        })
        .collect();
    reader.known = reader.table.iter().map(|function| function.start).collect();
    for place in 0..reader.table.len() {
        let function = reader.table[place];
        reader.follow(function.start, function.end);
        reader.read_rest(function);
    }

    if contents.header.start_address != 0 {
        reader.open.push(contents.header.start_address);
    }
    let exports = contents.exports.iter();
    let exports = exports.filter(|export| export.forward.is_none());
    reader.open.extend(exports.map(|export| export.address));
    for &address in &contents.starts {
        if !reader.is_inside_table(address) {
            reader.open.push(address);
        }
    }
    for &(from, to) in &contents.addresses {
        if find_range(&reader.ranges, from).is_none() {
            reader.refer(from, to, ReferenceKind::Address);
        }
    }
    reader.follow_open();
    reader.search_gaps();
    let jumps = contents.extra.jumps.iter();
    for &(from, to) in jumps {
        reader.refer(from, to, ReferenceKind::Jump);
    }
    finish(
        Code {
            functions: reader.table,
            to_order: reader.references,
            switches: reader.switches,
            ranges: reader.ranges,
            ..Code::default()
        },
        &reader.starts,
        bytes,
        &contents.header,
    )
}

impl Reader<'_> {
    fn to_address(&self, place: u64) -> Option<u32> {
        u32::try_from(place.checked_sub(self.image_base)?).ok()
    }

    fn word(&self, address: u32) -> Option<u32> {
        if !address.is_multiple_of(SIZE) {
            return None;
        }
        let range = &self.ranges[find_range(&self.ranges, address)?];
        let distance = address - range.address;
        // The last one must be whole.
        (range.size - distance >= SIZE)
            .then(|| read_u32(self.bytes, range.position + distance as usize))?
    }

    fn mark(&mut self, address: u32) -> bool {
        find_range(&self.ranges, address)
            .is_some_and(|place| self.ranges[place].mark(address, SIZE as usize))
    }

    fn is_known(&self, address: u32) -> bool {
        find_range(&self.ranges, address).is_some_and(|place| self.ranges[place].is_known(address))
    }

    fn is_inside_table(&self, address: u32) -> bool {
        let after = self.table.partition_point(|f| f.start < address);
        let before = self.table[..after].last();
        before.is_some_and(|f| address < f.end) && !self.known.contains(&address)
    }

    /// Remembers a reference, and reads the function that it leads to.
    fn refer(&mut self, from: u32, to: u32, kind: ReferenceKind) {
        self.references.push(Reference { to, from, kind });
        let starts_function = match kind {
            ReferenceKind::Call => true,
            ReferenceKind::Address => self.looks_like_a_start(to),
            ReferenceKind::Jump | ReferenceKind::Data => false,
        };
        if starts_function && !self.known.contains(&to) && self.word(to).is_some() {
            self.open.push(to);
        }
    }

    fn follow_open(&mut self) {
        while let Some(start) = self.open.pop() {
            let in_table = self.table.partition_point(|f| f.start <= start);
            let in_table = self.table[..in_table].last();
            if in_table.is_some_and(|f| start < f.end)
                || self.word(start).is_none()
                || self.cases.contains(&start)
                || !self.known.insert(start)
            {
                continue;
            }
            if self.starts.len() + self.table.len() >= MOST_FUNCTIONS {
                self.open.clear();
                break;
            }
            self.starts.push(start);
            self.follow(start, u32::MAX);
        }
    }

    /// Reads a function by following its jumps, at most until `end`.
    fn follow(&mut self, start: u32, end: u32) {
        let mut branches = vec![(start, None)];
        while let Some((branch, held)) = branches.pop() {
            let held = held.map_or([Held::Nothing; 32], |held: Box<Registers>| *held);
            let mut recent = Recent::new(held);
            let mut address = branch;
            if end != u32::MAX && !(start..end).contains(&branch) {
                // Code that the table of functions does not know.
                self.open.push(branch);
                continue;
            }
            while (start..end).contains(&address) || end == u32::MAX {
                // The function before this one ended with a call that never comes back.
                if address != start && self.known.contains(&address) {
                    break;
                }
                let is_code = |word: &u32| is_valid(*word) || is_newer(*word);
                let Some(word) = self.word(address).filter(is_code) else {
                    break;
                };
                if !self.mark(address) {
                    break;
                }
                let way = self.read(address, word, &mut recent);
                let mut next = Vec::new();
                match way {
                    Way::Branch(to) => next.extend(self.to_address(to)),
                    Way::Jump(to) => {
                        let to = self.to_address(to);
                        // A jump to another function is a call without a way back.
                        next.extend(to.filter(|to| !self.known.contains(to)));
                    }
                    Way::JumpTo(register) => {
                        next = self.read_cases(address, register, &recent, (start, end));
                    }
                    _ => {}
                }
                for to in next {
                    let held = (branches.len() < MOST_REMEMBERED).then(|| Box::new(recent.held));
                    branches.push((to, held));
                }
                if way.ends() {
                    break;
                }
                let Some(next) = address.checked_add(SIZE) else {
                    break;
                };
                address = next;
            }
        }
    }

    /// Reads the instructions of a function that no jump leads to, such as those that run after an
    /// error.
    fn read_rest(&mut self, function: Function) {
        let mut recent = Recent::new([Held::Nothing; 32]);
        let mut address = function.start.next_multiple_of(SIZE);
        while address < function.end {
            if !self.is_known(address)
                && let Some(word) = self.word(address)
                && word > 0xFFFF
                && is_valid(word)
                && self.mark(address)
            {
                let way = self.read(address, word, &mut recent);
                if let Way::JumpTo(register) = way {
                    let inside = (function.start, function.end);
                    self.read_cases(address, register, &recent, inside);
                }
                if way.ends() {
                    recent = Recent::new([Held::Nothing; 32]);
                }
            }
            let Some(next) = address.checked_add(SIZE) else {
                break;
            };
            address = next;
        }
    }

    /// Remembers what an instruction refers to and what its registers hold then.
    fn read(&mut self, address: u32, word: u32, recent: &mut Recent) -> Way {
        let place = self.image_base.wrapping_add(address.into());
        let way = way(word, place);
        let held = &recent.held;
        recent.seen[recent.count % KEPT] = Some(Seen {
            word,
            address,
            n: held[usize::from(register_at(word, 5))],
            m: held[usize::from(register_at(word, 16))],
        });
        recent.count += 1;

        let (to, kind) = match way {
            Way::Call(to) => (Some(to), ReferenceKind::Call),
            Way::Jump(to) | Way::Branch(to) => (Some(to), ReferenceKind::Jump),
            Way::CallTo(register) | Way::JumpTo(register) => {
                let kind = match way {
                    Way::CallTo(_) => ReferenceKind::Call,
                    _ => ReferenceKind::Jump,
                };
                match recent.held[usize::from(register)] {
                    Held::Address(to) => (Some(to), kind),
                    Held::Loaded(from) => {
                        if let Some(slot) = self.to_address(from) {
                            // It is the function that is meant, if the program cannot change it.
                            let to = self.pointers.get(&slot).copied().unwrap_or(slot);
                            self.references.push(Reference {
                                to,
                                from: address,
                                kind,
                            });
                        }
                        (None, kind)
                    }
                    Held::Nothing => (None, kind),
                }
            }
            _ => (None, ReferenceKind::Jump),
        };
        if let Some(to) = to.and_then(|to| self.to_address(to)) {
            self.refer(address, to, kind);
        }
        if way.is_call() {
            // The function may change these.
            recent.held[..=18].fill(Held::Nothing);
            recent.held[usize::from(LINK)] = Held::Nothing;
        } else if way == Way::Next {
            self.follow_registers(address, word, place, &mut recent.held);
        }
        way
    }

    fn follow_registers(&mut self, address: u32, word: u32, place: u64, held: &mut Registers) {
        let (d, n) = (
            usize::from(register_at(word, 0)),
            usize::from(register_at(word, 5)),
        );
        // `adr` and `adrp`
        if word >> 24 & 0x1F == 0x10 {
            let distance = signed_bits(word, 5, 19) << 2 | i64::from(bits(word, 29, 2));
            if word >> 31 == 1 {
                held[d] = Held::Address((place & !0xFFF).wrapping_add_signed(distance << 12));
            } else {
                let to = place.wrapping_add_signed(distance);
                held[d] = Held::Address(to);
                self.refer_if_inside(address, to, ReferenceKind::Address);
            }
        // `add` and `sub` with a number
        } else if word >> 23 & 0x3F == 0x22 && word >> 31 == 1 {
            let number = u64::from(bits(word, 10, 12)) << (bits(word, 22, 1) * 12);
            let result = match held[n] {
                Held::Address(from) if n != usize::from(LAST) => match bits(word, 30, 1) {
                    0 => from.wrapping_add(number),
                    _ => from.wrapping_sub(number),
                },
                _ => {
                    held[d] = Held::Nothing;
                    return;
                }
            };
            held[d] = Held::Address(result);
            self.refer_if_inside(address, result, ReferenceKind::Address);
        // `mov` from another register
        } else if word & 0xFFE0_FFE0 == 0xAA00_03E0 {
            let m = usize::from(register_at(word, 16));
            held[d] = if m == usize::from(LAST) {
                Held::Nothing
            } else {
                held[m]
            };
        // Loads and stores
        } else if word >> 27 & 1 == 1 && word >> 25 & 1 == 0 {
            self.follow_memory(address, word, place, held);
        } else {
            held[d] = Held::Nothing;
        }
    }

    fn follow_memory(&mut self, address: u32, word: u32, place: u64, held: &mut Registers) {
        let t = usize::from(register_at(word, 0));
        let n = usize::from(register_at(word, 5));
        let is_large = bits(word, 26, 1) == 1;
        let mut loaded = Held::Nothing;
        let mut writes = false;
        match bits(word, 27, 3) {
            // `ldr` from a place near the code
            3 if bits(word, 24, 2) == 0 => {
                let from = place.wrapping_add_signed(signed_bits(word, 5, 19) * 4);
                let size = if bits(word, 30, 2) == 0 { 4 } else { 8 };
                if let Some(from) = self.to_address(from) {
                    self.mark_data(from, size);
                }
                self.refer_if_inside(address, from, ReferenceKind::Data);
                loaded = Held::Loaded(from);
                writes = bits(word, 30, 2) != 3;
            }
            // Two registers
            5 => {
                let second = usize::from(register_at(word, 10));
                if bits(word, 22, 1) == 1 && !is_large {
                    held[second] = Held::Nothing;
                    writes = true;
                }
                if let (Held::Address(from), true) = (held[n], n != usize::from(LAST)) {
                    let size = match (is_large, bits(word, 30, 2)) {
                        (true, size) => 4 << size,
                        (false, 2) => 8,
                        _ => 4,
                    };
                    if bits(word, 23, 2) == 2 {
                        let to = from.wrapping_add_signed(signed_bits(word, 15, 7) * size);
                        self.refer_if_inside(address, to, ReferenceKind::Data);
                    }
                }
                if bits(word, 23, 1) == 1 {
                    held[n] = Held::Nothing;
                }
            }
            7 => {
                let scale = bits(word, 30, 2) | (bits(word, 23, 1) * 4 * u32::from(is_large));
                let is_near = bits(word, 24, 1) == 1;
                let distance = match is_near {
                    true => i64::from(bits(word, 10, 12)) << scale,
                    false => signed_bits(word, 12, 9),
                };
                // Without adding a register, and without changing the address first.
                let is_fixed = is_near || bits(word, 21, 1) == 0 && bits(word, 10, 2) == 0;
                if let (Held::Address(from), true, true) =
                    (held[n], is_fixed, n != usize::from(LAST))
                {
                    let from = from.wrapping_add_signed(distance);
                    self.refer_if_inside(address, from, ReferenceKind::Data);
                    if bits(word, 22, 10) == 0b11_1110_0101 || bits(word, 22, 10) == 0b11_1110_0001
                    {
                        loaded = Held::Loaded(from);
                    }
                }
                let is_atomic = !is_near && bits(word, 21, 1) == 1 && bits(word, 10, 2) == 0;
                writes = !is_large && (bits(word, 22, 2) != 0 || is_atomic);
                if !is_near && bits(word, 21, 1) == 0 && bits(word, 10, 1) == 1 {
                    held[n] = Held::Nothing;
                }
            }
            // Those that no other thread can disturb. They can write several registers.
            _ => {
                writes = !is_large;
                if !is_large {
                    held[usize::from(register_at(word, 16))] = Held::Nothing;
                    held[usize::from(register_at(word, 10))] = Held::Nothing;
                }
            }
        }
        if writes {
            held[t] = loaded;
            // What a place holds that the program cannot change is an address itself.
            if let Held::Loaded(from) = loaded
                && let Some(from) = self.to_address(from)
                && let Some(&to) = self.pointers.get(&from)
            {
                held[t] = Held::Address(self.image_base.wrapping_add(to.into()));
                self.refer(address, to, ReferenceKind::Address);
            }
        }
    }

    fn mark_data(&mut self, address: u32, size: usize) {
        if let Some(place) = find_range(&self.ranges, address) {
            self.ranges[place].mark_known(address, size);
        }
    }

    /// Calculated addresses can also lead somewhere else, for example if they are only the start of
    /// a longer calculation.
    fn refer_if_inside(&mut self, from: u32, to: u64, kind: ReferenceKind) {
        if let Some(to) = self.to_address(to)
            && let after = self.sections.partition_point(|section| section.0 <= to)
            && self.sections[..after].last().is_some_and(|s| to < s.1)
        {
            self.refer(from, to, kind);
        }
    }

    /// Reads the table of a `switch`, and gives back where its cases are. The program loads a
    /// distance from the table, adds it to an address, and jumps there.
    fn read_cases(
        &mut self,
        jump: u32,
        register: u8,
        recent: &Recent,
        function: (u32, u32),
    ) -> Vec<u32> {
        self.find_cases(jump, register, recent, function)
            .unwrap_or_default()
    }

    fn find_cases(
        &mut self,
        jump: u32,
        register: u8,
        recent: &Recent,
        function: (u32, u32),
    ) -> Option<Vec<u32>> {
        let (place, sum) = recent.writer_of(register, 1)?;
        // Newer programs check the address in between: `autia`. Nothing else is expected there.
        let (n, m) = (register_at(sum.word, 5), register_at(sum.word, 16));
        let is_shifted = sum.word >> 21 == 0x8B00_0000 >> 21;
        let is_extended = sum.word >> 21 == 0x8B20_0000 >> 21;
        let (loaded_to, from, shift, sign) = if is_shifted {
            let shift = bits(sum.word, 10, 6);
            match (sum.n, sum.m) {
                (Held::Address(from), _) => (m, from, shift, None),
                (_, Held::Address(from)) if shift == 0 => (n, from, 0, None),
                _ => return None,
            }
        } else if is_extended {
            let Held::Address(from) = sum.n else {
                return None;
            };
            // `sxtb`, `sxth`, `sxtw` or the same without a sign
            let option = bits(sum.word, 13, 3);
            (m, from, bits(sum.word, 10, 3), Some(option >= 4))
        } else {
            // A table of whole addresses.
            let (from, size) = read_index(sum)?;
            (size == 8).then_some(())?;
            let count = count_cases(recent, place, sum)?;
            let first = self.position_of(from)?;
            let targets =
                (0..count).map(|entry| self.to_address(read_u64(self.bytes, first + entry * 8)?));
            let targets: Vec<u32> = targets.collect::<Option<_>>()?;
            return self.add_switch(jump, sum, targets, function);
        };

        let (place, load) = recent.writer_of(loaded_to, place)?;
        let (table, size) = read_index(load)?;
        let position = self.position_of(table)?;
        // `ldrsb`, `ldrsh` and `ldrsw` keep the sign.
        let has_sign = bits(load.word, 23, 1) == 1 || sign == Some(true);
        let count = count_cases(recent, place, load).unwrap_or(LONGEST_JUMP_TABLE);
        let is_exact = count < LONGEST_JUMP_TABLE;
        let mut targets = Vec::new();
        for entry in 0..count.min(LONGEST_JUMP_TABLE) {
            let at = position + entry * size;
            let distance = match size {
                1 => self.bytes.get(at).map(|&byte| match has_sign {
                    true => i64::from(byte as i8),
                    false => i64::from(byte),
                }),
                2 => read_u16(self.bytes, at).map(|number| match has_sign {
                    true => i64::from(number as i16),
                    false => i64::from(number),
                }),
                4 => read_u32(self.bytes, at).map(|number| match has_sign {
                    true => i64::from(number as i32),
                    false => i64::from(number),
                }),
                _ => None,
            };
            let target = distance
                .and_then(|distance| self.to_address(from.wrapping_add_signed(distance << shift)));
            let target = target.filter(|&target| {
                self.word(target).is_some()
                    && (is_exact || function.1 != u32::MAX && in_function(target, function))
            });
            match target {
                Some(target) => targets.push(target),
                None if is_exact => return None,
                None => break,
            }
        }
        if let Some(table) = self.to_address(table) {
            self.mark_data(table, targets.len() * size);
        }
        let targets = self.add_switch(jump, load, targets, function)?;
        // The distances are counted from here.
        self.cases.extend(self.to_address(from));
        Some(targets)
    }

    fn add_switch(
        &mut self,
        jump: u32,
        load: &Seen,
        mut targets: Vec<u32>,
        function: (u32, u32),
    ) -> Option<Vec<u32>> {
        self.table_entries += targets.len();
        let is_wrong = targets
            .iter()
            .any(|&to| self.word(to).is_none() || !in_function(to, function));
        if targets.is_empty() || is_wrong || self.table_entries > MOST_TABLE_ENTRIES {
            return None;
        }
        let cases = targets.iter().enumerate();
        let cases = cases.map(|(number, &to)| (number as u32, to)).collect();
        self.switches.push(Switch {
            jump,
            asks: load.address,
            number: Holder::Arm(register_at(load.word, 16)),
            cases,
        });
        targets.sort_unstable();
        targets.dedup();
        self.cases.extend(&targets);
        self.references.extend(targets.iter().map(|&to| Reference {
            to,
            from: jump,
            kind: ReferenceKind::Jump,
        }));
        Some(targets)
    }

    fn position_of(&self, place: u64) -> Option<usize> {
        self.layout.position_of(self.to_address(place)?)
    }

    /// Looks for functions in the code that nothing led to.
    fn search_gaps(&mut self) {
        for place in 0..self.ranges.len() {
            let (first, end) = (self.ranges[place].address, self.ranges[place].end());
            let (mut hits, mut misses) = (0, 0);
            let mut address = first.next_multiple_of(SIZE);
            while address < end && misses < MOST_MISSES.max(hits) {
                let Some(next) = address.checked_add(SIZE) else {
                    break;
                };
                let Some(word) = self.word(address) else {
                    break;
                };
                if self.ranges[place].is_known(address) || is_filling(word) {
                    address = next;
                    continue;
                }
                match self.looks_like_code(address) {
                    Ok(()) => {
                        hits += 1;
                        self.open.push(address);
                        self.follow_open();
                        address = next;
                    }
                    Err(after) => {
                        misses += 1;
                        // Functions often start at round addresses.
                        address = after.max(next).next_multiple_of(16);
                    }
                }
            }
        }
    }

    /// Whether these bytes can be a function. If not, where the first wrong one is.
    fn looks_like_code(&self, start: u32) -> Result<(), u32> {
        let mut address = start;
        for _ in 0..ENOUGH_INSTRUCTIONS {
            let word = self.word(address).ok_or(address)?;
            if self.is_known(address) || is_unusual(word) || !is_valid(word) {
                return Err(address);
            }
            let way = way(word, self.image_base.wrapping_add(address.into()));
            if let Some(target) = way.target() {
                let next = self.to_address(target).and_then(|to| self.word(to));
                if next.is_none_or(|next| is_unusual(next) || !is_valid(next)) {
                    return Err(address);
                }
            }
            if way.ends() {
                return Ok(());
            }
            address = address.checked_add(SIZE).ok_or(address)?;
        }
        Ok(())
    }

    /// Code whose address is only taken: is it a function? Something must have ended before it, or
    /// it starts like one.
    fn looks_like_a_start(&self, address: u32) -> bool {
        let Some(word) = self.word(address) else {
            return false;
        };
        let before = address
            .checked_sub(SIZE)
            .and_then(|before| self.word(before));
        let is_start = starts_function(word)
            || before.is_none_or(|word| is_filling(word) || way(word, 0).ends());
        let place = find_range(&self.ranges, address);
        let is_read = place.is_some_and(|place| self.ranges[place].is_start(address));
        word != NOP && is_start && (is_read || self.looks_like_code(address).is_ok())
    }
}

fn in_function(target: u32, (start, end): (u32, u32)) -> bool {
    end == u32::MAX || (start..end).contains(&target)
}

/// The last instructions before the current one, and what the registers hold.
struct Recent {
    held: Registers,
    seen: [Option<Seen>; KEPT],
    count: usize,
}

impl Recent {
    fn new(held: Registers) -> Recent {
        Recent {
            held,
            seen: [None; KEPT],
            count: 0,
        }
    }

    /// The instruction that is `back` steps before the next one.
    fn back(&self, back: usize) -> Option<&Seen> {
        let place = self.count.checked_sub(back + 1)?;
        (back < KEPT).then(|| self.seen[place % KEPT].as_ref())?
    }

    /// The last instruction that wrote a register, and how many steps back it is.
    fn writer_of(&self, register: u8, after: usize) -> Option<(usize, &Seen)> {
        for back in after..KEPT {
            let seen = self.back(back)?;
            if register_at(seen.word, 0) == register && writes_whole(seen.word) {
                return Some((back + 1, seen));
            }
        }
        None
    }
}

/// Whether an instruction puts something into the register in its lowest bits.
fn writes_whole(word: u32) -> bool {
    let group = word >> 25 & 0xF;
    match group {
        // With numbers, and with registers. Comparing writes nowhere.
        8 | 9 | 5 | 13 => bits(word, 0, 5) != u32::from(LAST),
        // Loads
        4 | 6 | 12 | 14 => bits(word, 26, 1) == 0 && bits(word, 22, 2) != 0,
        _ => false,
    }
}

/// The table that an instruction reads with a number from a register, and how many bytes each of
/// its entries has.
fn read_index(load: &Seen) -> Option<(u64, usize)> {
    // `ldr`, `ldrb`, `ldrh`, `ldrsw` and so on, with a second register
    let is_load = load.word >> 24 & 0x3F == 0x38
        && bits(load.word, 21, 1) == 1
        && bits(load.word, 10, 2) == 2
        && bits(load.word, 22, 2) != 0;
    let size = bits(load.word, 30, 2);
    let is_scaled = bits(load.word, 12, 1) == 1 || size == 0;
    let Held::Address(table) = load.n else {
        return None;
    };
    (is_load && is_scaled).then_some((table, 1 << size))
}

/// How many cases there are. Before a number is used, the program checks that it is not too big.
fn count_cases(recent: &Recent, from: usize, load: &Seen) -> Option<usize> {
    let mut number = register_at(load.word, 16);
    let mut later = None;
    for back in from..KEPT {
        let seen = recent.back(back)?;
        // `cmp` with a number
        if seen.word & 0x7F80_001F == 0x7100_001F && register_at(seen.word, 5) == number {
            let last = bits(seen.word, 10, 12) << (bits(seen.word, 22, 1) * 12);
            return match later {
                // `b.hi` leaves, or `b.ls` leads here.
                Some(8 | 9) => Some(last as usize + 1),
                // `b.hs` and `b.lo`
                Some(2 | 3) => Some(last as usize),
                _ => None,
            };
        }
        if seen.word >> 24 == 0x54 {
            later = Some(bits(seen.word, 0, 4));
        }
        // Taking some bits out of a register gives only so many numbers.
        let is_part = seen.word & 0x7F80_0000 == 0x5300_0000
            && register_at(seen.word, 0) == number
            && bits(seen.word, 10, 6) >= bits(seen.word, 16, 6);
        if is_part {
            let count = bits(seen.word, 10, 6) - bits(seen.word, 16, 6) + 1;
            return (count <= 8).then_some(1 << count);
        }
        // The number was copied after the check.
        if register_at(seen.word, 0) == number && writes_whole(seen.word) {
            let is_copy = seen.word & 0x7FE0_FFE0 == 0x2A00_03E0;
            if !is_copy {
                return None;
            }
            number = register_at(seen.word, 16);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::analysis::code::testing::arm_file;
    use crate::analysis::{Program, ReferenceKind, list_function, write_rust};

    const PROGRAM: [u32; 14] = [
        0xA9BF_7BFD, // stp x29, x30, [sp, -16]!
        0x9400_000B, // bl near
        0x9000_0000, // adrp x0, data
        0x9107_C000, // add x0, x0, :lo12:data
        0x9000_0008, // adrp x8, slot
        0xF940_4108, // ldr x8, [x8, :lo12:slot]
        0xD63F_0100, // blr x8
        0x3400_0060, // cbz w0, 1f
        0xA8C1_7BFD, // ldp x29, x30, [sp], 16
        0x1400_0003, // b near
        0xA8C1_7BFD, // ldp x29, x30, [sp], 16
        0xD65F_03C0, // ret
        0x1100_0400, // add w0, w0, 1
        0xD65F_03C0, // ret
    ];

    #[test]
    fn follows_calls_and_the_two_steps_to_an_address() {
        let program = Program::read(arm_file(&PROGRAM)).unwrap();
        let functions = program.code.functions.iter();
        let functions: Vec<(u32, u32)> = functions.map(|f| (f.start, f.end)).collect();
        assert_eq!(functions, [(0x1100, 0x1130), (0x1130, 0x1138)]);
        let found = |from| {
            let references = program.code.references_from(from, from + 4).iter();
            references.map(|r| (r.to, r.kind)).collect::<Vec<_>>()
        };
        assert_eq!(found(0x1104), [(0x1130, ReferenceKind::Call)]);
        assert_eq!(found(0x1108), []);
        assert_eq!(found(0x110C), [(0x11F0, ReferenceKind::Address)]);
        // The place that Windows fills with the address of `Open`.
        assert_eq!(found(0x1118), [(0x1080, ReferenceKind::Call)]);
        assert_eq!(found(0x111C), [(0x1128, ReferenceKind::Jump)]);
        assert_eq!(found(0x1124), [(0x1130, ReferenceKind::Jump)]);
    }

    #[test]
    fn a_line_names_what_it_calls() {
        let program = Program::read(arm_file(&PROGRAM)).unwrap();
        let lines = list_function(&program, program.code.functions[0]).lines;
        assert_eq!(lines.len(), 12);
        let note = lines[6].note.as_deref();
        assert!(note.is_some_and(|note| note.contains("Open")), "{note:?}");
    }

    #[test]
    fn a_table_of_short_distances_is_a_switch() {
        let mut code = vec![
            0x7100_0C1F, // cmp w0, 3
            0x5400_0168, // b.hi 5f
            0x9000_0009, // adrp x9, table
            0x9107_8129, // add x9, x9, :lo12:table
            0x1000_008A, // adr x10, 1f
            0x3860_692B, // ldrb w11, [x9, x0]
            0x8B2B_094A, // add x10, x10, w11, uxtb 2
            0xD61F_0140, // br x10
            0x5280_0140, // mov w0, 10
            0xD65F_03C0, // ret
            0x5280_0280, // mov w0, 20
            0xD65F_03C0, // ret
            0x5280_0000, // mov w0, 0
            0xD65F_03C0, // ret
        ];
        code.resize(0x38, 0);
        code.push(0x0204_0200); // 11E0: the distances, in instructions
        let program = Program::read(arm_file(&code)).unwrap();
        let switch = program.code.switch_at(0x111C).unwrap();
        let expected = [(0, 0x1120), (1, 0x1128), (2, 0x1130), (3, 0x1128)];
        assert_eq!(switch.cases, expected);

        let lines = write_rust(&program, program.code.functions[0]);
        let lines: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert!(lines.contains(&"match w0 {"), "{lines:#?}");
        assert!(lines.contains(&"1 | 3 => {"), "{lines:#?}");
    }

    #[test]
    fn damaged_code_never_crashes() {
        let good = arm_file(&PROGRAM);
        for place in 0x300..0x338 {
            for value in [0, 0x1F, 0x91, 0xFF] {
                let mut bytes = good.clone();
                bytes[place] = value;
                let Ok(program) = Program::read(bytes) else {
                    continue;
                };
                for &function in &program.code.functions {
                    write_rust(&program, function);
                }
            }
        }
    }
}
