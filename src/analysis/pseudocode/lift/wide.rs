//! Describes instructions that work with several numbers at once, as in `addps xmm0, xmm1`.
//!
//! There is no calculation for them: nothing is simplified inside. But the line says in Rust what
//! they do, and the values that go in and come out are followed like all others. `f32x4(xmm0)`
//! means: the bytes of `xmm0`, seen as four `f32`. What has no better words becomes
//! `cpu::name(values)`.

use std::fmt::Write;

use iced_x86::{EncodingKind, Instruction, Mnemonic, OpAccess, OpKind, Register};

use super::{Action, Lifter, memory_size, place_of};
use crate::analysis::pseudocode::value::*;

/// The text of a line while it is made. Each `{number}` in it stands for a value.
struct Line<'a, 'b> {
    lifter: &'a Lifter<'b>,
    instruction: &'a Instruction,
    values: Vec<Value>,
}

/// A register with several numbers, and how many bytes it has.
fn wide_register(name: Register) -> Option<(u8, usize)> {
    let (place, _) = place_of(name)?;
    let is_wide = name.is_xmm() || name.is_ymm() || name.is_mm();
    is_wide.then(|| (place, name.size()))
}

/// `f32x4` for `f32` and 16 bytes.
fn lanes(kind: &str, size: usize) -> String {
    let bits: usize = kind[1..].parse().unwrap_or(128);
    format!("{kind}x{}", size * 8 / bits)
}

/// The bytes of a constant as numbers of a kind.
pub fn constant_text(kind: &str, bytes: &[u8]) -> String {
    let size = (kind[1..].parse().unwrap_or(128) / 8).clamp(1, bytes.len());
    let number = |part: &[u8]| {
        let bits = part
            .iter()
            .rev()
            .fold(0_u128, |sum, &byte| sum << 8 | u128::from(byte));
        match kind {
            "f32" => format!("{:?}", f32::from_bits(bits as u32)),
            "f64" => format!("{:?}", f64::from_bits(bits as u64)),
            _ if kind.starts_with('i') => signed(size as u8, bits as u64).to_string(),
            _ if bits < 10 => bits.to_string(),
            _ => format!("{bits:#x}"),
        }
    };
    let numbers: Vec<String> = bytes.chunks(size).map(number).collect();
    let name = lanes(kind, bytes.len());
    match numbers.iter().all(|number| *number == numbers[0]) {
        true => format!("{name}::splat({})", numbers[0]),
        false => format!("{name}([{}])", numbers.join(", ")),
    }
}

impl Line<'_, '_> {
    fn size(&self, operand: u32) -> usize {
        match self.instruction.op_kind(operand) {
            OpKind::Register => self.instruction.op_register(operand).size(),
            _ => self.instruction.memory_size().size(),
        }
    }

    /// The `{number}` of a value.
    fn add(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("{{{}}}", self.values.len() - 1)
    }

    fn constant(&self, size: usize) -> Option<Vec<u8>> {
        let Value::Number(place) = self.lifter.place(self.instruction)? else {
            return None;
        };
        let program = self.lifter.program;
        let first = place.checked_sub(program.header.image_base)?;
        let first = u32::try_from(first).ok()?;
        let parts = (0..size).step_by(8).map(|start| {
            let length = (size - start).min(8);
            let first = first.checked_add(start as u32)?;
            let bytes = program
                .layout
                .constant(&program.bytes, first, length as u32)?;
            Some(bytes.to_vec())
        });
        Some(parts.collect::<Option<Vec<_>>>()?.concat())
    }

    /// An operand as it is, without saying what stands in it.
    fn plain(&mut self, operand: u32) -> Option<String> {
        match self.instruction.op_kind(operand) {
            OpKind::Register => {
                let name = self.instruction.op_register(operand);
                if let Some((place, size)) = wide_register(name) {
                    let text = self.add(register(place));
                    return Some(match size {
                        32 => text.replace('{', "{y"),
                        _ => text,
                    });
                }
                let value = self.lifter.value(self.instruction, operand)?;
                Some(self.add(value))
            }
            OpKind::Memory => {
                let size = self.size(operand);
                if let Some(bytes) = self.constant(size).filter(|_| size >= 16) {
                    let bytes = bytes.iter().rev();
                    let number = bytes.fold(String::new(), |mut text, byte| {
                        let _ = write!(text, "{byte:02x}");
                        text
                    });
                    let number = number.trim_start_matches('0');
                    return Some(match number {
                        "" => "0".to_string(),
                        number => format!("0x{number}"),
                    });
                }
                if size == 32 {
                    let place = self.lifter.place(self.instruction)?;
                    return Some(format!("read::<u256>({})", self.add(place)));
                }
                let value = self.lifter.value(self.instruction, operand)?;
                Some(self.add(value))
            }
            OpKind::Immediate8 => Some(self.instruction.immediate8().to_string()),
            _ => None,
        }
    }

    /// An operand seen as several numbers of a kind, such as `f32`.
    fn seen_as(&mut self, kind: &str, operand: u32) -> Option<String> {
        let size = self.size(operand);
        let name = lanes(kind, size);
        if self.instruction.op_kind(operand) == OpKind::Memory {
            if let Some(bytes) = self.constant(size) {
                return Some(constant_text(kind, &bytes));
            }
            if size == 32 {
                let place = self.lifter.place(self.instruction)?;
                return Some(format!("read::<{name}>({})", self.add(place)));
            }
            if size.to_string() == kind[1..].parse::<usize>().ok().map(|b| b / 8)?.to_string() {
                // One number alone.
                let value = self.lifter.value(self.instruction, operand)?;
                let text = self.add(value);
                return Some(match kind {
                    "f32" => text.replace('{', "{s"),
                    "f64" => text.replace('{', "{f"),
                    _ => text,
                });
            }
        }
        Some(format!("{name}({})", self.plain(operand)?))
    }
}

/// Signs between two operands that are seen as the same kind of numbers.
fn sign_between(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "addps" => ("f32", "+"),
        "addpd" => ("f64", "+"),
        "subps" => ("f32", "-"),
        "subpd" => ("f64", "-"),
        "mulps" => ("f32", "*"),
        "mulpd" => ("f64", "*"),
        "divps" => ("f32", "/"),
        "divpd" => ("f64", "/"),
        "pfadd" => ("f32", "+"),
        "pfsub" => ("f32", "-"),
        "pfmul" => ("f32", "*"),
        "paddb" => ("i8", "+"),
        "paddw" => ("i16", "+"),
        "paddd" => ("i32", "+"),
        "paddq" => ("i64", "+"),
        "psubb" => ("i8", "-"),
        "psubw" => ("i16", "-"),
        "psubd" => ("i32", "-"),
        "psubq" => ("i64", "-"),
        "pmullw" => ("i16", "*"),
        "pmulld" => ("i32", "*"),
        "psllvd" => ("u32", "<<"),
        "psllvq" => ("u64", "<<"),
        "psrlvd" => ("u32", ">>"),
        "psrlvq" => ("u64", ">>"),
        "psravd" => ("i32", ">>"),
        _ => return None,
    })
}

/// Comparisons. Each number of the result has all bits set for `yes`, and none for `no`.
fn question_between(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "pcmpeqb" => ("i8", "=="),
        "pcmpeqw" => ("i16", "=="),
        "pcmpeqd" => ("i32", "=="),
        "pcmpeqq" => ("i64", "=="),
        "pcmpgtb" => ("i8", ">"),
        "pcmpgtw" => ("i16", ">"),
        "pcmpgtd" => ("i32", ">"),
        "pcmpgtq" => ("i64", ">"),
        _ => return None,
    })
}

/// Operations with a name, and how their two operands are seen.
fn named_between(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match name {
        "minps" => ("min", "f32", "f32"),
        "minpd" => ("min", "f64", "f64"),
        "maxps" => ("max", "f32", "f32"),
        "maxpd" => ("max", "f64", "f64"),
        "pminub" => ("min", "u8", "u8"),
        "pminuw" => ("min", "u16", "u16"),
        "pminud" => ("min", "u32", "u32"),
        "pminsb" => ("min", "i8", "i8"),
        "pminsw" => ("min", "i16", "i16"),
        "pminsd" => ("min", "i32", "i32"),
        "pmaxub" => ("max", "u8", "u8"),
        "pmaxuw" => ("max", "u16", "u16"),
        "pmaxud" => ("max", "u32", "u32"),
        "pmaxsb" => ("max", "i8", "i8"),
        "pmaxsw" => ("max", "i16", "i16"),
        "pmaxsd" => ("max", "i32", "i32"),
        "pavgb" => ("average", "u8", "u8"),
        "pavgw" => ("average", "u16", "u16"),
        "paddsb" => ("saturating_add", "i8", "i8"),
        "paddsw" => ("saturating_add", "i16", "i16"),
        "paddusb" => ("saturating_add", "u8", "u8"),
        "paddusw" => ("saturating_add", "u16", "u16"),
        "psubsb" => ("saturating_sub", "i8", "i8"),
        "psubsw" => ("saturating_sub", "i16", "i16"),
        "psubusb" => ("saturating_sub", "u8", "u8"),
        "psubusw" => ("saturating_sub", "u16", "u16"),
        "pmulhw" => ("multiply_high", "i16", "i16"),
        "pmulhuw" => ("multiply_high", "u16", "u16"),
        "pmuludq" => ("multiply_even", "u32", "u32"),
        "pmuldq" => ("multiply_even", "i32", "i32"),
        "pmaddwd" => ("multiply_add_pairs", "i16", "i16"),
        "pmaddubsw" => ("multiply_add_pairs", "u8", "i8"),
        "psadbw" => ("sum_of_differences", "u8", "u8"),
        "haddps" => ("add_pairs", "f32", "f32"),
        "haddpd" => ("add_pairs", "f64", "f64"),
        "phaddw" => ("add_pairs", "i16", "i16"),
        "phaddd" => ("add_pairs", "i32", "i32"),
        "pshufb" => ("pick_by", "u8", "u8"),
        _ => return None,
    })
}

/// Takes the lower or upper half of both operands and puts their numbers in turn.
fn interleaved(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "unpcklps" => ("interleave_low", "f32"),
        "unpckhps" => ("interleave_high", "f32"),
        "unpcklpd" => ("interleave_low", "f64"),
        "unpckhpd" => ("interleave_high", "f64"),
        "punpcklbw" => ("interleave_low", "u8"),
        "punpckhbw" => ("interleave_high", "u8"),
        "punpcklwd" => ("interleave_low", "u16"),
        "punpckhwd" => ("interleave_high", "u16"),
        "punpckldq" => ("interleave_low", "u32"),
        "punpckhdq" => ("interleave_high", "u32"),
        "punpcklqdq" => ("interleave_low", "u64"),
        "punpckhqdq" => ("interleave_high", "u64"),
        _ => return None,
    })
}

/// Shifts of each number by the same count.
fn shift(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "psllw" => ("u16", "<<"),
        "pslld" => ("u32", "<<"),
        "psllq" => ("u64", "<<"),
        "psrlw" => ("u16", ">>"),
        "psrld" => ("u32", ">>"),
        "psrlq" => ("u64", ">>"),
        "psraw" => ("i16", ">>"),
        "psrad" => ("i32", ">>"),
        _ => return None,
    })
}

/// Makes each number longer. The last part says how many of the source are used.
fn longer(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "pmovzxbw" => ("u8", "u16"),
        "pmovzxbd" => ("u8", "u32"),
        "pmovzxbq" => ("u8", "u64"),
        "pmovzxwd" => ("u16", "u32"),
        "pmovzxwq" => ("u16", "u64"),
        "pmovzxdq" => ("u32", "u64"),
        "pmovsxbw" => ("i8", "i16"),
        "pmovsxbd" => ("i8", "i32"),
        "pmovsxbq" => ("i8", "i64"),
        "pmovsxwd" => ("i16", "i32"),
        "pmovsxwq" => ("i16", "i64"),
        "pmovsxdq" => ("i32", "i64"),
        "cvtps2pd" => ("f32", "f64"),
        "cvtdq2pd" => ("i32", "f64"),
        _ => return None,
    })
}

/// Packs two operands into one. Numbers that do not fit become the nearest one that does.
fn narrower(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "packsswb" => ("i16", "i8"),
        "packuswb" => ("i16", "u8"),
        "packssdw" => ("i32", "i16"),
        "packusdw" => ("i32", "u16"),
        _ => return None,
    })
}

/// Which numbers a shuffle takes. Those of the second operand are counted on from the first one.
/// `count`: how many there are. Nothing if it is no shuffle of this kind.
fn picked(name: &str, number: usize) -> Option<(&'static str, bool, Vec<usize>)> {
    let two = |place: usize| number >> (place * 2) & 3;
    let one = |place: usize| number >> place & 1;
    Some(match name {
        "shufps" => ("f32", true, vec![two(0), two(1), 4 + two(2), 4 + two(3)]),
        "shufpd" => ("f64", true, vec![one(0), 2 + one(1)]),
        "pshufd" => ("u32", false, (0..4).map(two).collect()),
        "permilps" => ("f32", false, (0..4).map(two).collect()),
        "permilpd" => ("f64", false, (0..2).map(one).collect()),
        "pshuflw" => ("u16", false, (0..4).map(two).chain(4..8).collect()),
        "pshufhw" => {
            let high = (0..4).map(|place| 4 + two(place));
            ("u16", false, (0..4).chain(high).collect())
        }
        "movhlps" => ("f32", true, vec![6, 7, 2, 3]),
        "movlhps" => ("f32", true, vec![0, 1, 4, 5]),
        "movshdup" => ("f32", false, vec![1, 1, 3, 3]),
        "movsldup" => ("f32", false, vec![0, 0, 2, 2]),
        "blendps" => ("f32", true, (0..4).map(|i| i + 4 * one(i)).collect()),
        "blendpd" => ("f64", true, (0..2).map(|i| i + 2 * one(i)).collect()),
        "pblendw" => ("u16", true, (0..8).map(|i| i + 8 * one(i)).collect()),
        "pblendd" => ("u32", true, (0..4).map(|i| i + 4 * one(i)).collect()),
        _ => return None,
    })
}

/// Moves of a whole register that the calculations do not know.
fn is_move(name: &str) -> bool {
    matches!(
        name,
        "movaps"
            | "movups"
            | "movapd"
            | "movupd"
            | "movdqa"
            | "movdqu"
            | "lddqu"
            | "movntps"
            | "movntpd"
            | "movntdq"
            | "movntdqa"
    )
}

impl Lifter<'_> {
    /// Adds a step that is written as `text`, with values in the places `{0}`, `{1}` and so on.
    /// `{f0}` is an `f64`, `{s0}` an `f32`, and `{y0}` a register with 32 bytes. Nothing but the
    /// result changes, and without it the step is left out.
    pub fn say(
        &mut self,
        result: Option<u8>,
        size: u8,
        text: impl Into<String>,
        values: Vec<Value>,
    ) {
        self.add(Action::Say {
            text: text.into(),
            size,
            values,
            result,
            changes_memory: false,
        });
    }

    /// The same for a step that changes memory, or something else outside of the registers.
    pub fn change(&mut self, text: impl Into<String>, values: Vec<Value>) {
        self.add(Action::Say {
            text: text.into(),
            size: 0,
            values,
            result: None,
            changes_memory: true,
        });
    }

    /// Adds a line that describes an instruction. `None` if that is not possible.
    pub fn describe(&mut self, instruction: &Instruction) -> Option<()> {
        let registers = (0..instruction.op_count())
            .filter(|&operand| instruction.op_kind(operand) == OpKind::Register)
            .map(|operand| instruction.op_register(operand));
        let mut registers = registers.peekable();
        // The newest processors have more and longer registers, and can leave out single numbers.
        if instruction.has_op_mask()
            || instruction.is_broadcast()
            || registers.any(|name| name.is_zmm() || name.is_k() || place_of(name).is_none())
        {
            return None;
        }
        let is_new = instruction.encoding() != EncodingKind::Legacy;
        let name = format!("{:?}", instruction.mnemonic()).to_ascii_lowercase();
        let name = match is_new {
            true => name.strip_prefix('v').unwrap_or(&name),
            false => &name,
        };
        match instruction.mnemonic() {
            // They only end the use of the longer registers.
            Mnemonic::Vzeroupper | Mnemonic::Emms | Mnemonic::Femms => return Some(()),
            Mnemonic::Ldmxcsr | Mnemonic::Vldmxcsr | Mnemonic::Fldcw => {
                let value = self.value(instruction, 0)?;
                self.change(format!("cpu::{name}({{0}})"), vec![value]);
                return Some(());
            }
            Mnemonic::Stmxcsr | Mnemonic::Vstmxcsr | Mnemonic::Fnstcw | Mnemonic::Fstcw => {
                let size = memory_size(instruction)?;
                let place = self.place(instruction)?;
                let text = format!("write::<u{}>({{0}}, cpu::{name}())", size * 8);
                self.change(text, vec![place]);
                return Some(());
            }
            _ => {}
        }
        if let Some(done) = self.describe_whole(instruction) {
            return Some(done);
        }
        let is_wide = (0..instruction.op_count()).any(|operand| {
            instruction.op_kind(operand) == OpKind::Register
                && wide_register(instruction.op_register(operand)).is_some()
        });
        if !is_wide || instruction.op0_kind() != OpKind::Register {
            return match is_wide {
                true => self.describe_store(instruction, name),
                false => None,
            };
        }
        // The older registers, `mm0` and so on.
        if matches!(name, "movq" | "movd") {
            let size = if name == "movq" { 8 } else { 4 };
            let value = cut(size, self.value(instruction, 1)?);
            return self.store(instruction, value);
        }
        if is_move(name) && is_new && instruction.op0_register().is_xmm() {
            let value = self.value(instruction, 1)?;
            return self.store(instruction, value);
        }

        let (text, values) = {
            let mut line = Line {
                lifter: self,
                instruction,
                values: Vec::new(),
            };
            let text = line.text(name);
            match text {
                Some(text) => (text, line.values),
                None => {
                    line.values.clear();
                    let text = line.as_call(name, self.writes_only_first(instruction))?;
                    (text, line.values)
                }
            }
        };
        let to = instruction.op0_register();
        let (place, _) = place_of(to)?;
        // Writing 4 bytes of a register clears the rest.
        let size = to.size().max(4) as u8;
        self.say(Some(place), size, text, values);
        Some(())
    }

    /// Whether an instruction writes its first operand and nothing else, apart from flags that
    /// nobody is told about.
    fn writes_only_first(&self, instruction: &Instruction) -> bool {
        let mut infos = iced_x86::InstructionInfoFactory::new();
        let info = infos.info(instruction);
        let is_read = |access| {
            matches!(
                access,
                OpAccess::Read | OpAccess::CondRead | OpAccess::None | OpAccess::NoMemAccess
            )
        };
        let first = place_of(instruction.op0_register()).map(|(place, _)| place);
        let others = info.used_registers().iter();
        let mut others = others.filter(|used| {
            let place = place_of(used.register()).map(|(place, _)| place);
            place != first && !is_read(used.access())
        });
        // Registers that are used without being named would be missing in the line.
        let is_named = info.used_registers().iter().all(|used| {
            let place = place_of(used.register()).map(|(place, _)| place);
            let named = (0..instruction.op_count()).any(|operand| {
                instruction.op_kind(operand) == OpKind::Register
                    && place_of(instruction.op_register(operand)).map(|(place, _)| place) == place
            });
            let addresses = [instruction.memory_base(), instruction.memory_index()];
            named
                || addresses
                    .iter()
                    .any(|&name| place_of(name).map(|(place, _)| place) == place)
                || instruction.op_count() > 0 && used.register().is_segment_register()
        });
        others.next().is_none() && is_named && instruction.rflags_modified() == 0
    }

    /// Instructions for whole numbers that have a word in Rust.
    fn describe_whole(&mut self, instruction: &Instruction) -> Option<()> {
        use Mnemonic as M;
        let mnemonic = instruction.mnemonic();
        let to = instruction.op0_register();
        if mnemonic == M::Rdtsc && self.is_long() {
            self.say(Some(RAX), 8, "cpu::rdtsc()", Vec::new());
            let clock = register(RAX);
            self.set(
                RDX,
                pair(Operation::ShiftRight, 8, clock.clone(), Value::Number(32)),
            );
            self.set(RAX, cut(4, clock));
            return Some(());
        }
        if matches!(
            mnemonic,
            M::Prefetchnta | M::Prefetcht0 | M::Prefetcht1 | M::Prefetcht2 | M::Prefetchw
        ) {
            let place = self.place(instruction)?;
            self.change("cpu::prefetch({0})", vec![place]);
            return Some(());
        }
        if !to.is_gpr() || to.size() < 4 {
            return None;
        }
        let size = to.size() as u8;
        let bits = u64::from(size) * 8;
        let value = |operand| Some(cut(size, self.value(instruction, operand)?));
        let text = match mnemonic {
            M::Bswap => "{0}.swap_bytes()",
            M::Popcnt => "{0}.count_ones()",
            M::Tzcnt | M::Bsf => "{0}.trailing_zeros()",
            M::Lzcnt => "{0}.leading_zeros()",
            M::Bsr => match size {
                4 => "31 - {0}.leading_zeros()",
                _ => "63 - {0}.leading_zeros()",
            },
            _ => "",
        };
        if !text.is_empty() {
            let value = value(if mnemonic == M::Bswap { 0 } else { 1 })?;
            let (place, _) = place_of(to)?;
            self.say(Some(place), size, text, vec![value]);
            return Some(());
        }
        let last = Value::Number(bits - 1);
        let value = match mnemonic {
            M::Andn => {
                let not = pair(Operation::Xor, size, value(1)?, Value::Number(mask(size)));
                pair(Operation::And, size, not, value(2)?)
            }
            M::Shlx | M::Shrx | M::Sarx => {
                let operation = match mnemonic {
                    M::Shlx => Operation::ShiftLeft,
                    M::Shrx => Operation::ShiftRight,
                    _ => Operation::SignedShiftRight,
                };
                let steps = pair(Operation::And, size, value(2)?, last);
                pair(operation, size, value(1)?, steps)
            }
            M::Rorx => pair(Operation::RotateRight, size, value(1)?, value(2)?),
            M::Blsr => {
                let less = pair(Operation::Subtract, size, value(1)?, Value::Number(1));
                pair(Operation::And, size, value(1)?, less)
            }
            M::Blsi => {
                let minus = pair(Operation::Subtract, size, Value::Number(0), value(1)?);
                pair(Operation::And, size, value(1)?, minus)
            }
            M::Shld | M::Shrd => {
                let steps = match instruction.op2_kind() {
                    OpKind::Immediate8 => Value::Number(instruction.immediate8().into()),
                    _ => cut(size, self.value(instruction, 2)?),
                };
                let steps = pair(Operation::And, size, steps, last);
                let rest = pair(
                    Operation::Subtract,
                    size,
                    Value::Number(bits),
                    steps.clone(),
                );
                let (first, second) = match mnemonic {
                    M::Shld => (Operation::ShiftLeft, Operation::ShiftRight),
                    _ => (Operation::ShiftRight, Operation::ShiftLeft),
                };
                let first = pair(first, size, value(0)?, steps);
                pair(
                    Operation::Or,
                    size,
                    first,
                    pair(second, size, value(1)?, rest),
                )
            }
            M::Mulx => {
                let (high, _) = place_of(to)?;
                let (low, _) = place_of(instruction.op1_register())?;
                let (a, b) = (cut(size, register(RDX)), value(2)?);
                let uses = |place| {
                    let name = Variable::Register(place);
                    a.mentions(name) || b.mentions(name)
                };
                let upper = pair(Operation::MultiplyHigh, size, a.clone(), b.clone());
                let lower = pair(Operation::Multiply, size, a.clone(), b.clone());
                // The first one that is written must not be needed for the second one.
                if high == low {
                    self.set(high, upper);
                } else if !uses(high) {
                    self.set(high, upper);
                    self.set(low, lower);
                } else if !uses(low) {
                    self.set(low, lower);
                    self.set(high, upper);
                } else {
                    return None;
                }
                return Some(());
            }
            _ => return None,
        };
        self.store(instruction, value)
    }

    /// Instructions that write several numbers, or one of them, into memory.
    fn describe_store(&mut self, instruction: &Instruction, name: &str) -> Option<()> {
        if instruction.op0_kind() != OpKind::Memory {
            return None;
        }
        let from = instruction.op1_register();
        let (source, size) = wide_register(from)?;
        if matches!(name, "movq" | "movd" | "movlps" | "movlpd") {
            let size = if name == "movd" { 4 } else { 8 };
            let value = cut(size, register(source));
            return self.store(instruction, value);
        }
        if is_move(name) || name == "movntq" {
            if size == 32 {
                let place = self.place(instruction)?;
                self.change("write::<u256>({0}, {y1})", vec![place, register(source)]);
                return Some(());
            }
            let value = self.value(instruction, 1)?;
            return self.store(instruction, value);
        }
        let number = || instruction.immediate8();
        let (kind, lane) = match name {
            "movhps" | "movhpd" => ("u64", 1),
            "pextrb" => ("u8", number() & 15),
            "pextrw" => ("u16", number() & 7),
            "pextrd" | "extractps" => ("u32", number() & 3),
            "pextrq" => ("u64", number() & 1),
            "extractf128" | "extracti128" => ("u128", number() & 1),
            _ => return None,
        };
        let text = match size {
            32 => format!("write::<u128>({{0}}, u128x2({{y1}})[{lane}])"),
            _ => format!(
                "write::<{kind}>({{0}}, {}({{1}})[{lane}])",
                lanes(kind, size)
            ),
        };
        let place = self.place(instruction)?;
        self.change(text, vec![place, register(source)]);
        Some(())
    }
}

impl Line<'_, '_> {
    /// What the first operand gets.
    fn text(&mut self, name: &str) -> Option<String> {
        let instruction = self.instruction;
        let count = instruction.op_count();
        let size = self.size(0);
        let number = (0..count)
            .rev()
            .find(|&operand| instruction.op_kind(operand) == OpKind::Immediate8)
            .map(|_| usize::from(instruction.immediate8()));
        let operands = count - u32::from(number.is_some());
        // The older instructions write into one of the two that they calculate with.
        let (first, second) = match operands {
            3 => (1, 2),
            _ => (0, 1),
        };
        let is_same = operands > 1
            && instruction.op_kind(second) == OpKind::Register
            && instruction.op_kind(first) == OpKind::Register
            && instruction.op_register(first) == instruction.op_register(second);
        let is_long = size == 32;

        if let Some((kind, sign)) = sign_between(name) {
            if is_same && sign == "-" && kind.starts_with('i') {
                return Some("0".to_string());
            }
            let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
            return Some(format!("{a} {sign} {b}"));
        }
        if let Some((kind, sign)) = question_between(name) {
            if is_same && sign == "==" {
                return Some(
                    match size {
                        8 => "u64::MAX",
                        16 => "u128::MAX",
                        _ => "u256::MAX",
                    }
                    .to_string(),
                );
            }
            let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
            return Some(format!("mask({a} {sign} {b})"));
        }
        if let Some((word, one, two)) = named_between(name) {
            // In the longer registers some of these work in both halves on their own.
            if is_long && matches!(word, "add_pairs" | "pick_by") {
                return None;
            }
            let (a, b) = (self.seen_as(one, first)?, self.seen_as(two, second)?);
            return Some(format!("{word}({a}, {b})"));
        }
        if let Some((word, kind)) = interleaved(name).filter(|_| !is_long) {
            // Less is read from memory for the older registers.
            if self.size(second) != size {
                return None;
            }
            let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
            return Some(format!("{word}({a}, {b})"));
        }
        if let Some((kind, sign)) = shift(name) {
            if let Some(number) = number {
                let from = if operands == 2 { 1 } else { 0 };
                return Some(format!("{} {sign} {number}", self.seen_as(kind, from)?));
            }
            let value = self.seen_as(kind, first)?;
            return Some(format!("{value} {sign} {}", self.first_number(second)?));
        }
        if let Some((from, to)) = longer(name) {
            let name = lanes(to, size);
            let used = size * bits_of(from) / bits_of(to);
            let source = self.seen_as(from, 1)?;
            return Some(match self.size(1) > used {
                true => format!("low({source}) as {name}"),
                false => format!("{source} as {name}"),
            });
        }
        if let Some((from, to)) = narrower(name).filter(|_| !is_long) {
            let (a, b) = (self.seen_as(from, first)?, self.seen_as(from, second)?);
            return Some(format!("narrow({a}, {b}) as {}", lanes(to, size)));
        }
        if let Some((kind, has_two, places)) = picked(name, number.unwrap_or(0)) {
            // `vpermilps` can also take the places from a register.
            if is_long || size == 8 || name.starts_with("permil") && number.is_none() {
                return None;
            }
            let b = self.seen_as(kind, second);
            return Some(match has_two && !is_same {
                true => {
                    self.values.clear();
                    let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
                    format!("pick({a}, {b}, {places:?})")
                }
                // Both operands are the same, or there is only one.
                false => {
                    let count = places.len();
                    let places: Vec<usize> = places.iter().map(|place| place % count).collect();
                    let from = if has_two { first } else { 1 };
                    self.values.clear();
                    drop(b);
                    format!("pick({}, {places:?})", self.seen_as(kind, from)?)
                }
            });
        }
        self.single(name, number, first, second)
    }

    /// Operations that are not in one of the lists.
    fn single(
        &mut self,
        name: &str,
        number: Option<usize>,
        first: u32,
        second: u32,
    ) -> Option<String> {
        let instruction = self.instruction;
        let size = self.size(0);
        let is_same = instruction.op_count() > second
            && instruction.op_kind(second) == OpKind::Register
            && instruction.op_register(first) == instruction.op_register(second);
        Some(match name {
            "andps" | "andpd" | "pand" => {
                format!("{} & {}", self.plain(first)?, self.plain(second)?)
            }
            "orps" | "orpd" | "por" => {
                format!("{} | {}", self.plain(first)?, self.plain(second)?)
            }
            "xorps" | "xorpd" | "pxor" if is_same => "0".to_string(),
            "xorps" | "xorpd" | "pxor" => {
                format!("{} ^ {}", self.plain(first)?, self.plain(second)?)
            }
            "andnps" | "andnpd" | "pandn" => {
                format!("!{} & {}", self.plain(first)?, self.plain(second)?)
            }
            "sqrtps" => format!("sqrt({})", self.seen_as("f32", 1)?),
            "sqrtpd" => format!("sqrt({})", self.seen_as("f64", 1)?),
            "rcpps" => format!("about_1_over({})", self.seen_as("f32", 1)?),
            "rsqrtps" => format!("about_1_over(sqrt({}))", self.seen_as("f32", 1)?),
            "pabsb" => format!("abs({})", self.seen_as("i8", 1)?),
            "pabsw" => format!("abs({})", self.seen_as("i16", 1)?),
            "pabsd" => format!("abs({})", self.seen_as("i32", 1)?),
            "cvtdq2ps" => format!("{} as {}", self.seen_as("i32", 1)?, lanes("f32", size)),
            "cvttps2dq" => format!("{} as {}", self.seen_as("f32", 1)?, lanes("i32", size)),
            "cvtps2dq" => format!(
                "round({}) as {}",
                self.seen_as("f32", 1)?,
                lanes("i32", size)
            ),
            "cvtpd2ps" if self.size(1) == 16 => format!("{} as f32x2", self.seen_as("f64", 1)?),
            "cvttpd2dq" if self.size(1) == 16 => format!("{} as i32x2", self.seen_as("f64", 1)?),
            "cvtpd2dq" if self.size(1) == 16 => {
                format!("round({}) as i32x2", self.seen_as("f64", 1)?)
            }
            "pmovmskb" => format!("top_bits({})", self.seen_as("u8", 1)?),
            "movmskps" => format!("top_bits({})", self.seen_as("f32", 1)?),
            "movmskpd" => format!("top_bits({})", self.seen_as("f64", 1)?),
            "cmpps" | "cmppd" => {
                let kind = if name == "cmpps" { "f32" } else { "f64" };
                let (sign, is_not) = match number? {
                    0 => ("==", false),
                    1 => ("<", false),
                    2 => ("<=", false),
                    4 => ("!=", false),
                    5 => ("<", true),
                    6 => ("<=", true),
                    _ => return None,
                };
                let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
                match is_not {
                    true => format!("mask(!({a} {sign} {b}))"),
                    false => format!("mask({a} {sign} {b})"),
                }
            }
            "pslldq" | "psrldq" if size == 16 => {
                let from = if instruction.op_count() == 3 { 1 } else { 0 };
                let sign = if name == "pslldq" { "<<" } else { ">>" };
                match number? {
                    bytes @ 0..16 => format!("{} {sign} {}", self.plain(from)?, bytes * 8),
                    _ => "0".to_string(),
                }
            }
            "movhps" | "movhpd" => {
                let (a, b) = (self.seen_as("u64", first)?, self.plain(second)?);
                format!("with_number({a}, 1, {b})")
            }
            "movlps" | "movlpd" => {
                let (a, b) = (self.seen_as("u64", first)?, self.plain(second)?);
                format!("with_number({a}, 0, {b})")
            }
            "movddup" => match self.size(1) {
                16 => format!("f64x2::splat({}[0])", self.seen_as("f64", 1)?),
                8 => format!("f64x2::splat({})", self.seen_as("f64", 1)?),
                _ => return None,
            },
            "pinsrb" | "pinsrw" | "pinsrd" | "pinsrq" => {
                let (kind, last) = lane_kind(name)?;
                let last = last.min(size / (bits_of(kind) / 8) - 1);
                let place = number? & last;
                let a = self.seen_as(kind, first)?;
                let value = match instruction.op_kind(second) {
                    OpKind::Memory => self.plain(second)?,
                    _ => {
                        let value = self.lifter.value(instruction, second)?;
                        self.add(cut((bits_of(kind) / 8) as u8, value))
                    }
                };
                format!("with_number({a}, {place}, {value})")
            }
            "pextrb" | "pextrw" | "pextrd" | "pextrq" => {
                let (kind, last) = lane_kind(name)?;
                let last = last.min(self.size(1) / (bits_of(kind) / 8) - 1);
                format!("{}[{}]", self.seen_as(kind, 1)?, number? & last)
            }
            "extractps" => format!("{}[{}]", self.seen_as("u32", 1)?, number? & 3),
            "extractf128" | "extracti128" => {
                format!("{}[{}]", self.seen_as("u128", 1)?, number? & 1)
            }
            "insertf128" | "inserti128" => {
                let (a, b) = (self.seen_as("u128", first)?, self.plain(second)?);
                format!("with_number({a}, {}, {b})", number? & 1)
            }
            "broadcastss" | "pbroadcastd" | "pbroadcastb" | "pbroadcastw" | "pbroadcastq"
            | "broadcastsd" | "broadcastf128" | "broadcasti128" => {
                let kind = match name {
                    "broadcastss" => "f32",
                    "broadcastsd" => "f64",
                    "pbroadcastb" => "u8",
                    "pbroadcastw" => "u16",
                    "pbroadcastd" => "u32",
                    "pbroadcastq" => "u64",
                    _ => "u128",
                };
                let is_memory = instruction.op1_kind() == OpKind::Memory;
                let source = match is_memory {
                    true if kind != "u128" => self.seen_as(kind, 1)?,
                    true => self.plain(1)?,
                    false => format!("{}[0]", self.seen_as(kind, 1)?),
                };
                // A constant is written like this already.
                match source.contains("::splat(") {
                    true => return None,
                    false => format!("{}::splat({source})", lanes(kind, size)),
                }
            }
            "palignr" if size == 16 => {
                let (a, b) = (self.plain(first)?, self.plain(second)?);
                format!("join({a}, {b}) >> {}", number? * 8)
            }
            "blendvps" | "blendvpd" | "pblendvb" => {
                let kind = match name {
                    "blendvps" => "f32",
                    "blendvpd" => "f64",
                    _ => "u8",
                };
                let (a, b) = (self.seen_as(kind, first)?, self.seen_as(kind, second)?);
                // The older ones always look at `xmm0`.
                let question = match instruction.op_count() {
                    4 => self.seen_as(kind, 3)?,
                    _ => format!("{}({})", lanes(kind, size), self.add(register(XMM0))),
                };
                format!("choose(top_bits({question}), {b}, {a})")
            }
            _ if is_move(name) => self.plain(1)?,
            _ if name.starts_with("fm") || name.starts_with("fnm") => self.joined(name)?,
            _ => return None,
        })
    }

    /// Multiplies and adds in one go. The number in the name says which operands are multiplied.
    fn joined(&mut self, name: &str) -> Option<String> {
        let (word, rest) = ["fmadd", "fmsub", "fnmadd", "fnmsub"]
            .into_iter()
            .find_map(|word| name.strip_prefix(word).map(|rest| (word, rest)))?;
        let kind = match rest.get(3..)? {
            "ps" => "f32",
            "pd" => "f64",
            _ => return None,
        };
        let (a, b, c) = match rest.get(..3)? {
            "132" => (0, 2, 1),
            "213" => (1, 0, 2),
            "231" => (1, 2, 0),
            _ => return None,
        };
        let sign = if word.ends_with("add") { "+" } else { "-" };
        let minus = if word.starts_with("fn") { "-" } else { "" };
        let (a, b) = (self.seen_as(kind, a)?, self.seen_as(kind, b)?);
        Some(format!(
            "{minus}({a} * {b}) {sign} {}",
            self.seen_as(kind, c)?
        ))
    }

    /// How many steps a shift goes, from the lowest 8 bytes of a register.
    fn first_number(&mut self, operand: u32) -> Option<String> {
        match self.size(operand) {
            8 => self.plain(operand),
            _ => Some(format!("{}[0]", self.seen_as("u64", operand)?)),
        }
    }

    /// `cpu::name(values)`. `is_exact`: nothing else happens.
    fn as_call(&mut self, name: &str, is_exact: bool) -> Option<String> {
        if !is_exact {
            return None;
        }
        let mut infos = iced_x86::InstructionInfoFactory::new();
        let access = infos.info(self.instruction).op0_access();
        let first = match access {
            OpAccess::Write => 1,
            OpAccess::ReadWrite => 0,
            _ => return None,
        };
        let parts = (first..self.instruction.op_count()).map(|operand| self.plain(operand));
        let parts: Vec<String> = parts.collect::<Option<_>>()?;
        Some(format!("cpu::{name}({})", parts.join(", ")))
    }
}

fn bits_of(kind: &str) -> usize {
    kind[1..].parse().unwrap_or(128)
}

/// The kind of number that an instruction takes out or puts in, and its last place.
fn lane_kind(name: &str) -> Option<(&'static str, usize)> {
    Some(match name.as_bytes().last()? {
        b'b' => ("u8", 15),
        b'w' => ("u16", 7),
        b'd' => ("u32", 3),
        _ => ("u64", 1),
    })
}
