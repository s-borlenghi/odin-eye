//! The condition of a breakpoint, for example `rcx == 5 and u32[rsp+8] > 100`.
//!
//! `and` binds stronger than `or`. Numbers without a sign are compared without one. Each condition
//! is short, so calculating it takes only a few steps.

use crate::Registers;
use crate::frames::Memory;

const LONGEST: usize = 200;
const NAMES: [&str; 8] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];

#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// One of them must be true, and for that all of its parts.
    ways: Vec<Vec<Comparison>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Comparison {
    left: Value,
    how: How,
    right: Value,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    Equal,
    Different,
    Less,
    AtMost,
    More,
    AtLeast,
}

const SIGNS: [(&str, How); 7] = [
    ("==", How::Equal),
    ("!=", How::Different),
    ("<=", How::AtMost),
    (">=", How::AtLeast),
    ("<", How::Less),
    (">", How::More),
    ("=", How::Equal),
];

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(i128),
    Register(Register),
    /// How often the breakpoint was reached, with this time.
    Hits,
    Memory {
        size: usize,
        /// Registers and how often each one counts.
        registers: Vec<(Register, u64)>,
        distance: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Register {
    place: usize,
    size: usize,
    /// `ah` and the like: the second byte.
    is_second: bool,
}

impl Condition {
    /// Nothing if it cannot be understood. `place_of` says where an address of the file is in
    /// memory.
    pub fn parse(text: &str, is_64_bit: bool, place_of: impl Fn(u64) -> u64) -> Option<Condition> {
        if text.len() > LONGEST {
            return None;
        }
        let text = text.to_ascii_lowercase();
        let text = text.replace("&&", " and ").replace("||", " or ");
        let words: Vec<&str> = text.split_whitespace().collect();
        let ways = words.split(|&word| word == "or").map(|way| {
            let parts = way.split(|&word| word == "and");
            let parts = parts.map(|part| comparison(&join(part)?, is_64_bit, &place_of));
            parts.collect::<Option<Vec<_>>>()
        });
        Some(Condition {
            ways: ways.collect::<Option<_>>()?,
        })
    }

    /// Memory that is not there makes its comparison false.
    pub fn holds(&self, registers: &Registers, memory: &impl Memory, hits: u64) -> bool {
        let is_true = |part: &Comparison| {
            let value = |value: &Value| value.now(registers, memory, hits);
            let (Some(left), Some(right)) = (value(&part.left), value(&part.right)) else {
                return false;
            };
            // `eax == -1` and `eax < 0`: then the register can be below zero too.
            let is_signed = left.number < 0
                || right.number < 0
                || (right.number == 0 && matches!(part.how, How::Less | How::AtLeast));
            let (left, right) = (left.signed(is_signed), right.signed(is_signed));
            match part.how {
                How::Equal => left == right,
                How::Different => left != right,
                How::Less => left < right,
                How::AtMost => left <= right,
                How::More => left > right,
                How::AtLeast => left >= right,
            }
        };
        self.ways.iter().any(|way| way.iter().all(is_true))
    }
}

/// A number, and how many bytes it comes from. Nothing if the user wrote it.
struct Now {
    number: i128,
    size: Option<usize>,
}

impl Now {
    fn signed(self, is_signed: bool) -> i128 {
        let Some(size) = self.size.filter(|_| is_signed) else {
            return self.number;
        };
        let all = 1_i128 << (size * 8);
        if self.number >= all / 2 {
            self.number - all
        } else {
            self.number
        }
    }
}

impl Value {
    fn now(&self, registers: &Registers, memory: &impl Memory, hits: u64) -> Option<Now> {
        let (number, size) = match self {
            Value::Number(number) => {
                return Some(Now {
                    number: *number,
                    size: None,
                });
            }
            Value::Hits => (hits, 8),
            Value::Register(register) => (register.now(registers), register.size),
            Value::Memory {
                size,
                registers: used,
                distance,
            } => {
                let address = used.iter().fold(*distance, |sum, (register, count)| {
                    sum.wrapping_add(register.now(registers).wrapping_mul(*count))
                });
                (memory.number(address, *size)?, *size)
            }
        };
        Some(Now {
            number: number.into(),
            size: Some(size),
        })
    }
}

impl Register {
    fn now(self, registers: &Registers) -> u64 {
        let value = registers.general[self.place];
        let value = if self.is_second { value >> 8 } else { value };
        match self.size {
            8 => value,
            size => value & ((1 << (size * 8)) - 1),
        }
    }
}

/// Without spaces. Two words or numbers in a row are a mistake.
fn join(words: &[&str]) -> Option<String> {
    let is_word = |letter: Option<char>| letter.is_some_and(char::is_alphanumeric);
    let mut pairs = words.iter().zip(words.iter().skip(1));
    let is_wrong = pairs.any(|(a, b)| is_word(a.chars().last()) && is_word(b.chars().next()));
    (!is_wrong).then(|| words.concat())
}

fn comparison(text: &str, is_64_bit: bool, place_of: &impl Fn(u64) -> u64) -> Option<Comparison> {
    let (at, sign, how) = text.char_indices().find_map(|(at, _)| {
        let mut signs = SIGNS.iter();
        let &(sign, how) = signs.find(|(sign, _)| text[at..].starts_with(sign))?;
        Some((at, sign, how))
    })?;
    Some(Comparison {
        left: value(&text[..at], is_64_bit, place_of)?,
        how,
        right: value(&text[at + sign.len()..], is_64_bit, place_of)?,
    })
}

fn value(text: &str, is_64_bit: bool, place_of: &impl Fn(u64) -> u64) -> Option<Value> {
    if text == "hits" {
        return Some(Value::Hits);
    }
    if let Some(register) = register(text, is_64_bit) {
        return Some(Value::Register(register));
    }
    let Some((size, inside)) = text.strip_suffix(']').and_then(|text| text.split_once('[')) else {
        let (digits, sign) = match text.strip_prefix('-') {
            Some(digits) => (digits, -1),
            None => (text, 1),
        };
        return Some(Value::Number(i128::from(number(digits)?) * sign));
    };
    let size = match size {
        "u8" => 1,
        "u16" => 2,
        "u32" => 4,
        "u64" => 8,
        "" if is_64_bit => 8,
        "" => 4,
        _ => return None,
    };
    let (mut registers, mut distance) = (Vec::new(), 0_u64);
    let inside = inside.replace('-', "+-");
    for part in inside.strip_prefix('+').unwrap_or(&inside).split('+') {
        let (name, count) = part.split_once('*').unwrap_or((part, "1"));
        if let Some(register) = self::register(name, is_64_bit) {
            registers.push((register, number(count)?));
        } else if let Some(digits) = part.strip_prefix('-') {
            distance = distance.wrapping_sub(number(digits)?);
        } else {
            distance = distance.wrapping_add(number(part)?);
        }
    }
    if registers.is_empty() {
        distance = place_of(distance);
    }
    Some(Value::Memory {
        size,
        registers,
        distance,
    })
}

fn number(text: &str) -> Option<u64> {
    let is_digit = |text: &str| text.starts_with(|first: char| first.is_ascii_hexdigit());
    match text.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16)
            .ok()
            .filter(|_| is_digit(digits)),
        None => text.parse().ok().filter(|_| is_digit(text)),
    }
}

fn register(name: &str, is_64_bit: bool) -> Option<Register> {
    let of = |place, size| {
        Some(Register {
            place,
            size,
            is_second: false,
        })
    };
    let place_of = |name: &str| NAMES.iter().position(|&known| known == name);
    if let Some(place) = place_of(name) {
        return of(place, 2);
    }
    if let Some(place) = name.strip_prefix('e').and_then(place_of) {
        return of(place, 4);
    }
    if let Some(letter) = name.strip_suffix('h')
        && let Some(place) = ["a", "c", "d", "b"]
            .iter()
            .position(|&known| known == letter)
    {
        return Some(Register {
            place,
            size: 1,
            is_second: true,
        });
    }
    if let Some(short) = name.strip_suffix('l') {
        if let Some(place) = ["a", "c", "d", "b"]
            .iter()
            .position(|&known| known == short)
        {
            return of(place, 1);
        }
        if let Some(place) = place_of(short).filter(|&place| place >= 4 && is_64_bit) {
            return of(place, 1);
        }
    }
    let rest = name.strip_prefix('r').filter(|_| is_64_bit)?;
    if let Some(place) = place_of(rest) {
        return of(place, 8);
    }
    let (digits, size) = match rest.as_bytes().last()? {
        b'd' => (&rest[..rest.len() - 1], 4),
        b'w' => (&rest[..rest.len() - 1], 2),
        b'b' => (&rest[..rest.len() - 1], 1),
        _ => (rest, 8),
    };
    let place = (8..16).find(|place: &usize| place.to_string() == digits)?;
    of(place, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::Table;

    /// At each address stands its lowest byte.
    struct Counted;

    impl Memory for Counted {
        fn read(&self, address: u64, bytes: &mut [u8]) -> bool {
            for (place, byte) in bytes.iter_mut().enumerate() {
                *byte = (address as usize + place) as u8;
            }
            (0x1000..0x2000).contains(&address)
        }

        fn table_around(&self, _: u64) -> Option<Table> {
            None
        }
    }

    fn holds(text: &str) -> Option<bool> {
        let mut registers = Registers::default();
        registers.general[0] = 0xFFFF_FFFF_1234_FFFE; // rax
        registers.general[1] = 5; // rcx
        registers.general[4] = 0x1010; // rsp
        registers.general[12] = 0x1_0000_0003; // r12
        let condition = Condition::parse(text, true, |place| place + 0x1000)?;
        Some(condition.holds(&registers, &Counted, 3))
    }

    #[test]
    fn compares_registers_memory_and_numbers() {
        for text in [
            "rcx == 5",
            "RCX=5",
            "ecx!=6",
            "cl < 0x10",
            "r12d == 3",
            "r12 > 0xffffffff",
            "ax == -2",
            "ax < 0",
            "ax > 100",
            "rcx >= 0",
            "eax == 0x1234fffe",
            "al == 254",
            "ah == 255",
            "u8[rsp] == 0x10",
            "u8 [rsp + 8] == 0x18",
            "u16[rsp-1] == 0x100f",
            "[rsp] > 1",
            "u8[rsp+rcx*2+1] == 0x1b",
            "u8[0x20] == 0x20",
            "u32[rsp] == u32[0x10]",
            "hits >= 3",
            "rcx == 1 or rcx == 5",
            "rcx == 5 && hits == 3",
            "rcx==5 and ax!=5 or 1==2",
        ] {
            assert_eq!(holds(text), Some(true), "{text}");
        }
        for text in [
            "rcx != 5",
            "rcx == -5",
            "[rcx] == 0",
            "[rcx] != 0",
            "rcx == 1 || rcx == 2",
            "rcx == 5 and rcx == 6 or rcx == 7",
            "hits == 2",
        ] {
            assert_eq!(holds(text), Some(false), "{text}");
        }
    }

    #[test]
    fn refuses_what_it_does_not_understand() {
        for text in [
            "",
            "rcx",
            "rcx ==",
            "== 5",
            "rcx == five",
            "rcx == 5 and",
            "or",
            "r16 == 1",
            "rcx == 5 6",
            "u9[rsp] == 1",
            "[rsp == 1",
            "[] == 1",
            "[rsp+] == 1",
            "rcx == +5",
            "rcx == 0x",
            "rcx == 0x+5",
            "ähm == 1",
            "rcx === 5",
            "rcx == 5 == 5",
        ] {
            assert_eq!(holds(text), None, "{text}");
        }
        assert!(Condition::parse("rcx == 5", false, |place| place).is_none());
        assert!(Condition::parse("ecx == 5", false, |place| place).is_some());
        assert!(Condition::parse(&"1".repeat(300), true, |place| place).is_none());
    }
}
