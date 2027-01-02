//! The function table of 64-bit programs. Windows needs it to clean up after an error; for us it
//! says where almost every function starts and ends.

use super::bytes::read_u32;
use super::{Header, Layout, Machine};

const ENTRY_SIZE: usize = 12;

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
    if header.machine != Machine::X64 {
        return Vec::new();
    }
    let Some(table) = layout.position_of(directory.address) else {
        return Vec::new();
    };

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
