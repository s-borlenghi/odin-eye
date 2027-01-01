//! The import list: which functions a program asks other libraries for.
//!
//! It is a table with one entry for each library. Each entry leads to the library's name and to
//! a second table with one number for each function. That number is either the place of the
//! function's name or, if its highest bit is set, the function's number in the library.
//!
//! A second list has the libraries that are loaded later, when one of their functions is used for
//! the first time. Its entries look different, but lead to the same tables.

use super::bytes::{read_u32, read_u64};
use super::names::NameReader;
use super::{Error, Header, Kind, Layout};

// The size of one library's entry, and distances from its start.
const ENTRY_SIZE: usize = 20;
const NAME_TABLE: usize = 0;
const NAME: usize = 12;
const ADDRESS_TABLE: usize = 16;

// The same for a library that is loaded later.
const DELAYED_ENTRY_SIZE: usize = 32;
const DELAYED_FLAGS: usize = 0;
const DELAYED_NAME: usize = 4;
const DELAYED_ADDRESS_TABLE: usize = 12;
const DELAYED_NAME_TABLE: usize = 16;

/// Without this flag the addresses are not counted from the image base. Very old programs do it.
const COUNTED_FROM_BASE: u32 = 1;

/// Two bytes stand before each function's name: a hint for Windows where to search.
const HINT_SIZE: u32 = 2;

#[derive(Debug, PartialEq)]
pub struct Library {
    /// Safe to print: unusual bytes are shown as `\x1b`.
    pub name: String,
    pub functions: Vec<Function>,
    /// For each function the place where its address stands while the program runs.
    pub slots: Vec<u32>,
    /// Loaded only when one of its functions is used.
    pub is_delayed: bool,
}

impl Library {
    /// Its functions, and where their addresses stand.
    pub fn places(&self) -> impl Iterator<Item = (&Function, u32)> {
        self.functions.iter().zip(self.slots.iter().copied())
    }
}

#[derive(Debug, PartialEq)]
pub enum Function {
    /// Safe to print, like the library's name.
    Name(String),
    /// Some libraries offer functions by number only.
    Number(u16),
}

/// All libraries with their functions, in the order of the file.
pub fn read_imports(bytes: &[u8], header: &Header, layout: &Layout) -> Result<Vec<Library>, Error> {
    let Some(directory) = header.imports else {
        return Ok(Vec::new());
    };
    let mut reader = NameReader::new(bytes, layout);
    let table = reader.position(directory.address)?;

    let mut libraries = Vec::new();
    for number in 0.. {
        let entry = table + number * ENTRY_SIZE;
        let name = read_u32(bytes, entry + NAME).ok_or(Error::TooShort)?;
        let names = read_u32(bytes, entry + NAME_TABLE).ok_or(Error::TooShort)?;
        let addresses = read_u32(bytes, entry + ADDRESS_TABLE).ok_or(Error::TooShort)?;

        // The last entry is empty.
        if name == 0 || addresses == 0 {
            break;
        }

        // Some old programs have only the second table. Both hold the same in a file.
        let functions = if names != 0 { names } else { addresses };
        let functions = read_functions(bytes, header.kind, &mut reader, functions, 0)?;
        libraries.push(Library {
            slots: slots(addresses, functions.len(), header.kind),
            functions,
            name: reader.read(name)?,
            is_delayed: false,
        });
    }
    Ok(libraries)
}

/// The libraries that are loaded later, in the order of the file.
pub fn read_delayed_imports(
    bytes: &[u8],
    header: &Header,
    layout: &Layout,
) -> Result<Vec<Library>, Error> {
    let Some(directory) = header.delayed_imports else {
        return Ok(Vec::new());
    };
    let mut reader = NameReader::new(bytes, layout);
    let table = reader.position(directory.address)?;

    let mut libraries = Vec::new();
    for number in 0.. {
        let entry = table + number * DELAYED_ENTRY_SIZE;
        let field = |distance| read_u32(bytes, entry + distance).ok_or(Error::TooShort);
        let name = field(DELAYED_NAME)?;
        // The last entry is empty.
        if name == 0 {
            break;
        }

        // Only 32-bit programs can have full addresses here, because the fields have 32 bits.
        let base = match field(DELAYED_FLAGS)? & COUNTED_FROM_BASE {
            0 => header.image_base as u32,
            _ => 0,
        };
        let functions = field(DELAYED_NAME_TABLE)?.wrapping_sub(base);
        let functions = read_functions(bytes, header.kind, &mut reader, functions, base)?;
        let addresses = field(DELAYED_ADDRESS_TABLE)?.wrapping_sub(base);
        libraries.push(Library {
            slots: slots(addresses, functions.len(), header.kind),
            functions,
            name: reader.read(name.wrapping_sub(base))?,
            is_delayed: true,
        });
    }
    Ok(libraries)
}

/// The addresses of the functions stand one behind the other.
fn slots(first: u32, count: usize, kind: Kind) -> Vec<u32> {
    let size = kind.address_size() as u32;
    let places = 0..count as u32;
    places
        .map(|place| first.wrapping_add(place.wrapping_mul(size)))
        .collect()
}

/// `base` is what the addresses of the names have too much.
fn read_functions(
    bytes: &[u8],
    kind: Kind,
    reader: &mut NameReader,
    address: u32,
    base: u32,
) -> Result<Vec<Function>, Error> {
    let table = reader.position(address)?;

    let mut functions = Vec::new();
    for number in 0.. {
        let (value, by_number) = read_entry(bytes, kind, table, number).ok_or(Error::TooShort)?;
        // The last entry is empty.
        if value == 0 {
            break;
        }

        functions.push(if by_number {
            reader.count_entry()?;
            Function::Number(value as u16)
        } else {
            // Only the lower 31 bits are the address of the name.
            let name = ((value & 0x7FFF_FFFF) as u32).wrapping_sub(base);
            Function::Name(reader.read(name.wrapping_add(HINT_SIZE))?)
        });
    }
    Ok(functions)
}

/// One number of a function table, and whether its highest bit is set.
fn read_entry(bytes: &[u8], kind: Kind, table: usize, number: usize) -> Option<(u64, bool)> {
    let start = table + number * kind.address_size();
    match kind {
        Kind::Bits32 => {
            let value = read_u32(bytes, start)?;
            Some((value.into(), value >> 31 == 1))
        }
        Kind::Bits64 => {
            let value = read_u64(bytes, start)?;
            Some((value, value >> 63 == 1))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::read_sections;

    fn imports(bytes: &[u8]) -> Result<Vec<Library>, Error> {
        let header = Header::read(bytes)?;
        let layout = Layout::new(&read_sections(bytes, &header)?);
        read_imports(bytes, &header, &layout)
    }

    fn expected(kind: Kind) -> Vec<Library> {
        vec![Library {
            name: "test.dll".to_string(),
            functions: vec![Function::Name("Open".to_string()), Function::Number(7)],
            slots: vec![0x1080, 0x1080 + kind.address_size() as u32],
            is_delayed: false,
        }]
    }

    /// The list of libraries that are loaded later stands at 0x1100 and uses the same tables.
    fn delayed_file(kind: Kind, base: u32) -> Vec<u8> {
        let mut bytes = small_file(kind);
        let directories = match kind {
            Kind::Bits32 => 0x58 + 96,
            Kind::Bits64 => 0x58 + 112,
        };
        put(&mut bytes, directories + 13 * 8, &0x1100_u32.to_le_bytes());
        put(&mut bytes, 0x300, &u32::from(base == 0).to_le_bytes());
        for (field, address) in [
            (DELAYED_NAME, 0x10C0),
            (DELAYED_ADDRESS_TABLE, 0x1080),
            (DELAYED_NAME_TABLE, 0x1040),
        ] {
            put(&mut bytes, 0x300 + field, &(address + base).to_le_bytes());
        }
        if base != 0 {
            put(&mut bytes, 0x240, &(0x10E0 + base).to_le_bytes());
        }
        bytes
    }

    fn delayed_imports(bytes: &[u8]) -> Result<Vec<Library>, Error> {
        let header = Header::read(bytes)?;
        let layout = Layout::new(&read_sections(bytes, &header)?);
        read_delayed_imports(bytes, &header, &layout)
    }

    #[test]
    fn reads_libraries_that_are_loaded_later() {
        for (kind, base) in [
            (Kind::Bits32, 0),
            (Kind::Bits64, 0),
            (Kind::Bits32, 0x40_0000),
        ] {
            let mut expected = expected(kind);
            expected[0].is_delayed = true;
            let found = delayed_imports(&delayed_file(kind, base));
            assert_eq!(found.as_ref(), Ok(&expected), "{kind:?} {base:#x}");
        }
        assert_eq!(delayed_imports(&small_file(Kind::Bits64)), Ok(Vec::new()));
    }

    #[test]
    fn reads_names_and_numbers_of_64_bit_programs() {
        assert_eq!(
            imports(&small_file(Kind::Bits64)),
            Ok(expected(Kind::Bits64))
        );
    }

    #[test]
    fn reads_names_and_numbers_of_32_bit_programs() {
        assert_eq!(
            imports(&small_file(Kind::Bits32)),
            Ok(expected(Kind::Bits32))
        );
    }

    #[test]
    fn uses_the_second_table_if_the_first_is_missing() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x200 + NAME_TABLE, &[0; 4]);
        assert_eq!(imports(&bytes), Ok(expected(Kind::Bits64)));
    }

    #[test]
    fn a_program_without_imports_is_fine() {
        let bytes = small_file(Kind::Bits64);
        let mut header = Header::read(&bytes).unwrap();
        header.imports = None;
        assert_eq!(
            read_imports(&bytes, &header, &Layout::default()),
            Ok(Vec::new())
        );
    }

    #[test]
    fn refuses_an_address_outside_of_the_file() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x200 + NAME, &0x9999_u32.to_le_bytes());
        assert_eq!(imports(&bytes), Err(Error::BadAddress(0x9999)));
    }

    #[test]
    fn refuses_a_name_that_does_not_end() {
        let mut bytes = small_file(Kind::Bits64);
        bytes[0x2C0..].fill(b'A');
        assert_eq!(imports(&bytes), Err(Error::EndlessName));
    }

    /// A file with room for a big table at 0x1200 in memory, and a long name at 0x1400 + `size`.
    fn big_file(size: usize) -> (Vec<u8>, Header, Layout) {
        let mut bytes = small_file(Kind::Bits64);
        let header = Header::read(&bytes).unwrap();
        let mut sections = read_sections(&bytes, &header).unwrap();
        bytes.resize(0x600 + size, 0);
        bytes.extend([b'A'; 4000]);
        bytes.push(0);
        sections[0].file_size = bytes.len() as u32 - 0x200;
        (bytes, header, Layout::new(&sections))
    }

    #[test]
    fn refuses_too_many_libraries_without_functions() {
        let size = 5000 * ENTRY_SIZE;
        let (mut bytes, mut header, layout) = big_file(size);
        header.imports.as_mut().unwrap().address = 0x1200;
        for number in 0..5000 {
            let entry = 0x400 + number * ENTRY_SIZE;
            put(
                &mut bytes,
                entry + NAME,
                &(0x1400 + size as u32).to_le_bytes(),
            );
            // There are only zeros at 0x1100: a table without functions.
            put(&mut bytes, entry + ADDRESS_TABLE, &0x1100_u32.to_le_bytes());
        }
        let result = read_imports(&bytes, &header, &layout);
        assert!(result == Err(Error::ListTooLong));
    }

    #[test]
    fn refuses_too_many_long_function_names() {
        let size = 5000 * 8;
        let (mut bytes, header, layout) = big_file(size);
        put(&mut bytes, 0x200 + NAME_TABLE, &0x1200_u32.to_le_bytes());
        for number in 0..5000 {
            let name = 0x1400 + size as u64 - u64::from(HINT_SIZE);
            put(&mut bytes, 0x400 + number * 8, &name.to_le_bytes());
        }
        let result = read_imports(&bytes, &header, &layout);
        assert!(result == Err(Error::ListTooLong));
    }

    /// Whatever is wrong with a file, reading it must never panic.
    #[test]
    fn damaged_files_never_crash() {
        for kind in [Kind::Bits32, Kind::Bits64] {
            let good = small_file(kind);
            for length in 0..good.len() {
                let _ = imports(&good[..length]);
            }
            for place in 0..good.len() {
                for value in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                    let mut bytes = good.clone();
                    bytes[place] = value;
                    let _ = imports(&bytes);
                }
            }
            let good = delayed_file(kind, 0);
            for place in 0..good.len() {
                for value in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                    let mut bytes = good.clone();
                    bytes[place] = value;
                    let _ = delayed_imports(&bytes);
                }
                let _ = delayed_imports(&good[..place]);
            }
        }
    }
}
