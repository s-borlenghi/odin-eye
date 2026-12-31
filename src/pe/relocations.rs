//! The relocation table: every place that holds a full address. Windows corrects them when the
//! program is not loaded where it wanted to be; for us it shows which data leads to code or texts.
//!
//! It has a block for each 4 KB of memory: the address, the size of the block, and then 16 bits
//! for each place: 4 bits say what stands there, 12 bits how far into the 4 KB.

use super::bytes::{read_u16, read_u32};
use super::{Header, Kind, Layout};

const HEAD_SIZE: usize = 8;
const FULL_32: u16 = 3;
const FULL_64: u16 = 10;

/// The addresses of all places that hold a full address. A damaged table is read up to the damage.
pub fn read_relocations(bytes: &[u8], header: &Header, layout: &Layout) -> Vec<u32> {
    let Some(directory) = header.relocations else {
        return Vec::new();
    };
    let Some(start) = layout.position_of(directory.address) else {
        return Vec::new();
    };
    let wanted = match header.kind {
        Kind::Bits32 => FULL_32,
        Kind::Bits64 => FULL_64,
    };

    let mut places = Vec::new();
    let end = start.saturating_add(directory.size as usize);
    let mut block = start;
    while block + HEAD_SIZE <= end {
        let (Some(page), Some(size)) = (read_u32(bytes, block), read_u32(bytes, block + 4)) else {
            break;
        };
        let block_end = block.saturating_add(size as usize);
        if (size as usize) < HEAD_SIZE || block_end > end {
            break;
        }
        for entry in (block + HEAD_SIZE..block_end).step_by(2) {
            let Some(value) = read_u16(bytes, entry) else {
                return places;
            };
            if value >> 12 == wanted {
                places.extend(page.checked_add(u32::from(value & 0xFFF)));
            }
        }
        block = block_end;
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::{Directory, read_sections};

    fn relocations(size: u32, block_size: u32) -> Vec<u32> {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x300, &0x1000_u32.to_le_bytes());
        put(&mut bytes, 0x304, &block_size.to_le_bytes());
        for (place, value) in [0xA010_u16, 0x0000, 0xA018, 0x3020].iter().enumerate() {
            put(&mut bytes, 0x308 + place * 2, &value.to_le_bytes());
        }
        let mut header = Header::read(&bytes).unwrap();
        header.relocations = Some(Directory {
            address: 0x1100,
            size,
        });
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());
        read_relocations(&bytes, &header, &layout)
    }

    #[test]
    fn reads_the_places_of_the_right_size() {
        assert_eq!(relocations(16, 16), [0x1010, 0x1018]);
    }

    #[test]
    fn stops_at_damage() {
        assert_eq!(relocations(16, 0), []);
        assert_eq!(relocations(16, 17), []);
        assert_eq!(relocations(4, 16), []);
        assert_eq!(relocations(u32::MAX, u32::MAX).len(), 2);
    }
}
