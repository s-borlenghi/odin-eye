//! Reads numbers from bytes, smallest part first. `None` if the bytes are not there.

pub fn read_u16(bytes: &[u8], position: usize) -> Option<u16> {
    let end = position.checked_add(2)?;
    let two = bytes.get(position..end)?;

    Some(u16::from_le_bytes(two.try_into().ok()?))
}

pub fn read_u32(bytes: &[u8], position: usize) -> Option<u32> {
    let end = position.checked_add(4)?;
    let four = bytes.get(position..end)?;

    Some(u32::from_le_bytes(four.try_into().ok()?))
}

pub fn read_u64(bytes: &[u8], position: usize) -> Option<u64> {
    let end = position.checked_add(8)?;
    let eight = bytes.get(position..end)?;

    Some(u64::from_le_bytes(eight.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_smallest_part_first() {
        assert_eq!(read_u16(&[0x64, 0x86], 0), Some(0x8664));
        assert_eq!(read_u32(&[0xF8, 0x00, 0x00, 0x00], 0), Some(0xF8));
        assert_eq!(
            read_u64(&[0, 0, 0, 0x40, 1, 0, 0, 0], 0),
            Some(0x1_4000_0000)
        );
    }

    #[test]
    fn refuses_to_read_past_the_end() {
        assert_eq!(read_u32(&[0; 10], 8), None);
        assert_eq!(read_u32(&[0; 10], usize::MAX), None);
    }
}

/// A tiny invented program, so that the tests need no real files.
#[cfg(test)]
pub mod testing {
    use crate::pe::Kind;

    pub fn put(bytes: &mut [u8], position: usize, new: &[u8]) {
        bytes[position..position + new.len()].copy_from_slice(new);
    }

    /// One section, `.rdata`, at 0x200 in the file and 0x1000 in memory. It holds the import
    /// list: from `test.dll` the function `Open` and the function with the number 7.
    pub fn small_file(kind: Kind) -> Vec<u8> {
        let mut bytes = vec![0; 0x400];
        let (machine, magic, optional_size, directories) = match kind {
            Kind::Bits32 => (0x014C_u16, 0x010B_u16, 224_u16, 96),
            Kind::Bits64 => (0x8664, 0x020B, 240, 112),
        };
        let optional = 0x40 + 24;

        put(&mut bytes, 0, b"MZ");
        put(&mut bytes, 0x3C, &0x40_u32.to_le_bytes());
        put(&mut bytes, 0x40, b"PE\0\0");
        put(&mut bytes, 0x44, &machine.to_le_bytes());
        put(&mut bytes, 0x46, &1_u16.to_le_bytes());
        put(&mut bytes, 0x54, &optional_size.to_le_bytes());

        put(&mut bytes, optional, &magic.to_le_bytes());
        put(&mut bytes, optional + 16, &0x1234_u32.to_le_bytes());
        match kind {
            Kind::Bits32 => put(&mut bytes, optional + 28, &0x40_0000_u32.to_le_bytes()),
            Kind::Bits64 => put(&mut bytes, optional + 24, &0x1_4000_0000_u64.to_le_bytes()),
        }
        put(
            &mut bytes,
            optional + directories - 4,
            &16_u32.to_le_bytes(),
        );
        put(
            &mut bytes,
            optional + directories + 8,
            &0x1000_u32.to_le_bytes(),
        );

        let section = optional + optional_size as usize;
        put(&mut bytes, section, b".rdata");
        put(&mut bytes, section + 8, &0x200_u32.to_le_bytes());
        put(&mut bytes, section + 12, &0x1000_u32.to_le_bytes());
        put(&mut bytes, section + 16, &0x200_u32.to_le_bytes());
        put(&mut bytes, section + 20, &0x200_u32.to_le_bytes());
        put(&mut bytes, section + 36, &0x4000_0040_u32.to_le_bytes());

        // The library: its two function tables are at 0x1040 and 0x1080, its name at 0x10C0.
        put(&mut bytes, 0x200, &0x1040_u32.to_le_bytes());
        put(&mut bytes, 0x20C, &0x10C0_u32.to_le_bytes());
        put(&mut bytes, 0x210, &0x1080_u32.to_le_bytes());
        put(&mut bytes, 0x2C0, b"test.dll\0");
        put(&mut bytes, 0x2E2, b"Open\0");
        for table in [0x240, 0x280] {
            match kind {
                Kind::Bits32 => {
                    put(&mut bytes, table, &0x10E0_u32.to_le_bytes());
                    put(&mut bytes, table + 4, &(1_u32 << 31 | 7).to_le_bytes());
                }
                Kind::Bits64 => {
                    put(&mut bytes, table, &0x10E0_u64.to_le_bytes());
                    put(&mut bytes, table + 8, &(1_u64 << 63 | 7).to_le_bytes());
                }
            }
        }
        bytes
    }
}
