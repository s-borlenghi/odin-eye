//! Translates calculations with decimal numbers (`f32` and `f64`) in the registers `xmm0` to
//! `xmm15`.
//!
//! Such a register has 16 bytes, and a decimal number only uses the first 4 or 8 of them. Most
//! instructions leave the rest as it is. To write `xmm0 = xmm0 + 2.5` it must be known that nobody
//! needs the rest, so this is found out first.

use iced_x86::{
    FlowControl, Instruction, InstructionInfoFactory, Mnemonic, OpAccess, OpKind, Register,
};

use super::lift::{Lifter, memory_size, place_of};
use super::value::*;
use crate::analysis::listing::Listing;

/// Registers that a function gives back as they were in 64-bit programs: `xmm6` to `xmm15`.
const KEPT: u16 = 0xFFC0;

/// The registers whose upper bytes are still needed. One bit for each register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needed {
    /// The bytes 4 to 7.
    after_4: u16,
    /// The bytes 8 to 15.
    after_8: u16,
}

impl Needed {
    pub const ALL: Needed = Needed {
        after_4: u16::MAX,
        after_8: u16::MAX,
    };
    const NOTHING: Needed = Needed {
        after_4: 0,
        after_8: 0,
    };

    /// Whether something behind the first `size` bytes is needed.
    fn is_behind(self, place: u8, size: u8) -> bool {
        let bit = 1 << (place - XMM0);
        self.after_8 & bit != 0 || size == 4 && self.after_4 & bit != 0
    }

    fn join(&mut self, other: Needed) {
        self.after_4 |= other.after_4;
        self.after_8 |= other.after_8;
    }

    fn forget(&mut self, bits: u16) {
        self.after_4 &= !bits;
        self.after_8 &= !bits;
    }

    /// Of `bits` the same is needed as of `like` until now.
    fn share(&mut self, bits: u16, like: u16) {
        if self.after_4 & like != 0 {
            self.after_4 |= bits;
        }
        if self.after_8 & like != 0 {
            self.after_8 |= bits;
        }
    }
}

/// What is needed after each instruction. Nothing if the function has no decimal numbers.
/// O(n) steps for n instructions, a few times if there are loops.
pub fn find_needed(
    listing: &Listing,
    instructions: &[Option<Instruction>],
    is_64_bit: bool,
) -> Vec<Needed> {
    let uses_large = |i: &Instruction| {
        (0..i.op_count()).any(|operand| {
            i.op_kind(operand) == OpKind::Register && i.op_register(operand).is_vector_register()
        })
    };
    if !instructions.iter().flatten().any(uses_large) {
        return Vec::new();
    }
    let mut infos = InstructionInfoFactory::new();
    let mut needed = vec![Needed::ALL; instructions.len()];
    let mut at_start = vec![Needed::NOTHING; listing.blocks.len()];
    let mut has_changed = true;
    while has_changed {
        has_changed = false;
        for (place, block) in listing.blocks.iter().enumerate().rev() {
            let mut now = Needed::NOTHING;
            if block.ways.is_empty() {
                // It is not known where a jump leads to.
                now = Needed::ALL;
            }
            block.ways.iter().for_each(|way| now.join(at_start[way.to]));
            for place in (block.first..block.end).rev() {
                needed[place] = now;
                if let Some(instruction) = &instructions[place] {
                    now = before(instruction, now, is_64_bit, &mut infos);
                }
            }
            has_changed |= at_start[place] != now;
            at_start[place] = now;
        }
    }
    needed
}

/// One of the registers `xmm0` to `xmm15`.
fn large(instruction: &Instruction, operand: u32) -> Option<u8> {
    let is_register =
        operand < instruction.op_count() && instruction.op_kind(operand) == OpKind::Register;
    let name = is_register.then(|| instruction.op_register(operand))?;
    let (place, _) = place_of(name).filter(|_| name.is_xmm())?;
    Some(place)
}

fn is_same(instruction: &Instruction) -> bool {
    instruction.op_count() == 2
        && instruction.op1_kind() == OpKind::Register
        && instruction.op0_register() == instruction.op1_register()
}

/// What is needed before an instruction, if `now` is needed after it.
fn before(
    instruction: &Instruction,
    mut now: Needed,
    is_64_bit: bool,
    infos: &mut InstructionInfoFactory,
) -> Needed {
    match instruction.flow_control() {
        FlowControl::Return => {
            return Needed {
                after_4: if is_64_bit { KEPT } else { 0 },
                after_8: if is_64_bit { KEPT } else { 0 },
            };
        }
        // Decimal arguments and results only use the first bytes.
        FlowControl::Call | FlowControl::IndirectCall => {
            now.forget(if is_64_bit { !KEPT } else { 0xFF });
            return now;
        }
        _ => {}
    }
    let bit = |operand| large(instruction, operand).map_or(0, |place| 1_u16 << (place - XMM0));
    let (to, from) = (bit(0), bit(1));
    match instruction.mnemonic() {
        _ if instruction.is_string_instruction() => {}
        Mnemonic::Addss | Mnemonic::Subss | Mnemonic::Mulss | Mnemonic::Divss => {}
        Mnemonic::Minss | Mnemonic::Maxss | Mnemonic::Sqrtss => {}
        Mnemonic::Comiss | Mnemonic::Ucomiss | Mnemonic::Cvtsi2ss | Mnemonic::Cvttss2si => {}
        Mnemonic::Cvtss2si => {}
        Mnemonic::Addsd | Mnemonic::Subsd | Mnemonic::Mulsd | Mnemonic::Divsd => {
            now.after_4 |= to | from;
        }
        Mnemonic::Minsd | Mnemonic::Maxsd | Mnemonic::Comisd | Mnemonic::Ucomisd => {
            now.after_4 |= to | from;
        }
        Mnemonic::Cvttsd2si | Mnemonic::Cvtsd2si | Mnemonic::Cvtsd2ss => now.after_4 |= from,
        Mnemonic::Vcvttss2si | Mnemonic::Vcvtss2si => {}
        Mnemonic::Vcvttsd2si | Mnemonic::Vcvtsd2si => now.after_4 |= from,
        Mnemonic::Vcomiss | Mnemonic::Vucomiss => {}
        Mnemonic::Vcomisd | Mnemonic::Vucomisd => now.after_4 |= to | from,
        Mnemonic::Vmovss | Mnemonic::Vmovsd if instruction.op_count() == 2 => {
            now.forget(to);
            if mnemonic_of(instruction) == Mnemonic::Movsd {
                now.after_4 |= from;
            }
        }
        // These take what they do not calculate from their second operand.
        _ if newer(instruction).is_some() => {
            let other = bit(2);
            let size = newer(instruction).map_or(8, |(_, size)| size);
            let is_rest = now.after_4 & to != 0 && size == 4;
            let is_second = now.after_8 & to != 0;
            now.forget(to);
            now.after_8 |= if is_second { from } else { 0 };
            now.after_4 |= if is_rest { from } else { 0 };
            now.after_4 |= reads_long(instruction, from, other);
        }
        Mnemonic::Cvtsi2sd | Mnemonic::Cvtss2sd => now.after_4 &= !to,
        Mnemonic::Sqrtsd => now.after_4 = now.after_4 & !to | from,
        Mnemonic::Movss | Mnemonic::Movsd if to != 0 && from == 0 => now.forget(to),
        Mnemonic::Movss | Mnemonic::Movd if to == 0 => {}
        Mnemonic::Movss => {}
        Mnemonic::Movsd => now.after_4 = now.after_4 & !to | from,
        Mnemonic::Movd => now.forget(to),
        Mnemonic::Movq => {
            now.forget(to);
            now.after_4 |= from;
        }
        Mnemonic::Movaps
        | Mnemonic::Movups
        | Mnemonic::Movapd
        | Mnemonic::Movupd
        | Mnemonic::Movdqa
        | Mnemonic::Movdqu
            if to != 0 && from != 0 =>
        {
            if to != from {
                now.share(from, to);
                now.forget(to);
            }
        }
        Mnemonic::Xorps | Mnemonic::Xorpd | Mnemonic::Pxor if is_same(instruction) => {
            now.forget(to);
        }
        mnemonic if bitwise(mnemonic).is_some() => now.share(from, to),
        // Two small numbers become two large ones.
        Mnemonic::Cvtps2pd | Mnemonic::Cvtdq2pd => {
            let is_second = now.after_8 & to != 0;
            now.forget(to);
            if is_second {
                now.after_4 |= from;
            }
        }
        Mnemonic::Cvtpd2ps => {
            let is_second = now.after_4 & to != 0;
            now.forget(to);
            now.after_4 |= from;
            if is_second {
                now.after_8 |= from;
            }
        }
        Mnemonic::Unpcklps => {
            let is_rest = now.after_8 & to != 0;
            now.forget(to);
            if is_rest {
                now.after_4 |= to | from;
            }
        }
        _ => {
            let (mut read, mut written) = (0, 0);
            for used in infos.info(instruction).used_registers() {
                let Some((place, _)) = place_of(used.register()) else {
                    continue;
                };
                if !(XMM0..FS).contains(&place) {
                    continue;
                }
                match used.access() {
                    OpAccess::Write => written |= 1 << (place - XMM0),
                    OpAccess::None | OpAccess::NoMemAccess => {}
                    _ => read |= 1 << (place - XMM0),
                }
            }
            now.forget(written);
            now.join(Needed {
                after_4: read,
                after_8: read,
            });
        }
    }
    now
}

/// The older instruction that does the same as a newer one with three operands.
fn mnemonic_of(instruction: &Instruction) -> Mnemonic {
    match instruction.mnemonic() {
        Mnemonic::Vaddss => Mnemonic::Addss,
        Mnemonic::Vsubss => Mnemonic::Subss,
        Mnemonic::Vmulss => Mnemonic::Mulss,
        Mnemonic::Vdivss => Mnemonic::Divss,
        Mnemonic::Vminss => Mnemonic::Minss,
        Mnemonic::Vmaxss => Mnemonic::Maxss,
        Mnemonic::Vsqrtss => Mnemonic::Sqrtss,
        Mnemonic::Vaddsd => Mnemonic::Addsd,
        Mnemonic::Vsubsd => Mnemonic::Subsd,
        Mnemonic::Vmulsd => Mnemonic::Mulsd,
        Mnemonic::Vdivsd => Mnemonic::Divsd,
        Mnemonic::Vminsd => Mnemonic::Minsd,
        Mnemonic::Vmaxsd => Mnemonic::Maxsd,
        Mnemonic::Vsqrtsd => Mnemonic::Sqrtsd,
        Mnemonic::Vcvtss2sd => Mnemonic::Cvtss2sd,
        Mnemonic::Vcvtsd2ss => Mnemonic::Cvtsd2ss,
        Mnemonic::Vcvtsi2ss => Mnemonic::Cvtsi2ss,
        Mnemonic::Vcvtsi2sd => Mnemonic::Cvtsi2sd,
        Mnemonic::Vmovss => Mnemonic::Movss,
        Mnemonic::Vmovsd => Mnemonic::Movsd,
        other => other,
    }
}

/// A newer instruction with three operands, and how long its result is.
fn newer(instruction: &Instruction) -> Option<(Mnemonic, u8)> {
    let old = mnemonic_of(instruction);
    if old == instruction.mnemonic() || instruction.op_count() != 3 {
        return None;
    }
    let size = match old {
        Mnemonic::Sqrtss | Mnemonic::Cvtsd2ss | Mnemonic::Cvtsi2ss | Mnemonic::Movss => 4,
        Mnemonic::Sqrtsd | Mnemonic::Cvtss2sd | Mnemonic::Cvtsi2sd | Mnemonic::Movsd => 8,
        _ => calculation(old)?.1,
    };
    Some((old, size))
}

/// The registers from which such an instruction reads 8 bytes.
fn reads_long(instruction: &Instruction, first: u16, second: u16) -> u16 {
    match newer(instruction).map(|(old, _)| old) {
        Some(Mnemonic::Sqrtsd | Mnemonic::Cvtsd2ss | Mnemonic::Movsd) => second,
        Some(old) if calculation(old).is_some_and(|(_, size)| size == 8) => first | second,
        _ => 0,
    }
}

fn bitwise(mnemonic: Mnemonic) -> Option<Operation> {
    Some(match mnemonic {
        Mnemonic::Xorps | Mnemonic::Xorpd | Mnemonic::Pxor => Operation::Xor,
        Mnemonic::Andps | Mnemonic::Andpd | Mnemonic::Pand => Operation::And,
        Mnemonic::Orps | Mnemonic::Orpd | Mnemonic::Por => Operation::Or,
        _ => return None,
    })
}

/// A calculation with two numbers, and how long they are.
fn calculation(mnemonic: Mnemonic) -> Option<(Operation, u8)> {
    use Operation as Op;
    Some(match mnemonic {
        Mnemonic::Addss => (Op::DecimalAdd, 4),
        Mnemonic::Subss => (Op::DecimalSubtract, 4),
        Mnemonic::Mulss => (Op::DecimalMultiply, 4),
        Mnemonic::Divss => (Op::DecimalDivide, 4),
        Mnemonic::Minss => (Op::DecimalLess, 4),
        Mnemonic::Maxss => (Op::DecimalGreater, 4),
        Mnemonic::Addsd => (Op::DecimalAdd, 8),
        Mnemonic::Subsd => (Op::DecimalSubtract, 8),
        Mnemonic::Mulsd => (Op::DecimalMultiply, 8),
        Mnemonic::Divsd => (Op::DecimalDivide, 8),
        Mnemonic::Minsd => (Op::DecimalLess, 8),
        Mnemonic::Maxsd => (Op::DecimalGreater, 8),
        _ => return None,
    })
}

impl Lifter<'_> {
    /// Adds the step of an instruction for decimal numbers. `None` if it is none, or not known.
    pub fn translate_decimal(&mut self, instruction: &Instruction) -> Option<()> {
        // `movsd` is also the name of an instruction that copies memory.
        if instruction.is_string_instruction() {
            return None;
        }
        if let Some((old, size)) = newer(instruction) {
            return self.translate_newer(instruction, old, size);
        }
        let mnemonic = instruction.mnemonic();
        let first = |size| self.decimal(instruction, 0, size);
        let second = |size| self.decimal(instruction, 1, size);
        if let Some((operation, size)) = calculation(mnemonic) {
            let (a, b) = (first(size)?, second(size)?);
            let value = pair(operation, size, a.clone(), b.clone());
            // The smaller or the larger one of both.
            let value = match operation.is_question() {
                true => choose(value, a, b),
                false => value,
            };
            return self.set_first(instruction, size, value);
        }
        let (size, value) = match mnemonic {
            _ if self.compared(instruction).is_some() => return Some(()),
            Mnemonic::Vmovss | Mnemonic::Vmovsd => {
                let size = if mnemonic == Mnemonic::Vmovss { 4 } else { 8 };
                let value = second(size)?;
                if instruction.op0_kind() == OpKind::Memory {
                    return self.store(instruction, value);
                }
                self.set(large(instruction, 0)?, value);
                return Some(());
            }
            Mnemonic::Movss | Mnemonic::Movsd | Mnemonic::Movlps | Mnemonic::Movlpd => {
                let size = if mnemonic == Mnemonic::Movss { 4 } else { 8 };
                let value = second(size)?;
                if instruction.op0_kind() == OpKind::Memory {
                    return self.store(instruction, value);
                }
                let clears = instruction.op1_kind() == OpKind::Memory
                    && matches!(mnemonic, Mnemonic::Movss | Mnemonic::Movsd);
                if clears {
                    let to = large(instruction, 0)?;
                    self.set(to, value);
                    return Some(());
                }
                (size, value)
            }
            Mnemonic::Movd | Mnemonic::Movq | Mnemonic::Vmovd | Mnemonic::Vmovq => {
                let is_short = matches!(mnemonic, Mnemonic::Movd | Mnemonic::Vmovd);
                let size = if is_short { 4 } else { 8 };
                let value = cut(size, self.value(instruction, 1)?);
                if let Some(to) = large(instruction, 0) {
                    self.set(to, value);
                    return Some(());
                }
                // There are also older registers with this name.
                large(instruction, 1)?;
                return self.store(instruction, value);
            }
            Mnemonic::Sqrtss => (4, convert(Conversion::Root, 4, 4, second(4)?)),
            Mnemonic::Sqrtsd => (8, convert(Conversion::Root, 8, 8, second(8)?)),
            Mnemonic::Cvtss2sd | Mnemonic::Cvtps2pd => {
                (8, convert(Conversion::Length, 4, 8, second(4)?))
            }
            Mnemonic::Cvtsd2ss => (4, convert(Conversion::Length, 8, 4, second(8)?)),
            Mnemonic::Cvtpd2ps => {
                // This one clears the rest.
                let to = large(instruction, 0)?;
                if self.needed.is_behind(to, 4) {
                    return None;
                }
                (4, convert(Conversion::Length, 8, 4, second(8)?))
            }
            Mnemonic::Cvtsi2ss | Mnemonic::Cvtsi2sd => {
                let from = match instruction.op1_kind() {
                    OpKind::Memory => memory_size(instruction)?,
                    _ => instruction.op1_register().size() as u8,
                };
                let size = if mnemonic == Mnemonic::Cvtsi2ss { 4 } else { 8 };
                let value = self.value(instruction, 1)?;
                (size, convert(Conversion::FromWhole, from, size, value))
            }
            Mnemonic::Cvtdq2ps | Mnemonic::Cvtdq2pd => {
                let size = if mnemonic == Mnemonic::Cvtdq2ps { 4 } else { 8 };
                let value = second(4)?;
                (size, convert(Conversion::FromWhole, 4, size, value))
            }
            Mnemonic::Cvttss2si
            | Mnemonic::Cvttsd2si
            | Mnemonic::Cvtss2si
            | Mnemonic::Cvtsd2si
            | Mnemonic::Vcvttss2si
            | Mnemonic::Vcvttsd2si
            | Mnemonic::Vcvtss2si
            | Mnemonic::Vcvtsd2si => {
                let (how, from) = match mnemonic {
                    Mnemonic::Cvttss2si | Mnemonic::Vcvttss2si => (Conversion::ToWhole, 4),
                    Mnemonic::Cvttsd2si | Mnemonic::Vcvttsd2si => (Conversion::ToWhole, 8),
                    Mnemonic::Cvtss2si | Mnemonic::Vcvtss2si => (Conversion::ToNearest, 4),
                    _ => (Conversion::ToNearest, 8),
                };
                let to = instruction.op0_register().size() as u8;
                let value = convert(how, from, to, second(from)?);
                return self.store(instruction, value);
            }
            // The first number stays where it is.
            Mnemonic::Unpcklps => {
                let to = large(instruction, 0)?;
                return (!self.needed.is_behind(to, 4)).then_some(());
            }
            _ => {
                let operation = bitwise(mnemonic)?;
                let to = large(instruction, 0)?;
                if is_same(instruction) {
                    return None;
                }
                let size = if self.needed.is_behind(to, 4) { 8 } else { 4 };
                // These work with all 16 bytes.
                if self.needed.is_behind(to, size) {
                    return None;
                }
                // Changes the sign, or the like.
                let mask = match second(size)? {
                    Value::Decimal { bits, .. } => Value::Number(bits),
                    value => value,
                };
                (size, pair(operation, size, first(size)?, mask))
            }
        };
        // Instructions for two or more numbers change all of them.
        let is_wide = matches!(
            mnemonic,
            Mnemonic::Cvtps2pd | Mnemonic::Cvtdq2pd | Mnemonic::Cvtdq2ps
        );
        if is_wide && self.needed.is_behind(large(instruction, 0)?, size) {
            return None;
        }
        self.set_first(instruction, size, value)
    }

    /// An instruction with three operands. `old`: the one that calculates the same with two.
    fn translate_newer(
        &mut self,
        instruction: &Instruction,
        old: Mnemonic,
        size: u8,
    ) -> Option<()> {
        let to = large(instruction, 0)?;
        let source = |size| self.decimal(instruction, 2, size);
        let value = match old {
            Mnemonic::Movss | Mnemonic::Movsd => source(size)?,
            Mnemonic::Sqrtss | Mnemonic::Sqrtsd => {
                convert(Conversion::Root, size, size, source(size)?)
            }
            Mnemonic::Cvtss2sd => convert(Conversion::Length, 4, 8, source(4)?),
            Mnemonic::Cvtsd2ss => convert(Conversion::Length, 8, 4, source(8)?),
            Mnemonic::Cvtsi2ss | Mnemonic::Cvtsi2sd => {
                let from = match instruction.op2_kind() {
                    OpKind::Memory => memory_size(instruction)?,
                    _ => instruction.op2_register().size() as u8,
                };
                let value = self.value(instruction, 2)?;
                convert(Conversion::FromWhole, from, size, value)
            }
            _ => {
                let (operation, _) = calculation(old)?;
                let (a, b) = (self.decimal(instruction, 1, size)?, source(size)?);
                let value = pair(operation, size, a.clone(), b.clone());
                match operation.is_question() {
                    true => choose(value, a, b),
                    false => value,
                }
            }
        };
        let value = match self.needed.is_behind(to, size) {
            true => insert(0, size, register(large(instruction, 1)?), value),
            false => value,
        };
        self.set(to, value);
        Some(())
    }

    /// Two decimal numbers that an instruction compares.
    pub fn compared(&self, instruction: &Instruction) -> Option<(u8, Value, Value)> {
        let size = match instruction.mnemonic() {
            Mnemonic::Comiss | Mnemonic::Ucomiss | Mnemonic::Vcomiss | Mnemonic::Vucomiss => 4,
            Mnemonic::Comisd | Mnemonic::Ucomisd | Mnemonic::Vcomisd | Mnemonic::Vucomisd => 8,
            Mnemonic::Fcomi | Mnemonic::Fcomip | Mnemonic::Fucomi | Mnemonic::Fucomip => {
                let (a, b) = self.floats_compared(instruction)?;
                return Some((8, a, b));
            }
            _ => return None,
        };
        let first = self.decimal(instruction, 0, size)?;
        Some((size, first, self.decimal(instruction, 1, size)?))
    }

    /// Puts a number into the first bytes of the first operand.
    fn set_first(&mut self, instruction: &Instruction, size: u8, value: Value) -> Option<()> {
        let to = large(instruction, 0)?;
        let value = match self.needed.is_behind(to, size) {
            true => insert(0, size, register(to), value),
            false => value,
        };
        self.set(to, value);
        Some(())
    }

    /// The decimal number in an operand.
    pub fn decimal(&self, instruction: &Instruction, operand: u32, size: u8) -> Option<Value> {
        if instruction.op_kind(operand) != OpKind::Memory {
            return large(instruction, operand).map(|place| cut(size, register(place)));
        }
        let place = self.place(instruction)?;
        Some(match self.constant(&place, size) {
            Some(bits) => Value::Decimal { size, bits },
            None => read(size, place),
        })
    }

    /// The number at an address that the program cannot change.
    fn constant(&self, place: &Value, size: u8) -> Option<u64> {
        let Value::Number(place) = *place else {
            return None;
        };
        let place = place.checked_sub(self.program.header.image_base)?;
        let first = u32::try_from(place).ok()?;
        let program = self.program;
        let bytes = program
            .layout
            .constant(&program.bytes, first, size.into())?;
        let bytes = bytes.iter().rev();
        Some(bytes.fold(0, |sum, &byte| sum << 8 | u64::from(byte)))
    }
}

/// Whether this is one of the registers that decimal numbers are in.
pub fn is_large(name: Register) -> bool {
    place_of(name).is_some_and(|(place, _)| (XMM0..FS).contains(&place))
}
