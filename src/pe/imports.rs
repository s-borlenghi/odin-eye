//! The import list: which functions a program asks other libraries for.
//!
//! It is a table with one entry for each library. Each entry leads to the library's name and to
//! a second table with one number for each function. That number is either the place of the
//! function's name or, if its highest bit is set, the function's number in the library.

use super::bytes::{read_u32, read_u64};
use super::{Error, Header, Kind, Section, file_position_of};

// The size of one library's entry, and distances from its start.
const ENTRY_SIZE: usize = 20;
const NAME_TABLE: usize = 0;
const NAME: usize = 12;
const ADDRESS_TABLE: usize = 16;

/// Two bytes stand before each function's name: a hint for Windows where to search.
const HINT_SIZE: u32 = 2;

// A manipulated file could use the same table or name again and again, to fill the memory.
const MOST_IMPORTS: usize = 100_000;
const LONGEST_NAME: usize = 4096;

#[derive(Debug, PartialEq)]
pub struct Library {
    /// Safe to print: unusual bytes are shown as `\x1b`.
    pub name: String,
    pub functions: Vec<Function>,
}

#[derive(Debug, PartialEq)]
pub enum Function {
    /// Safe to print, like the library's name.
    Name(String),
    /// Some libraries offer functions by number only.
    Number(u16),
}

/// All libraries with their functions, in the order of the file.
pub fn read_imports(
    bytes: &[u8],
    header: &Header,
    sections: &[Section],
) -> Result<Vec<Library>, Error> {
    let Some(address) = header.import_address else {
        return Ok(Vec::new());
    };
    let table = position(sections, address)?;

    let mut libraries = Vec::new();
    let mut total = 0;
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
        let functions = read_functions(bytes, header.kind, sections, functions, &mut total)?;
        libraries.push(Library {
            name: read_text(bytes, position(sections, name)?)?,
            functions,
        });
    }
    Ok(libraries)
}

fn read_functions(
    bytes: &[u8],
    kind: Kind,
    sections: &[Section],
    address: u32,
    total: &mut usize,
) -> Result<Vec<Function>, Error> {
    let table = position(sections, address)?;

    let mut functions = Vec::new();
    for number in 0.. {
        let (value, by_number) = read_entry(bytes, kind, table, number).ok_or(Error::TooShort)?;
        // The last entry is empty.
        if value == 0 {
            break;
        }

        *total += 1;
        if *total > MOST_IMPORTS {
            return Err(Error::TooManyImports);
        }

        functions.push(if by_number {
            Function::Number(value as u16)
        } else {
            // Only the lower 31 bits are the address of the name.
            let name = (value & 0x7FFF_FFFF) as u32 + HINT_SIZE;
            Function::Name(read_text(bytes, position(sections, name)?)?)
        });
    }
    Ok(functions)
}

/// One number of a function table, and whether its highest bit is set.
fn read_entry(bytes: &[u8], kind: Kind, table: usize, number: usize) -> Option<(u64, bool)> {
    match kind {
        Kind::Bits32 => {
            let value = read_u32(bytes, table + number * 4)?;
            Some((value.into(), value >> 31 == 1))
        }
        Kind::Bits64 => {
            let value = read_u64(bytes, table + number * 8)?;
            Some((value, value >> 63 == 1))
        }
    }
}

fn position(sections: &[Section], address: u32) -> Result<usize, Error> {
    file_position_of(sections, address).ok_or(Error::BadAddress(address))
}

/// Reads a text that ends with a zero byte.
fn read_text(bytes: &[u8], start: usize) -> Result<String, Error> {
    let rest = bytes.get(start..).ok_or(Error::TooShort)?;
    let rest = &rest[..rest.len().min(LONGEST_NAME)];
    let end = rest.iter().position(|&byte| byte == 0);
    let text = &rest[..end.ok_or(Error::EndlessName)?];
    Ok(text.escape_ascii().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::read_sections;

    fn imports(bytes: &[u8]) -> Result<Vec<Library>, Error> {
        let header = Header::read(bytes)?;
        read_imports(bytes, &header, &read_sections(bytes, &header)?)
    }

    fn expected() -> Vec<Library> {
        vec![Library {
            name: "test.dll".to_string(),
            functions: vec![Function::Name("Open".to_string()), Function::Number(7)],
        }]
    }

    #[test]
    fn reads_names_and_numbers_of_64_bit_programs() {
        assert_eq!(imports(&small_file(Kind::Bits64)), Ok(expected()));
    }

    #[test]
    fn reads_names_and_numbers_of_32_bit_programs() {
        assert_eq!(imports(&small_file(Kind::Bits32)), Ok(expected()));
    }

    #[test]
    fn uses_the_second_table_if_the_first_is_missing() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x200 + NAME_TABLE, &[0; 4]);
        assert_eq!(imports(&bytes), Ok(expected()));
    }

    #[test]
    fn a_program_without_imports_is_fine() {
        let bytes = small_file(Kind::Bits64);
        let mut header = Header::read(&bytes).unwrap();
        header.import_address = None;
        assert_eq!(read_imports(&bytes, &header, &[]), Ok(Vec::new()));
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
        }
    }
}
