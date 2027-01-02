//! Reads lists of symbols: the names of functions and variables, and where they are.

use super::header::{Fields, Table, from_base};
use crate::pe::bytes::{read_u16, read_u32};
use crate::pe::{Error, Kind};

/// The kind of section with all names. Many programs are published without it.
const ALL_SYMBOLS: u32 = 2;

// What a symbol stands for.
const NOTHING_SPECIAL: u8 = 0;
const VARIABLE: u8 = 1;
const FUNCTION: u8 = 2;
/// A function that chooses another one while the program starts.
const CHOOSER: u8 = 10;

// Who can see a symbol.
const GLOBAL: u8 = 1;
const WEAK: u8 = 2;
const UNIQUE: u8 = 10;

const LONGEST_NAME: usize = 4096;
/// About this much memory is needed for each name.
const NAME_MEMORY: usize = 64;
const LEAST_MEMORY: usize = 16 * 1024 * 1024;

/// A manipulated file could use the same long name again and again. So the names together can only
/// take a few times as much memory as the file.
pub struct NameReader<'a> {
    bytes: &'a [u8],
    left: usize,
}

impl<'a> NameReader<'a> {
    pub fn new(bytes: &'a [u8]) -> NameReader<'a> {
        NameReader {
            bytes,
            left: bytes.len().saturating_mul(4).max(LEAST_MEMORY),
        }
    }

    /// The name at a place in a list of names. The result is safe to print.
    pub fn read(&mut self, names: usize, place: u32) -> Result<String, Error> {
        let start = names.checked_add(place as usize).ok_or(Error::TooShort)?;
        let rest = self.bytes.get(start..).ok_or(Error::TooShort)?;
        let rest = &rest[..rest.len().min(LONGEST_NAME)];
        let end = rest.iter().position(|&byte| byte == 0);
        let name = &rest[..end.ok_or(Error::EndlessName)?];
        let name = name.escape_ascii().to_string();
        let left = self.left.checked_sub(name.len() + NAME_MEMORY);
        self.left = left.ok_or(Error::ListTooLong)?;
        Ok(name)
    }
}

#[derive(Debug)]
pub struct Symbol {
    /// Safe to print: unusual bytes are shown as `\x1b`.
    pub name: String,
    /// Nothing if it comes from another file.
    pub address: Option<u32>,
    pub size: u32,
    pub is_function: bool,
    /// Other files can use it.
    pub is_offered: bool,
}

/// Reads up to `count` symbols; fewer if the file ends. `names` is where the list of names is.
pub fn read(
    fields: Fields,
    base: u64,
    (start, count): (usize, usize),
    names: usize,
    reader: &mut NameReader,
) -> Result<Vec<Symbol>, Error> {
    let size = fields.choose(16, 24);
    let mut symbols = Vec::new();
    for number in 0..count {
        let Some(at) = number.checked_mul(size).and_then(|n| start.checked_add(n)) else {
            break;
        };
        let (Some(name), Some(&info), Some(&other), Some(section), Some(value), Some(length)) = (
            read_u32(fields.bytes, at),
            fields.bytes.get(at + fields.choose(12, 4)),
            fields.bytes.get(at + fields.choose(13, 5)),
            read_u16(fields.bytes, at + fields.choose(14, 6)),
            fields.word(at + fields.choose(4, 8)),
            fields.word(at + fields.choose(8, 16)),
        ) else {
            break;
        };
        let (what, seen) = (info & 15, info >> 4);
        // The names of files and sections, and places in the memory of a thread, are no addresses.
        let is_place = matches!(what, NOTHING_SPECIAL | VARIABLE | FUNCTION | CHOOSER);
        let is_defined = is_place && (1..0xFF00).contains(&section);
        let address = from_base(value, base).filter(|_| is_defined);
        // Names with `$` mark where data stands between code.
        let name = match name {
            0 => String::new(),
            _ if !is_place => String::new(),
            name => reader.read(names, name)?,
        };
        let name = if name.starts_with('$') {
            String::new()
        } else {
            name
        };
        symbols.push(Symbol {
            is_offered: address.is_some()
                && matches!(seen, GLOBAL | WEAK | UNIQUE)
                // The others are hidden.
                && matches!(other & 3, 0 | 3)
                && !name.is_empty(),
            name,
            address,
            size: length.try_into().unwrap_or(0),
            is_function: matches!(what, FUNCTION | CHOOSER),
        });
    }
    Ok(symbols)
}

/// The list with all names, also those that only the author needs.
pub fn read_own(
    bytes: &[u8],
    kind: Kind,
    base: u64,
    tables: &[Table],
    reader: &mut NameReader,
) -> Result<Vec<Symbol>, Error> {
    let Some(table) = tables.iter().find(|table| table.kind == ALL_SYMBOLS) else {
        return Ok(Vec::new());
    };
    let names = tables.get(table.link as usize).ok_or(Error::TooShort)?;
    let place = |number: u64| usize::try_from(number).map_err(|_| Error::TooShort);
    let fields = Fields { bytes, kind };
    let count = place(table.size)? / fields.choose(16, 24);
    let range = (place(table.position)?, count);
    read(fields, base, range, place(names.position)?, reader)
}
