//! The first part of an ELF file, and its parts in memory.
//!
//! There are two tables. Linux only uses the one of segments to load a program. The one of sections
//! is finer and has names, but it is there for other tools: it can be missing, or lie. So it is only
//! used if it fits the first one.

use crate::pe::bytes::{read_u16, read_u32, read_u64};
use crate::pe::{Error, Format, Header, Kind, Layout, Machine, Section, ThreadData, flags_for};

pub const LETTERS: &[u8] = b"\x7FELF";

// What a file can be.
const PROGRAM: u16 = 2;
const SHARED: u16 = 3;
const OBJECT: u16 = 1;
const MEMORY_DUMP: u16 = 4;

// Kinds of segments.
const LOADED: u32 = 1;
const DYNAMIC: u32 = 2;
const LOADER: u32 = 3;
const THREAD_DATA: u32 = 7;
const FRAMES: u32 = 0x6474_E550;
const FIXED: u32 = 0x6474_E552;

// Rights of segments.
const RUN: u32 = 1;
const WRITE: u32 = 2;

// Flags and kinds of sections.
const CAN_WRITE: u64 = 1;
const IS_LOADED: u64 = 2;
const CAN_RUN: u64 = 4;
const IS_FOR_THREADS: u64 = 0x400;
const IS_EMPTY: u32 = 8;
/// Symbols, addresses for the loader, and the lists that find a symbol or its version.
const LISTS: [u32; 8] = [2, 4, 5, 6, 9, 11, 0x6FFF_FFF6, 0x6FFF_FFFF];
const LONGEST_NAME: usize = 256;

const PAGE: u64 = 0x1000;
/// From here on, a program has chosen its place.
const SMALLEST_FIXED: u64 = 0x1_0000;

/// Reads the numbers of a file whose size depends on the kind of program.
#[derive(Clone, Copy)]
pub struct Fields<'a> {
    pub bytes: &'a [u8],
    pub kind: Kind,
}

impl Fields<'_> {
    /// A number with the size of an address.
    pub fn word(&self, position: usize) -> Option<u64> {
        match self.kind {
            Kind::Bits32 => read_u32(self.bytes, position).map(u64::from),
            Kind::Bits64 => read_u64(self.bytes, position),
        }
    }

    pub fn half(&self, position: usize) -> Option<u32> {
        read_u32(self.bytes, position)
    }

    /// The same, where the place depends on the kind of program.
    fn word_at(&self, start: usize, in_32: usize, in_64: usize) -> Option<u64> {
        self.word(start + self.choose(in_32, in_64))
    }

    pub fn choose<T>(&self, in_32: T, in_64: T) -> T {
        match self.kind {
            Kind::Bits32 => in_32,
            Kind::Bits64 => in_64,
        }
    }
}

/// An address, counted from the image base.
pub fn from_base(address: u64, base: u64) -> Option<u32> {
    address.checked_sub(base)?.try_into().ok()
}

/// One entry of the table of sections.
#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub kind: u32,
    flags: u64,
    pub address: u64,
    pub position: u64,
    pub size: u64,
    /// The place of another section that belongs to it.
    pub link: u32,
    pub entry_size: u64,
}

impl Table {
    pub fn is_loaded(&self) -> bool {
        self.flags & IS_LOADED != 0
    }

    pub fn has_bytes(&self) -> bool {
        self.kind != IS_EMPTY && self.size > 0
    }

    /// It holds lists for the loader or for cleaning up after errors. Some of their numbers look
    /// like letters.
    pub fn is_list(&self) -> bool {
        LISTS.contains(&self.kind)
            || self.name.starts_with(".eh_frame")
            || self.name.starts_with(".gcc_except_table")
    }

    /// It holds small functions that jump to those of other libraries.
    pub fn is_stubs(&self) -> bool {
        self.flags & CAN_RUN != 0 && (self.name.starts_with(".plt") || self.name == ".iplt")
    }
}

struct Segment {
    kind: u32,
    flags: u32,
    position: u64,
    address: u64,
    file_size: u64,
    memory_size: u64,
    align: u64,
}

/// Where the clean-up data is that says where functions start and end.
#[derive(Debug, Clone, Copy)]
pub struct FramesPlace {
    pub address: u32,
    pub size: u32,
    /// Only the short table in front of it is known.
    pub is_index: bool,
}

pub struct Parts {
    pub header: Header,
    /// The first address in memory, as the file says it. The lists of the file count from there.
    pub base: u64,
    /// Linux makes these places read-only before the program starts: address and size.
    pub fixed: Option<(u32, u32)>,
    pub sections: Vec<Section>,
    /// Also the sections that are not loaded. Empty if the table is missing or lies.
    pub tables: Vec<Table>,
    pub layout: Layout,
    /// What Linux really loads.
    pub file_layout: Layout,
    /// The address and size of the list for the loader.
    pub dynamic: Option<(u32, u32)>,
    pub frames: Option<FramesPlace>,
    pub thread_data: Option<ThreadData>,
    pub end: usize,
    pub problems: Vec<String>,
}

pub fn read(bytes: &[u8]) -> Result<Parts, Error> {
    let kind = match bytes.get(4) {
        Some(1) => Kind::Bits32,
        Some(2) => Kind::Bits64,
        Some(&other) => return Err(Error::UnknownKind(other.into())),
        None => return Err(Error::TooShort),
    };
    if bytes.get(5) != Some(&1) {
        return Err(Error::OtherFile(
            "it is for Linux on a processor that is not supported",
        ));
    }
    let fields = Fields { bytes, kind };
    let short = |position| read_u16(bytes, position).ok_or(Error::TooShort);
    let machine = match (short(18)?, kind) {
        (3, Kind::Bits32) => Machine::X86,
        (62, Kind::Bits64) => Machine::X64,
        (183, Kind::Bits64) => Machine::Arm64,
        (62, Kind::Bits32) => {
            return Err(Error::OtherFile(
                "it is a rare kind of Linux program (x32) that is not supported",
            ));
        }
        (other, _) => Machine::Unknown(other),
    };
    let what = short(16)?;
    match what {
        PROGRAM | SHARED => {}
        OBJECT => {
            return Err(Error::OtherFile(
                "it is a part of a program or of the system for Linux (.o or .ko) that is not linked yet",
            ));
        }
        MEMORY_DUMP => {
            return Err(Error::OtherFile("it is the memory of a crashed program"));
        }
        other => return Err(Error::UnknownKind(other)),
    }

    let segments = read_segments(fields)?;
    let loaded = segments.iter().filter(|s| s.kind == LOADED);
    let base = loaded.clone().map(|s| s.address / PAGE * PAGE).min();
    let base = base.ok_or(Error::OtherFile("it has no part that Linux would load"))?;
    let by_segment: Vec<Section> = loaded
        .enumerate()
        .filter_map(|(number, segment)| segment.as_section(number, base))
        .collect();
    let file_layout = Layout::new(&by_segment);

    let mut problems = Vec::new();
    let entry = fields.word(24).ok_or(Error::TooShort)?;
    let start_address = match from_base(entry, base) {
        _ if entry == 0 => 0,
        Some(start) => start,
        None => {
            problems.push("The start address is outside of the file.".to_string());
            0
        }
    };

    let table_start = fields.word_at(0, 32, 40).ok_or(Error::TooShort)?;
    let (mut tables, tables_end) = read_tables(fields, table_start).unwrap_or_default();
    let fits = |table: &Table| {
        let place = from_base(table.address, base).and_then(|a| file_layout.position_of(a));
        !table.is_loaded() || !table.has_bytes() || place == usize::try_from(table.position).ok()
    };
    let holds_start = |table: &Table| {
        let distance = entry.wrapping_sub(table.address);
        table.flags & CAN_RUN != 0 && distance < table.size
    };
    let has_tables = tables.iter().any(Table::is_loaded);
    if has_tables
        && !(tables.iter().all(fits) && (start_address == 0 || tables.iter().any(holds_start)))
    {
        problems.push(
            "The list of sections does not fit the rest of the file, so the parts that Linux loads are shown."
                .to_string(),
        );
        tables.clear();
    }
    let sections: Vec<Section> = match has_tables && !tables.is_empty() {
        true => tables.iter().filter_map(|t| as_section(t, base)).collect(),
        false => by_segment,
    };

    let ends = segments
        .iter()
        .map(|s| s.position.saturating_add(s.file_size));
    let table_ends = tables.iter().filter(|table| table.has_bytes());
    let table_ends = table_ends.map(|table| table.position.saturating_add(table.size));
    let end = ends.chain(table_ends).chain([tables_end]).max();

    let place = |segment: &Segment| {
        let address = from_base(segment.address, base)?;
        Some((address, segment.memory_size.try_into().ok()?))
    };
    let find = |kind| segments.iter().find(|segment| segment.kind == kind);
    let frames = tables.iter().find(|table| table.name == ".eh_frame");
    let frames = frames.and_then(|table| {
        Some(FramesPlace {
            address: from_base(table.address, base)?,
            size: table.size.try_into().ok()?,
            is_index: false,
        })
    });
    let index = find(FRAMES)
        .and_then(place)
        .map(|(address, size)| FramesPlace {
            address,
            size,
            is_index: true,
        });

    Ok(Parts {
        header: Header {
            format: Format::Linux,
            position: 0,
            machine,
            kind,
            section_count: tables.len().try_into().unwrap_or(u16::MAX),
            time: 0,
            // The list for the loader says more about this.
            is_library: what == SHARED && find(LOADER).is_none(),
            section_table: table_start.try_into().unwrap_or(0),
            image_base: shown_base(what, kind, base),
            start_address,
            exports: None,
            imports: None,
            delayed_imports: None,
            function_table: None,
            signature: None,
            relocations: None,
            debug: None,
            load_config: None,
            dotnet: None,
        },
        base,
        fixed: find(FIXED).and_then(place),
        layout: Layout::new(&sections),
        sections,
        tables,
        file_layout,
        dynamic: find(DYNAMIC).and_then(place),
        frames: frames.or(index),
        thread_data: find(THREAD_DATA).and_then(|segment| {
            Some(ThreadData {
                address: from_base(segment.address, base)?,
                file_size: segment.file_size.try_into().ok()?,
                memory_size: segment.memory_size.try_into().ok()?,
                // At most a page, as the loader allows.
                align: segment.align.clamp(1, PAGE) as u32,
            })
        }),
        end: end.map_or(0, |end| end.try_into().unwrap_or(usize::MAX)),
        problems,
    })
}

/// Most programs can be loaded anywhere, and count their addresses from 0. Then each small number in
/// the code would look like an address. So they are shown where they could be in memory; the last
/// digits stay as in other tools.
fn shown_base(what: u16, kind: Kind, base: u64) -> u64 {
    match kind {
        _ if what != SHARED || base >= SMALLEST_FIXED => base,
        Kind::Bits32 => base + 0x5000_0000,
        Kind::Bits64 => base + 0x1_0000_0000,
    }
}

impl Segment {
    fn as_section(&self, number: usize, base: u64) -> Option<Section> {
        Some(Section {
            name: format!("load{}", number + 1),
            address: from_base(self.address, base)?,
            memory_size: self.memory_size.try_into().ok()?,
            file_position: self.position.try_into().ok()?,
            file_size: self.file_size.min(self.memory_size).try_into().ok()?,
            flags: flags_for(self.flags & WRITE != 0, self.flags & RUN != 0),
        })
    }
}

/// Only for sections that are in memory. Data that each thread gets for itself can have an address
/// that belongs to something else.
fn as_section(table: &Table, base: u64) -> Option<Section> {
    let is_for_threads = table.flags & IS_FOR_THREADS != 0 && !table.has_bytes();
    if !table.is_loaded() || is_for_threads {
        return None;
    }
    let size = table.size.try_into().ok()?;
    Some(Section {
        name: table.name.clone(),
        address: from_base(table.address, base)?,
        memory_size: size,
        file_position: table.position.try_into().ok()?,
        file_size: if table.has_bytes() { size } else { 0 },
        flags: flags_for(table.flags & CAN_WRITE != 0, table.flags & CAN_RUN != 0),
    })
}

fn read_segments(fields: Fields) -> Result<Vec<Segment>, Error> {
    let start = fields.word_at(0, 28, 32).ok_or(Error::TooShort)?;
    let start = usize::try_from(start).map_err(|_| Error::TooShort)?;
    let sizes = fields.choose(42, 54);
    let size = read_u16(fields.bytes, sizes).ok_or(Error::TooShort)? as usize;
    let count = read_u16(fields.bytes, sizes + 2).ok_or(Error::TooShort)? as usize;
    if count > 0 && size < fields.choose(32, 56) {
        return Err(Error::TooShort);
    }
    let segments = (0..count).map(|number| {
        let at = start.checked_add(number * size)?;
        Some(Segment {
            kind: fields.half(at)?,
            flags: fields.half(at + fields.choose(24, 4))?,
            position: fields.word_at(at, 4, 8)?,
            address: fields.word_at(at, 8, 16)?,
            file_size: fields.word_at(at, 16, 32)?,
            memory_size: fields.word_at(at, 20, 40)?,
            align: fields.word_at(at, 28, 48)?,
        })
    });
    segments.collect::<Option<_>>().ok_or(Error::TooShort)
}

/// The sections, and where their table ends. Nothing if it is missing or damaged.
fn read_tables(fields: Fields, start: u64) -> Option<(Vec<Table>, u64)> {
    let bytes = fields.bytes;
    let sizes = fields.choose(46, 58);
    let size = read_u16(bytes, sizes)? as usize;
    let start = usize::try_from(start).ok().filter(|&start| start > 0)?;
    if size < fields.choose(40, 64) {
        return None;
    }
    // If there are too many for 16 bits, the first entry has the numbers.
    let mut count = read_u16(bytes, sizes + 2)? as usize;
    if count == 0 {
        count = fields.word_at(start, 20, 32)?.try_into().ok()?;
    }
    let mut names = read_u16(bytes, sizes + 4)? as usize;
    if names == 0xFFFF {
        names = fields.half(start + fields.choose(24, 40))? as usize;
    }
    let end = start.checked_add(count.checked_mul(size)?)?;
    bytes.get(start..end)?;

    let names = start.checked_add(names.checked_mul(size)?)?;
    let names = usize::try_from(fields.word_at(names, 16, 24)?).ok()?;
    let mut tables = Vec::new();
    for number in 0..count {
        let at = start + number * size;
        let name = names.checked_add(fields.half(at)? as usize)?;
        let name = bytes.get(name..).unwrap_or(&[]);
        let name = &name[..name.len().min(LONGEST_NAME)];
        let length = name.iter().position(|&byte| byte == 0);
        tables.push(Table {
            name: name[..length.unwrap_or(0)].escape_ascii().to_string(),
            kind: fields.half(at + 4)?,
            flags: fields.word(at + 8)?,
            address: fields.word_at(at, 12, 16)?,
            position: fields.word_at(at, 16, 24)?,
            size: fields.word_at(at, 20, 32)?,
            link: fields.half(at + fields.choose(24, 40))?,
            entry_size: fields.word_at(at, 36, 56)?,
        });
    }
    Some((tables, end as u64))
}
