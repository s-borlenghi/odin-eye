//! Code for 64-bit ARM processors.
//!
//! Each instruction is one number with 4 bytes. `yaxpeax-arm` writes it as text and says whether it
//! exists. What it does is read here from its bits, because the other parts need to know it exactly.

use yaxpeax_arch::{Decoder, U8Reader};
use yaxpeax_arm::armv8::a64::{InstDecoder, Instruction};

mod reader;
mod text;

pub use reader::read_arm_code;
pub use text::write_text;

use crate::analysis::Program;
use crate::pe::bytes::read_u32;

/// Every instruction has so many bytes.
pub const SIZE: u32 = 4;

/// The register that holds where a function goes back to.
pub const LINK: u8 = 30;
/// This number means the stack pointer, or zero. The instruction decides which.
pub const LAST: u8 = 31;

const NOP: u32 = 0xD503_201F;

/// `count` bits of an instruction, from the bit `first` on.
pub const fn bits(word: u32, first: u32, count: u32) -> u32 {
    word >> first & ((1 << count) - 1)
}

/// The same, where the highest bit is a sign.
pub const fn signed_bits(word: u32, first: u32, count: u32) -> i64 {
    ((word << (32 - first - count)) as i32 >> (32 - count)) as i64
}

/// The register whose number starts at a bit.
pub const fn register_at(word: u32, first: u32) -> u8 {
    bits(word, first, 5) as u8
}

/// How the program goes on after an instruction. Places are addresses of the running program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Next,
    Call(u64),
    /// Calls the address in a register.
    CallTo(u8),
    Jump(u64),
    JumpTo(u8),
    /// Jumps there, or goes on.
    Branch(u64),
    Return,
    /// The program ends here, or an error is reported.
    Stop,
}

impl Way {
    pub fn ends(self) -> bool {
        matches!(
            self,
            Way::Jump(_) | Way::JumpTo(_) | Way::Return | Way::Stop
        )
    }

    pub fn is_call(self) -> bool {
        matches!(self, Way::Call(_) | Way::CallTo(_))
    }

    /// Where a jump or a call leads, if the instruction says it.
    pub fn target(self) -> Option<u64> {
        match self {
            Way::Call(to) | Way::Jump(to) | Way::Branch(to) => Some(to),
            _ => None,
        }
    }
}

/// How the program goes on after the instruction at `place`.
pub fn way(word: u32, place: u64) -> Way {
    let to = |first, count| place.wrapping_add_signed(signed_bits(word, first, count) * 4);
    match bits(word, 24, 8) {
        0x14..=0x17 => Way::Jump(to(0, 26)),
        0x94..=0x97 => Way::Call(to(0, 26)),
        0x54 if bits(word, 0, 4) >= 14 => Way::Jump(to(5, 19)),
        0x54 | 0x34 | 0x35 | 0xB4 | 0xB5 => Way::Branch(to(5, 19)),
        0x36 | 0x37 | 0xB6 | 0xB7 => Way::Branch(to(5, 14)),
        // `brk`, `hlt` and `udf`
        0xD4 if matches!(bits(word, 21, 3), 1 | 2) && bits(word, 0, 5) == 0 => Way::Stop,
        0x00 if word <= 0xFFFF => Way::Stop,
        0xD6 | 0xD7 => {
            let register = register_at(word, 5);
            // Some also check the address with a secret number. That changes nothing here.
            match bits(word, 21, 4) {
                0 | 8 => Way::JumpTo(register),
                1 | 9 => Way::CallTo(register),
                2 => Way::Return,
                _ => Way::Stop,
            }
        }
        _ => Way::Next,
    }
}

/// The instruction at an address, if one was found there.
pub fn word_at(program: &Program, address: u32) -> Option<u32> {
    let is_found = program.has_arm_code() && program.code.is_instruction(address);
    is_found.then(|| read_u32(&program.bytes, program.layout.position_of(address)?))?
}

pub fn decode(word: u32) -> Option<Instruction> {
    let bytes = word.to_le_bytes();
    InstDecoder::default()
        .decode(&mut U8Reader::new(&bytes))
        .ok()
}

/// Whether the processor knows this instruction.
pub fn is_valid(word: u32) -> bool {
    decode(word).is_some()
}

/// Calculations with registers of any length (`SVE`), which only newer processors for servers have.
/// The decoder does not know them, but the program goes on behind them.
pub fn is_newer(word: u32) -> bool {
    bits(word, 25, 4) == 2
}

/// Instructions that programs do not have. Data that is read as code is full of them.
fn is_unusual(word: u32) -> bool {
    // `udf`, and everything that only an operating system may do.
    word <= 0xFFFF
        || word >> 24 == 0xD4 && (bits(word, 0, 2) > 1 || bits(word, 21, 3) == 2)
        || matches!(word, 0xD69F_03E0 | 0xD6BF_03E0)
        // Reading and writing registers of the system, except those for programs (`el0`).
        || word >> 20 & 0xFFD == 0xD51 && bits(word, 16, 3) != 3
}

/// How many bytes a simple instruction loads.
pub fn bytes_read(word: u32) -> Option<u32> {
    let is_large = bits(word, 26, 1) == 1;
    match bits(word, 24, 6) & 0b11_1011 {
        // With a fixed distance from a register
        0b11_1001 if is_large && bits(word, 23, 1) == 1 => Some(16),
        0b11_1001 => Some(1 << bits(word, 30, 2)),
        // From a place near the instruction
        0b01_1000 if is_large => Some(4 << bits(word, 30, 2)),
        0b01_1000 if word >> 30 == 1 => Some(8),
        0b01_1000 => Some(4),
        _ => None,
    }
}

/// The instruction without the part of an address in it. `leaves`: it refers to something outside
/// of its function. Distances inside of it are kept.
pub fn without_address(word: u32, leaves: bool) -> u32 {
    let part = match bits(word, 24, 8) {
        // `adrp` has the distance to a page, which every version changes.
        0x90 | 0xB0 | 0xD0 | 0xF0 => 0x60FF_FFE0,
        _ if !leaves => 0,
        0x10 | 0x30 | 0x50 | 0x70 => 0x60FF_FFE0,
        0x14..=0x17 | 0x94..=0x97 => 0x03FF_FFFF,
        0x54 | 0x34 | 0x35 | 0xB4 | 0xB5 => 0x00FF_FFE0,
        0x36 | 0x37 | 0xB6 | 0xB7 => 0x0007_FFE0,
        _ => match bits(word, 24, 5) {
            // `ldr` from a place near the instruction, and `add` or `ldr` with the lower part
            0x18 | 0x1C if bits(word, 29, 1) == 0 => 0x00FF_FFE0,
            0x11 | 0x19 | 0x1D => 0x003F_FC00,
            _ => 0,
        },
    };
    word & !part
}

/// Between functions.
fn is_filling(word: u32) -> bool {
    word == 0 || word == NOP || word >> 21 == 0xD420_0000 >> 21
}

/// What compilers put at the start of a function: a mark for a protection, or saving registers.
fn starts_function(word: u32) -> bool {
    // `paciasp`, `pacibsp`, `bti c` and `bti jc`
    matches!(word, 0xD503_233F | 0xD503_237F | 0xD503_245F | 0xD503_24DF)
        // `stp x29, x30, [sp, -n]!`, and `sub sp, sp, n`
        || word & 0xFFC0_7FFF == 0xA980_7BFD
        || word & 0xFFC0_03FF == 0xD100_03FF
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_how_the_program_goes_on() {
        let place = 0x1_4000_1000;
        assert_eq!(way(0x9400_0010, place), Way::Call(place + 0x40));
        assert_eq!(way(0x17FF_FFFF, place), Way::Jump(place - 4));
        assert_eq!(way(0x5400_0041, place), Way::Branch(place + 8));
        assert_eq!(way(0xB400_0060, place), Way::Branch(place + 12));
        assert_eq!(way(0x3600_0080, place), Way::Branch(place + 16));
        assert_eq!(way(0xD65F_03C0, place), Way::Return);
        // `retaa` checks the address first.
        assert_eq!(way(0xD65F_0BFF, place), Way::Return);
        assert_eq!(way(0xD61F_0200, place), Way::JumpTo(16));
        assert_eq!(way(0xD63F_0100, place), Way::CallTo(8));
        assert_eq!(way(0xD420_0020, place), Way::Stop);
        assert_eq!(way(0, place), Way::Stop);
        // `svc 0` comes back.
        assert_eq!(way(0xD400_0001, place), Way::Next);
        assert_eq!(way(0x9100_0400, place), Way::Next);
    }
}
