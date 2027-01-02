//! The section table: the parts of a program file and where they are.

use super::bytes::read_u32;
use super::{Error, Header};

// The size of one entry, and distances from its start.
const ENTRY_SIZE: usize = 40;
const NAME_SIZE: usize = 8;
const MEMORY_SIZE: usize = 8;
const ADDRESS: usize = 12;
const FILE_SIZE: usize = 16;
const FILE_POSITION: usize = 20;
const FLAGS: usize = 36;

const CAN_BE_DROPPED: u32 = 0x0200_0000;
const CAN_RUN: u32 = 0x2000_0000;
const CAN_READ: u32 = 0x4000_0000;
const CAN_WRITE: u32 = 0x8000_0000;

#[derive(Debug, PartialEq)]
pub struct Section {
    /// Safe to print: unusual bytes are shown as `\x1b`.
    pub name: String,
    /// Where it is in memory, counted from the image base.
    pub address: u32,
    pub memory_size: u32,
    pub file_position: u32,
    pub file_size: u32,
    pub flags: u32,
}

impl Section {
    fn read(bytes: &[u8], start: usize) -> Option<Section> {
        let name = bytes.get(start..start + NAME_SIZE)?;
        let end = name.iter().position(|&byte| byte == 0).unwrap_or(NAME_SIZE);

        Some(Section {
            name: name[..end].escape_ascii().to_string(),
            address: read_u32(bytes, start + ADDRESS)?,
            memory_size: read_u32(bytes, start + MEMORY_SIZE)?,
            file_position: read_u32(bytes, start + FILE_POSITION)?,
            file_size: read_u32(bytes, start + FILE_SIZE)?,
            flags: read_u32(bytes, start + FLAGS)?,
        })
    }

    /// Its bytes in the file. A damaged file may have fewer than it says.
    pub fn bytes<'a>(&self, file: &'a [u8]) -> &'a [u8] {
        let rest = file.get(self.file_position as usize..).unwrap_or(&[]);
        &rest[..rest.len().min(self.file_size as usize)]
    }

    /// Only needed while Windows loads the file.
    pub fn can_be_dropped(&self) -> bool {
        self.flags & CAN_BE_DROPPED != 0
    }

    pub fn can_read(&self) -> bool {
        self.flags & CAN_READ != 0
    }

    pub fn can_write(&self) -> bool {
        self.flags & CAN_WRITE != 0
    }

    pub fn can_run(&self) -> bool {
        self.flags & CAN_RUN != 0
    }
}

/// The flags of a section that can be read, and what else is allowed.
pub fn flags_for(can_write: bool, can_run: bool) -> u32 {
    let write = if can_write { CAN_WRITE } else { 0 };
    let run = if can_run { CAN_RUN } else { 0 };
    CAN_READ | write | run
}

/// Reads the whole section table.
pub fn read_sections(bytes: &[u8], header: &Header) -> Result<Vec<Section>, Error> {
    let mut sections = Vec::new();
    for number in 0..header.section_count as usize {
        let start = header.section_table + number * ENTRY_SIZE;
        sections.push(Section::read(bytes, start).ok_or(Error::TooShort)?);
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::Kind;
    use crate::pe::bytes::testing::small_file;

    fn sections() -> Vec<Section> {
        let bytes = small_file(Kind::Bits64);
        read_sections(&bytes, &Header::read(&bytes).unwrap()).unwrap()
    }

    #[test]
    fn reads_a_section() {
        let sections = sections();

        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].name, ".rdata");
        assert_eq!(sections[0].address, 0x1000);
        assert_eq!(sections[0].file_position, 0x200);
        assert!(sections[0].can_read());
        assert!(!sections[0].can_write());
        assert!(!sections[0].can_run());
    }

    #[test]
    fn a_name_cannot_send_commands_to_the_terminal() {
        let mut bytes = small_file(Kind::Bits64);
        let header = Header::read(&bytes).unwrap();
        bytes[header.section_table] = 0x1B;

        let sections = read_sections(&bytes, &header).unwrap();
        assert_eq!(sections[0].name, "\\x1brdata");
    }

    #[test]
    fn refuses_a_table_that_is_cut_off() {
        let bytes = small_file(Kind::Bits64);
        let header = Header::read(&bytes).unwrap();
        let cut = &bytes[..header.section_table + 20];
        assert_eq!(read_sections(cut, &header), Err(Error::TooShort));
    }
}
