//! The first part of a program file: what it is and which machine it is for.

use super::Error;
use super::bytes::{read_u16, read_u32, read_u64};
use super::other::recognize;

const MZ_LETTERS: &[u8] = b"MZ";
const PE_LETTERS: u32 = 0x0000_4550;

/// Where the file stores the position of the PE header.
const PE_POSITION: usize = 0x3C;

// Distances from the PE header.
const MACHINE: usize = 4;
const SECTION_COUNT: usize = 6;
const TIME: usize = 8;
const OPTIONAL_SIZE: usize = 20;
const FLAGS: usize = 22;
const OPTIONAL_HEADER: usize = 24;

// Distances from the optional header.
const START_ADDRESS: usize = 16;

/// This flag says that the file is a library and not a program.
const IS_LIBRARY: u16 = 0x2000;

// The places of the lists in the table of directories.
const EXPORTS: usize = 0;
const IMPORTS: usize = 1;
const FUNCTION_TABLE: usize = 3;
const SIGNATURE: usize = 4;
const RELOCATIONS: usize = 5;
const DEBUG: usize = 6;
const LOAD_CONFIG: usize = 10;
const DELAYED_IMPORTS: usize = 13;
const DOTNET: usize = 14;
const DIRECTORY_SIZE: usize = 8;

#[derive(Debug, PartialEq)]
pub struct Header {
    pub format: Format,
    /// Where the PE header is in the file.
    pub position: usize,
    pub machine: Machine,
    pub kind: Kind,
    pub section_count: u16,
    /// When it was built, in seconds since 1970. Often it is something else: see `has_real_time`.
    pub time: u32,
    pub is_library: bool,
    /// Where the section table is in the file.
    pub section_table: usize,
    /// Where the program would like to be in memory.
    pub image_base: u64,
    /// Where it starts to run, counted from the image base. 0 if it does not.
    pub start_address: u32,
    pub exports: Option<Directory>,
    pub imports: Option<Directory>,
    /// Libraries that are only loaded when one of their functions is used.
    pub delayed_imports: Option<Directory>,
    pub function_table: Option<Directory>,
    /// Here the address is a position in the file.
    pub signature: Option<Directory>,
    pub relocations: Option<Directory>,
    /// What the compiler left for its debugger.
    pub debug: Option<Directory>,
    /// How Windows protects the program while it runs.
    pub load_config: Option<Directory>,
    /// Present if the program is made for .NET; then the machine code is only a small starter.
    pub dotnet: Option<Directory>,
}

/// The system that a program is made for.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Format {
    Windows,
    Linux,
}

/// Where a list is, counted from the image base.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Directory {
    pub address: u32,
    pub size: u32,
}

impl Directory {
    pub fn contains(&self, address: u32) -> bool {
        address >= self.address && address - self.address < self.size
    }
}

impl Header {
    /// Checks the file and reads its header.
    pub fn read(bytes: &[u8]) -> Result<Header, Error> {
        if !bytes.starts_with(MZ_LETTERS) {
            return Err(recognize(bytes).map_or(Error::NotAProgram, Error::OtherFile));
        }

        let position = read_u32(bytes, PE_POSITION).ok_or(Error::TooShort)? as usize;
        if read_u32(bytes, position) != Some(PE_LETTERS) {
            return Err(Error::NoPeHeader);
        }

        let machine = read_u16(bytes, position + MACHINE).ok_or(Error::TooShort)?;
        let section_count = read_u16(bytes, position + SECTION_COUNT).ok_or(Error::TooShort)?;
        let optional_size = read_u16(bytes, position + OPTIONAL_SIZE).ok_or(Error::TooShort)?;

        let time = read_u32(bytes, position + TIME).ok_or(Error::TooShort)?;
        let flags = read_u16(bytes, position + FLAGS).ok_or(Error::TooShort)?;

        let optional = position + OPTIONAL_HEADER;
        let kind = Kind::from_number(read_u16(bytes, optional).ok_or(Error::TooShort)?)?;
        let directory = |entry| read_directory(bytes, optional, kind, entry);

        Ok(Header {
            format: Format::Windows,
            position,
            machine: Machine::from_number(machine),
            section_count,
            time,
            is_library: flags & IS_LIBRARY != 0,
            section_table: optional + optional_size as usize,
            image_base: read_image_base(bytes, optional, kind).ok_or(Error::TooShort)?,
            start_address: read_u32(bytes, optional + START_ADDRESS).ok_or(Error::TooShort)?,
            exports: directory(EXPORTS)?,
            imports: directory(IMPORTS)?,
            delayed_imports: directory(DELAYED_IMPORTS)?,
            function_table: directory(FUNCTION_TABLE)?,
            signature: directory(SIGNATURE)?,
            relocations: directory(RELOCATIONS)?,
            debug: directory(DEBUG)?,
            load_config: directory(LOAD_CONFIG)?,
            dotnet: directory(DOTNET)?,
            kind,
        })
    }
}

fn read_image_base(bytes: &[u8], optional: usize, kind: Kind) -> Option<u64> {
    match kind {
        Kind::Bits32 => read_u32(bytes, optional + 28).map(u64::from),
        Kind::Bits64 => read_u64(bytes, optional + 24),
    }
}

fn read_directory(
    bytes: &[u8],
    optional: usize,
    kind: Kind,
    entry: usize,
) -> Result<Option<Directory>, Error> {
    let directories = match kind {
        Kind::Bits32 => optional + 96,
        Kind::Bits64 => optional + 112,
    };
    // The number of directories stands directly before them.
    let count = read_u32(bytes, directories - 4).ok_or(Error::TooShort)?;
    if count as usize <= entry {
        return Ok(None);
    }

    let start = directories + entry * DIRECTORY_SIZE;
    let address = read_u32(bytes, start).ok_or(Error::TooShort)?;
    let size = read_u32(bytes, start + 4).ok_or(Error::TooShort)?;
    Ok((address != 0).then_some(Directory { address, size }))
}

/// Whether addresses have 32 or 64 bits. The format calls it PE32 and PE32+.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Kind {
    Bits32,
    Bits64,
}

impl Kind {
    fn from_number(number: u16) -> Result<Kind, Error> {
        match number {
            0x010B => Ok(Kind::Bits32),
            0x020B => Ok(Kind::Bits64),
            other => Err(Error::UnknownKind(other)),
        }
    }

    /// How many bytes an address has.
    pub fn address_size(self) -> usize {
        match self {
            Kind::Bits32 => 4,
            Kind::Bits64 => 8,
        }
    }
}

/// The processor that a program is made for.
#[derive(Debug, PartialEq)]
pub enum Machine {
    X86,
    X64,
    Arm64,
    Unknown(u16),
}

impl Machine {
    pub fn from_number(number: u16) -> Machine {
        match number {
            0x014C => Machine::X86,
            0x8664 => Machine::X64,
            0xAA64 => Machine::Arm64,
            other => Machine::Unknown(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::small_file;

    #[test]
    fn reads_a_64_bit_header() {
        let header = Header::read(&small_file(Kind::Bits64)).unwrap();

        assert_eq!(header.position, 0x40);
        assert_eq!(header.machine, Machine::X64);
        assert_eq!(header.kind, Kind::Bits64);
        assert_eq!(header.section_count, 1);
        assert_eq!(header.image_base, 0x1_4000_0000);
        assert_eq!(header.start_address, 0x1234);
        assert_eq!(header.imports.unwrap().address, 0x1000);
    }

    #[test]
    fn reads_a_32_bit_header() {
        let header = Header::read(&small_file(Kind::Bits32)).unwrap();

        assert_eq!(header.machine, Machine::X86);
        assert_eq!(header.kind, Kind::Bits32);
        assert_eq!(header.image_base, 0x40_0000);
        assert_eq!(header.imports.unwrap().address, 0x1000);
    }

    #[test]
    fn refuses_text_and_empty_files() {
        assert_eq!(Header::read(b"Hello"), Err(Error::NotAProgram));
        assert_eq!(Header::read(b""), Err(Error::OtherFile("it is empty")));
    }

    #[test]
    fn refuses_other_letters() {
        let mut bytes = small_file(Kind::Bits64);
        bytes[0x40] = b'X';
        assert_eq!(Header::read(&bytes), Err(Error::NoPeHeader));
    }

    #[test]
    fn refuses_a_file_that_ends_too_early() {
        let bytes = small_file(Kind::Bits64);
        assert_eq!(Header::read(b"MZ"), Err(Error::TooShort));
        assert_eq!(Header::read(&bytes[..0x46]), Err(Error::TooShort));
    }

    #[test]
    fn keeps_the_number_of_an_unknown_machine() {
        assert_eq!(Machine::from_number(7), Machine::Unknown(7));
    }
}
