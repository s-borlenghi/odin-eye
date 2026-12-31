//! The export list: the functions that a library offers to others.
//!
//! It has three tables: the addresses of all functions, the names, and for each name the place of
//! its function in the first table. Functions without a name are asked for by number.

use super::bytes::{read_u16, read_u32};
use super::names::NameReader;
use super::{Error, Header, Layout};

// Distances from the start of the list.
const FIRST_NUMBER: usize = 16;
const FUNCTION_COUNT: usize = 20;
const NAME_COUNT: usize = 24;
const FUNCTIONS: usize = 28;
const NAMES: usize = 32;
const NAME_PLACES: usize = 36;

/// A name leads to its function with 16 bits, so more cannot be used.
const MOST_FUNCTIONS: u32 = 0x1_0000;

#[derive(Debug, PartialEq)]
pub struct Export {
    /// Safe to print: unusual bytes are shown as `\x1b`.
    pub name: Option<String>,
    pub number: u32,
    pub address: u32,
    /// Another library's function that is used instead, such as `NTDLL.RtlAllocateHeap`.
    pub forward: Option<String>,
}

/// All functions that the file offers, in the order of their numbers.
pub fn read_exports(bytes: &[u8], header: &Header, layout: &Layout) -> Result<Vec<Export>, Error> {
    let Some(directory) = header.exports else {
        return Ok(Vec::new());
    };
    let mut reader = NameReader::new(bytes, layout);
    let list = reader.position(directory.address)?;
    let field = |distance| read_u32(bytes, list + distance).ok_or(Error::TooShort);

    let function_count = field(FUNCTION_COUNT)?;
    let name_count = field(NAME_COUNT)?;
    if function_count > MOST_FUNCTIONS || name_count > MOST_FUNCTIONS {
        return Err(Error::ListTooLong);
    }

    let mut names = vec![None; function_count as usize];
    if name_count > 0 {
        let name_table = reader.position(field(NAMES)?)?;
        let place_table = reader.position(field(NAME_PLACES)?)?;
        for entry in 0..name_count as usize {
            let name = read_u32(bytes, name_table + entry * 4).ok_or(Error::TooShort)?;
            let place = read_u16(bytes, place_table + entry * 2).ok_or(Error::TooShort)?;
            if let Some(slot) = names.get_mut(place as usize) {
                *slot = Some(reader.read(name)?);
            }
        }
    }

    let mut exports = Vec::new();
    if function_count == 0 {
        return Ok(exports);
    }
    let first_number = field(FIRST_NUMBER)?;
    let functions = reader.position(field(FUNCTIONS)?)?;
    for (place, name) in names.into_iter().enumerate() {
        let address = read_u32(bytes, functions + place * 4).ok_or(Error::TooShort)?;
        // The numbers may have gaps.
        if address == 0 {
            continue;
        }
        // An address inside of the list itself leads to a text: the name of another function.
        let forward = if directory.contains(address) {
            Some(reader.read(address)?)
        } else {
            None
        };
        exports.push(Export {
            name,
            number: first_number.wrapping_add(place as u32),
            address,
            forward,
        });
    }
    Ok(exports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::{Directory, Kind, read_sections};

    /// Adds a list at 0x1100: function 5 is `Run`, 6 is missing, 7 has no name, 8 is elsewhere.
    fn exports(change: impl Fn(&mut Vec<u8>)) -> Result<Vec<Export>, Error> {
        let mut bytes = small_file(Kind::Bits64);
        let list = 0x300;
        for (distance, value) in [
            (FIRST_NUMBER, 5_u32),
            (FUNCTION_COUNT, 4),
            (NAME_COUNT, 1),
            (FUNCTIONS, 0x1140),
            (NAMES, 0x1150),
            (NAME_PLACES, 0x1154),
            (0x40, 0x1010),
            (0x48, 0x1020),
            (0x4C, 0x1168),
            (0x50, 0x1160),
        ] {
            put(&mut bytes, list + distance, &value.to_le_bytes());
        }
        put(&mut bytes, 0x360, b"Run\0");
        put(&mut bytes, 0x368, b"other.Go\0");
        change(&mut bytes);

        let mut header = Header::read(&bytes).unwrap();
        header.exports = Some(Directory {
            address: 0x1100,
            size: 0x80,
        });
        let layout = Layout::new(&read_sections(&bytes, &header).unwrap());
        read_exports(&bytes, &header, &layout)
    }

    #[test]
    fn reads_names_numbers_and_forwards() {
        let exports = exports(|_| {}).unwrap();

        assert_eq!(exports.len(), 3);
        assert_eq!(exports[0].name.as_deref(), Some("Run"));
        assert_eq!((exports[0].number, exports[0].address), (5, 0x1010));
        assert_eq!((exports[1].number, exports[1].address), (7, 0x1020));
        assert_eq!(exports[1].name, None);
        assert_eq!(exports[2].forward.as_deref(), Some("other.Go"));
    }

    #[test]
    fn refuses_a_list_that_is_too_long() {
        let result = exports(|bytes| put(bytes, 0x300 + FUNCTION_COUNT, &[0xFF; 4]));
        assert_eq!(result, Err(Error::ListTooLong));
    }

    #[test]
    fn damaged_lists_never_crash() {
        for place in 0x300..0x380 {
            for value in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                let _ = exports(|bytes| bytes[place] = value);
            }
        }
    }
}
