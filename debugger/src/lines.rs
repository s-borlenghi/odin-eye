//! Writes instructions from the memory of a program, for code that is not in the open file.

use iced_x86::{Decoder, DecoderOptions, Formatter, Instruction, IntelFormatter, OpKind, Register};

use crate::Registers;

pub struct Line {
    pub address: u64,
    pub size: usize,
    pub text: String,
}

/// Where the next call leads to.
#[derive(Debug, PartialEq)]
pub enum Called {
    Function(u64),
    /// The address of the function stands at this place.
    Slot(u64),
}

/// At most `most` instructions. It ends where the bytes are no code.
pub fn write_lines(bytes: &[u8], address: u64, is_64_bit: bool, most: usize) -> Vec<Line> {
    let mut formatter = IntelFormatter::new();
    let options = formatter.options_mut();
    options.set_hex_prefix("0x");
    options.set_hex_suffix("");
    options.set_uppercase_hex(false);
    options.set_space_after_operand_separator(true);
    let all = Decoder::with_ip(bits(is_64_bit), bytes, address, DecoderOptions::NONE);
    let lines = all.into_iter().take_while(|one| !one.is_invalid());
    let write = |one: Instruction| {
        let mut text = String::new();
        formatter.format(&one, &mut text);
        Line {
            address: one.ip(),
            size: one.len(),
            text,
        }
    };
    lines.take(most).map(write).collect()
}

/// Where the instruction in `bytes` leads to, if it is a call.
pub fn called(bytes: &[u8], registers: &Registers, is_64_bit: bool) -> Option<Called> {
    let options = DecoderOptions::NONE;
    let call = Decoder::with_ip(bits(is_64_bit), bytes, registers.next, options).decode();
    if call.is_invalid() || !call.is_call_near() && !call.is_call_near_indirect() {
        return None;
    }
    let value = |register: Register| {
        let whole = register.full_register();
        whole
            .is_gpr()
            .then(|| registers.general[whole.number() & 15])
    };
    match call.op0_kind() {
        OpKind::Register => Some(Called::Function(value(call.op0_register())?)),
        OpKind::Memory => {
            // The thread's own memory is somewhere else.
            if matches!(call.segment_prefix(), Register::FS | Register::GS) {
                return None;
            }
            let of = |register| match register {
                // The distance already counts from there.
                Register::None | Register::RIP | Register::EIP => Some(0),
                register => value(register),
            };
            let index = of(call.memory_index())?.wrapping_mul(call.memory_index_scale().into());
            let base = of(call.memory_base())?;
            let distance = call.memory_displacement64();
            let place = distance.wrapping_add(base).wrapping_add(index);
            Some(Called::Slot(match is_64_bit {
                true => place,
                false => place & u64::from(u32::MAX),
            }))
        }
        _ => Some(Called::Function(call.near_branch_target())),
    }
}

fn bits(is_64_bit: bool) -> u32 {
    if is_64_bit { 64 } else { 32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_lines_until_something_is_no_code() {
        // mov ecx, 10; ret; (no instruction)
        let bytes = [0xB9, 0x10, 0, 0, 0, 0xC3, 0x06];
        let lines = write_lines(&bytes, 0x1000, true, 10);
        let texts: Vec<_> = lines.iter().map(|l| (l.address, &*l.text)).collect();
        assert_eq!(texts, [(0x1000, "mov ecx, 0x10"), (0x1005, "ret")]);
        assert_eq!(write_lines(&bytes, 0x1000, true, 1).len(), 1);
    }

    #[test]
    fn knows_where_a_call_leads_to() {
        let mut registers = Registers {
            next: 0x1000,
            ..Registers::default()
        };
        registers.general[0] = 0x5000;
        registers.general[1] = 2;
        let of = |bytes: &[u8], is_64_bit| called(bytes, &registers, is_64_bit);
        let function = |address| Some(Called::Function(address));
        let slot = |address| Some(Called::Slot(address));
        assert_eq!(of(&[0xE8, 0x10, 0, 0, 0], true), function(0x1015));
        assert_eq!(of(&[0xFF, 0xD0], true), function(0x5000));
        assert_eq!(of(&[0xFF, 0x15, 0x10, 0, 0, 0], true), slot(0x1016));
        assert_eq!(of(&[0xFF, 0x15, 0x10, 0, 0, 0], false), slot(0x10));
        assert_eq!(of(&[0xFF, 0x54, 0xC8, 0xF8], true), slot(0x5008)); // [rax + rcx * 8 - 8]
        assert_eq!(of(&[0xC3], true), None);
        assert_eq!(of(&[], true), None);
    }
}
