//! The instructions for decimal numbers, and for several numbers at once (SSE and SSE2).
//!
//! They give the same bits as a processor, also for results that are no number. Calculating with
//! `f32` and `f64` alone would not: Rust leaves open which "no number" comes out.

use iced_x86::{Mnemonic, OpKind};

use super::Step;
use super::memory::Fault;
use super::registers::{CARRY, PARITY, RESULT, ZERO};

/// How decimal numbers are rounded at the start of each program, and that mistakes are no crash.
const USUAL_CONTROL: u32 = 0x1F80;
/// The bits that say something else: another rounding, or that very small numbers are zero.
const UNUSUAL_CONTROL: u32 = 0xE040;

#[derive(Clone, Copy, PartialEq)]
enum Work {
    Add,
    Subtract,
    Multiply,
    Divide,
    Least,
    Most,
    Root,
}

/// How many numbers, and how long they are.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    OneShort,
    OneLong,
    Short,
    Long,
}

impl Step<'_> {
    pub(super) fn calculate_decimals(&mut self) -> Result<(), Fault> {
        use Mnemonic as M;
        let mnemonic = self.instruction.mnemonic();
        if let Some((work, shape)) = decimal_work(mnemonic) {
            return self.work(work, shape);
        }
        if self.instruction.op_count() == 0 || self.uses_old_registers() {
            return Err(Fault::Unknown);
        }
        match mnemonic {
            M::Movaps
            | M::Movapd
            | M::Movdqa
            | M::Movups
            | M::Movupd
            | M::Movdqu
            | M::Lddqu
            | M::Movntps
            | M::Movntpd
            | M::Movntdq => {
                let value = self.wide(1)?;
                self.write_wide(0, value)
            }
            M::Movss => self.move_one(32),
            M::Movsd => self.move_one(64),
            M::Movd | M::Movq => {
                // Everything above is zero afterwards.
                let value = part(self.any(1)?, 64, 0);
                match self.size_of(0) {
                    16 => self.write_wide(0, value),
                    _ => self.write(0, value as u64),
                }
            }
            M::Movhps | M::Movhpd | M::Movlps | M::Movlpd | M::Movhlps | M::Movlhps => {
                self.move_half()
            }
            M::Ucomiss | M::Comiss | M::Ucomisd | M::Comisd => {
                let (a, b) = (self.any(0)?, self.any(1)?);
                let (a, b) = match mnemonic {
                    M::Ucomiss | M::Comiss => (longer(a as u32), longer(b as u32)),
                    _ => (a as u64, b as u64),
                };
                let order = f64::from_bits(a).partial_cmp(&f64::from_bits(b));
                self.set(RESULT, false);
                self.set(ZERO, order.is_none_or(|order| order.is_eq()));
                self.set(CARRY, order.is_none_or(|order| order.is_lt()));
                self.set(PARITY, order.is_none());
                Ok(())
            }
            M::Cvtsi2sd | M::Cvtsi2ss => {
                let size = self.size_of(1);
                let value = self.read(1)?;
                let value = if size == 4 {
                    i64::from(value as i32)
                } else {
                    value as i64
                };
                let old = self.wide(0)?;
                let new = match mnemonic {
                    M::Cvtsi2sd => part(old, 64, 1) << 64 | u128::from((value as f64).to_bits()),
                    _ => old >> 32 << 32 | u128::from((value as f32).to_bits()),
                };
                self.write_wide(0, new)
            }
            M::Cvttsd2si | M::Cvtsd2si | M::Cvttss2si | M::Cvtss2si => {
                let value = self.any(1)?;
                let value = match mnemonic {
                    M::Cvttsd2si | M::Cvtsd2si => f64::from_bits(value as u64),
                    _ => f32::from_bits(value as u32).into(),
                };
                let value = match mnemonic {
                    M::Cvttsd2si | M::Cvttss2si => value.trunc(),
                    _ => value.round_ties_even(),
                };
                self.write(0, whole(value, self.size_of(0)))
            }
            M::Cvtss2sd => {
                let (old, value) = (self.wide(0)?, self.any(1)?);
                self.write_wide(0, old >> 64 << 64 | u128::from(longer(value as u32)))
            }
            M::Cvtsd2ss => {
                let (old, value) = (self.wide(0)?, self.any(1)?);
                self.write_wide(0, old >> 32 << 32 | u128::from(shorter(value as u64)))
            }
            M::Cvtps2pd => self.turn(64, 32, |value| longer(value as u32)),
            M::Cvtpd2ps => self.turn(32, 64, |value| shorter(value).into()),
            M::Cvtdq2pd => self.turn(64, 32, |value| f64::from(value as i32).to_bits()),
            M::Cvtdq2ps => self.turn(32, 32, |value| (value as i32 as f32).to_bits().into()),
            M::Cvttps2dq => self.turn(32, 32, |v| {
                whole(f32::from_bits(v as u32).trunc().into(), 4)
            }),
            M::Cvtps2dq => self.turn(32, 32, |v| {
                whole(f32::from_bits(v as u32).round_ties_even().into(), 4)
            }),
            M::Cvttpd2dq => self.turn(32, 64, |value| whole(f64::from_bits(value).trunc(), 4)),
            M::Cvtpd2dq => self.turn(32, 64, |value| {
                whole(f64::from_bits(value).round_ties_even(), 4)
            }),
            M::Cmpss | M::Cmpsd | M::Cmpps | M::Cmppd => self.compare(),
            M::Movmskps => self.top_bits(32),
            M::Movmskpd => self.top_bits(64),
            M::Pmovmskb => self.top_bits(8),
            M::Pshufd | M::Pshuflw | M::Pshufhw | M::Shufps | M::Shufpd => self.shuffle(),
            M::Pextrw => {
                let place = self.instruction.immediate8() as u32 % 8;
                let value = self.wide(1)?;
                self.write(0, part(value, 16, place) as u64)
            }
            M::Pinsrw => {
                let place = self.instruction.immediate8() as u32 % 8;
                let (old, new) = (self.wide(0)?, self.read(1)? & 0xFFFF);
                let old = old & !(0xFFFF << (place * 16));
                self.write_wide(0, old | u128::from(new) << (place * 16))
            }
            M::Psllw
            | M::Pslld
            | M::Psllq
            | M::Psrlw
            | M::Psrld
            | M::Psrlq
            | M::Psraw
            | M::Psrad
            | M::Pslldq
            | M::Psrldq => self.shift_parts(),
            M::Stmxcsr => self.write(0, USUAL_CONTROL.into()),
            M::Ldmxcsr => match self.read(0)? as u32 & UNUSUAL_CONTROL {
                0 => Ok(()),
                _ => Err(Fault::Unknown),
            },
            _ => {
                let (a, b) = (self.wide(0)?, self.any(1)?);
                let result = parts(mnemonic, a, b).ok_or(Fault::Unknown)?;
                self.write_wide(0, result)
            }
        }
    }

    /// The registers `mm0` to `mm7` and the ones of AVX are not known.
    fn uses_old_registers(&self) -> bool {
        let mut operands = 0..self.instruction.op_count();
        operands.any(|operand| {
            self.instruction.op_kind(operand) == OpKind::Register && {
                let register = self.instruction.op_register(operand);
                !register.is_xmm() && !register.is_gpr()
            }
        })
    }

    /// All 16 bytes of an operand.
    fn wide(&mut self, operand: u32) -> Result<u128, Fault> {
        match self.instruction.op_kind(operand) {
            OpKind::Register if !self.instruction.op_register(operand).is_xmm() => {
                Err(Fault::Unknown)
            }
            OpKind::Memory if self.size_of(operand) != 16 => Err(Fault::Unknown),
            _ => self.any(operand),
        }
    }

    /// An operand of any size. What is missing is zero.
    fn any(&mut self, operand: u32) -> Result<u128, Fault> {
        match self.instruction.op_kind(operand) {
            OpKind::Register => {
                let register = self.instruction.op_register(operand);
                match register.is_xmm() {
                    true => Ok(self.machine.registers.decimals[register.number() % 16]),
                    false => self.read(operand).map(u128::from),
                }
            }
            OpKind::Memory => {
                let address = self.address_of(operand)?;
                let size = self.size_of(operand);
                self.check_place(address, size)?;
                let mut bytes = [0; 16];
                let to = bytes.get_mut(..size).ok_or(Fault::Unknown)?;
                self.machine.memory.read(self.program, address, to)?;
                Ok(u128::from_le_bytes(bytes))
            }
            _ => Err(Fault::Unknown),
        }
    }

    fn write_wide(&mut self, operand: u32, value: u128) -> Result<(), Fault> {
        match self.instruction.op_kind(operand) {
            OpKind::Register if self.instruction.op_register(operand).is_xmm() => {
                let place = self.instruction.op_register(operand).number() % 16;
                self.machine.registers.decimals[place] = value;
                Ok(())
            }
            OpKind::Memory => {
                let address = self.address_of(operand)?;
                let size = self.size_of(operand);
                self.check_place(address, size)?;
                let bytes = value.to_le_bytes();
                let bytes = bytes.get(..size).ok_or(Fault::Unknown)?;
                self.machine.memory.write(self.program, address, bytes)
            }
            _ => Err(Fault::Unknown),
        }
    }

    /// Most instructions for 16 bytes crash if the address cannot be divided by 16.
    fn check_place(&self, address: u64, size: usize) -> Result<(), Fault> {
        let is_free = matches!(
            self.instruction.mnemonic(),
            Mnemonic::Movups | Mnemonic::Movupd | Mnemonic::Movdqu | Mnemonic::Lddqu
        );
        match size == 16 && !is_free && !address.is_multiple_of(16) {
            true => Err(Fault::Alignment { address }),
            false => Ok(()),
        }
    }

    /// From memory the rest becomes zero, from another register it stays.
    fn move_one(&mut self, bits: u32) -> Result<(), Fault> {
        let value = self.any(1)?;
        let is_between_registers = self.instruction.op0_kind() == OpKind::Register
            && self.instruction.op1_kind() == OpKind::Register;
        let value = match is_between_registers {
            true => self.wide(0)? >> bits << bits | part(value, bits, 0),
            false => value,
        };
        self.write_wide(0, value)
    }

    fn move_half(&mut self) -> Result<(), Fault> {
        use Mnemonic as M;
        let mnemonic = self.instruction.mnemonic();
        let new = self.any(1)?;
        let is_upper = matches!(mnemonic, M::Movhps | M::Movhpd);
        if self.instruction.op0_kind() == OpKind::Memory {
            return self.write(0, part(new, 64, is_upper.into()) as u64);
        }
        let old = self.wide(0)?;
        self.write_wide(
            0,
            match mnemonic {
                M::Movhlps => old >> 64 << 64 | new >> 64,
                M::Movhps | M::Movhpd | M::Movlhps => part(old, 64, 0) | new << 64,
                _ => old >> 64 << 64 | part(new, 64, 0),
            },
        )
    }

    fn work(&mut self, work: Work, shape: Shape) -> Result<(), Fault> {
        let (old, new) = (self.wide(0)?, self.any(1)?);
        let result = match shape {
            Shape::OneShort => old >> 32 << 32 | u128::from(short(work, old as u32, new as u32)),
            Shape::OneLong => old >> 64 << 64 | u128::from(long(work, old as u64, new as u64)),
            Shape::Short => each(old, new, 32, |a, b| short(work, a as u32, b as u32).into()),
            Shape::Long => each(old, new, 64, |a, b| long(work, a, b)),
        };
        self.write_wide(0, result)
    }

    /// Makes other numbers out of as many as there is room for. The rest becomes zero.
    fn turn(&mut self, to: u32, from: u32, work: impl Fn(u64) -> u64) -> Result<(), Fault> {
        let value = self.any(1)?;
        let places = 0..128 / to.max(from);
        let result = places.fold(0, |all, place| {
            let new = work(part(value, from, place) as u64);
            all | part(new.into(), to, 0) << (place * to)
        });
        self.write_wide(0, result)
    }

    fn compare(&mut self) -> Result<(), Fault> {
        let mnemonic = self.instruction.mnemonic();
        let question = self.instruction.immediate8();
        let (old, new) = (self.wide(0)?, self.any(1)?);
        let is_short = matches!(mnemonic, Mnemonic::Cmpss | Mnemonic::Cmpps);
        let bits = if is_short { 32 } else { 64 };
        let all = each(old, new, bits, |a, b| {
            let number = |value: u64| match is_short {
                true => f64::from(f32::from_bits(value as u32)),
                false => f64::from_bits(value),
            };
            let (a, b) = (number(a), number(b));
            let is_true = match question & 3 {
                0 => a == b,
                1 => a < b,
                2 => a <= b,
                _ => a.is_nan() || b.is_nan(),
            };
            // The other four ask for the opposite.
            if is_true != (question & 4 != 0) {
                u64::MAX
            } else {
                0
            }
        });
        self.write_wide(
            0,
            match mnemonic {
                Mnemonic::Cmpss | Mnemonic::Cmpsd => old >> bits << bits | part(all, bits, 0),
                _ => all,
            },
        )
    }

    /// The highest bit of each part, one after the other.
    fn top_bits(&mut self, bits: u32) -> Result<(), Fault> {
        let value = self.wide(1)?;
        let places = 0..128 / bits;
        let result = places.fold(0, |all, place| {
            all | (part(value, bits, place) as u64 >> (bits - 1)) << place
        });
        self.write(0, result)
    }

    fn shuffle(&mut self) -> Result<(), Fault> {
        let order = u32::from(self.instruction.immediate8());
        let new = self.wide(1)?;
        // Four parts of `bits`, each from the place that two bits of the order say.
        let four = |from: u128, bits: u32| {
            (0..4).fold(0, |all, place| {
                all | part(from, bits, order >> (place * 2) & 3) << (place * bits)
            })
        };
        let result = match self.instruction.mnemonic() {
            Mnemonic::Pshufd => four(new, 32),
            Mnemonic::Pshuflw => new >> 64 << 64 | four(part(new, 64, 0), 16),
            Mnemonic::Pshufhw => part(new, 64, 0) | four(new >> 64, 16) << 64,
            Mnemonic::Shufps => {
                let old = self.wide(0)?;
                part(four(old, 32), 64, 0) | four(new, 32) >> 64 << 64
            }
            _ => {
                let old = self.wide(0)?;
                part(old, 64, order & 1) | part(new, 64, order >> 1 & 1) << 64
            }
        };
        self.write_wide(0, result)
    }

    fn shift_parts(&mut self) -> Result<(), Fault> {
        use Mnemonic as M;
        let mnemonic = self.instruction.mnemonic();
        let count = match self.instruction.op1_kind() {
            OpKind::Immediate8 => self.instruction.immediate8().into(),
            _ => self.wide(1)? as u64,
        };
        let value = self.wide(0)?;
        let bits = match mnemonic {
            M::Pslldq | M::Psrldq => {
                let count = count as u32 * 8;
                let result = match mnemonic {
                    M::Pslldq => value.checked_shl(count),
                    _ => value.checked_shr(count),
                };
                return self.write_wide(0, result.unwrap_or(0));
            }
            M::Psllw | M::Psrlw | M::Psraw => 16,
            M::Pslld | M::Psrld | M::Psrad => 32,
            _ => 64,
        };
        let result = each(value, 0, bits, |part, _| match mnemonic {
            M::Psraw | M::Psrad => {
                let count = count.min(u64::from(bits) - 1);
                (with_sign(part, bits) >> count) as u64
            }
            _ if count >= bits.into() => 0,
            M::Psllw | M::Pslld | M::Psllq => part << count,
            _ => part >> count,
        });
        self.write_wide(0, result)
    }
}

fn decimal_work(mnemonic: Mnemonic) -> Option<(Work, Shape)> {
    use Mnemonic as M;
    use Shape::{Long, OneLong, OneShort, Short};
    Some(match mnemonic {
        M::Addss => (Work::Add, OneShort),
        M::Addsd => (Work::Add, OneLong),
        M::Addps => (Work::Add, Short),
        M::Addpd => (Work::Add, Long),
        M::Subss => (Work::Subtract, OneShort),
        M::Subsd => (Work::Subtract, OneLong),
        M::Subps => (Work::Subtract, Short),
        M::Subpd => (Work::Subtract, Long),
        M::Mulss => (Work::Multiply, OneShort),
        M::Mulsd => (Work::Multiply, OneLong),
        M::Mulps => (Work::Multiply, Short),
        M::Mulpd => (Work::Multiply, Long),
        M::Divss => (Work::Divide, OneShort),
        M::Divsd => (Work::Divide, OneLong),
        M::Divps => (Work::Divide, Short),
        M::Divpd => (Work::Divide, Long),
        M::Minss => (Work::Least, OneShort),
        M::Minsd => (Work::Least, OneLong),
        M::Minps => (Work::Least, Short),
        M::Minpd => (Work::Least, Long),
        M::Maxss => (Work::Most, OneShort),
        M::Maxsd => (Work::Most, OneLong),
        M::Maxps => (Work::Most, Short),
        M::Maxpd => (Work::Most, Long),
        M::Sqrtss => (Work::Root, OneShort),
        M::Sqrtsd => (Work::Root, OneLong),
        M::Sqrtps => (Work::Root, Short),
        M::Sqrtpd => (Work::Root, Long),
        _ => return None,
    })
}

/// The instructions that do the same with each part of two values.
fn parts(mnemonic: Mnemonic, a: u128, b: u128) -> Option<u128> {
    use Mnemonic as M;
    let all = |bits, work: fn(u64, u64) -> u64| each(a, b, bits, work);
    // With signs, and the result as near as it fits.
    let near = |bits: u32, work: fn(i64, i64) -> i64| {
        let most = (1_i64 << (bits - 1)) - 1;
        each(a, b, bits, |a, b| {
            work(with_sign(a, bits), with_sign(b, bits)).clamp(-most - 1, most) as u64
        })
    };
    let yes = |bits: u32, question: fn(i64, i64) -> bool| {
        each(a, b, bits, |a, b| {
            if question(with_sign(a, bits), with_sign(b, bits)) {
                u64::MAX
            } else {
                0
            }
        })
    };
    Some(match mnemonic {
        M::Pxor | M::Xorps | M::Xorpd => a ^ b,
        M::Por | M::Orps | M::Orpd => a | b,
        M::Pand | M::Andps | M::Andpd => a & b,
        M::Pandn | M::Andnps | M::Andnpd => !a & b,
        M::Paddb => all(8, u64::wrapping_add),
        M::Paddw => all(16, u64::wrapping_add),
        M::Paddd => all(32, u64::wrapping_add),
        M::Paddq => all(64, u64::wrapping_add),
        M::Psubb => all(8, u64::wrapping_sub),
        M::Psubw => all(16, u64::wrapping_sub),
        M::Psubd => all(32, u64::wrapping_sub),
        M::Psubq => all(64, u64::wrapping_sub),
        M::Paddusb => all(8, |a, b| (a + b).min(0xFF)),
        M::Paddusw => all(16, |a, b| (a + b).min(0xFFFF)),
        M::Psubusb => all(8, u64::saturating_sub),
        M::Psubusw => all(16, u64::saturating_sub),
        M::Paddsb => near(8, |a, b| a + b),
        M::Paddsw => near(16, |a, b| a + b),
        M::Psubsb => near(8, |a, b| a - b),
        M::Psubsw => near(16, |a, b| a - b),
        M::Pminub => all(8, u64::min),
        M::Pmaxub => all(8, u64::max),
        M::Pminsw => near(16, i64::min),
        M::Pmaxsw => near(16, i64::max),
        M::Pavgb => all(8, |a, b| (a + b + 1) >> 1),
        M::Pavgw => all(16, |a, b| (a + b + 1) >> 1),
        M::Pcmpeqb => yes(8, |a, b| a == b),
        M::Pcmpeqw => yes(16, |a, b| a == b),
        M::Pcmpeqd => yes(32, |a, b| a == b),
        M::Pcmpgtb => yes(8, |a, b| a > b),
        M::Pcmpgtw => yes(16, |a, b| a > b),
        M::Pcmpgtd => yes(32, |a, b| a > b),
        M::Pmullw => all(16, u64::wrapping_mul),
        M::Pmulhuw => all(16, |a, b| (a * b) >> 16),
        M::Pmulhw => each(a, b, 16, |a, b| {
            ((with_sign(a, 16) * with_sign(b, 16)) >> 16) as u64
        }),
        M::Pmuludq => all(64, |a, b| u64::from(a as u32) * u64::from(b as u32)),
        M::Pmaddwd => each(a, b, 32, |a, b| {
            let product =
                |at: u32| with_sign(a >> at & 0xFFFF, 16) * with_sign(b >> at & 0xFFFF, 16);
            (product(0) + product(16)) as u64
        }),
        M::Psadbw => each(a, b, 64, |a, b| {
            let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
            a.into_iter()
                .zip(b)
                .map(|(a, b)| u64::from(a.abs_diff(b)))
                .sum()
        }),
        M::Punpcklbw => mix(a, b, 8),
        M::Punpcklwd => mix(a, b, 16),
        M::Punpckldq | M::Unpcklps => mix(a, b, 32),
        M::Punpcklqdq | M::Unpcklpd => mix(a, b, 64),
        M::Punpckhbw => mix(a >> 64, b >> 64, 8),
        M::Punpckhwd => mix(a >> 64, b >> 64, 16),
        M::Punpckhdq | M::Unpckhps => mix(a >> 64, b >> 64, 32),
        M::Punpckhqdq | M::Unpckhpd => mix(a >> 64, b >> 64, 64),
        M::Packsswb => pack(a, b, 16, -0x80, 0x7F),
        M::Packuswb => pack(a, b, 16, 0, 0xFF),
        M::Packssdw => pack(a, b, 32, -0x8000, 0x7FFF),
        _ => return None,
    })
}

/// One part of a value, counted from the lowest.
fn part(value: u128, bits: u32, place: u32) -> u128 {
    value >> (place * bits) & (u128::MAX >> (128 - bits))
}

/// Does the same with each part.
fn each(a: u128, b: u128, bits: u32, work: impl Fn(u64, u64) -> u64) -> u128 {
    (0..128 / bits).fold(0, |all, place| {
        let result = work(part(a, bits, place) as u64, part(b, bits, place) as u64);
        all | part(result.into(), bits, 0) << (place * bits)
    })
}

/// One part of each in turn, from the lower halves.
fn mix(a: u128, b: u128, bits: u32) -> u128 {
    (0..64 / bits).fold(0, |all, place| {
        let both = part(a, bits, place) | part(b, bits, place) << bits;
        all | both << (place * bits * 2)
    })
}

/// Makes each part half as long, as near as it fits. First those of `a`, then those of `b`.
fn pack(a: u128, b: u128, bits: u32, least: i64, most: i64) -> u128 {
    let half = |value: u128| {
        (0..128 / bits).fold(0, |all, place| {
            let number = with_sign(part(value, bits, place) as u64, bits).clamp(least, most);
            all | part(number as u64 as u128, bits / 2, 0) << (place * bits / 2)
        })
    };
    half(a) | half(b) << 64
}

fn with_sign(value: u64, bits: u32) -> i64 {
    (value << (64 - bits)) as i64 >> (64 - bits)
}

/// A whole number, or the one with only the highest bit if it does not fit.
fn whole(value: f64, size: usize) -> u64 {
    let limit = if size == 8 {
        2_f64.powi(63)
    } else {
        2_f64.powi(31)
    };
    match value >= -limit && value < limit {
        true => value as i64 as u64,
        false if size == 8 => 1 << 63,
        false => 1 << 31,
    }
}

// "No number" keeps its bits, but is marked as noticed. The one that comes out of a wrong
// calculation is negative.
const NOTICED: u32 = 1 << 22;
const NOTICED_LONG: u64 = 1 << 51;
const NO_NUMBER: u32 = 0xFFC0_0000;
const NO_NUMBER_LONG: u64 = 0xFFF8_0000_0000_0000;

fn longer(bits: u32) -> u64 {
    let value = f32::from_bits(bits);
    if !value.is_nan() {
        return f64::from(value).to_bits();
    }
    let sign = u64::from(bits >> 31) << 63;
    sign | 0x7FF0_0000_0000_0000 | NOTICED_LONG | u64::from(bits & 0x7F_FFFF) << 29
}

fn shorter(bits: u64) -> u32 {
    let value = f64::from_bits(bits);
    if !value.is_nan() {
        return (value as f32).to_bits();
    }
    (bits >> 63 << 31) as u32 | 0x7F80_0000 | NOTICED | (bits >> 29) as u32 & 0x7F_FFFF
}

fn short(work: Work, old: u32, new: u32) -> u32 {
    let (a, b) = (f32::from_bits(old), f32::from_bits(new));
    let result = match work {
        Work::Least => return if a < b { old } else { new },
        Work::Most => return if a > b { old } else { new },
        Work::Root if b.is_nan() => return new | NOTICED,
        Work::Root => b.sqrt(),
        _ if a.is_nan() => return old | NOTICED,
        _ if b.is_nan() => return new | NOTICED,
        Work::Add => a + b,
        Work::Subtract => a - b,
        Work::Multiply => a * b,
        Work::Divide => a / b,
    };
    if result.is_nan() {
        NO_NUMBER
    } else {
        result.to_bits()
    }
}

fn long(work: Work, old: u64, new: u64) -> u64 {
    let (a, b) = (f64::from_bits(old), f64::from_bits(new));
    let result = match work {
        Work::Least => return if a < b { old } else { new },
        Work::Most => return if a > b { old } else { new },
        Work::Root if b.is_nan() => return new | NOTICED_LONG,
        Work::Root => b.sqrt(),
        _ if a.is_nan() => return old | NOTICED_LONG,
        _ if b.is_nan() => return new | NOTICED_LONG,
        Work::Add => a + b,
        Work::Subtract => a - b,
        Work::Multiply => a * b,
        Work::Divide => a / b,
    };
    if result.is_nan() {
        NO_NUMBER_LONG
    } else {
        result.to_bits()
    }
}
