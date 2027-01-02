//! Writes an instruction as the parts of a line.

use yaxpeax_arm::armv8::a64::{Instruction, Opcode, Operand, ShiftStyle, SizeCode};

use super::decode;
use crate::analysis::code::listing::{Part, PartKind};

/// Words that say how a value is changed, or ask about the flags.
const KEYWORDS: [&str; 28] = [
    "lsl", "lsr", "asr", "ror", "msl", "uxtb", "uxth", "uxtw", "uxtx", "sxtb", "sxth", "sxtw",
    "sxtx", "eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
    "al",
];

/// Writes the instruction at `place`, an address of the running program.
pub fn write_text(word: u32, place: u64) -> Vec<Part> {
    let Some(instruction) = decode(word) else {
        let part = |kind, text: &str| Part {
            kind,
            text: text.to_string(),
        };
        let number = part(PartKind::Number, &format!("{word:#010x}"));
        return vec![part(PartKind::Keyword, "unknown "), number];
    };
    let text = instruction.to_string();
    let (name, mut operands) = match text.split_once([' ', '\t']) {
        Some((name, operands)) => (name, operands.trim().to_string()),
        None => (text.as_str(), String::new()),
    };
    if is_longer(&instruction) {
        operands.push_str(", uxtw");
    }
    let mut parts = vec![Part {
        kind: PartKind::Mnemonic,
        text: name.to_string(),
    }];
    if !operands.is_empty() {
        add(&mut parts, PartKind::Other, " ");
        // Addresses are counted from the start of the page in one of them.
        let from = match instruction.opcode {
            Opcode::ADRP => place & !0xFFF,
            _ => place,
        };
        split(&operands, from, &mut parts);
    }
    parts
}

/// The decoder does not say that a 32-bit register is made longer if nothing else happens to it.
fn is_longer(instruction: &Instruction) -> bool {
    let is_whole = matches!(
        instruction.operands[0],
        Operand::Register(SizeCode::X, _) | Operand::RegisterOrSP(SizeCode::X, _)
    );
    let has_short = instruction.operands.iter().any(|operand| {
        matches!(
            operand,
            Operand::RegShift(ShiftStyle::LSL, 0, SizeCode::W, _)
        )
    });
    is_whole && has_short
}

fn add(parts: &mut Vec<Part>, kind: PartKind, text: &str) {
    match parts.last_mut() {
        Some(last) if last.kind == kind => last.text.push_str(text),
        _ => parts.push(Part {
            kind,
            text: text.to_string(),
        }),
    }
}

fn split(text: &str, from: u64, parts: &mut Vec<Part>) {
    let is_word = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_');
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let mut size = match first {
            '$' | '#' => {
                let sign = rest[1..].starts_with(['+', '-']);
                let start = 1 + usize::from(sign);
                let digits = rest[start..].find(|letter| !is_word(letter));
                digits.map_or(rest.len(), |digits| start + digits)
            }
            letter if is_word(letter) => rest.find(|letter| !is_word(letter)).unwrap_or(rest.len()),
            letter => letter.len_utf8(),
        };
        size = size.clamp(1, rest.len());
        let (word, after) = rest.split_at(size);
        rest = after;
        match first {
            '$' => {
                let number = u64::from_str_radix(word[2..].trim_start_matches("0x"), 16);
                let number = number.unwrap_or(0);
                let to = match word.starts_with("$-") {
                    true => from.wrapping_sub(number),
                    false => from.wrapping_add(number),
                };
                add(parts, PartKind::Name, &format!("{to:#x}"));
            }
            '#' => add(parts, PartKind::Number, &short(word)),
            first if first.is_ascii_alphanumeric() => {
                let kind = match word {
                    word if KEYWORDS.contains(&word) => PartKind::Keyword,
                    word if word.starts_with("0x") || first.is_ascii_digit() => PartKind::Number,
                    _ => PartKind::Register,
                };
                add(parts, kind, word);
            }
            _ => add(parts, PartKind::Other, word),
        }
    }
}

/// Numbers below 10 look the same without `0x`.
fn short(number: &str) -> String {
    match number.split_once("0x") {
        Some((sign, digit)) if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
            format!("{sign}{digit}")
        }
        _ => number.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(word: u32) -> String {
        let parts = write_text(word, 0x1_4000_1234);
        parts.iter().map(|part| part.text.as_str()).collect()
    }

    #[test]
    fn writes_addresses_of_the_program() {
        assert_eq!(text(0x9400_0010), "bl 0x140001274");
        assert_eq!(text(0x5400_0041), "b.ne 0x14000123c");
        assert_eq!(text(0xB000_0000), "adrp x0, 0x140002000");
        assert_eq!(text(0xB4FF_FFE1), "cbz x1, 0x140001230");
    }

    #[test]
    fn writes_registers_and_numbers() {
        assert_eq!(text(0xA9BF_7BFD), "stp x29, x30, [sp, #-0x10]!");
        assert_eq!(text(0x7100_041F), "cmp w0, #1");
        assert_eq!(text(0x8B20_4020), "add x0, x1, w0, uxtw");
        assert_eq!(text(0xD503_233F), "paciasp");
        assert_eq!(text(0xFFFF_FFFF), "unknown 0xffffffff");
        let parts = write_text(0xF862_7820, 0);
        let parts: Vec<_> = parts.iter().map(|p| (p.kind, p.text.as_str())).collect();
        assert_eq!(
            parts,
            [
                (PartKind::Mnemonic, "ldr"),
                (PartKind::Other, " "),
                (PartKind::Register, "x0"),
                (PartKind::Other, ", ["),
                (PartKind::Register, "x1"),
                (PartKind::Other, ", "),
                (PartKind::Register, "x2"),
                (PartKind::Other, ", "),
                (PartKind::Keyword, "lsl"),
                (PartKind::Other, " "),
                (PartKind::Number, "#3"),
                (PartKind::Other, "]"),
            ]
        );
    }
}
