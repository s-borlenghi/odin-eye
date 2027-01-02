//! Describes instructions for ARM that work with several numbers at once, in the same words as
//! `wide` does it for Intel processors: `u8x16(v0)` are the bytes of `v0`, seen as 16 numbers.
//!
//! Many names follow rules. A letter at the start says what the numbers are (`s` with a sign, `u`
//! without one, `f` decimal), and a `2` at the end means the upper half of a register.

use yaxpeax_arm::armv8::a64::{Instruction, Operand, SIMDSizeCode, SizeCode};

use super::arm::Lifter;
use super::wide::constant_text;
use crate::analysis::code::arm::{LAST, bits, decode, is_newer, register_at};
use crate::analysis::pseudocode::value::*;

/// The text of a line while it is made. Each `{number}` in it stands for a value.
struct Line<'a, 'b> {
    lifter: &'a Lifter<'b>,
    operands: [Operand; 4],
    values: Vec<Value>,
}

/// How many bytes a part of a register has.
fn bytes_of(size: SIMDSizeCode) -> usize {
    match size {
        SIMDSizeCode::B => 1,
        SIMDSizeCode::H => 2,
        SIMDSizeCode::S => 4,
        SIMDSizeCode::D => 8,
        SIMDSizeCode::Q => 16,
    }
}

/// `u8x16` for the letter `u`, numbers of one byte and a register of 16.
fn lanes(letter: char, lane: usize, size: usize) -> String {
    format!("{letter}{}x{}", lane * 8, size / lane)
}

impl Line<'_, '_> {
    /// The `{number}` of a value.
    fn add(&mut self, value: Value) -> String {
        self.values.push(value);
        format!("{{{}}}", self.values.len() - 1)
    }

    /// How many bytes an operand has, and each number in it.
    fn sizes(&self, operand: usize) -> Option<(usize, usize)> {
        match self.operands[operand] {
            Operand::SIMDRegisterElements(size, _, lane) => Some((bytes_of(size), bytes_of(lane))),
            Operand::SIMDRegister(size, _) => Some((bytes_of(size), bytes_of(size))),
            Operand::SIMDRegisterElementsLane(_, _, lane, _) => Some((16, bytes_of(lane))),
            _ => None,
        }
    }

    /// A register as it is, without saying what stands in it.
    fn plain(&mut self, operand: usize) -> Option<String> {
        Some(match self.operands[operand] {
            Operand::SIMDRegisterElements(SIMDSizeCode::Q, number, _) => {
                self.add(self.lifter.large(16, number as u8))
            }
            Operand::SIMDRegisterElementsLane(_, number, lane, place) => {
                let size = bytes_of(lane);
                let value = self.add(self.lifter.large(16, number as u8));
                format!("{}({value})[{place}]", lanes('u', size, 16))
            }
            Operand::SIMDRegisterElementsMultipleLane(_, number, lane, place, count) => {
                let value = self.add(self.lifter.large(16, number as u8));
                let size = bytes_of(lane) * usize::from(count);
                format!("{}({value})[{place}]", lanes('u', size, 16))
            }
            Operand::SIMDRegisterElements(_, number, _) => {
                let value = self.add(self.lifter.large(8, number as u8));
                value.replace('{', "{d")
            }
            Operand::SIMDRegister(size, number) => {
                self.add(self.lifter.large(bytes_of(size) as u8, number as u8))
            }
            Operand::Register(size, number) => {
                let size = if size == SizeCode::X { 8 } else { 4 };
                self.add(self.lifter.register(size, number as u8))
            }
            Operand::Immediate(number) => number.to_string(),
            Operand::Imm16(number) => number.to_string(),
            Operand::Imm64(number) => number.to_string(),
            _ => return None,
        })
    }

    /// An operand seen as numbers of a kind: `u`, `i` or `f`.
    fn seen_as(&mut self, letter: char, operand: usize) -> Option<String> {
        match self.operands[operand] {
            Operand::SIMDRegisterElements(..) => {
                let (size, lane) = self.sizes(operand)?;
                Some(format!(
                    "{}({})",
                    lanes(letter, lane, size),
                    self.plain(operand)?
                ))
            }
            Operand::SIMDRegisterElementsLane(_, number, lane, place) => {
                let value = self.add(self.lifter.large(16, number as u8));
                let name = lanes(letter, bytes_of(lane), 16);
                Some(format!("{name}({value})[{place}]"))
            }
            Operand::SIMDRegister(size, _) => {
                let text = self.plain(operand)?;
                match (letter, size) {
                    ('f', SIMDSizeCode::S) => Some(text.replace('{', "{s")),
                    ('f', SIMDSizeCode::D) => Some(text.replace('{', "{f")),
                    ('f', _) => None,
                    ('i', size) => Some(format!("({text} as i{})", bytes_of(size) * 8)),
                    _ => Some(text),
                }
            }
            Operand::Immediate(0) | Operand::Imm16(0) | Operand::Imm64(0) => Some("0".to_string()),
            Operand::ImmediateDouble(0.0) => Some("0.0".to_string()),
            _ => None,
        }
    }

    /// The same, but only the half that an instruction uses.
    fn half(&mut self, letter: char, operand: usize, is_upper: bool) -> Option<String> {
        let text = self.seen_as(letter, operand)?;
        let is_whole = self.sizes(operand)?.0 == 16
            && !matches!(
                self.operands[operand],
                Operand::SIMDRegisterElementsLane(..)
            );
        Some(match (is_whole, is_upper) {
            (true, true) => format!("high({text})"),
            _ => text,
        })
    }
}

/// Signs between two operands.
fn sign_between(name: &str) -> Option<(char, &'static str)> {
    Some(match name {
        "add" => ('u', "+"),
        "sub" => ('u', "-"),
        "mul" => ('u', "*"),
        "fadd" => ('f', "+"),
        "fsub" => ('f', "-"),
        "fmul" => ('f', "*"),
        "fdiv" => ('f', "/"),
        _ => return None,
    })
}

/// Comparisons. Each number of the result has all bits set for `yes`, and none for `no`.
fn question_between(name: &str) -> Option<(char, &'static str)> {
    Some(match name {
        "cmeq" => ('u', "=="),
        "cmgt" => ('i', ">"),
        "cmge" => ('i', ">="),
        "cmlt" => ('i', "<"),
        "cmle" => ('i', "<="),
        "cmhi" => ('u', ">"),
        "cmhs" => ('u', ">="),
        "fcmeq" => ('f', "=="),
        "fcmgt" => ('f', ">"),
        "fcmge" => ('f', ">="),
        "fcmlt" => ('f', "<"),
        "fcmle" => ('f', "<="),
        _ => return None,
    })
}

/// The letter for the kind of numbers, and the rest of a name.
fn kind_of(name: &str) -> Option<(char, &str)> {
    let (letter, rest) = name.split_at_checked(1)?;
    Some((
        match letter {
            "s" => 'i',
            "u" => 'u',
            "f" => 'f',
            _ => return None,
        },
        rest,
    ))
}

/// Operations with a name, for two registers of the same kind.
fn named_between(name: &str) -> Option<(&'static str, char)> {
    Some(match name {
        "addp" => ("add_pairs", 'u'),
        "zip1" => ("interleave_low", 'u'),
        "zip2" => ("interleave_high", 'u'),
        "uzp1" => ("even_numbers", 'u'),
        "uzp2" => ("odd_numbers", 'u'),
        "trn1" => ("transpose_even", 'u'),
        "trn2" => ("transpose_odd", 'u'),
        "sqdmulh" => ("saturating_double_multiply_high", 'i'),
        _ => {
            let (letter, rest) = kind_of(name)?;
            let word = match rest {
                "max" | "maxnm" => "max",
                "min" | "minnm" => "min",
                "maxp" | "maxnmp" => "max_of_pairs",
                "minp" | "minnmp" => "min_of_pairs",
                "addp" if letter == 'f' => "add_pairs",
                "abd" => "distance",
                "qadd" => "saturating_add",
                "qsub" => "saturating_sub",
                "hadd" => "average_down",
                "rhadd" => "average",
                "shl" if letter != 'f' => "shift_by",
                _ => return None,
            };
            (word, letter)
        }
    })
}

/// Operations with only one register.
fn named_alone(name: &str) -> Option<(&'static str, char)> {
    Some(match name {
        "abs" => ("abs", 'i'),
        "fabs" => ("abs", 'f'),
        "neg" => ("-", 'i'),
        "fneg" => ("-", 'f'),
        "fsqrt" => ("sqrt", 'f'),
        "cnt" => ("count_ones", 'u'),
        "clz" => ("leading_zeros", 'u'),
        "rbit" => ("reverse_bits", 'u'),
        "frintn" | "frintx" | "frinti" => ("round_ties_even", 'f'),
        "frinta" => ("round", 'f'),
        "frintp" => ("ceil", 'f'),
        "frintm" => ("floor", 'f'),
        "frintz" => ("trunc", 'f'),
        _ => return None,
    })
}

/// The instruction also looks at what was in the register that it writes.
fn uses_old(name: &str) -> bool {
    const PARTS: [&str; 8] = ["mla", "mls", "aba", "adalp", "dot", "sra", "sha", "mmla"];
    const WHOLE: [&str; 13] = [
        "aese", "aesd", "bsl", "bit", "bif", "ins", "tbx", "sli", "sri", "suqadd", "usqadd", "orr",
        "bic",
    ];
    PARTS.iter().any(|part| name.contains(part))
        || WHOLE.contains(&name)
        || name.ends_with('2') && (name.contains('n') || name.contains("sm"))
        || name.starts_with("sm3")
        || name == "sm4e"
}

impl Line<'_, '_> {
    /// What the first operand gets.
    fn text(&mut self, name: &str) -> Option<String> {
        let (size, lane) = self.sizes(0)?;
        let is_vector = matches!(self.operands[0], Operand::SIMDRegisterElements(..));
        let is_same = self.operands[1] == self.operands[2];
        if let Some((letter, sign)) = sign_between(name) {
            let (a, b) = (self.seen_as(letter, 1)?, self.seen_as(letter, 2)?);
            return Some(format!("{a} {sign} {b}"));
        }
        if let Some((letter, sign)) = question_between(name) {
            if is_same && sign == "==" && letter == 'u' {
                return Some(if size == 16 { "u128::MAX" } else { "u64::MAX" }.to_string());
            }
            let (a, b) = (self.seen_as(letter, 1)?, self.seen_as(letter, 2)?);
            return Some(format!("mask({a} {sign} {b})"));
        }
        if matches!(self.operands[2], Operand::SIMDRegisterElements(..))
            && self.operands[3] == Operand::Nothing
            && let Some((word, letter)) = named_between(name)
        {
            let (a, b) = (self.seen_as(letter, 1)?, self.seen_as(letter, 2)?);
            return Some(format!("{word}({a}, {b})"));
        }
        if let (Some((word, letter)), true) = (named_alone(name), is_vector) {
            let a = self.seen_as(letter, 1)?;
            return Some(match word {
                "-" => format!("-{a}"),
                _ => format!("{word}({a})"),
            });
        }
        if let Some(text) = self.across(name, lane) {
            return Some(text);
        }
        self.values.clear();
        if let Some(text) = self.longer_or_shorter(name, size, lane) {
            return Some(text);
        }
        self.values.clear();
        self.single(name, size, lane, is_same)
    }

    /// One number from all numbers of a register.
    fn across(&mut self, name: &str, lane: usize) -> Option<String> {
        if !matches!(self.operands[0], Operand::SIMDRegister(..))
            || !matches!(self.operands[1], Operand::SIMDRegisterElements(..))
            || self.operands[2] != Operand::Nothing
        {
            return None;
        }
        let (letter, word) = match name {
            "addv" | "addp" => ('u', "sum"),
            "saddlv" => ('i', "sum"),
            "uaddlv" => ('u', "sum"),
            "faddp" => ('f', "sum"),
            "smaxv" => ('i', "max"),
            "umaxv" => ('u', "max"),
            "fmaxv" | "fmaxnmv" | "fmaxp" | "fmaxnmp" => ('f', "max"),
            "sminv" => ('i', "min"),
            "uminv" => ('u', "min"),
            "fminv" | "fminnmv" | "fminp" | "fminnmp" => ('f', "min"),
            _ => return None,
        };
        let text = self.seen_as(letter, 1)?;
        let text = format!("{word}_of_all({text})");
        Some(match name.ends_with("lv") {
            true => format!("{text} as {letter}{}", lane * 8),
            false => text,
        })
    }

    /// Operations whose result has longer or shorter numbers than what goes in.
    fn longer_or_shorter(&mut self, name: &str, size: usize, lane: usize) -> Option<String> {
        let (short, is_upper) = match name.strip_suffix('2') {
            Some(short) => (short, true),
            None => (name, false),
        };
        // The upper half of the result is new, and the lower one stays.
        let joined = |line: &mut Self, text: String| {
            if !is_upper {
                return Some(text);
            }
            let old = line.operands[0];
            let Operand::SIMDRegisterElements(_, number, _) = old else {
                return None;
            };
            let old = line
                .add(line.lifter.large(8, number as u8))
                .replace('{', "{d");
            Some(format!("join({text}, {old})"))
        };
        let to = |letter| lanes(letter, lane, if is_upper { 8 } else { size });
        match short {
            "xtn" => {
                let a = self.seen_as('u', 1)?;
                return joined(self, format!("{a} as {}", to('u')));
            }
            "sqxtn" | "uqxtn" | "sqxtun" => {
                let from = if short == "uqxtn" { 'u' } else { 'i' };
                let letter = if short == "sqxtn" { 'i' } else { 'u' };
                let a = self.seen_as(from, 1)?;
                return joined(self, format!("narrow({a}) as {}", to(letter)));
            }
            "fcvtn" => {
                let a = self.seen_as('f', 1)?;
                return joined(self, format!("{a} as {}", to('f')));
            }
            "fcvtl" => {
                let a = self.half('f', 1, is_upper)?;
                return Some(format!("{a} as {}", lanes('f', lane, size)));
            }
            "shrn" | "rshrn" => {
                let (a, count) = (self.seen_as('u', 1)?, self.plain(2)?);
                let text = match short {
                    "shrn" => format!("({a} >> {count}) as {}", to('u')),
                    _ => format!("rounded_shift({a}, {count}) as {}", to('u')),
                };
                return joined(self, text);
            }
            _ => {}
        }
        let (letter, rest) = kind_of(short).filter(|kind| kind.0 != 'f')?;
        let wide = lanes(letter, lane, size);
        // The old value, for those that add to it.
        let old = |line: &mut Self| line.seen_as(letter, 0);
        Some(match rest {
            "shll" => {
                let (a, count) = (self.half(letter, 1, is_upper)?, self.plain(2)?);
                match count.as_str() {
                    "0" => format!("{a} as {wide}"),
                    _ => format!("({a} as {wide}) << {count}"),
                }
            }
            "addl" | "subl" | "mull" | "abdl" => {
                let (a, b) = (
                    self.half(letter, 1, is_upper)?,
                    self.half(letter, 2, is_upper)?,
                );
                let b = self.as_wide(b, letter, lane, &wide);
                match rest {
                    "addl" => format!("({a} as {wide}) + ({b})"),
                    "subl" => format!("({a} as {wide}) - ({b})"),
                    "mull" => format!("({a} as {wide}) * ({b})"),
                    _ => format!("distance({a} as {wide}, {b})"),
                }
            }
            "addw" | "subw" => {
                let sign = if rest == "addw" { "+" } else { "-" };
                let (a, b) = (self.seen_as(letter, 1)?, self.half(letter, 2, is_upper)?);
                format!("{a} {sign} ({b} as {wide})")
            }
            "mlal" | "mlsl" | "abal" => {
                let first = old(self)?;
                let (a, b) = (
                    self.half(letter, 1, is_upper)?,
                    self.half(letter, 2, is_upper)?,
                );
                let b = self.as_wide(b, letter, lane, &wide);
                match rest {
                    "mlal" => format!("{first} + ({a} as {wide}) * ({b})"),
                    "mlsl" => format!("{first} - ({a} as {wide}) * ({b})"),
                    _ => format!("{first} + distance({a} as {wide}, {b})"),
                }
            }
            "addlp" if !is_upper => {
                format!("add_pairs({}) as {wide}", self.seen_as(letter, 1)?)
            }
            "adalp" if !is_upper => {
                let first = old(self)?;
                format!(
                    "{first} + (add_pairs({}) as {wide})",
                    self.seen_as(letter, 1)?
                )
            }
            _ => return None,
        })
    }

    /// A second operand made longer. If it is only one number, it has no several ones.
    fn as_wide(&self, text: String, letter: char, lane: usize, wide: &str) -> String {
        match self.operands[2] {
            Operand::SIMDRegisterElementsLane(..) => format!("{text} as {letter}{}", lane * 8),
            _ => format!("{text} as {wide}"),
        }
    }

    /// Operations that are not in one of the lists.
    fn single(&mut self, name: &str, size: usize, lane: usize, is_same: bool) -> Option<String> {
        let whole = |letter| lanes(letter, lane, size);
        let is_vector = matches!(self.operands[0], Operand::SIMDRegisterElements(..));
        Some(match name {
            "eor" if is_same => "0".to_string(),
            "and" | "eor" | "orr" | "bic" | "orn" if self.operands[2] != Operand::Nothing => {
                let sign = match name {
                    "and" => "&",
                    "eor" => "^",
                    "orr" => "|",
                    "bic" => "& !",
                    _ => "| !",
                };
                let (a, b) = (self.plain(1)?, self.plain(2)?);
                match sign.len() {
                    1 => format!("{a} {sign} {b}"),
                    _ => format!("{a} {sign}{b}"),
                }
            }
            "not" => format!("!{}", self.plain(1)?),
            "eor3" => format!(
                "{} ^ {} ^ {}",
                self.plain(1)?,
                self.plain(2)?,
                self.plain(3)?
            ),
            "bcax" => format!(
                "{} ^ ({} & !{})",
                self.plain(1)?,
                self.plain(2)?,
                self.plain(3)?
            ),
            // The mask stands in one of the three, each time in another one.
            "bsl" | "bit" | "bif" => {
                let (old, a, b) = (self.plain(0)?, self.plain(1)?, self.plain(2)?);
                match name {
                    "bsl" => format!("choose_bits({old}, {a}, {b})"),
                    "bit" => format!("choose_bits({b}, {a}, {old})"),
                    _ => format!("choose_bits({b}, {old}, {a})"),
                }
            }
            "cmtst" if is_same => format!("mask({} != 0)", self.seen_as('u', 1)?),
            "cmtst" => {
                let (a, b) = (self.seen_as('u', 1)?, self.seen_as('u', 2)?);
                format!("mask({a} & {b} != 0)")
            }
            "mla" | "mls" | "fmla" | "fmls" => {
                let letter = if name.starts_with('f') { 'f' } else { 'u' };
                let sign = if name.ends_with('a') { "+" } else { "-" };
                let old = self.seen_as(letter, 0)?;
                let (a, b) = (self.seen_as(letter, 1)?, self.seen_as(letter, 2)?);
                format!("{old} {sign} {a} * {b}")
            }
            "fabd" => {
                let (a, b) = (self.seen_as('f', 1)?, self.seen_as('f', 2)?);
                format!("distance({a}, {b})")
            }
            "shl" | "ushr" | "sshr" => {
                let letter = if name == "sshr" { 'i' } else { 'u' };
                let sign = if name == "shl" { "<<" } else { ">>" };
                let (a, count) = (self.seen_as(letter, 1)?, self.plain(2)?);
                format!("{a} {sign} {count}")
            }
            "ssra" | "usra" => {
                let letter = if name == "ssra" { 'i' } else { 'u' };
                let old = self.seen_as(letter, 0)?;
                let (a, count) = (self.seen_as(letter, 1)?, self.plain(2)?);
                format!("{old} + ({a} >> {count})")
            }
            "shll" => {
                let (a, count) = (self.half('u', 1, false)?, self.plain(2)?);
                format!("({a} as {}) << {count}", whole('u'))
            }
            // These keep the bits of the old value that the shift would fill with zeros.
            "sli" | "sri" => {
                let old = self.seen_as('u', 0)?;
                let (a, count) = (self.seen_as('u', 1)?, self.plain(2)?);
                let sign = if name == "sli" { "<<" } else { ">>" };
                format!("insert_bits({old}, {a} {sign} {count})")
            }
            "scvtf" | "ucvtf" if self.operands[2] == Operand::Nothing && is_vector => {
                let letter = if name == "scvtf" { 'i' } else { 'u' };
                format!("{} as {}", self.seen_as(letter, 1)?, whole('f'))
            }
            "fcvtzs" | "fcvtzu" if self.operands[2] == Operand::Nothing && is_vector => {
                let letter = if name == "fcvtzs" { 'i' } else { 'u' };
                format!("{} as {}", self.seen_as('f', 1)?, whole(letter))
            }
            "rev16" | "rev32" | "rev64" => {
                let group = name[3..].parse::<usize>().ok()? / 8 / lane;
                format!("reverse_each_{group}({})", self.seen_as('u', 1)?)
            }
            "ext" => {
                let Operand::Imm16(count) = self.operands[3] else {
                    return None;
                };
                let (a, b) = (self.plain(1)?, self.plain(2)?);
                format!("join({b}, {a}) >> {}", u32::from(count) * 8)
            }
            "tbl" => {
                let Operand::SIMDRegisterGroup(_, first, _, count) = self.operands[1] else {
                    return None;
                };
                let tables: Vec<String> = (0..u16::from(count))
                    .map(|next| {
                        let number = ((first + next) % 32) as u8;
                        self.add(self.lifter.large(16, number))
                    })
                    .collect();
                format!(
                    "pick_by([{}], {})",
                    tables.join(", "),
                    self.seen_as('u', 2)?
                )
            }
            "dup" => match self.operands[1] {
                Operand::Register(_, number) => {
                    let value = self.add(self.lifter.register(lane as u8, number as u8));
                    format!("{}::splat({value})", whole('u'))
                }
                _ if is_vector => format!("{}::splat({})", whole('u'), self.seen_as('u', 1)?),
                _ => self.seen_as('u', 1)?,
            },
            "ins" => {
                let Operand::SIMDRegisterElementsLane(_, number, _, place) = self.operands[0]
                else {
                    return None;
                };
                let old = self.add(self.lifter.large(16, number as u8));
                let value = match self.operands[1] {
                    Operand::Register(_, number) => {
                        self.add(self.lifter.register(lane as u8, number as u8))
                    }
                    _ => self.seen_as('u', 1)?,
                };
                format!(
                    "with_number({}({old}), {place}, {value})",
                    lanes('u', lane, 16)
                )
            }
            _ => return None,
        })
    }

    /// `cpu::name(values)`.
    fn as_call(&mut self, name: &str) -> Option<String> {
        let first = usize::from(!uses_old(name));
        let count = self.operands.iter().position(|o| *o == Operand::Nothing);
        let parts = (first..count.unwrap_or(4)).map(|operand| self.plain(operand));
        let parts: Vec<String> = parts.collect::<Option<_>>()?;
        Some(format!("cpu::{name}({})", parts.join(", ")))
    }
}

/// The register that an instruction writes, and how many bytes of it. The rest becomes zero.
fn written(operand: Operand) -> Option<(u8, u8)> {
    Some(match operand {
        Operand::SIMDRegisterElements(size, number, _) | Operand::SIMDRegister(size, number) => {
            (number as u8, bytes_of(size) as u8)
        }
        Operand::SIMDRegisterElementsLane(_, number, ..) => (number as u8, 16),
        _ => return None,
    })
}

impl Lifter<'_> {
    /// Adds a line that describes an instruction. `None` if that is not possible.
    pub fn describe(&mut self, word: u32) -> Option<()> {
        let instruction = decode(word)?;
        let name = instruction.opcode.to_string();
        if matches!(word >> 25 & 0xF, 4 | 6) && bits(word, 26, 1) == 1 {
            return self.several_in_memory(word, &instruction);
        }
        if !matches!(word >> 25 & 0xF, 7 | 15) {
            return None;
        }
        // A number from a large register into another one.
        if let (
            Operand::Register(size, to),
            Operand::SIMDRegisterElementsLane(_, from, lane, place),
        ) = (instruction.operands[0], instruction.operands[1])
        {
            return self.take_out(&name, (size, to as u8), (from as u8, bytes_of(lane), place));
        }
        let (to, size) = written(instruction.operands[0])?;
        if let Some(done) = self.calculated(&name, &instruction, to, size) {
            return Some(done);
        }
        if let Some(text) = constant(&name, &instruction) {
            let mut values = Vec::new();
            let text = match name.as_str() {
                "orr" | "bic" => {
                    values.push(self.large(size, to));
                    let old = if size == 8 { "{d0}" } else { "{0}" };
                    let sign = if name == "orr" { "|" } else { "& !" };
                    format!("{old} {sign} {text}").replace("! ", "!")
                }
                _ => text,
            };
            self.say_large(text, size, values, to);
            return Some(());
        }
        let mut line = Line {
            lifter: self,
            operands: instruction.operands,
            values: Vec::new(),
        };
        let text = match line.text(&name) {
            Some(text) => text,
            None => {
                line.values.clear();
                line.as_call(&name)?
            }
        };
        let values = line.values;
        self.say_large(text, size, values, to);
        Some(())
    }

    /// Instructions for large registers that are simple calculations.
    fn calculated(
        &mut self,
        name: &str,
        instruction: &Instruction,
        to: u8,
        size: u8,
    ) -> Option<()> {
        let operands = &instruction.operands;
        let value = match (name, operands[0], operands[1]) {
            // `mov` of a whole register
            ("orr", _, Operand::SIMDRegisterElements(_, from, _)) if operands[1] == operands[2] => {
                self.large(size, from as u8)
            }
            ("eor", _, _) if operands[1] == operands[2] => Value::Number(0),
            ("movi", _, Operand::ImmShift(0, _) | Operand::Imm64(0)) => Value::Number(0),
            ("movi", Operand::SIMDRegister(..), Operand::Imm64(number)) => Value::Number(number),
            ("scvtf", Operand::SIMDRegister(..), Operand::SIMDRegister(from, number))
                if operands[2] == Operand::Nothing && size >= 4 =>
            {
                let from = bytes_of(from) as u8;
                let value = self.large(from, number as u8);
                convert(Conversion::FromWhole, from, size, value)
            }
            ("fcvtzs", Operand::SIMDRegister(..), Operand::SIMDRegister(from, number))
                if operands[2] == Operand::Nothing && size >= 4 =>
            {
                let from = bytes_of(from) as u8;
                let value = self.large(from, number as u8);
                convert(Conversion::ToWhole, from, size, value)
            }
            (
                "dup",
                Operand::SIMDRegister(..),
                Operand::SIMDRegisterElementsLane(_, from, _, 0),
            ) => self.large(size, from as u8),
            _ => return None,
        };
        self.set_large(size, to, value);
        Some(())
    }

    fn take_out(
        &mut self,
        name: &str,
        (size, to): (SizeCode, u8),
        (from, lane, place): (u8, usize, u8),
    ) -> Option<()> {
        let size = if size == SizeCode::X { 8 } else { 4 };
        let part = self.large(lane as u8, from);
        match (name, place) {
            ("umov", 0) => self.set(size, to, part),
            ("smov", 0) => self.set(size, to, extend(lane as u8, size, part)),
            ("umov", _) => {
                let text = format!("{}({{0}})[{place}]", lanes('u', lane, 16));
                self.say(text, size, vec![self.large(16, from)], Some(to));
            }
            ("smov", _) => {
                let bits = u32::from(size) * 8;
                let kind = lanes('i', lane, 16);
                let text = format!("{kind}({{0}})[{place}] as i{bits} as u{bits}");
                self.say(text, size, vec![self.large(16, from)], Some(to));
            }
            _ => return None,
        }
        Some(())
    }

    /// `ld1`, `st1` and their relatives, which load or store several registers or one number.
    fn several_in_memory(&mut self, word: u32, instruction: &Instruction) -> Option<()> {
        let is_load = bits(word, 22, 1) == 1;
        let (first, n) = (register_at(word, 0), register_at(word, 5));
        let base = self.register_or_stack(8, n);
        let is_all = bits(word, 24, 1) == 0;
        let number = |next: u8| (first + next) % 32;
        // How many bytes are read or written. An address in a register moves on by so many.
        let used;
        if let (Operand::SIMDRegisterGroup(size, _, lane, count), true) =
            (instruction.operands[0], is_all)
        {
            let (size, lane) = (bytes_of(size) as u8, bytes_of(lane));
            used = i64::from(size) * i64::from(count);
            let kind = lanes('u', lane, size.into());
            // Only those that load one after the other have these numbers.
            let is_simple = matches!(bits(word, 12, 4), 2 | 6 | 7 | 10);
            let places: Vec<Value> = (0..count)
                .map(|next| {
                    let distance = Value::Number(u64::from(next) * u64::from(size));
                    pair(Operation::Add, 8, base.clone(), distance)
                })
                .collect();
            match (is_simple, is_load) {
                (true, true) => {
                    for (next, place) in places.into_iter().enumerate() {
                        self.set_large(size, number(next as u8), read(size, place));
                    }
                }
                (true, false) => {
                    for (next, place) in places.into_iter().enumerate() {
                        let value = self.large(size, number(next as u8));
                        self.add(super::Action::Write { size, place, value });
                    }
                }
                // Each register gets every second, third or fourth number.
                (false, true) => {
                    for next in 0..count {
                        let text = format!("read_every::<{kind}>({{0}}, {count}, {next})");
                        self.say_large(text, size, vec![base.clone()], number(next));
                    }
                }
                (false, false) => {
                    let mut values = vec![base.clone()];
                    values.extend((0..count).map(|next| self.large(size, number(next))));
                    let names: Vec<String> = (1..=count)
                        .map(|next| match size {
                            8 => format!("{{d{next}}}"),
                            _ => format!("{{{next}}}"),
                        })
                        .collect();
                    let text = format!("write_in_turn::<{kind}>({{0}}, {})", names.join(", "));
                    self.say(text, 0, values, None);
                }
            }
        } else if let Operand::SIMDRegisterGroup(size, _, lane, count) = instruction.operands[0] {
            // The same number into all parts of a register.
            let (size, lane) = (bytes_of(size), bytes_of(lane));
            used = lane as i64 * i64::from(count);
            for next in 0..count {
                let distance = Value::Number(u64::from(next) * lane as u64);
                let place = pair(Operation::Add, 8, base.clone(), distance);
                let text = format!("{}::splat({{0}})", lanes('u', lane, size));
                let value = read(lane as u8, place);
                self.say_large(text, size as u8, vec![value], number(next));
            }
        } else if let Operand::SIMDRegisterGroupLane(_, lane, count, part) = instruction.operands[0]
        {
            let lane = bytes_of(lane);
            used = lane as i64 * i64::from(count);
            let kind = lanes('u', lane, 16);
            for next in 0..count {
                let distance = Value::Number(u64::from(next) * lane as u64);
                let place = pair(Operation::Add, 8, base.clone(), distance);
                let old = self.large(16, number(next));
                match (is_load, part) {
                    (true, _) => {
                        let text = format!("with_number({kind}({{0}}), {part}, {{1}})");
                        let values = vec![old, read(lane as u8, place)];
                        self.say_large(text, 16, values, number(next));
                    }
                    (false, 0) => {
                        let (size, value) = (lane as u8, self.large(lane as u8, number(next)));
                        self.add(super::Action::Write { size, place, value });
                    }
                    (false, _) => {
                        let text = format!("write::<u{}>({{0}}, {kind}({{1}})[{part}])", lane * 8);
                        self.say(text, 0, vec![place, old], None);
                    }
                }
            }
        } else {
            return None;
        }
        // The address moves on by what was used, or by what stands in a register.
        if bits(word, 23, 1) == 1 {
            let by = match register_at(word, 16) {
                LAST => Value::Number(used as u64),
                m => self.register(8, m),
            };
            let value = pair(Operation::Add, 8, base, by);
            self.set(8, n, value.clone());
            if n == LAST {
                let stack = Variable::Register(RSP);
                self.add(super::Action::Set(stack, value));
            }
        }
        Some(())
    }

    /// The registers that an instruction reads and writes, and whether it changes memory. It is
    /// better to name too many: then nothing is moved across it that should not be.
    pub fn used(&self, word: u32) -> (Places, Places, bool) {
        let bit = |number: u8| match number {
            31 => 0,
            number => 1 << arm_place(number),
        };
        let large = |number: u8| 1 << (XMM0 + number);
        let numbers = [0, 5, 16, 10].map(|first| register_at(word, first));
        let all_large = numbers.iter().fold(0, |sum, &number| sum | large(number));
        match word >> 25 & 0xF {
            // A call of the system gets its number in `x8`.
            _ if word & 0xFFE0_001F == 0xD400_0001 => {
                let reads = (0..=5).chain([8]).fold(0, |sum, number| sum | bit(number));
                (reads, bit(0), true)
            }
            _ if is_newer(word) => {
                let named = numbers.iter().fold(0, |sum, &number| sum | bit(number));
                let changes_memory = word >> 29 == 7;
                // `cntb`, `incb`, `addvl`, `cntp` and their relatives count in a normal register.
                let counts = word & 0xFF20_F000 == 0x0420_5000
                    || word & 0xFF20_E000 == 0x0420_E000
                    || word & 0xFF38_C000 == 0x2520_8000
                    || word & 0xFF38_F000 == 0x2528_8000;
                let written = match counts {
                    true if numbers[0] == 31 && word >> 11 & 0x1F == 10 => 1 << RSP,
                    true => bit(numbers[0]),
                    false => large(numbers[0]),
                };
                let writes = if changes_memory { 0 } else { written };
                (all_large | named, writes, changes_memory)
            }
            10 | 11 => match bits(word, 21, 1) {
                1 => (0, bit(numbers[0]), true),
                _ => (bit(numbers[0]), 0, true),
            },
            4 | 6 | 12 | 14 => {
                let base = bit(numbers[1]);
                let others = bit(numbers[0]) | bit(numbers[2]) | bit(numbers[3]);
                let group = (0..4).fold(0, |sum, next| sum | large((numbers[0] + next) % 32));
                let large = if bits(word, 26, 1) == 1 {
                    all_large | group
                } else {
                    0
                };
                (base | others | large, others | large | base, true)
            }
            7 | 15 => (
                all_large | bit(numbers[1]) | bit(numbers[2]),
                large(numbers[0]) | bit(numbers[0]),
                false,
            ),
            _ => {
                let reads = numbers.iter().fold(0, |sum, &number| sum | bit(number));
                (reads, bit(numbers[0]), false)
            }
        }
    }
}

/// The same number in all parts of a register, if an instruction holds it itself.
fn constant(name: &str, instruction: &Instruction) -> Option<String> {
    let Operand::SIMDRegisterElements(size, _, lane) = instruction.operands[0] else {
        return None;
    };
    let (size, lane) = (bytes_of(size), bytes_of(lane));
    let (letter, number) = match instruction.operands[1] {
        Operand::ImmShift(number, shift) => ('u', u64::from(number) << shift),
        Operand::ImmShiftMSL(number, shift) => {
            ('u', u64::from(number) << shift | ((1 << shift) - 1))
        }
        Operand::Imm64(number) => ('u', number),
        Operand::ImmediateDouble(number) if name == "fmov" => match lane {
            4 => ('f', (number as f32).to_bits().into()),
            8 => ('f', number.to_bits()),
            _ => return None,
        },
        _ => return None,
    };
    let number = match name {
        "movi" | "orr" | "bic" | "fmov" => number,
        "mvni" => !number,
        _ => return None,
    };
    let bytes = number.to_le_bytes();
    let bytes: Vec<u8> = bytes[..lane].iter().copied().cycle().take(size).collect();
    Some(constant_text(&format!("{letter}{}", lane * 8), &bytes))
}
