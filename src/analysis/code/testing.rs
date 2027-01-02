//! Small invented files with machine code for the tests.

use crate::pe::Kind;
use crate::pe::testing::{put, small_file};

/// The small file with machine code at 0x1100, where it also starts.
pub fn code_file(kind: Kind, code: &[u8]) -> Vec<u8> {
    let mut bytes = small_file(kind);
    let optional = 0x40 + 24;
    let section = optional + if kind == Kind::Bits64 { 240 } else { 224 };
    put(&mut bytes, optional + 16, &0x1100_u32.to_le_bytes());
    put(&mut bytes, section + 36, &0x6000_0020_u32.to_le_bytes());
    put(&mut bytes, 0x300, code);
    bytes
}

/// The same for ARM.
pub fn arm_file(words: &[u32]) -> Vec<u8> {
    let code: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut bytes = code_file(Kind::Bits64, &code);
    put(&mut bytes, 0x44, &0xAA64_u16.to_le_bytes());
    bytes
}
