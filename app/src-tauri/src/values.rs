//! What the emulator and the debugger show alike: values, and what they could mean.

use serde::Serialize;

use crate::views::hex;

/// Of memory that the user wants to see.
pub const MOST_LOOKED_AT: usize = 256;
pub const SHOWN_STACK: u64 = 24;
pub const LONGEST_NOTE: usize = 48;
const SHORTEST_TEXT: usize = 3;

/// A name or place, its value, and what the value could mean.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub name: String,
    pub value: String,
    pub note: Option<String>,
    pub is_changed: bool,
}

#[derive(Serialize)]
pub struct MemoryRow {
    pub address: String,
    pub bytes: String,
    pub text: String,
}

pub fn rows(address: u64, bytes: &[u8]) -> Vec<MemoryRow> {
    let rows = bytes.chunks(16).enumerate();
    rows.map(|(number, bytes)| MemoryRow {
        address: number_text(address.wrapping_add(number as u64 * 16)),
        bytes: hex(bytes),
        text: bytes
            .iter()
            .map(|&byte| letter(byte).unwrap_or('.'))
            .collect(),
    })
    .collect()
}

const NAMES: [&str; 8] = ["ax", "cx", "dx", "bx", "sp", "bp", "si", "di"];

/// The names of the whole registers, in the order of the processor.
pub fn register_names(is_64_bit: bool) -> Vec<String> {
    let (count, letter) = if is_64_bit { (16, 'r') } else { (8, 'e') };
    let name = |place: usize| match NAMES.get(place) {
        Some(name) => format!("{letter}{name}"),
        None => format!("r{place}"),
    };
    (0..count).map(name).collect()
}

/// An address that the user typed: a number, or the name of a register.
pub fn address_of(place: &str, registers: &[(String, u64)]) -> Result<u64, String> {
    let place = place.trim().to_ascii_lowercase();
    let register = registers.iter().find(|(name, _)| *name == place);
    let digits = place.strip_prefix("0x").unwrap_or(&place);
    let address = register
        .map(|&(_, value)| value)
        .or_else(|| u64::from_str_radix(digits, 16).ok());
    address.ok_or_else(|| "This is no address, for example 0x140001000 or rsp.".to_string())
}

pub fn number_text(value: u64) -> String {
    match value {
        0..=9 => value.to_string(),
        _ => format!("{value:#x}"),
    }
}

/// The same number as people write it. `size`: how many bytes an address has.
pub fn plain(size: usize, value: u64) -> Option<String> {
    let signed = match (size, value >> 31) {
        (4, 1) | (8, 1) => i64::from(value as u32 as i32),
        _ => value as i64,
    };
    matches!(signed, -1_000_000..=-1 | 10..=999_999_999).then(|| signed.to_string())
}

/// The decimal numbers of the processor that are not 0, or were not before.
pub fn decimal_cells(now: &[u128], before: &[u128]) -> impl Iterator<Item = Cell> {
    let pairs = now.iter().zip(before).enumerate();
    pairs
        .filter(|(_, (now, before))| **now != 0 || now != before)
        .map(|(place, (&now, before))| Cell {
            name: format!("xmm{place}"),
            value: format!("{now:#x}"),
            note: Some(decimals(now)),
            is_changed: now != *before,
        })
}

/// A text with one or two bytes for each letter.
pub fn text_in(bytes: &[u8]) -> Option<String> {
    let narrow: String = bytes
        .iter()
        .map_while(|&byte| letter(byte))
        .take(LONGEST_NOTE)
        .collect();
    if narrow.len() >= SHORTEST_TEXT {
        return Some(narrow);
    }
    let pairs = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
    let wide: String = pairs
        .map_while(|pair| letter(u8::try_from(pair).ok()?))
        .collect();
    (wide.len() >= SHORTEST_TEXT).then_some(wide)
}

pub fn letter(byte: u8) -> Option<char> {
    matches!(byte, b' '..=b'~').then_some(byte as char)
}

/// The same bits can be one long number or two short ones. Only the one that looks sensible helps.
pub fn decimals(value: u128) -> String {
    let long = f64::from_bits(value as u64);
    let short = f32::from_bits(value as u32);
    let is_sensible = |number: f64| number == 0.0 || (1e-6..1e15).contains(&number.abs());
    match is_sensible(long) && value as u64 != 0 || value as u32 == 0 {
        true => format!("{long}"),
        false if is_sensible(short.into()) => format!("{short}"),
        false => format!("{long:e}"),
    }
}

/// The names of those that are on, as the processor's manual writes them.
pub fn flags(flags: u64) -> String {
    let names = [
        (0, "CF"),
        (2, "PF"),
        (4, "AF"),
        (6, "ZF"),
        (7, "SF"),
        (10, "DF"),
        (11, "OF"),
    ];
    let on = names.iter().filter(|(bit, _)| flags >> bit & 1 != 0);
    let on: Vec<&str> = on.map(|&(_, name)| name).collect();
    if on.is_empty() {
        "-".to_string()
    } else {
        on.join(" ")
    }
}
