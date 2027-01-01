//! What the compiler left in the file for its debugger. Only one thing is of interest here.

use super::bytes::read_u32;
use super::{Header, Layout};

const ENTRY_SIZE: usize = 28;
const TYPE: usize = 12;
const MOST_ENTRIES: usize = 64;

/// This entry says: the same source always gives the same file. So the time in the header is a
/// check number that only looks like a time.
const ALWAYS_THE_SAME: u32 = 16;

/// Whether the time in the header can be a time. Windows itself is built without one.
pub fn has_real_time(bytes: &[u8], header: &Header, layout: &Layout) -> bool {
    let Some(directory) = header.debug else {
        return true;
    };
    let Some(list) = layout.position_of(directory.address) else {
        return true;
    };
    let count = (directory.size as usize / ENTRY_SIZE).min(MOST_ENTRIES);
    (0..count)
        .all(|entry| read_u32(bytes, list + entry * ENTRY_SIZE + TYPE) != Some(ALWAYS_THE_SAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::{Directory, Kind, read_sections};

    #[test]
    fn a_check_number_is_no_time() {
        let mut bytes = small_file(Kind::Bits64);
        let mut header = Header::read(&bytes).unwrap();
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());
        assert!(has_real_time(&bytes, &header, &layout));

        header.debug = Some(Directory {
            address: 0x1100,
            size: 56,
        });
        assert!(has_real_time(&bytes, &header, &layout));
        put(&mut bytes, 0x300 + 28 + 12, &16_u32.to_le_bytes());
        assert!(!has_real_time(&bytes, &header, &layout));
    }
}
