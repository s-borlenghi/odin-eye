//! Translates single instructions of 64-bit ARM processors into calculations.
//!
//! All of them have 4 bytes, and the same bits mostly mean the same thing. The names of the groups
//! are those of the manual ("Arm Architecture Reference Manual", chapter C4). What is not known
//! here is described by `arm_wide`, or stays as it is, in `asm!`.

use std::collections::{HashMap, HashSet};

use super::{Action, Block, Step, Target, find_questions};
use crate::analysis::code::arm::{
    LAST, Way, bits, is_newer, register_at, signed_bits, way, word_at,
};
use crate::analysis::code::listing::Listing;
use crate::analysis::code::{Holder, ReferenceKind, Switch};
use crate::analysis::pseudocode::calls::arguments::count_arguments;
use crate::analysis::pseudocode::calls::stack::Stack;
use crate::analysis::pseudocode::value::*;
use crate::analysis::{Program, code::arm};
use crate::pe::bytes::{read_u32, read_u64};

/// So many jumps to other functions are followed to find a name.
const MOST_JUMPS: usize = 4;

/// The conditions that an instruction can ask for, by their numbers. Each odd one is the opposite
/// of the one before it.
const CARRY: u32 = 2;
const ALWAYS: u32 = 14;

/// What the flags of the processor say after an instruction.
enum Flags {
    Compare(u8, Value, Value),
    /// Both sides of a sum.
    Sum(u8, Value, Value),
    /// The same two with the flag for a carry, which continues a longer calculation.
    SumRest(u8, Value, Value, Value),
    CompareRest(u8, Value, Value, Value),
    /// The result of `and`.
    Logic(u8, Value),
    Decimal(u8, Value, Value),
    /// The flags say this if the question is true, or else they are a fixed number.
    If(Value, Box<Flags>, u32),
    Unknown,
}

pub struct Lifter<'a> {
    pub program: &'a Program,
    steps: Vec<Step>,
    address: u32,
    /// The instructions whose questions are answered by an earlier one.
    answered: HashSet<u32>,
}

/// Translates all blocks of a function. O(n) steps for n instructions.
pub fn lift_arm(program: &Program, listing: &Listing) -> Vec<Block> {
    let lines = listing.lines.iter();
    let words: Vec<Option<u32>> = lines.map(|line| word_at(program, line.address)).collect();
    let mut questions = find_questions(
        listing,
        |place| words[place].is_some(),
        |place| asked(words[place]?),
        |place| words[place].is_none_or(sets_flags),
    );
    let askers = questions.values().flatten();
    let mut lifter = Lifter {
        program,
        steps: Vec::new(),
        address: 0,
        answered: askers.map(|&(asker, _)| asker).collect(),
    };
    // The number of a `switch` is remembered where it is used: the table can overwrite it.
    let mut numbers: HashMap<u32, Vec<&Switch>> = HashMap::new();
    for block in listing.blocks.iter().filter(|block| !block.ways.is_empty()) {
        let jump = listing.lines[block.end - 1].address;
        if let Some(switch) = program.code.switch_at(jump) {
            numbers.entry(switch.asks).or_default().push(switch);
        }
    }

    let mut blocks = Vec::new();
    for block in &listing.blocks {
        let mut question = None;
        for place in block.first..block.end {
            let Some(word) = words[place] else {
                continue;
            };
            lifter.address = listing.lines[place].address;
            for switch in numbers.remove(&lifter.address).unwrap_or_default() {
                if let Holder::Arm(number) = switch.number {
                    lifter.answered.insert(switch.jump);
                    let flag = Variable::Flag(switch.jump);
                    lifter.add(Action::Set(flag, lifter.register(4, number)));
                }
            }
            if let Some(asked) = questions.remove(&place) {
                lifter.answer(word, &asked);
            }
            let text = || {
                let parts = listing.lines[place].parts.iter();
                parts.map(|part| part.text.as_str()).collect::<String>()
            };
            let here = program
                .header
                .image_base
                .wrapping_add(lifter.address.into());
            match way(word, here) {
                Way::Branch(_) => {
                    let asks = lifter.jump_question(word);
                    if block.ways.len() == 2 {
                        question = Some(asks);
                    } else if let Some(to) = lifter.target_of(ReferenceKind::Jump) {
                        lifter.add(Action::LeaveIf(asks, Target::Place(to)));
                    }
                }
                Way::Jump(_) if !block.ways.is_empty() => {}
                Way::JumpTo(_) if lifter.answered.contains(&lifter.address) => {
                    question = Some(Value::Variable(Variable::Flag(lifter.address)));
                }
                Way::Jump(_) => match lifter.target_of(ReferenceKind::Jump) {
                    Some(to) => lifter.leave(Target::Place(to)),
                    None => lifter.raw(word, text()),
                },
                Way::JumpTo(register) => match lifter.target_of(ReferenceKind::Jump) {
                    Some(to) if program.code.switch_at(lifter.address).is_none() => {
                        lifter.leave(Target::Place(to));
                    }
                    _ if !uses_table(&words[block.first..place], register) => {
                        lifter.leave(Target::Value(lifter.register(8, register)));
                    }
                    _ => lifter.add(Action::Jump(lifter.register(8, register))),
                },
                Way::Call(_) | Way::CallTo(_) => {
                    let to = lifter.target_of(ReferenceKind::Call);
                    let target = match (to, way(word, here)) {
                        (Some(to), _) => Some(Target::Place(to)),
                        (None, Way::CallTo(register)) => {
                            Some(Target::Value(lifter.register(8, register)))
                        }
                        _ => None,
                    };
                    let next = words.get(place + 1).copied().flatten();
                    match target {
                        Some(target) => lifter.call(target, next),
                        None => lifter.raw(word, text()),
                    }
                }
                Way::Return => lifter.add(Action::Return(register(RAX))),
                // Compilers put this behind a call that never comes back. The end of the block
                // says the same.
                Way::Stop
                    if place > block.first
                        && words[place - 1].is_some_and(|word| way(word, 0).is_call()) => {}
                Way::Stop => lifter.stop(word),
                Way::Next => {
                    let known = lifter.steps.len();
                    if lifter.translate(word, here).is_none() {
                        lifter.steps.truncate(known);
                        if lifter.describe(word).is_none() {
                            lifter.steps.truncate(known);
                            lifter.raw(word, text());
                        }
                    }
                }
            }
        }
        blocks.push(Block {
            steps: std::mem::take(&mut lifter.steps),
            question,
        });
    }
    blocks
}

/// Whether the address in a register comes from a table, so that it can lead into this function.
fn uses_table(before: &[Option<u32>], register: u8) -> bool {
    let mut before = before.iter().rev().flatten();
    let writer =
        before.find(|&&word| register_at(word, 0) == register && way(word, 0) == Way::Next);
    writer.is_some_and(|&word| {
        // `add` with two registers, and `ldr` with a second register
        word >> 24 == 0x8B || word & 0xFFE0_0C00 == 0xF860_0800
    })
}

/// The condition that an instruction asks for, if it is one of the flags.
fn asked(word: u32) -> Option<u32> {
    let code = match word {
        // `b.eq` and so on
        _ if word >> 24 == 0x54 => bits(word, 0, 4),
        // `csel` and its relatives, and those that compare only if something is true
        _ if word & 0x3FE0_0000 == 0x1A80_0000 || word & 0x3FE0_0000 == 0x3A40_0000 => {
            bits(word, 12, 4)
        }
        // `fcsel` and `fccmp`
        _ if word & 0xFF20_0C00 == 0x1E20_0C00 || word & 0xFF20_0C00 == 0x1E20_0400 => {
            bits(word, 12, 4)
        }
        // `adc` and `sbc`
        _ if word & 0x1FE0_FC00 == 0x1A00_0000 => CARRY,
        _ => return None,
    };
    (code < ALWAYS).then_some(code)
}

fn sets_flags(word: u32) -> bool {
    let with_sign = bits(word, 29, 1) == 1;
    let group = word >> 24 & 0x1F;
    group == 0x11 && with_sign && bits(word, 23, 1) == 0
        || group == 0x0B && with_sign
        || group == 0x0A && bits(word, 29, 2) == 3
        || word >> 23 & 0xFF == 0xE4
        || word & 0x3FE0_0000 == 0x3A40_0000
        || word & 0x3FE0_0000 == 0x3A00_0000
        || word & 0xFF20_FC07 == 0x1E20_2000
        || word & 0xFF20_0C00 == 0x1E20_0400
        // `msr nzcv`
        || word & 0xFFFF_FFE0 == 0xD51B_4200
        // Comparing many numbers at once
        || is_newer(word) && word >> 24 == 0x25
        || way(word, 0).is_call()
}

/// What a fixed number says about a condition.
fn says(flags: u32, code: u32) -> bool {
    let has = |bit: u32| flags >> bit & 1 == 1;
    let (negative, zero, carry, overflow) = (has(3), has(2), has(1), has(0));
    let is_true = match code / 2 {
        0 => zero,
        1 => carry,
        2 => negative,
        3 => overflow,
        4 => carry && !zero,
        5 => negative == overflow,
        6 => !zero && negative == overflow,
        _ => return true,
    };
    is_true != (code % 2 == 1)
}

impl Flags {
    /// The answer to a condition, if it can be said with a calculation.
    fn ask(&self, code: u32) -> Option<Value> {
        use Operation as Op;
        if code >= ALWAYS {
            return Some(Value::Number(1));
        }
        if let Flags::If(question, flags, number) = self {
            let inner = flags.ask(code)?;
            return Some(match says(*number, code) {
                true => pair(Op::Or, 1, opposite(question.clone()), inner),
                false => pair(Op::And, 1, question.clone(), inner),
            });
        }
        let zero = || Value::Number(0);
        let answer = match self {
            Flags::Compare(size, a, b) => {
                let ask = |operation| pair(operation, *size, a.clone(), b.clone());
                match code / 2 {
                    0 => ask(Op::Equal),
                    1 => ask(Op::GreaterEqual),
                    2 => pair(Op::SignedLess, *size, ask(Op::Subtract), zero()),
                    3 => match negative(*size, b) {
                        Some(b) => pair(Op::AddOverflows, *size, a.clone(), b),
                        None => ask(Op::SubtractOverflows),
                    },
                    4 => ask(Op::Greater),
                    5 => ask(Op::SignedGreaterEqual),
                    _ => ask(Op::SignedGreater),
                }
            }
            Flags::Sum(size, a, b) => {
                let sum = pair(Op::Add, *size, a.clone(), b.clone());
                let has_carry = || pair(Op::Less, *size, sum.clone(), a.clone());
                let overflows = || pair(Op::AddOverflows, *size, a.clone(), b.clone());
                let is_negative = || pair(Op::SignedLess, *size, sum.clone(), zero());
                let is_zero = || pair(Op::Equal, *size, sum.clone(), zero());
                let same = || pair(Op::Equal, 1, is_negative(), overflows());
                match code / 2 {
                    0 => is_zero(),
                    1 => has_carry(),
                    2 => is_negative(),
                    3 => overflows(),
                    4 => pair(Op::And, 1, has_carry(), opposite(is_zero())),
                    5 => same(),
                    _ => pair(Op::And, 1, opposite(is_zero()), same()),
                }
            }
            Flags::SumRest(size, a, b, carry) => {
                let sum = pair(Op::Add, *size, a.clone(), b.clone());
                let sum = pair(Op::Add, *size, sum, carry.clone());
                let ask = |operation| pair(operation, *size, sum.clone(), a.clone());
                match code / 2 {
                    0 => pair(Op::Equal, *size, sum, zero()),
                    1 => {
                        let is_same = pair(Op::And, 1, carry.clone(), ask(Op::Equal));
                        pair(Op::Or, 1, ask(Op::Less), is_same)
                    }
                    2 => pair(Op::SignedLess, *size, sum, zero()),
                    _ => return None,
                }
            }
            // Where the upper parts are the same, the lower ones decide.
            Flags::CompareRest(size, a, b, carry) => {
                let ask = |operation| pair(operation, *size, a.clone(), b.clone());
                let or_same = |operation| {
                    let is_same = pair(Op::And, 1, carry.clone(), ask(Op::Equal));
                    pair(Op::Or, 1, ask(operation), is_same)
                };
                let rest = || {
                    let rest = ask(Op::Subtract);
                    pair(Op::Subtract, *size, rest, opposite(carry.clone()))
                };
                match code / 2 {
                    0 => pair(Op::Equal, *size, rest(), zero()),
                    1 => or_same(Op::Greater),
                    2 => pair(Op::SignedLess, *size, rest(), zero()),
                    5 => or_same(Op::SignedGreater),
                    _ => return None,
                }
            }
            Flags::Logic(size, value) => {
                let ask = |operation| pair(operation, *size, value.clone(), zero());
                match code / 2 {
                    0 => ask(Op::Equal),
                    2 => ask(Op::SignedLess),
                    5 => ask(Op::SignedGreaterEqual),
                    6 => ask(Op::SignedGreater),
                    // These never carry anything.
                    _ => zero(),
                }
            }
            Flags::Decimal(size, a, b) => {
                let ask = |operation| pair(operation, *size, a.clone(), b.clone());
                match code / 2 {
                    0 => ask(Op::DecimalEqual),
                    1 => opposite(ask(Op::DecimalLess)),
                    2 => ask(Op::DecimalLess),
                    3 => ask(Op::DecimalNone),
                    4 => opposite(pair(Op::DecimalGreaterEqual, *size, b.clone(), a.clone())),
                    5 => ask(Op::DecimalGreaterEqual),
                    _ => ask(Op::DecimalGreater),
                }
            }
            Flags::If(..) | Flags::Unknown => return None,
        };
        Some(match code % 2 {
            0 => answer,
            _ => opposite(answer),
        })
    }
}

/// The number without its minus, if it has one. The lowest number has no opposite.
fn negative(size: u8, value: &Value) -> Option<Value> {
    match value {
        Value::Number(number) => {
            let number = signed(size, *number);
            let lowest = signed(size, 1 << (u32::from(size) * 8 - 1));
            let is_negative = number < 0 && number != lowest;
            is_negative.then(|| Value::Number(number.unsigned_abs()))
        }
        _ => None,
    }
}

/// Some lowest bits.
fn ones(count: u32) -> u64 {
    match count {
        0 => 0,
        count => u64::MAX >> (64 - count.min(64)),
    }
}

/// The number that `and`, `orr` and `eor` have: ones and zeros that repeat.
fn pattern(word: u32, size: u8) -> Option<u64> {
    let (long, turn, last) = (bits(word, 22, 1), bits(word, 16, 6), bits(word, 10, 6));
    let length = (long << 6 | !last & 0x3F).checked_ilog2()?;
    if length < 1 || size == 4 && long == 1 {
        return None;
    }
    let width = 1_u32 << length;
    let (turn, last) = (turn & (width - 1), last & (width - 1));
    if last == width - 1 {
        return None;
    }
    let part = ones(last + 1);
    let part = (part >> turn | part << ((width - turn) % width)) & ones(width);
    let all = (0..64 / width).fold(0, |all, place| all | part << (place * width));
    Some(all & mask(size))
}

impl Lifter<'_> {
    pub fn add(&mut self, action: Action) {
        self.steps.push(Step {
            address: self.address,
            action,
        });
    }

    /// A register, where the last number means zero.
    pub fn register(&self, size: u8, number: u8) -> Value {
        match number {
            LAST => Value::Number(0),
            number => cut(size, register(arm_place(number))),
        }
    }

    /// A register, where the last number means the stack pointer.
    pub fn register_or_stack(&self, size: u8, number: u8) -> Value {
        match number {
            LAST => cut(size, register(RSP)),
            number => self.register(size, number),
        }
    }

    pub fn set(&mut self, size: u8, number: u8, value: Value) {
        if number != LAST {
            let place = Variable::Register(arm_place(number));
            self.add(Action::Set(place, cut(size, value)));
        }
    }

    fn set_or_stack(&mut self, size: u8, number: u8, value: Value) {
        match number {
            LAST => self.add(Action::Set(Variable::Register(RSP), cut(size, value))),
            number => self.set(size, number, value),
        }
    }

    /// The lowest bytes of one of the large registers.
    pub fn large(&self, size: u8, number: u8) -> Value {
        cut(size, register(XMM0 + number))
    }

    pub fn set_large(&mut self, size: u8, number: u8, value: Value) {
        let place = Variable::Register(XMM0 + number);
        self.add(Action::Set(place, cut(size, value)));
    }

    /// The one place that this instruction refers to in some way.
    fn target_of(&self, kind: ReferenceKind) -> Option<u32> {
        let after = self.address.saturating_add(arm::SIZE);
        let references = self.program.code.references_from(self.address, after);
        let mut found = references.iter().filter(|reference| reference.kind == kind);
        let first = found.next()?;
        let is_known = self.program.name_of(first.to).is_some()
            || way(word_at(self.program, self.address)?, 0)
                .target()
                .is_some();
        (is_known && found.next().is_none()).then_some(first.to)
    }

    fn question(&self, code: u32) -> Value {
        match code >= ALWAYS {
            true => Value::Number(1),
            false if self.answered.contains(&self.address) => {
                Value::Variable(Variable::Flag(self.address))
            }
            false => Value::Unknown(flags_text(code)),
        }
    }

    fn answer(&mut self, word: u32, asked: &[(u32, u32)]) {
        let flags = self.flags(word).unwrap_or(Flags::Unknown);
        for &(asker, code) in asked {
            let answer = flags.ask(code);
            let answer = answer.unwrap_or_else(|| Value::Unknown(flags_text(code)));
            self.add(Action::Set(Variable::Flag(asker), answer));
        }
    }

    /// What an instruction does with the flags.
    fn flags(&self, word: u32) -> Option<Flags> {
        let size = if word >> 31 == 1 { 8 } else { 4 };
        let n = register_at(word, 5);
        let is_less = bits(word, 30, 1) == 1;
        let compare = |a: Value, b: Value, is_less: bool| match (is_less, b) {
            (true, b) => Flags::Compare(size, a, b),
            // Adding 5 is the same as comparing with -5.
            (false, Value::Number(number)) if number != 0 => {
                Flags::Compare(size, a, Value::Number(number.wrapping_neg() & mask(size)))
            }
            (false, b) => Flags::Sum(size, a, b),
        };
        match word >> 24 & 0x1F {
            0x11 => {
                let number = bits(word, 10, 12) << (bits(word, 22, 1) * 12);
                let a = self.register_or_stack(size, n);
                return Some(compare(a, Value::Number(number.into()), is_less));
            }
            0x0B if bits(word, 21, 1) == 1 => {
                let b = self.extended(word, size);
                return Some(compare(self.register_or_stack(size, n), b, is_less));
            }
            0x0B => {
                let b = self.shifted(word, size)?;
                return Some(compare(self.register(size, n), b, is_less));
            }
            0x0A | 0x12 => return Some(Flags::Logic(size, self.logic(word, size)?)),
            // `adcs` and `sbcs`
            0x1A if word & 0x3FE0_FC00 == 0x3A00_0000 => {
                let a = self.register(size, n);
                let b = self.register(size, register_at(word, 16));
                let carry = self.question(CARRY);
                return Some(match is_less {
                    true => Flags::CompareRest(size, a, b, carry),
                    false => Flags::SumRest(size, a, b, carry),
                });
            }
            _ => {}
        }
        // `ccmp` and `ccmn`
        if word & 0x3FE0_0000 == 0x3A40_0000 {
            let m = register_at(word, 16);
            let b = match bits(word, 11, 1) {
                0 => self.register(size, m),
                _ => Value::Number(m.into()),
            };
            let flags = compare(self.register(size, n), b, is_less);
            let question = self.question(bits(word, 12, 4));
            return Some(Flags::If(question, Box::new(flags), bits(word, 0, 4)));
        }
        let size = match bits(word, 22, 2) {
            0 => 4,
            1 => 8,
            _ => return None,
        };
        let a = self.large(size, n);
        let b = self.large(size, register_at(word, 16));
        if word & 0xFF20_FC07 == 0x1E20_2000 {
            // The second one can also be zero.
            let is_zero = bits(word, 3, 1) == 1;
            let b = if is_zero {
                Value::Decimal { size, bits: 0 }
            } else {
                b
            };
            return Some(Flags::Decimal(size, a, b));
        }
        if word & 0xFF20_0C00 == 0x1E20_0400 {
            let question = self.question(bits(word, 12, 4));
            let flags = Box::new(Flags::Decimal(size, a, b));
            return Some(Flags::If(question, flags, bits(word, 0, 4)));
        }
        None
    }

    fn jump_question(&mut self, word: u32) -> Value {
        let is_other = bits(word, 24, 1) == 1;
        let (operation, register) = match is_other {
            true => (Operation::NotEqual, register_at(word, 0)),
            false => (Operation::Equal, register_at(word, 0)),
        };
        match word >> 25 & 0x3F {
            // `cbz` and `cbnz`
            0x1A => {
                let size = if word >> 31 == 1 { 8 } else { 4 };
                pair(
                    operation,
                    size,
                    self.register(size, register),
                    Value::Number(0),
                )
            }
            // `tbz` and `tbnz` ask for one bit.
            0x1B => {
                let bit = bits(word, 31, 1) << 5 | bits(word, 19, 5);
                let size = if bit >= 32 { 8 } else { 4 };
                let value = self.register(size, register);
                // The highest bit is the sign.
                if bit == u32::from(size) * 8 - 1 {
                    let operation = match is_other {
                        true => Operation::SignedLess,
                        false => Operation::SignedGreaterEqual,
                    };
                    return pair(operation, size, value, Value::Number(0));
                }
                let value = pair(Operation::And, size, value, Value::Number(1 << bit));
                pair(operation, size, value, Value::Number(0))
            }
            _ => self.question(bits(word, 0, 4)),
        }
    }

    /// A call without a way back.
    fn leave(&mut self, target: Target) {
        self.call(target, None);
        self.add(Action::Return(register(RAX)));
    }

    fn call(&mut self, target: Target, next: Option<u32>) {
        let count = match target {
            Target::Place(mut address) => {
                for _ in 0..MOST_JUMPS {
                    let word = word_at(self.program, address);
                    match word.map(|word| way(word, self.program.header.image_base)) {
                        Some(Way::Jump(_)) => {
                            let mut next = self.program.code.jumps_from(address);
                            address = next.next().unwrap_or(address);
                        }
                        _ => break,
                    }
                }
                let name = self.program.name_of(address);
                name.and_then(|name| count_arguments(self.program.header.format, &name))
            }
            Target::Value(_) => None,
        };
        self.add(Action::Call {
            count,
            stack: Stack::Unknown,
            target,
            arguments: Vec::new(),
            // Before a function takes much of the stack, it lets another function check it. The
            // next instruction is `sub sp, sp, x15, uxtx 4`.
            keeps_all: next == Some(0xCB2F_73FF),
            has_result: true,
        });
    }

    /// `brk` and its relatives.
    fn stop(&mut self, word: u32) {
        let number = match word >> 24 {
            0 => word,
            _ => bits(word, 5, 16),
        };
        self.add(Action::Do {
            name: "stop",
            size: 0,
            values: vec![Value::Number(number.into())],
            result: None,
        });
    }

    /// The second register of a calculation, after its shift.
    fn shifted(&self, word: u32, size: u8) -> Option<Value> {
        let value = self.register(size, register_at(word, 16));
        let count = bits(word, 10, 6);
        if count >= u32::from(size) * 8 {
            return None;
        }
        let operation = match bits(word, 22, 2) {
            0 => Operation::ShiftLeft,
            1 => Operation::ShiftRight,
            2 => Operation::SignedShiftRight,
            _ => Operation::RotateRight,
        };
        Some(pair(operation, size, value, Value::Number(count.into())))
    }

    /// The second register of a calculation, made longer and then shifted.
    fn extended(&self, word: u32, size: u8) -> Value {
        let value = self.longer(register_at(word, 16), bits(word, 13, 3), size);
        let count = Value::Number(bits(word, 10, 3).into());
        pair(Operation::ShiftLeft, size, value, count)
    }

    /// The lowest bytes of a register, made longer with or without their sign.
    fn longer(&self, number: u8, option: u32, size: u8) -> Value {
        let from = (1 << (option & 3)).min(size);
        let value = self.register(from, number);
        match option >= 4 {
            true => extend(from, size, value),
            false => value,
        }
    }

    /// `and`, `orr`, `eor` and `ands`.
    fn logic(&self, word: u32, size: u8) -> Option<Value> {
        let a = self.register(size, register_at(word, 5));
        let b = match word >> 24 & 0x1F {
            0x12 => Value::Number(pattern(word, size)?),
            _ => {
                let value = self.shifted(word, size)?;
                match bits(word, 21, 1) {
                    0 => value,
                    _ => pair(Operation::Xor, size, value, Value::Number(mask(size))),
                }
            }
        };
        let operation = match bits(word, 29, 2) {
            1 => Operation::Or,
            2 => Operation::Xor,
            _ => Operation::And,
        };
        Some(pair(operation, size, a, b))
    }

    /// Adds the steps of one instruction. `None` if it is not known.
    fn translate(&mut self, word: u32, here: u64) -> Option<()> {
        match word >> 25 & 0xF {
            8 | 9 => self.with_number(word, here),
            10 | 11 => self.system(word),
            5 | 13 => self.with_registers(word),
            4 | 6 | 12 | 14 => self.memory(word, here),
            _ => self.decimal(word),
        }
    }

    fn with_number(&mut self, word: u32, here: u64) -> Option<()> {
        use Operation as Op;
        let size = if word >> 31 == 1 { 8 } else { 4 };
        let (d, n) = (register_at(word, 0), register_at(word, 5));
        let what = bits(word, 29, 2);
        match word >> 23 & 7 {
            0 | 1 => {
                let distance = signed_bits(word, 5, 19) << 2 | i64::from(what);
                let to = match size {
                    8 => (here & !0xFFF).wrapping_add_signed(distance << 12),
                    _ => here.wrapping_add_signed(distance),
                };
                self.set(8, d, Value::Number(to));
            }
            2 => {
                let number = bits(word, 10, 12) << (bits(word, 22, 1) * 12);
                let operation = if what & 2 == 0 { Op::Add } else { Op::Subtract };
                let a = self.register_or_stack(size, n);
                let value = pair(operation, size, a, Value::Number(number.into()));
                match what & 1 {
                    0 => self.set_or_stack(size, d, value),
                    _ => self.set(size, d, value),
                }
            }
            4 => {
                let value = self.logic(word, size)?;
                match what {
                    3 => self.set(size, d, value),
                    _ => self.set_or_stack(size, d, value),
                }
            }
            5 => {
                let shift = bits(word, 21, 2) * 16;
                if shift >= u32::from(size) * 8 {
                    return None;
                }
                let number = u64::from(bits(word, 5, 16)) << shift;
                let value = match what {
                    0 => Value::Number(!number & mask(size)),
                    2 => Value::Number(number),
                    3 => {
                        let hole = Value::Number(!(0xFFFF << shift) & mask(size));
                        let rest = pair(Op::And, size, self.register(size, d), hole);
                        pair(Op::Or, size, rest, Value::Number(number))
                    }
                    _ => return None,
                };
                self.set(size, d, value);
            }
            6 => return self.bit_field(word, size),
            7 => {
                let (m, count) = (register_at(word, 16), bits(word, 10, 6));
                let all = u32::from(size) * 8;
                if what != 0 || count >= all || bits(word, 21, 1) == 1 {
                    return None;
                }
                let (upper, lower) = (self.register(size, n), self.register(size, m));
                let number = |number: u32| Value::Number(number.into());
                let value = match count {
                    0 => lower,
                    _ if n == m => pair(Op::RotateRight, size, lower, number(count)),
                    _ => {
                        let upper = pair(Op::ShiftLeft, size, upper, number(all - count));
                        let lower = pair(Op::ShiftRight, size, lower, number(count));
                        pair(Op::Or, size, upper, lower)
                    }
                };
                self.set(size, d, value);
            }
            _ => return None,
        }
        Some(())
    }

    /// Takes some bits out of a register, or puts some into it. Most shifts are also of this kind.
    fn bit_field(&mut self, word: u32, size: u8) -> Option<()> {
        use Operation as Op;
        let (d, n) = (register_at(word, 0), register_at(word, 5));
        let (turn, last) = (bits(word, 16, 6), bits(word, 10, 6));
        let all = u32::from(size) * 8;
        if turn >= all || last >= all || (bits(word, 22, 1) == 1) != (size == 8) {
            return None;
        }
        let what = bits(word, 29, 2);
        let source = self.register(size, n);
        let number = |number: u32| Value::Number(number.into());
        let only = |value, count| pair(Op::And, size, value, Value::Number(ones(count)));
        // Whole bytes at the start of the register.
        let part = match last {
            7 | 15 | 31 if last + 1 < all => Some(((last + 1) / 8) as u8),
            _ => None,
        };
        let value = match (what, last >= turn) {
            (0, true) if turn == 0 && part.is_some() => extend(part?, size, source),
            (0, true) => {
                let value = pair(Op::ShiftLeft, size, source, number(all - 1 - last));
                pair(
                    Op::SignedShiftRight,
                    size,
                    value,
                    number(all - 1 - last + turn),
                )
            }
            (0, false) => match part {
                Some(part) => {
                    let value = extend(part, size, source);
                    pair(Op::ShiftLeft, size, value, number(all - turn))
                }
                None => {
                    let value = pair(Op::ShiftLeft, size, source, number(all - 1 - last));
                    pair(Op::SignedShiftRight, size, value, number(turn - last - 1))
                }
            },
            (1, is_taken) => {
                let count = if is_taken { last - turn + 1 } else { last + 1 };
                let to = if is_taken { 0 } else { all - turn };
                let value = match is_taken {
                    true => pair(Op::ShiftRight, size, source, number(turn)),
                    false => source,
                };
                let value = pair(Op::ShiftLeft, size, only(value, count), number(to));
                let hole = Value::Number(!(ones(count) << to) & mask(size));
                pair(
                    Op::Or,
                    size,
                    pair(Op::And, size, self.register(size, d), hole),
                    value,
                )
            }
            (2, true) => match part {
                Some(part) if turn == 0 => cut(part, source),
                _ => {
                    let value = pair(Op::ShiftRight, size, source, number(turn));
                    match last + 1 == all {
                        true => value,
                        false => only(value, last - turn + 1),
                    }
                }
            },
            (2, false) => {
                // The upper bits fall out in any case.
                let value = match last + 1 == turn {
                    true => source,
                    false => only(source, last + 1),
                };
                pair(Op::ShiftLeft, size, value, number(all - turn))
            }
            _ => return None,
        };
        self.set(size, d, value);
        Some(())
    }

    fn with_registers(&mut self, word: u32) -> Option<()> {
        use Operation as Op;
        let size = if word >> 31 == 1 { 8 } else { 4 };
        let (d, n, m) = (
            register_at(word, 0),
            register_at(word, 5),
            register_at(word, 16),
        );
        let is_second = bits(word, 30, 1) == 1;
        let changes_flags = bits(word, 29, 1) == 1;
        match word >> 24 & 0x1F {
            0x0A => {
                let value = self.logic(word, size)?;
                self.set(size, d, value);
            }
            0x0B => {
                let operation = if is_second { Op::Subtract } else { Op::Add };
                if bits(word, 21, 1) == 0 {
                    let (a, b) = (self.register(size, n), self.shifted(word, size)?);
                    self.set(size, d, pair(operation, size, a, b));
                    return Some(());
                }
                if bits(word, 22, 2) != 0 || bits(word, 10, 3) > 4 {
                    return None;
                }
                let (a, b) = (self.register_or_stack(size, n), self.extended(word, size));
                let value = pair(operation, size, a, b);
                match changes_flags {
                    true => self.set(size, d, value),
                    false => self.set_or_stack(size, d, value),
                }
            }
            0x1B => return self.with_three(word, size),
            0x1A => match bits(word, 21, 3) {
                0 if bits(word, 10, 6) == 0 => {
                    let (a, b) = (self.register(size, n), self.register(size, m));
                    let carry = self.question(CARRY);
                    let value = match is_second {
                        false => {
                            let sum = pair(Op::Add, size, a, b);
                            pair(Op::Add, size, sum, carry)
                        }
                        true => {
                            let rest = pair(Op::Subtract, size, a, b);
                            pair(Op::Subtract, size, rest, opposite(carry))
                        }
                    };
                    self.set(size, d, value);
                }
                // Only the flags change.
                2 if changes_flags => {}
                4 if !changes_flags => {
                    let (a, b) = (self.register(size, n), self.register(size, m));
                    let question = self.question(bits(word, 12, 4));
                    let other = match (is_second, bits(word, 10, 2)) {
                        (false, 0) => b,
                        (false, 1) => pair(Op::Add, size, b, Value::Number(1)),
                        (true, 0) => pair(Op::Xor, size, b, Value::Number(mask(size))),
                        (true, 1) => pair(Op::Subtract, size, Value::Number(0), b),
                        _ => return None,
                    };
                    let value = match (&a, &other) {
                        (Value::Number(0), Value::Number(1)) => opposite(question),
                        _ if n == m => choose(opposite(question), other, a),
                        _ => choose(question, a, other),
                    };
                    self.set(size, d, value);
                }
                6 if !is_second => {
                    let (a, b) = (self.register(size, n), self.register(size, m));
                    let what = bits(word, 10, 6);
                    // The processor only looks at the lowest bits of the number of steps.
                    let most = Value::Number(if size == 8 { 0x3F } else { 0x1F });
                    let steps = || pair(Op::And, 1, cut(1, b.clone()), most.clone());
                    let value = match what {
                        2 => pair(Op::Divide, size, a, b),
                        3 => pair(Op::SignedDivide, size, a, b),
                        8 => pair(Op::ShiftLeft, size, a, steps()),
                        9 => pair(Op::ShiftRight, size, a, steps()),
                        10 => pair(Op::SignedShiftRight, size, a, steps()),
                        11 => pair(Op::RotateRight, size, a, steps()),
                        // Checksums. The first one is always short.
                        16..=23 => {
                            let (kind, length) = (["b", "h", "w", "x"], what as usize & 3);
                            let c = if what >= 20 { "c" } else { "" };
                            let text = format!("cpu::crc32{c}{}({{0}}, {{1}})", kind[length]);
                            let b = self.register(1 << length, m);
                            self.say(text, 4, vec![self.register(4, n), b], Some(d));
                            return Some(());
                        }
                        _ => return None,
                    };
                    self.set(size, d, value);
                }
                6 => {
                    let a = self.register(size, n);
                    if m == 1 {
                        // `pacia` and its relatives put a secret number into the unused bits of
                        // an address, and check it later. For the reader it is the same address.
                        return (size == 8 && bits(word, 10, 6) < 18).then_some(());
                    }
                    let text = match bits(word, 10, 11) {
                        0 => "{0}.reverse_bits()".to_string(),
                        1 => "{0}.swap_bytes_in_each_u16()".to_string(),
                        2 if size == 8 => "{0}.swap_bytes_in_each_u32()".to_string(),
                        2 | 3 => "{0}.swap_bytes()".to_string(),
                        4 => "{0}.leading_zeros()".to_string(),
                        5 => "{0}.leading_sign_bits()".to_string(),
                        _ => return None,
                    };
                    self.say(text, size, vec![a], Some(d));
                }
                _ => return None,
            },
            _ => return None,
        }
        Some(())
    }

    /// Multiplies two registers, and adds the result to a third one or takes it away.
    fn with_three(&mut self, word: u32, size: u8) -> Option<()> {
        use Operation as Op;
        let (n, m) = (register_at(word, 5), register_at(word, 16));
        let rest = register_at(word, 10);
        let what = bits(word, 21, 3);
        let value = match what {
            0 => pair(
                Op::Multiply,
                size,
                self.register(size, n),
                self.register(size, m),
            ),
            1 | 5 if size == 8 => {
                let long = |number| match what {
                    1 => extend(4, 8, self.register(4, number)),
                    _ => self.register(4, number),
                };
                pair(Op::Multiply, 8, long(n), long(m))
            }
            2 | 6 if size == 8 => {
                let operation = match what {
                    2 => Op::SignedMultiplyHigh,
                    _ => Op::MultiplyHigh,
                };
                let value = pair(operation, 8, self.register(8, n), self.register(8, m));
                self.set(8, register_at(word, 0), value);
                return Some(());
            }
            _ => return None,
        };
        let operation = match bits(word, 15, 1) {
            0 => Op::Add,
            _ => Op::Subtract,
        };
        let value = pair(operation, size, self.register(size, rest), value);
        self.set(size, register_at(word, 0), value);
        Some(())
    }

    /// Says in words what an instruction does with a register as its result.
    pub fn say(&mut self, text: String, size: u8, values: Vec<Value>, d: Option<u8>) {
        let result = match d {
            Some(LAST) => return,
            d => d.map(arm_place),
        };
        self.add(Action::Say {
            text,
            size,
            values,
            result,
            changes_memory: result.is_none(),
        });
    }

    pub fn say_large(&mut self, text: String, size: u8, values: Vec<Value>, d: u8) {
        self.add(Action::Say {
            text,
            size,
            values,
            result: Some(XMM0 + d),
            changes_memory: false,
        });
    }

    fn system(&mut self, word: u32) -> Option<()> {
        // Hints: `nop`, marks for a protection, and checks of the address in `x30`.
        if word & 0xFFFF_F01F == 0xD503_201F {
            return Some(());
        }
        // `mrs x0, tpidr_el0`: where the variables of this thread are.
        if word & 0xFFFF_FFE0 == 0xD53B_D040 {
            self.set(8, register_at(word, 0), register(FS));
            return Some(());
        }
        // `clrex` forgets what `load_exclusive` has noted.
        if word & 0xFFFF_F0FF == 0xD503_305F {
            self.say("cpu::clear_exclusive()".to_string(), 8, Vec::new(), None);
            return Some(());
        }
        // `dmb`, `dsb` and `isb`
        if word & 0xFFFF_F09F == 0xD503_309F {
            self.say("cpu::memory_fence()".to_string(), 8, Vec::new(), None);
            return Some(());
        }
        None
    }

    /// The place that a load or store uses, and the step that changes its register before or after.
    fn memory(&mut self, word: u32, here: u64) -> Option<()> {
        let is_large = bits(word, 26, 1) == 1;
        match bits(word, 27, 3) {
            1 if !is_large => self.at_once(word),
            3 if bits(word, 24, 2) == 0 => {
                let place = here.wrapping_add_signed(signed_bits(word, 5, 19) * 4);
                let what = bits(word, 30, 2);
                let t = register_at(word, 0);
                match (is_large, what) {
                    (false, 3) => {}
                    (false, 1) => {
                        let value = self.constant(8, place);
                        self.set(8, t, value);
                    }
                    (false, _) => {
                        let value = self.constant(4, place);
                        let size = if what == 2 { 8 } else { 4 };
                        self.set(size, t, extend_if(what == 2, 4, size, value));
                    }
                    (true, 0..=2) => {
                        let value = self.constant(4 << what, place);
                        self.set_large(4 << what, t, value);
                    }
                    _ => return None,
                }
                Some(())
            }
            5 => self.two_registers(word, is_large),
            7 => self.one_register(word, is_large),
            _ => None,
        }
    }

    /// What stands beside the code. Nothing can change it.
    fn constant(&self, size: u8, place: u64) -> Value {
        let address = place.checked_sub(self.program.header.image_base);
        let position = address
            .and_then(|address| u32::try_from(address).ok())
            .and_then(|address| self.program.layout.position_of(address));
        let bytes = &self.program.bytes;
        let number = position.and_then(|position| match size {
            4 => read_u32(bytes, position).map(u64::from),
            8 => read_u64(bytes, position),
            _ => None,
        });
        match number {
            Some(number) => Value::Number(number),
            None => read(size, Value::Number(place)),
        }
    }

    fn sum(&self, place: &Value, distance: i64) -> Value {
        let distance = Value::Number(distance as u64);
        pair(Operation::Add, 8, place.clone(), distance)
    }

    fn load(&mut self, size: u8, t: u8, place: Value, is_large: bool) {
        match is_large {
            true => self.set_large(size, t, read(size, place)),
            false => self.set(size, t, read(size, place)),
        }
    }

    fn store(&mut self, size: u8, t: u8, place: Value, is_large: bool) {
        let value = match is_large {
            true => self.large(size, t),
            false => self.register(size, t),
        };
        self.add(Action::Write { size, place, value });
    }

    fn two_registers(&mut self, word: u32, is_large: bool) -> Option<()> {
        let (t, second, n) = (
            register_at(word, 0),
            register_at(word, 10),
            register_at(word, 5),
        );
        let (what, is_load) = (bits(word, 30, 2), bits(word, 22, 1) == 1);
        let size: u8 = match (is_large, what) {
            (true, 0..=2) => 4 << what,
            (false, 0 | 1) => 4,
            (false, 2) => 8,
            _ => return None,
        };
        // `ldpsw` keeps the sign. Saving works differently there.
        let has_sign = !is_large && what == 1;
        if has_sign && !is_load {
            return None;
        }
        let distance = signed_bits(word, 15, 7) * i64::from(size);
        let base = self.register_or_stack(8, n);
        let way = bits(word, 23, 2);
        // The address of the second one is calculated before the first one is overwritten.
        let (first, next) = match way {
            1 => (base.clone(), self.sum(&base, size.into())),
            3 => (base.clone(), self.sum(&base, size.into())),
            _ => (
                self.sum(&base, distance),
                self.sum(&base, distance + i64::from(size)),
            ),
        };
        if way == 3 {
            self.set_or_stack(8, n, self.sum(&base, distance));
        }
        if is_load {
            let (mut parts, is_same) = (vec![(t, first), (second, next)], t == n && !is_large);
            if is_same {
                parts.reverse();
            }
            for (to, place) in parts {
                match has_sign {
                    true => {
                        let value = extend(4, 8, read(4, place));
                        self.set(8, to, value);
                    }
                    false => self.load(size, to, place, is_large),
                }
            }
        } else {
            self.store(size, t, first, is_large);
            self.store(size, second, next, is_large);
        }
        if way == 1 {
            self.set_or_stack(8, n, self.sum(&base, distance));
        }
        Some(())
    }

    fn one_register(&mut self, word: u32, is_large: bool) -> Option<()> {
        let (t, n) = (register_at(word, 0), register_at(word, 5));
        let (what, kind) = (bits(word, 22, 2), bits(word, 30, 2));
        let scale = match is_large {
            true if what >= 2 && kind != 0 => return None,
            true if what >= 2 => 4,
            _ => kind,
        };
        let size = 1_u8 << scale;
        let base = self.register_or_stack(8, n);
        let mut change = None;
        let place = if bits(word, 24, 1) == 1 {
            self.sum(&base, i64::from(bits(word, 10, 12)) << scale)
        } else if bits(word, 21, 1) == 0 {
            let distance = self.sum(&base, signed_bits(word, 12, 9));
            match bits(word, 10, 2) {
                1 => {
                    change = Some(distance);
                    base
                }
                3 => {
                    self.set_or_stack(8, n, distance);
                    base
                }
                _ => distance,
            }
        } else {
            match bits(word, 10, 2) {
                0 if !is_large => return self.change_at_once(word, size, base),
                2 => {}
                _ => return None,
            }
            let index = self.longer(register_at(word, 16), bits(word, 13, 3), 8);
            if bits(word, 14, 1) == 0 {
                return None;
            }
            let steps = Value::Number(1 << (scale * bits(word, 12, 1)));
            let index = pair(Operation::Multiply, 8, index, steps);
            pair(Operation::Add, 8, base, index)
        };
        match (is_large, what) {
            (_, 0) | (true, 2) => self.store(size, t, place, is_large),
            (_, 1) | (true, 3) => self.load(size, t, place, is_large),
            // `prfm` only says what will be needed soon.
            (false, 2) if kind == 3 => {
                self.say("cpu::prefetch({0})".to_string(), 8, vec![place], None);
            }
            (false, 2) => self.set(8, t, extend(size, 8, read(size, place))),
            (false, _) if kind < 2 => self.set(4, t, extend(size, 4, read(size, place))),
            _ => return None,
        }
        if let Some(value) = change {
            self.set_or_stack(8, n, value);
        }
        Some(())
    }

    /// Reads and changes a value in memory so that no other thread can come between.
    fn change_at_once(&mut self, word: u32, size: u8, place: Value) -> Option<()> {
        let (t, s) = (register_at(word, 0), register_at(word, 16));
        let name = match bits(word, 12, 4) {
            0 => "atomic_add",
            1 => "atomic_clear",
            2 => "atomic_xor",
            3 => "atomic_or",
            4 => "atomic_signed_max",
            5 => "atomic_signed_min",
            6 => "atomic_max",
            7 => "atomic_min",
            8 => "atomic_exchange",
            // `ldapr`
            12 if s == LAST => {
                self.set(size, t, read(size, place));
                return Some(());
            }
            _ => return None,
        };
        let result = (t != LAST).then(|| arm_place(t));
        self.add(Action::Do {
            name,
            size,
            values: vec![place, self.register(size, s)],
            result,
        });
        Some(())
    }

    /// Loads and stores that other threads must see in their order.
    fn at_once(&mut self, word: u32) -> Option<()> {
        if bits(word, 24, 2) != 0 {
            return None;
        }
        let size = 1_u8 << bits(word, 30, 2);
        let (t, s) = (register_at(word, 0), register_at(word, 16));
        let place = self.register_or_stack(8, register_at(word, 5));
        let is_load = bits(word, 22, 1) == 1;
        match (bits(word, 23, 1), bits(word, 21, 1)) {
            (1, 0) if is_load => self.load(size, t, place, false),
            (1, 0) => self.store(size, t, place, false),
            (1, 1) => {
                let values = vec![place, self.register(size, s), self.register(size, t)];
                self.add(Action::Do {
                    name: "atomic_compare_exchange",
                    size,
                    values,
                    result: (s != LAST).then(|| arm_place(s)),
                });
            }
            // These two belong together: the second one only writes if nobody else did since.
            (0, 0) if is_load => self.add(Action::Do {
                name: "load_exclusive",
                size,
                values: vec![place],
                result: (t != LAST).then(|| arm_place(t)),
            }),
            (0, 0) => {
                let text = format!("store_exclusive::<u{}>({{0}}, {{1}})", u32::from(size) * 8);
                let values = vec![place, self.register(size, t)];
                self.add(Action::Say {
                    text,
                    size: 4,
                    values,
                    result: (s != LAST).then(|| arm_place(s)),
                    changes_memory: true,
                });
            }
            _ => return None,
        }
        Some(())
    }

    /// Calculations with one decimal number in each register.
    fn decimal(&mut self, word: u32) -> Option<()> {
        use Operation as Op;
        let size: u8 = match bits(word, 22, 2) {
            0 => 4,
            1 => 8,
            _ => return None,
        };
        let (d, n, m) = (
            register_at(word, 0),
            register_at(word, 5),
            register_at(word, 16),
        );
        // `{s0}` shows the bits as an `f32`, and `{f0}` as an `f64`.
        let letter = if size == 4 { 's' } else { 'f' };
        if word >> 24 == 0x1F {
            let rest = register_at(word, 10);
            let (is_opposite, is_less) = (bits(word, 21, 1) == 1, bits(word, 15, 1) == 1);
            // `fmadd`, `fmsub`, `fnmadd` and `fnmsub`. They round only once.
            let product = if is_opposite == is_less { "" } else { "-" };
            let sum = if is_opposite { "-" } else { "" };
            let first = match product {
                "" => format!("{{{letter}0}}"),
                _ => format!("(-{{{letter}0}})"),
            };
            let text = format!("{first}.mul_add({{{letter}1}}, {sum}{{{letter}2}})");
            let values = [n, m, rest].map(|number| self.large(size, number)).to_vec();
            self.say_large(text, size, values, d);
            return Some(());
        }
        if word >> 24 & 0x7F != 0x1E || bits(word, 21, 1) == 0 {
            return None;
        }
        if bits(word, 10, 6) == 0 {
            return self.decimal_or_whole(word, size, letter);
        }
        if word >> 31 == 1 {
            return None;
        }
        let a = self.large(size, n);
        match bits(word, 10, 2) {
            // `fccmp` only changes the flags.
            1 => {}
            2 => {
                let b = self.large(size, m);
                let operation = match bits(word, 12, 4) {
                    0 => Op::DecimalMultiply,
                    1 => Op::DecimalDivide,
                    2 => Op::DecimalAdd,
                    3 => Op::DecimalSubtract,
                    8 => {
                        let product = pair(Op::DecimalMultiply, size, a, b);
                        let value = self.negative(size, product);
                        self.set_large(size, d, value);
                        return Some(());
                    }
                    what => {
                        let name = match what {
                            4 | 6 => "max",
                            5 | 7 => "min",
                            _ => return None,
                        };
                        let text = format!("{{{letter}0}}.{name}({{{letter}1}})");
                        self.say_large(text, size, vec![a, b], d);
                        return Some(());
                    }
                };
                self.set_large(size, d, pair(operation, size, a, b));
            }
            3 => {
                let question = self.question(bits(word, 12, 4));
                self.set_large(size, d, choose(question, a, self.large(size, m)));
            }
            _ if bits(word, 12, 1) == 1 => {
                let bits = decimal_number(bits(word, 13, 8), size);
                self.set_large(size, d, Value::Decimal { size, bits });
            }
            // `fcmp` only changes the flags.
            _ if bits(word, 13, 1) == 1 => {}
            _ if bits(word, 14, 1) == 1 => return self.decimal_alone(word, size, letter),
            _ => return None,
        }
        Some(())
    }

    fn negative(&self, size: u8, value: Value) -> Value {
        let sign = Value::Number(1 << (u32::from(size) * 8 - 1));
        pair(Operation::Xor, size, value, sign)
    }

    /// Calculations with only one number.
    fn decimal_alone(&mut self, word: u32, size: u8, letter: char) -> Option<()> {
        let d = register_at(word, 0);
        let a = self.large(size, register_at(word, 5));
        let other = 12 - size;
        let text = match bits(word, 15, 6) {
            0 => {
                self.set_large(size, d, a);
                return Some(());
            }
            1 => {
                let rest = Value::Number(mask(size) >> 1);
                self.set_large(size, d, pair(Operation::And, size, a, rest));
                return Some(());
            }
            2 => {
                let value = self.negative(size, a);
                self.set_large(size, d, value);
                return Some(());
            }
            3 => {
                self.set_large(size, d, convert(Conversion::Root, size, size, a));
                return Some(());
            }
            what @ (4 | 5) if (what == 5) == (other == 8) => {
                self.set_large(other, d, convert(Conversion::Length, size, other, a));
                return Some(());
            }
            8 | 14 | 15 => "round_ties_even",
            9 => "ceil",
            10 => "floor",
            11 => "trunc",
            12 => "round",
            _ => return None,
        };
        self.say_large(format!("{{{letter}0}}.{text}()"), size, vec![a], d);
        Some(())
    }

    /// Turns decimal numbers into whole ones and back.
    fn decimal_or_whole(&mut self, word: u32, size: u8, letter: char) -> Option<()> {
        let long = if word >> 31 == 1 { 8 } else { 4 };
        let (d, n) = (register_at(word, 0), register_at(word, 5));
        let (round, what) = (bits(word, 19, 2), bits(word, 16, 3));
        let whole = self.register(long, n);
        let decimal = self.large(size, n);
        let kind = u32::from(long) * 8;
        match (what, round) {
            // The bits stay the same.
            (6, 0) if long == size => self.set(size, d, decimal),
            (7, 0) if long == size => self.set_large(size, d, whole),
            (2, 0) => self.set_large(size, d, convert(Conversion::FromWhole, long, size, whole)),
            // Without a sign, 4 bytes are always a positive number of 8 bytes.
            (3, 0) if long == 4 => {
                let value = convert(Conversion::FromWhole, 8, size, whole);
                self.set_large(size, d, value);
            }
            (3, 0) => {
                let text = format!("{{0}} as f{}", u32::from(size) * 8);
                self.say_large(text, size, vec![whole], d);
            }
            (0, 3) => self.set(long, d, convert(Conversion::ToWhole, size, long, decimal)),
            (0 | 1 | 4 | 5, _) => {
                let sign = if what % 4 == 0 { 'i' } else { 'u' };
                let how = match (what, round) {
                    (4 | 5, 0) => ".round()",
                    (4 | 5, _) => return None,
                    (_, 0) => ".round_ties_even()",
                    (_, 1) => ".ceil()",
                    (_, 2) => ".floor()",
                    _ => "",
                };
                let cast = match sign {
                    'i' => format!("i{kind} as u{kind}"),
                    _ => format!("u{kind}"),
                };
                let text = format!("{{{letter}0}}{how} as {cast}");
                self.say(text, long, vec![decimal], Some(d));
            }
            _ => return None,
        }
        Some(())
    }

    /// Keeps an instruction as it is.
    fn raw(&mut self, word: u32, text: String) {
        let (reads, writes, changes_memory) = self.used(word);
        self.add(Action::Raw {
            text,
            reads,
            writes,
            changes_memory,
        });
    }
}

fn extend_if(has_sign: bool, from: u8, to: u8, value: Value) -> Value {
    match has_sign {
        true => extend(from, to, value),
        false => value,
    }
}

/// The decimal number that an instruction can hold in 8 bits: a sign, 3 bits that say how big it
/// is, and 4 bits behind the point.
pub fn decimal_number(number: u32, size: u8) -> u64 {
    let number = u64::from(number);
    let (sign, upper, rest) = (number >> 7, number >> 6 & 1, number & 0x3F);
    match size {
        4 => {
            let size_of_it = (upper ^ 1) << 7 | (upper * 0x1F) << 2;
            sign << 31 | size_of_it << 23 | rest << 19
        }
        _ => {
            let size_of_it = (upper ^ 1) << 10 | (upper * 0xFF) << 2;
            sign << 63 | size_of_it << 52 | rest << 48
        }
    }
}

fn flags_text(code: u32) -> String {
    const NAMES: [&str; 14] = [
        "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
    ];
    format!("flags({:?})", NAMES.get(code as usize).unwrap_or(&"al"))
}

#[cfg(test)]
mod tests {
    use crate::analysis::code::testing::arm_file;
    use crate::analysis::{Program, write_rust};

    fn rust(code: &[u32]) -> Vec<String> {
        let program = Program::read(arm_file(code)).unwrap();
        let lines = write_rust(&program, program.code.functions[0]);
        let lines = lines.iter();
        lines
            .map(|line| format!("{}{}", "    ".repeat(line.depth), line.text))
            .collect()
    }

    #[test]
    fn puts_calculations_together() {
        let code = [
            0x8B01_0C08, // add x8, x0, x1, lsl 3
            0xB940_1109, // ldr w9, [x8, 16]
            0x1218_1D29, // and w9, w9, 0xff00
            0xD344_2C0A, // ubfx x10, x0, 4, 8
            0x9340_7C2B, // sxtw x11, w1
            0x9B0A_2560, // madd x0, x11, x10, x9
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, x1: u64) -> u64 {",
            "    return (read::<u32>(x0 + (x1 << 3) + 0x10) & 0xff00) as u64 + w1 as i32 as u64 * (x0 >> 4 & 0xff);",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn chooses_between_two_values() {
        let code = [
            0x7100_281F, // cmp w0, 10
            0x1A82_B028, // csel w8, w1, w2, lt
            0x1A88_0500, // cinc w0, w8, ne
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(w0: u32, w1: u32, w2: u32) -> u32 {",
            "    w8 = if (w0 as i32) < 0xa { w1 } else { w2 };",
            "    return if w0 != 0xa { w8 + 1 } else { w8 };",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn two_questions_are_one() {
        let code = [
            0x7100_041F, // cmp w0, 1
            0x7A45_1820, // ccmp w1, 5, 0, ne
            0x5400_0068, // b.hi 1f
            0x5280_0020, // mov w0, 1
            0xD65F_03C0, // ret
            0x2A1F_03E0, // mov w0, wzr
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(w0: u32, w1: u32) -> u32 {",
            "    if (w0 != 1) & (w1 > 5) {",
            "        return 0;",
            "    }",
            "    return 1;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn asks_whether_a_sum_fits() {
        let code = [
            0xAB01_0008, // adds x8, x0, x1
            0x5400_0066, // b.vs 1f
            0xAA08_03E0, // mov x0, x8
            0xD65F_03C0, // ret
            0x9280_0000, // mov x0, -1
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, x1: u64) -> u64 {",
            "    x8 = x0 + x1;",
            "    if (x0 as i64).overflowing_add(x1 as i64).1 {",
            "        return 0xffffffffffffffff;",
            "    }",
            "    return x8;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn adds_numbers_of_16_bytes() {
        let code = [
            0xAB02_0000, // adds x0, x0, x2
            0xBA03_0021, // adcs x1, x1, x3
            0x1A9F_37E0, // cset w0, hs
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, x1: u64, x2: u64, x3: u64) -> u8 {",
            "    let is_1108 = !(((x1 + x3 + (x0 + x2 < x0) as u64) < x1) | (x0 + x2 < x0) & (x1 + x3 + (x0 + x2 < x0) as u64 == x1));",
            "    x1_2 = x1 + x3 + (x0 + x2 < x0) as u64;",
            "    return !is_1108;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn compares_numbers_of_16_bytes() {
        let code = [
            0xEB02_001F, // cmp x0, x2
            0xFA03_003F, // sbcs xzr, x1, x3
            0x1A9F_A7E0, // cset w0, lt
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, x1: u64, x2: u64, x3: u64) -> u8 {",
            "    return !((x1 as i64 > x3 as i64) | (x0 >= x2) & (x1 == x3));",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn finds_loops() {
        let code = [
            0x2A1F_03E8, // mov w8, wzr
            0x1200_0009, // and w9, w0, 1
            0x0B09_0108, // add w8, w8, w9
            0x5301_7C00, // lsr w0, w0, 1
            0x35FF_FFA0, // cbnz w0, 1b
            0x2A08_03E0, // mov w0, w8
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(w0: u32) -> u32 {",
            "    w8 = 0;",
            "    loop {",
            "        w8 += w0 & 1;",
            "        w0 >>= 1;",
            "        if w0 == 0 {",
            "            break;",
            "        }",
            "    }",
            "    return w8;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn asks_for_one_bit() {
        let code = [
            0x3628_0060, // tbz w0, 5, 1f
            0x5280_00E0, // mov w0, 7
            0xD65F_03C0, // ret
            0x5280_0120, // mov w0, 9
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(w0: u32) -> u32 {",
            "    if w0 & 0x20 == 0 {",
            "        return 9;",
            "    }",
            "    return 7;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn calculates_with_decimal_numbers() {
        let code = [
            0x1E61_0801, // fmul d1, d0, d1
            0x1E62_2820, // fadd d0, d1, d2
            0x1E78_0000, // fcvtzs w0, d0
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(d0: f64, d1: f64, d2: f64) {",
            "    d1_2 = d0 * d1;",
            "    d0_2 = d1_2 + d2;",
            "    return d0_2 as i32 as u32;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn shows_what_other_threads_must_not_interrupt() {
        let code = [
            0x885F_FC08, // ldaxr w8, [x0]
            0x0B01_0108, // add w8, w8, w1
            0x8809_FC08, // stlxr w9, w8, [x0]
            0x35FF_FFA9, // cbnz w9, 1b
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, w1: u32) -> u64 {",
            "    loop {",
            "        w8 = load_exclusive::<u32>(x0);",
            "        w9 = store_exclusive::<u32>(x0, w8 + w1);",
            "        if w9 == 0 {",
            "            break;",
            "        }",
            "    }",
            "    return x0;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn describes_several_numbers_at_once() {
        let code = [
            0x4F00_0421, // movi v1.4s, 1
            0x3DC0_0000, // ldr q0, [x0]
            0x4EA1_8400, // add v0.4s, v0.4s, v1.4s
            0x3D80_0000, // str q0, [x0]
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64) {",
            "    v1 = u32x4::splat(1);",
            "    v0 = read::<u32x4>(x0) + u32x4(v1);",
            "    write::<u128>(x0, v0);",
            "    return d0;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn goes_on_behind_an_unknown_instruction() {
        let code = [
            0x2518_E3E0, // ptrue p0.b
            0xA400_A000, // ld1b {{ z0.b }}, p0/z, [x0]
            0x5280_0060, // mov w0, 3
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, d0: u128) -> u32 {",
            "    asm!(\"unknown 0x2518e3e0\");",
            "    asm!(\"unknown 0xa400a000\");",
            "    return 3;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }

    #[test]
    fn leaves_out_saved_registers() {
        let code = [
            0xA9BE_7BFD, // stp x29, x30, [sp, -32]!
            0xA901_53F3, // stp x19, x20, [sp, 16]
            0xAA00_03F3, // mov x19, x0
            0xD63F_0020, // blr x1
            0x8B13_0000, // add x0, x0, x19
            0xA941_53F3, // ldp x19, x20, [sp, 16]
            0xA8C2_7BFD, // ldp x29, x30, [sp], 32
            0xD65F_03C0, // ret
        ];
        let expected = [
            "fn start(x0: u64, x1: u64) -> u64 {",
            "    x0_2 = call(x1)();",
            "    return x0_2 + x0;",
            "}",
        ];
        assert_eq!(rust(&code), expected);
    }
}
