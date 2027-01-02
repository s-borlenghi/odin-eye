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
