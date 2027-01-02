//! The small functions through which a program calls those of other libraries (`.plt`). Each one
//! only jumps to an address that the loader writes.

use super::header::{Table, from_base};
use crate::pe::bytes::read_u32;
use crate::pe::{Header, Kind, Machine, TableEntry};

const ENTRY_SIZE: u32 = 16;

pub struct Stub {
    pub function: TableEntry,
    /// Where the address stands that it jumps to.
    pub slot: Option<u32>,
    /// Where the jump is.
    pub jump: u32,
    /// The jump counts from a register, so reading it alone does not tell where it goes.
    pub is_hidden: bool,
}

/// `slots` is where code that can be loaded anywhere counts from in 32-bit programs.
pub fn find(
    bytes: &[u8],
    header: &Header,
    base: u64,
    tables: &[Table],
    slots: Option<u32>,
) -> Vec<Stub> {
    let mut stubs = Vec::new();
    if !matches!(header.machine, Machine::X86 | Machine::X64 | Machine::Arm64) {
        return stubs;
    }
    for table in tables.iter().filter(|table| table.is_stubs()) {
        let place = from_base(table.address, base);
        let (Some(first), Ok(position), Ok(size)) = (
            place,
            usize::try_from(table.position),
            u32::try_from(table.size),
        ) else {
            continue;
        };
        if header.machine == Machine::Arm64 {
            let end = position.saturating_add(size as usize).min(bytes.len());
            if let Some(code) = bytes.get(position..end) {
                find_arm(code, first, base, &mut stubs);
            }
            continue;
        }
        let step = match table.entry_size {
            8 => 8,
            _ => ENTRY_SIZE,
        };
        for number in 0..size / step {
            let distance = number * step;
            let Some(start) = first.checked_add(distance) else {
                break;
            };
            let at = position + distance as usize;
            let Some(code) = bytes.get(at..at + step as usize) else {
                break;
            };
            let found = read_jump(code, (header.kind, base), start, slots);
            stubs.push(Stub {
                function: TableEntry {
                    start,
                    end: start.saturating_add(step),
                    is_part: false,
                },
                slot: found.map(|(_, slot, _)| slot),
                jump: start + found.map_or(0, |(before, ..)| before),
                is_hidden: found.is_some_and(|(.., is_hidden)| is_hidden),
            });
        }
    }
    stubs
}

/// On ARM each of them makes the address of its place in two steps, and the third one loads what
/// is there: `adrp x16`, `ldr x17`, `add x16`, `br x17`.
fn find_arm(code: &[u8], first: u32, base: u64, stubs: &mut Vec<Stub>) {
    let word = |at: usize| read_u32(code, at).unwrap_or_default();
    let mut last_end = 0;
    for at in (0..code.len().saturating_sub(12)).step_by(4) {
        let (page, load, jump) = (word(at), word(at + 4), word(at + 12));
        let is_stub = page & 0x9F00_001F == 0x9000_0010
            && load & 0xFFC0_03FF == 0xF940_0211
            && matches!(jump, 0xD61F_0220 | 0xD71F_0A30);
        let Some(place) = first.checked_add(at as u32).filter(|_| is_stub) else {
            continue;
        };
        let pages = ((page << 8) as i32 >> 13) << 2 | (page >> 29 & 3) as i32;
        let here = base.wrapping_add(place.into()) & !0xFFF;
        let slot = here
            .wrapping_add_signed(i64::from(pages) << 12)
            .wrapping_add(u64::from(load >> 10 & 0xFFF) * 8);
        // A mark for a protection can stand before it.
        let before = if at >= last_end + 4 && word(at - 4) == 0xD503_245F {
            4
        } else {
            0
        };
        last_end = at + 16;
        stubs.push(Stub {
            function: TableEntry {
                start: place - before,
                end: place.saturating_add(16),
                is_part: false,
            },
            slot: slot.checked_sub(base).and_then(|slot| slot.try_into().ok()),
            jump: place.saturating_add(12),
            is_hidden: false,
        });
    }
}

/// How many bytes are before the jump, where the address stands, and whether that is hidden.
fn read_jump(
    code: &[u8],
    (kind, base): (Kind, u64),
    start: u32,
    slots: Option<u32>,
) -> Option<(u32, u32, bool)> {
    let mut before = 0;
    // `endbr64` and `endbr32` mark places that a protection allows to jump to.
    if code.starts_with(&[0xF3, 0x0F, 0x1E]) {
        before += 4;
    }
    // Before a jump this byte also belongs to a protection, and changes nothing.
    let at_jump = before + usize::from(code.get(before) == Some(&0xF2));
    let what = code.get(at_jump..at_jump + 2)?;
    let number = read_u32(code, at_jump + 2)?;
    let after = start.wrapping_add(at_jump as u32 + 6);
    let (slot, is_hidden) = match (what, kind) {
        ([0xFF, 0x25], Kind::Bits64) => (after.wrapping_add(number), false),
        ([0xFF, 0x25], Kind::Bits32) => (number.wrapping_sub(base as u32), false),
        ([0xFF, 0xA3], Kind::Bits32) => (slots?.wrapping_add(number), true),
        _ => return None,
    };
    Some((before as u32, slot, is_hidden))
}
