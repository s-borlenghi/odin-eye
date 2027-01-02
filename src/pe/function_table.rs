//! The function table of 64-bit programs. Windows needs it to clean up after an error; for us it
//! says where almost every function starts and ends.

use super::bytes::read_u32;
use super::{Header, Layout, Machine};

const ENTRY_SIZE: usize = 12;
const ARM_ENTRY_SIZE: usize = 8;

/// This bit of the clean-up data means: the entry is a part of another function.
const IS_PART: u8 = 0x20;

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct TableEntry {
    pub start: u32,
    /// The first address after the function.
    pub end: u32,
    /// Compilers move code that is rarely used away from its function.
    pub is_part: bool,
}

/// All entries, sorted by their start and without overlaps, so that reading the code of all of
/// them takes O(n) steps for n bytes. Entries that make no sense are left out.
pub fn read_function_table(bytes: &[u8], header: &Header, layout: &Layout) -> Vec<TableEntry> {
    let Some(directory) = header.function_table else {
        return Vec::new();
    };
    let Some(table) = layout.position_of(directory.address) else {
        return Vec::new();
    };
    match header.machine {
        Machine::X64 => {}
        Machine::Arm64 => return read_arm_table(bytes, table, directory.size as usize, layout),
        _ => return Vec::new(),
    }

    let mut entries = Vec::new();
    for number in 0..directory.size as usize / ENTRY_SIZE {
        let entry = table + number * ENTRY_SIZE;
        let (Some(start), Some(end), Some(cleanup)) = (
            read_u32(bytes, entry),
            read_u32(bytes, entry + 4),
            read_u32(bytes, entry + 8),
        ) else {
            break;
        };
        if start == 0 || end <= start {
            continue;
        }
        let flags = layout
            .position_of(cleanup)
            .and_then(|position| bytes.get(position));
        entries.push(TableEntry {
            start,
            end,
            is_part: flags.is_some_and(|flags| flags & IS_PART != 0),
        });
    }

    sort_entries(entries)
}

/// Programs for ARM have shorter entries: the start, and then the clean-up data itself or where it
/// is. Both say how long the function is, in instructions of 4 bytes. Compilers write several
/// entries for one function if it saves its registers in several steps.
fn read_arm_table(bytes: &[u8], table: usize, size: usize, layout: &Layout) -> Vec<TableEntry> {
    let mut entries = Vec::new();
    for number in 0..size / ARM_ENTRY_SIZE {
        let entry = table + number * ARM_ENTRY_SIZE;
        let (Some(start), Some(data)) = (read_u32(bytes, entry), read_u32(bytes, entry + 4)) else {
            break;
        };
        let position = layout.position_of(data).filter(|_| data & 3 == 0);
        let count = match data & 3 {
            0 => {
                let first = position.and_then(|position| read_u32(bytes, position));
                first.map(|data| data & 0x3_FFFF)
            }
            _ => Some(data >> 2 & 0x7FF),
        };
        let end = count.and_then(|count| start.checked_add(count * 4));
        if let Some(end) = end.filter(|&end| start != 0 && end > start) {
            entries.push(TableEntry {
                start,
                end,
                // A part has no own beginning that could be undone.
                is_part: data & 3 == 2 || position.is_some_and(|at| continues(bytes, at)),
            });
        }
    }
    let mut whole: Vec<TableEntry> = Vec::new();
    for entry in sort_entries(entries) {
        let goes_on = |before: &TableEntry| {
            let last = layout.position_of(before.end - 4);
            let last = last.and_then(|position| read_u32(bytes, position));
            // Not behind `b`, `br` or `ret`: there, the part of another function can follow.
            before.end == entry.start
                && last.is_some_and(|word| word >> 26 != 5 && word >> 25 != 0x6B)
        };
        match whole.last_mut() {
            Some(before) if entry.is_part && goes_on(before) => before.end = entry.end,
            _ => whole.push(entry),
        }
    }
    whole
}

/// Whether the clean-up data at a place in the file is for a later part of a function: then the
/// steps to undo have a mark, and behind it those of the part before.
fn continues(bytes: &[u8], position: usize) -> bool {
    const LAST: u8 = 0xE4;
    const LAST_OF_PART: u8 = 0xE5;
    let Some(first) = read_u32(bytes, position) else {
        return false;
    };
    let (ends, size) = (first >> 22 & 0x1F, first >> 27);
    let (ends, size, start) = match (ends, size) {
        // More than fits there is in a second number.
        (0, 0) => {
            let Some(more) = read_u32(bytes, position + 4) else {
                return false;
            };
            (more & 0xFFFF, more >> 16 & 0xFF, position + 8)
        }
        _ => (ends, size, position + 4),
    };
    // With this bit there is only one end, and no list of them.
    let ends = if first >> 21 & 1 == 1 { 0 } else { ends };
    let start = start + ends as usize * 4;
    let Some(steps) = bytes.get(start..start + size as usize * 4) else {
        return false;
    };
    let mut place = 0;
    while let Some(&step) = steps.get(place) {
        match step {
            LAST => return false,
            LAST_OF_PART => return true,
            _ => {}
        }
        place += match step {
            0xC0..=0xDF | 0xE2 | 0xF8 => 2,
            0xE7 | 0xF9 => 3,
            0xE0 | 0xFA => 4,
            0xFB => 5,
            _ => 1,
        };
    }
    false
}

/// Sorts functions by their start and cuts those that reach into the next one.
pub fn sort_entries(mut entries: Vec<TableEntry>) -> Vec<TableEntry> {
    entries.sort_by_key(|entry| entry.start);
    entries.dedup_by_key(|entry| entry.start);
    for place in 1..entries.len() {
        entries[place - 1].end = entries[place - 1].end.min(entries[place].start);
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::{Directory, Kind, read_sections};

    #[test]
    fn reads_the_table_for_arm() {
        let mut bytes = small_file(Kind::Bits64);
        // The clean-up data at 0x1180 says 5 instructions, and has more in its upper bits.
        put(&mut bytes, 0x380, &0x1080_0005_u32.to_le_bytes());
        let table = [0x1040_u32, 0x1180, 0x1060, 3 << 2 | 1, 0x1070, 2 << 2 | 2];
        for (place, value) in table.iter().enumerate() {
            put(&mut bytes, 0x300 + place * 4, &value.to_le_bytes());
        }
        let mut header = Header::read(&bytes).unwrap();
        header.machine = Machine::Arm64;
        header.function_table = Some(Directory {
            address: 0x1100,
            size: 24,
        });
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());
        let entries = read_function_table(&bytes, &header, &layout);
        let entries: Vec<_> = entries
            .iter()
            .map(|e| (e.start, e.end, e.is_part))
            .collect();
        assert_eq!(
            entries,
            [
                (0x1040, 0x1054, false),
                (0x1060, 0x106C, false),
                (0x1070, 0x1078, true)
            ]
        );
    }

    #[test]
    fn a_function_for_arm_can_have_several_entries() {
        let mut bytes = small_file(Kind::Bits64);
        // Four instructions each. The second part says so with E5; the third one is behind `ret`.
        for (place, steps) in [
            (0x380, [0x81, 0xE4, 0, 0]),
            (0x388, [0xC8, 0xE4, 0xE5, 0xE4]),
        ] {
            put(
                &mut bytes,
                place,
                &(1_u32 << 27 | 1 << 21 | 4).to_le_bytes(),
            );
            put(&mut bytes, place + 4, &steps);
        }
        put(&mut bytes, 0x24C, &0xD503_201F_u32.to_le_bytes()); // nop
        put(&mut bytes, 0x25C, &0xD65F_03C0_u32.to_le_bytes()); // ret
        let table = [0x1040_u32, 0x1180, 0x1050, 0x1188, 0x1060, 0x1188];
        for (place, value) in table.iter().enumerate() {
            put(&mut bytes, 0x300 + place * 4, &value.to_le_bytes());
        }
        let header = Header::read(&bytes).unwrap();
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());
        let entries = read_arm_table(&bytes, 0x300, 24, &layout);
        let entries = entries.iter();
        let entries: Vec<_> = entries.map(|e| (e.start, e.end, e.is_part)).collect();
        assert_eq!(entries, [(0x1040, 0x1060, false), (0x1060, 0x1070, true)]);
    }

    #[test]
    fn sorts_entries_and_removes_overlaps() {
        let mut bytes = small_file(Kind::Bits64);
        // The clean-up data at 0x1180 says "part", the one at 0x1184 does not.
        bytes[0x380] = 0x21;
        bytes[0x384] = 0x01;
        for (place, value) in [
            0x1020_u32, 0x1030, 0x1180, // a part
            0x1010, 0x1028, 0x1184, // reaches into the one above
            0x1040, 0x1040, 0x1184, // empty
        ]
        .iter()
        .enumerate()
        {
            put(&mut bytes, 0x300 + place * 4, &value.to_le_bytes());
        }
        let mut header = Header::read(&bytes).unwrap();
        header.function_table = Some(Directory {
            address: 0x1100,
            size: 36,
        });
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());

        let entry = |start, end, is_part| TableEntry {
            start,
            end,
            is_part,
        };
        assert_eq!(
            read_function_table(&bytes, &header, &layout),
            [entry(0x1010, 0x1020, false), entry(0x1020, 0x1030, true)]
        );
    }
}
