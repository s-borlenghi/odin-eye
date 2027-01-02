//! Recognises programs that were packed, and data that hangs behind the end of a program.
//!
//! A packer compresses or encrypts a finished program and adds code that undoes this in memory.
//! Nothing is unpacked here. Names can be changed or invented, so this is a hint and no proof.

use crate::analysis::Program;
use crate::pe::Section;
use crate::pe::bytes::read_u32;

/// How packers and protectors call their sections, in small letters and without a dot in front.
const SECTION_NAMES: &[(&str, &[&str])] = &[
    ("UPX", &["upx0", "upx1", "upx2", "upx!"]),
    ("ASPack or ASProtect", &["aspack", "adata", "asprotec"]),
    ("Enigma", &["enigma1", "enigma2"]),
    ("kkrunchy", &["kkrunchy"]),
    ("MPRESS", &["mpress1", "mpress2"]),
    ("NsPack", &["nsp0", "nsp1", "nsp2"]),
    (
        "PECompact",
        &["pec1", "pec2", "pec2to", "pec2mo", "pec2cgo"],
    ),
    ("Petite", &["petite"]),
    ("RLPack", &["rlpack"]),
    ("Themida or WinLicense", &["themida", "winlice", "winlicen"]),
    ("Upack", &["upack", "bydwing"]),
    ("VMProtect", &["vmp0", "vmp1", "vmp2", "vmp3"]),
    ("yoda's Protector", &["yp", "y0da"]),
];

/// UPX writes this close to the start of the file, also if its sections were renamed.
const UPX_MARK: &[u8] = b"UPX!";
const PLACE_OF_MARK: usize = 4096;

/// What the data behind a program starts with, or has soon after its start.
const CONTENTS: &[(&str, &[u8])] = &[
    ("NSIS", b"NullsoftInst"),
    ("7z", b"7z\xBC\xAF\x27\x1C"),
    ("RAR", b"Rar!\x1A\x07"),
    ("CAB", b"MSCF\0\0\0\0"),
    ("ZIP", b"PK\x03\x04"),
    // AppImages keep their files in this form.
    ("SquashFS", b"hsqs"),
    ("PE", b"This program cannot be run in DOS mode"),
];
/// PyInstaller writes this close to the end of its data.
const PYINSTALLER_MARK: &[u8] = b"MEI\x0C\x0B\x0A\x0B\x0E";
const PLACE_OF_CONTENT: usize = 512;
const PLACE_AT_END: usize = 4096;
/// Less than this is only filling.
const SMALLEST_DATA: usize = 512;

// Distances from the PE header, and the size of one entry of the table that they lead to.
const SYMBOLS: usize = 12;
const SYMBOL_COUNT: usize = 16;
const SYMBOL_SIZE: usize = 18;

/// The packers that left their name.
pub fn find_packers(program: &Program) -> Vec<String> {
    let start = &program.bytes[..program.bytes.len().min(PLACE_OF_MARK)];
    let packers = SECTION_NAMES.iter().filter(|(packer, names)| {
        let has_section = program.sections.iter().any(|section| {
            let name = section.name.to_ascii_lowercase();
            names.contains(&name.trim_start_matches('.'))
        });
        has_section || *packer == "UPX" && contains(start, UPX_MARK)
    });
    packers.map(|(packer, _)| packer.to_string()).collect()
}

/// Sections for code that have none in the file: it is written there while the program runs.
pub fn is_filled_later(section: &Section) -> bool {
    section.can_run() && section.can_write() && section.file_size == 0 && section.memory_size > 0
}

#[derive(Debug, PartialEq)]
pub struct ExtraData {
    /// Where it starts in the file.
    pub position: usize,
    pub size: usize,
    /// What it seems to be.
    pub content: Option<&'static str>,
}

/// What stands in the file behind the program. Windows does not load it: the program has to read
/// its own file for it, as installers do.
pub fn find_extra_data(program: &Program) -> Option<ExtraData> {
    let bytes = &program.bytes;
    let position = match program.file_end {
        Some(end) => end,
        None => end_of_windows_program(program)?,
    };
    let signature = program.header.signature.map(|s| s.address as usize);
    let end = signature.unwrap_or(bytes.len()).min(bytes.len());
    let data = bytes.get(position..end)?;
    if data.len() < SMALLEST_DATA || data.iter().all(|&byte| byte == data[0]) {
        return None;
    }
    let start = &data[..data.len().min(PLACE_OF_CONTENT)];
    let known = CONTENTS.iter().find(|(_, mark)| contains(start, mark));
    let last = &data[data.len().saturating_sub(PLACE_AT_END)..];
    let content = if contains(last, PYINSTALLER_MARK) {
        Some("PyInstaller")
    } else {
        known.map(|(name, _)| *name)
    };
    Some(ExtraData {
        position,
        size: data.len(),
        content,
    })
}

fn end_of_windows_program(program: &Program) -> Option<usize> {
    let bytes = &program.bytes;
    let sections = program.sections.iter().filter(|s| s.file_size > 0);
    let ends = sections.map(|s| s.file_position as usize + s.file_size as usize);
    let end = ends.max()?;

    // Names that some compilers leave for a debugger, and then a list of the long ones.
    let header = program.header.position;
    let symbols = read_u32(bytes, header + SYMBOLS)? as usize;
    let count = read_u32(bytes, header + SYMBOL_COUNT)? as usize;
    if symbols < end || count == 0 {
        return Some(end);
    }
    let names = symbols.checked_add(count.checked_mul(SYMBOL_SIZE)?)?;
    names.checked_add(read_u32(bytes, names)? as usize)
}

fn contains(bytes: &[u8], wanted: &[u8]) -> bool {
    bytes.windows(wanted.len()).any(|part| part == wanted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::Kind;
    use crate::pe::testing::{put, small_file};

    fn program() -> Program {
        Program::read(small_file(Kind::Bits64)).unwrap()
    }

    #[test]
    fn knows_a_packer_by_its_sections() {
        let mut program = program();
        assert!(find_packers(&program).is_empty());
        for (name, packer) in [
            ("UPX0", "UPX"),
            (".MPRESS1", "MPRESS"),
            (".vmp0", "VMProtect"),
        ] {
            program.sections[0].name = name.to_string();
            assert_eq!(find_packers(&program), [packer]);
        }
        // Only the whole name counts.
        program.sections[0].name = "UPX0data".to_string();
        assert!(find_packers(&program).is_empty());
    }

    #[test]
    fn knows_upx_with_other_section_names() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x3E0, b"UPX!");
        assert_eq!(find_packers(&Program::read(bytes).unwrap()), ["UPX"]);
    }

    /// The program ends at 0x400.
    #[test]
    fn finds_data_behind_the_program() {
        let mut bytes = small_file(Kind::Bits64);
        bytes.extend([0; 600]);
        let read = |bytes: &[u8]| find_extra_data(&Program::read(bytes.to_vec()).unwrap());
        assert_eq!(read(&bytes), None);

        put(&mut bytes, 0x408, b"NullsoftInst");
        let found = read(&bytes).unwrap();
        assert_eq!((found.position, found.size), (0x400, 600));
        assert_eq!(found.content, Some("NSIS"));

        let end = bytes.len();
        put(&mut bytes, end - 60, b"MEI\x0C\x0B\x0A\x0B\x0E");
        assert_eq!(read(&bytes).unwrap().content, Some("PyInstaller"));
    }

    #[test]
    fn names_for_a_debugger_are_no_extra_data() {
        let mut bytes = small_file(Kind::Bits64);
        // 40 names with 18 bytes each, then a list with 300 bytes.
        put(&mut bytes, 0x4C, &0x400_u32.to_le_bytes());
        put(&mut bytes, 0x50, &40_u32.to_le_bytes());
        bytes.extend([1; 720]);
        bytes.extend(300_u32.to_le_bytes());
        bytes.extend([2; 296]);
        let read = |bytes: &[u8]| find_extra_data(&Program::read(bytes.to_vec()).unwrap());
        assert_eq!(read(&bytes), None);

        bytes.extend(b"PK\x03\x04");
        bytes.extend([3; 600]);
        let found = read(&bytes).unwrap();
        assert_eq!((found.position, found.size), (0x400 + 720 + 300, 604));
        assert_eq!(found.content, Some("ZIP"));
    }

    #[test]
    fn a_wrong_place_for_the_names_is_no_problem() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x4C, &u32::MAX.to_le_bytes());
        put(&mut bytes, 0x50, &u32::MAX.to_le_bytes());
        bytes.extend([7; 600]);
        assert_eq!(find_extra_data(&Program::read(bytes).unwrap()), None);
    }
}
