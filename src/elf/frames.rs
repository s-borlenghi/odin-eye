//! The clean-up data (`.eh_frame`). It says how to leave each function after an error, and so where
//! almost every function starts and ends.
//!
//! It is a list of entries of two kinds. One kind says how the addresses in others are written, the
//! other has the start and the size of a function.

use std::collections::HashMap;

use super::header::{Fields, FramesPlace, from_base};
use crate::pe::bytes::{read_u16, read_u32, read_u64};
use crate::pe::{Kind, Layout, TableEntry};

// How an address is written: the lower half says its size, the upper half where it counts from.
const IS_MISSING: u8 = 0xFF;
const FROM_HERE: u8 = 0x10;
const FROM_INDEX: u8 = 0x30;

struct Reader<'a> {
    fields: Fields<'a>,
    /// What is added to a position in the file to get the address in memory.
    distance: u64,
    index: u64,
}

pub fn read(
    bytes: &[u8],
    kind: Kind,
    base: u64,
    layout: &Layout,
    place: FramesPlace,
) -> Vec<TableEntry> {
    find(bytes, kind, base, layout, place).unwrap_or_default()
}

fn find(
    bytes: &[u8],
    kind: Kind,
    base: u64,
    layout: &Layout,
    place: FramesPlace,
) -> Option<Vec<TableEntry>> {
    let mut start = layout.position_of(place.address)?;
    let mut end = start.saturating_add(place.size as usize);
    let mut reader = Reader {
        fields: Fields { bytes, kind },
        distance: base + u64::from(place.address) - start as u64,
        index: base + u64::from(place.address),
    };
    if place.is_index {
        // The size of the list is not known, but it has an end.
        let mut at = start + 4;
        let address = reader.address(&mut at, *bytes.get(start + 1)?)?;
        let address = from_base(address, base)?;
        start = layout.position_of(address)?;
        reader.distance = base + u64::from(address) - start as u64;
        end = bytes.len();
    }

    let mut entries = Vec::new();
    let mut ways: HashMap<usize, Option<u8>> = HashMap::new();
    let mut at = start;
    while at < end {
        let Some(size) = read_u32(bytes, at) else {
            break;
        };
        let head = at;
        at += 4;
        let mut size = u64::from(size);
        if size == 0 {
            // The end, but some programs have several lists one behind the other.
            if place.is_index {
                break;
            }
            continue;
        }
        if size == 0xFFFF_FFFF {
            size = read_u64(bytes, at)?;
            at += 8;
        }
        let next = usize::try_from(size)
            .ok()
            .and_then(|size| at.checked_add(size));
        let Some(next) = next.filter(|&next| next <= bytes.len()) else {
            break;
        };
        let Some(back) = read_u32(bytes, at) else {
            break;
        };
        if back != 0 {
            let first = at.checked_sub(back as usize);
            let way = first.and_then(|first| {
                let way = ways.entry(first);
                *way.or_insert_with(|| reader.way_of(first))
            });
            let mut inner = at + 4;
            if let Some(way) = way
                && let Some(start) = reader.address(&mut inner, way)
                && let Some(size) = reader.address(&mut inner, way & 0x0F)
                && let Some(start) = from_base(start, base)
                && let Some(end) = u32::try_from(size).ok().and_then(|s| start.checked_add(s))
                && end > start
                && start != 0
            {
                entries.push(TableEntry {
                    start,
                    end,
                    is_part: false,
                });
            }
        }
        at = next.max(head + 4);
    }
    Some(entries)
}

impl Reader<'_> {
    /// How the entries write their addresses that belong to the one at `start`.
    fn way_of(&self, start: usize) -> Option<u8> {
        let bytes = self.fields.bytes;
        // The long form is not used by any compiler for this kind.
        if read_u32(bytes, start)? == 0xFFFF_FFFF || read_u32(bytes, start + 4)? != 0 {
            return None;
        }
        let version = *bytes.get(start + 8)?;
        let letters = start + 9;
        let count = bytes
            .get(letters..)?
            .iter()
            .take(16)
            .position(|&b| b == 0)?;
        let mut at = letters + count + 1;
        // Two factors, and the register with the way back.
        skip_number(bytes, &mut at)?;
        skip_number(bytes, &mut at)?;
        match version {
            1 => at += 1,
            _ => skip_number(bytes, &mut at)?,
        }
        let letters = bytes.get(letters..letters + count)?;
        if letters.first() != Some(&b'z') {
            return Some(0);
        }
        skip_number(bytes, &mut at)?;
        for letter in &letters[1..] {
            match letter {
                b'R' => return bytes.get(at).copied(),
                b'L' => at += 1,
                b'P' => {
                    let way = *bytes.get(at)?;
                    at += 1;
                    self.address(&mut at, way)?;
                }
                _ => {}
            }
        }
        Some(0)
    }

    fn address(&self, at: &mut usize, way: u8) -> Option<u64> {
        if way == IS_MISSING {
            return None;
        }
        let here = (*at as u64).wrapping_add(self.distance);
        let bytes = self.fields.bytes;
        let (number, size) = match way & 0x0F {
            0 => (self.fields.word(*at)?, self.fields.kind.address_size()),
            2 => (read_u16(bytes, *at)?.into(), 2),
            3 => (read_u32(bytes, *at)?.into(), 4),
            4 | 0xC => (read_u64(bytes, *at)?, 8),
            0xA => (read_u16(bytes, *at)? as i16 as u64, 2),
            0xB => (read_u32(bytes, *at)? as i32 as u64, 4),
            _ => return None,
        };
        *at += size;
        let address = match way & 0x70 {
            0 => number,
            FROM_HERE => number.wrapping_add(here),
            FROM_INDEX => number.wrapping_add(self.index),
            _ => return None,
        };
        Some(match self.fields.kind {
            Kind::Bits32 => address & 0xFFFF_FFFF,
            Kind::Bits64 => address,
        })
    }
}

/// A number that takes as many bytes as it needs: all but the last one have their highest bit set.
fn skip_number(bytes: &[u8], at: &mut usize) -> Option<()> {
    let size = bytes.get(*at..)?.iter().take(10).position(|&b| b < 0x80)?;
    *at += size + 1;
    Some(())
}
