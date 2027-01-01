//! Recognises functions of well-known libraries that were built into a program.
//!
//! Each function gets a fingerprint: a number calculated from its bytes, without the addresses in
//! them, because those are different in each program. `known.txt` has the fingerprints of the C and
//! C++ libraries of Microsoft; `examples/learn.rs` made it. No code of them is in there.
//!
//! The same bytes mean the same code. Another version of the library can have other bytes, and
//! then a function is not recognised. It is never guessed.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use iced_x86::{Decoder, DecoderOptions, FlowControl};

use crate::pe::Kind;

/// First a line with `64` or `32`, then a fingerprint and a name in each line.
const LIST: &str = include_str!("known.txt");

/// After so many instructions nearly every other function can be ruled out.
const FIRST_INSTRUCTIONS: usize = 5;
/// Shorter functions look the same by chance.
const FEWEST_INSTRUCTIONS: usize = 9;
const FEWEST_BYTES: usize = 30;
/// A function that only calls another one looks like many others: what is left out is the only
/// difference. So each address needs more bytes, until there are enough in any case.
const BYTES_FOR_ADDRESS: usize = 9;
const ENOUGH_BYTES: usize = 150;
/// Longer ones are not in the list, so that each function takes a limited number of steps.
const LONGEST: usize = 8 * 1024;

/// The fingerprint of some code after one of its instructions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Print {
    pub hash: u64,
    /// How many bytes and instructions it is made from.
    pub size: usize,
    pub instructions: usize,
    /// The bytes that are no address, and how many addresses were left out.
    pub own_bytes: usize,
    pub addresses: usize,
}

impl Print {
    /// It is made from enough code to say something.
    pub fn is_enough(&self) -> bool {
        let needed = (FEWEST_BYTES + self.addresses * BYTES_FOR_ADDRESS).min(ENOUGH_BYTES);
        self.instructions >= FEWEST_INSTRUCTIONS && self.own_bytes >= needed
    }

    pub fn is_first(&self) -> bool {
        self.instructions == FIRST_INSTRUCTIONS
    }
}

/// The fingerprints after each instruction. `is_address` gets the place of a number with 4 or 8
/// bytes in the code, and its value. Distances to other places are always left out.
pub fn prints<'a>(
    code: &'a [u8],
    kind: Kind,
    is_address: impl Fn(usize, u64) -> bool + 'a,
) -> impl Iterator<Item = Print> + 'a {
    let bits = kind.address_size() as u32 * 8;
    let code = &code[..code.len().min(LONGEST)];
    let mut decoder = Decoder::with_ip(bits, code, 0, DecoderOptions::NONE);
    let mut print = Print {
        hash: 0xCBF2_9CE4_8422_2325,
        size: 0,
        instructions: 0,
        own_bytes: 0,
        addresses: 0,
    };
    std::iter::from_fn(move || {
        if !decoder.can_decode() {
            return None;
        }
        let instruction = decoder.decode();
        if instruction.is_invalid() {
            return None;
        }
        let bytes = code.get(print.size..print.size + instruction.len())?;
        let constants = decoder.get_constant_offsets(&instruction);
        let is_way = !matches!(
            instruction.flow_control(),
            FlowControl::Next
                | FlowControl::Return
                | FlowControl::Interrupt
                | FlowControl::Exception
        );
        let numbers = [
            (
                constants.displacement_offset(),
                constants.displacement_size(),
                instruction.is_ip_rel_memory_operand(),
            ),
            (
                constants.immediate_offset(),
                constants.immediate_size(),
                is_way,
            ),
        ];
        let mut left_out = [false; 15];
        for (start, size, is_distance) in numbers {
            if size < 4 {
                continue;
            }
            let value = bytes.get(start..start + size)?;
            let value = value
                .iter()
                .rev()
                .fold(0, |all, &byte| all << 8 | u64::from(byte));
            if is_distance || is_address(print.size + start, value) {
                left_out[start..start + size].fill(true);
                print.addresses += 1;
            }
        }
        for (&byte, is_out) in bytes.iter().zip(left_out) {
            // The place of an address still counts.
            let byte = if is_out { 0x100 } else { u64::from(byte) };
            print.hash = (print.hash ^ byte).wrapping_mul(0x100_0000_01B3);
            print.own_bytes += usize::from(!is_out);
        }
        print.size += bytes.len();
        print.instructions += 1;
        Some(print)
    })
}

/// All known functions for one kind of program.
struct Known {
    names: HashMap<u64, &'static str>,
    /// How they begin.
    first: HashSet<u64>,
}

fn known(kind: Kind) -> &'static Known {
    static ALL: OnceLock<[Known; 2]> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut all = [(); 2].map(|()| Known {
            names: HashMap::new(),
            first: HashSet::new(),
        });
        let mut place = 0;
        for line in LIST.lines() {
            match line.split_once(' ') {
                // The beginnings have no name.
                None if line.len() == 2 => place = usize::from(line == "32"),
                None => {
                    all[place].first.extend(u64::from_str_radix(line, 16));
                }
                Some((hash, name)) => {
                    let hash = u64::from_str_radix(hash, 16);
                    all[place].names.extend(hash.map(|hash| (hash, name)));
                }
            }
        }
        all
    });
    &all[usize::from(kind == Kind::Bits32)]
}

/// The name of the library function that starts with these bytes. An address in the code is a
/// number between the two ends of the program in memory.
///
/// A longer match counts more. Most functions are ruled out after a few instructions.
pub fn recognise(code: &[u8], kind: Kind, program: std::ops::Range<u64>) -> Option<&'static str> {
    let known = known(kind);
    let is_address = |_, value: u64| match kind {
        Kind::Bits32 => program.contains(&value),
        // Also distances from the start of the program, as in tables of a `switch`.
        Kind::Bits64 => {
            program.contains(&value) || (0x1000..program.end - program.start).contains(&value)
        }
    };
    let mut found = None;
    for print in prints(code, kind, is_address) {
        if print.is_first() && !known.first.contains(&print.hash) {
            return None;
        }
        if print.is_enough() {
            found = known.names.get(&print.hash).copied().or(found);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An invented function: a loop over two addresses and a call.
    fn code(address: u32, distance: u8) -> Vec<u8> {
        let mut code = vec![0x48, 0x8D, 0x0D]; // lea rcx, [rip+address]
        code.extend(address.to_le_bytes());
        code.extend([0x31, 0xC0, 0x48, 0xFF, 0xC0, 0x48, 0x83, 0xF8, distance]);
        code.extend([0x75, 0xF7, 0x49, 0x89, 0xC8, 0x49, 0x89, 0xC9]);
        code.extend([0x49, 0x89, 0xCA, 0x49, 0x89, 0xCB, 0x48, 0x83, 0xC0, 0x08]);
        code.extend([
            0x48, 0x83, 0xC1, 0x10, 0x48, 0x29, 0xC8, 0x48, 0x01, 0xC8, 0xC3,
        ]);
        code
    }

    fn last(code: &[u8]) -> Print {
        prints(code, Kind::Bits64, |_, _| false).last().unwrap()
    }

    #[test]
    fn only_addresses_may_be_different() {
        let print = last(&code(0x1234, 7));
        assert_eq!(print.addresses, 1);
        assert!(print.is_enough());
        assert_eq!(print, last(&code(0x777, 7)));
        assert_ne!(print.hash, last(&code(0x1234, 8)).hash);
    }

    #[test]
    fn a_short_function_says_nothing() {
        // sub rsp, 28h; call; add rsp, 28h; ret
        let code = [
            0x48, 0x83, 0xEC, 0x28, 0xE8, 1, 2, 3, 4, 0x48, 0x83, 0xC4, 0x28, 0xC3,
        ];
        assert!(!last(&code).is_enough());
        assert_eq!(recognise(&code, Kind::Bits64, 0..0x10000), None);
        assert_eq!(recognise(&[], Kind::Bits64, 0..0), None);
    }

    #[test]
    fn the_list_is_complete() {
        for (kind, name) in [(Kind::Bits64, "memset"), (Kind::Bits32, "_allmul")] {
            let known = known(kind);
            assert!(known.names.len() > 1500);
            assert!(known.first.len() > 500);
            assert!(known.names.values().any(|&known| known == name));
        }
    }
}
