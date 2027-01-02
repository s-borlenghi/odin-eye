//! The list for the loader: which libraries a program needs, which functions it wants from them, and
//! which addresses have to be written before it starts.

use std::collections::HashMap;

use super::header::{Fields, Table, from_base};
use super::symbols::{self, NameReader, Symbol};
use crate::pe::bytes::{read_u16, read_u32};
use crate::pe::{Error, Kind, Layout, Library, Machine};

/// More entries than any real list has.
const MOST_ENTRIES: usize = 4096;
const MOST_LIBRARIES: usize = 65_536;
/// The short form of the list of addresses names up to 63 places with 8 bytes.
const MOST_SHORT: usize = 8_000_000;

// Kinds of entries.
const LIBRARY: u64 = 1;
const SLOTS_SIZE: u64 = 2;
const SLOTS: u64 = 3;
const HASH: u64 = 4;
const NAMES: u64 = 5;
const SYMBOLS: u64 = 6;
const LONG: u64 = 7;
const LONG_SIZE: u64 = 8;
const FIRST: u64 = 12;
const LAST: u64 = 13;
const OWN_NAME: u64 = 14;
const PLAIN: u64 = 17;
const PLAIN_SIZE: u64 = 18;
const SLOTS_KIND: u64 = 20;
const FOR_SLOTS: u64 = 23;
/// Lists of functions that run before and after `main`: where each is, and its size.
const LISTS: [(u64, u64); 3] = [(25, 27), (26, 28), (32, 33)];
const SHORT_SIZE: u64 = 35;
const SHORT: u64 = 36;
const NEW_HASH: u64 = 0x6FFF_FEF5;
const VERSIONS: u64 = 0x6FFF_FFF0;
const FLAGS: u64 = 0x6FFF_FFFB;
const NEEDED_VERSIONS: u64 = 0x6FFF_FFFE;
const NEEDED_COUNT: u64 = 0x6FFF_FFFF;

/// This flag says that it is a program, although it can be loaded anywhere like a library.
const IS_PROGRAM: u64 = 0x0800_0000;

// Kinds of sections, for programs without a list for the loader.
const SHARED_SYMBOLS: u32 = 11;
const LONG_RELOCATIONS: u32 = 4;
const PLAIN_RELOCATIONS: u32 = 9;

/// Programs ask for these in case they are there. Nobody misses them.
const OPTIONAL: &[&str] = &[
    "__gmon_start__",
    "_ITM_deregisterTMCloneTable",
    "_ITM_registerTMCloneTable",
    "_Jv_RegisterClasses",
];

/// What is written into a place before the program starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Use {
    /// An address in the same file.
    Address(Option<u32>),
    /// Where a symbol is, and how far behind it.
    Symbol(u64),
    /// The result of a function in the same file.
    Starter(Option<u32>),
    /// A whole variable from a library.
    Copy,
}

#[derive(Debug, Clone, Copy)]
pub struct Relocation {
    pub place: u32,
    pub symbol: u32,
    pub what: Use,
}

pub struct Dynamic<'a> {
    fields: Fields<'a>,
    base: u64,
    layout: &'a Layout,
    entries: Vec<(u64, u64)>,
    /// From the table of sections, if that is there.
    symbol_count: Option<usize>,
    pub relocations: Vec<Relocation>,
    /// Functions that the loader calls.
    pub starts: Vec<u32>,
    /// The first and the last of them, which come from the compiler, with their names.
    pub ends: Vec<(u32, &'static str)>,
    /// From here the code counts where the addresses of other functions are.
    pub slots_start: Option<u32>,
}

impl<'a> Dynamic<'a> {
    pub fn read(
        bytes: &'a [u8],
        (kind, machine): (Kind, &Machine),
        base: u64,
        layout: &'a Layout,
        place: Option<(u32, u32)>,
        tables: &[Table],
    ) -> Dynamic<'a> {
        let fields = Fields { bytes, kind };
        let word = kind.address_size();
        let mut entries = Vec::new();
        if let Some((address, size)) = place
            && let Some(start) = layout.position_of(address)
        {
            let count = (size as usize / (2 * word)).min(MOST_ENTRIES);
            let entry = |number: usize| {
                let at = start + number * 2 * word;
                Some((fields.word(at)?, fields.word(at + word)?))
            };
            entries.extend((0..count).map_while(entry).take_while(|entry| entry.0 != 0));
        }
        let symbols = tables.iter().find(|table| table.kind == SHARED_SYMBOLS);
        let symbol_size = fields.choose(16, 24);
        let mut dynamic = Dynamic {
            fields,
            base,
            layout,
            entries,
            symbol_count: symbols.and_then(|t| Some(usize::try_from(t.size).ok()? / symbol_size)),
            relocations: Vec::new(),
            starts: Vec::new(),
            ends: Vec::new(),
            slots_start: None,
        };
        dynamic.slots_start = dynamic.address(SLOTS);
        dynamic.read_relocations(machine, tables);
        dynamic.find_starts();
        dynamic
    }

    fn get(&self, kind: u64) -> Option<u64> {
        let entry = self.entries.iter().find(|entry| entry.0 == kind)?;
        Some(entry.1)
    }

    fn address(&self, kind: u64) -> Option<u32> {
        from_base(self.get(kind)?, self.base)
    }

    fn position(&self, kind: u64) -> Option<usize> {
        self.layout.position_of(self.address(kind)?)
    }

    /// `as_first` is what the header says.
    pub fn is_library(&self, as_first: bool) -> bool {
        let is_program = self.get(FLAGS).is_some_and(|flags| flags & IS_PROGRAM != 0);
        !is_program && (as_first || self.get(OWN_NAME).is_some())
    }

    fn read_relocations(&mut self, machine: &Machine, tables: &[Table]) {
        let mut lists = Vec::new();
        for (start, size, is_long) in [
            (LONG, LONG_SIZE, true),
            (PLAIN, PLAIN_SIZE, false),
            (FOR_SLOTS, SLOTS_SIZE, self.get(SLOTS_KIND) == Some(LONG)),
        ] {
            if let (Some(start), Some(size)) = (self.position(start), self.get(size)) {
                lists.push((start, size, is_long));
            }
        }
        if self.entries.is_empty() {
            let tables = tables.iter().filter(|table| table.is_loaded());
            lists.extend(tables.filter_map(|table| {
                let is_long = match table.kind {
                    LONG_RELOCATIONS => true,
                    PLAIN_RELOCATIONS => false,
                    _ => return None,
                };
                Some((table.position.try_into().ok()?, table.size, is_long))
            }));
        }
        let word = self.fields.kind.address_size();
        let mut has_read = std::collections::HashSet::new();
        for (start, size, is_long) in lists {
            let step = word * if is_long { 3 } else { 2 };
            let count = usize::try_from(size).unwrap_or(0) / step;
            // The same list must not count twice.
            if !has_read.insert(start) {
                continue;
            }
            for number in 0..count {
                let at = start + number * step;
                let (Some(place), Some(info)) = (self.fields.word(at), self.fields.word(at + word))
                else {
                    break;
                };
                let more = is_long.then(|| self.fields.word(at + 2 * word)).flatten();
                self.relocations
                    .extend(self.understand(machine, place, info, more));
            }
        }
        self.read_short();
    }

    fn understand(
        &self,
        machine: &Machine,
        place: u64,
        info: u64,
        more: Option<u64>,
    ) -> Option<Relocation> {
        let (symbol, kind) = self
            .fields
            .choose((info >> 8, info & 0xFF), (info >> 32, info & 0xFFFF_FFFF));
        let place = from_base(place, self.base)?;
        // In short entries the rest stands in the place itself.
        let more = || {
            more.or_else(|| self.fields.word(self.layout.position_of(place)?))
                .unwrap_or(0)
        };
        let to = || from_base(more(), self.base);
        // The numbers of the processors for: a whole address, a variable, the address of a
        // function (two kinds), a place in this file, and the result of a function.
        let kinds: [u64; 6] = match machine {
            Machine::X64 => [1, 5, 6, 7, 8, 37],
            Machine::X86 => [1, 5, 6, 7, 8, 42],
            Machine::Arm64 => [257, 1024, 1025, 1026, 1027, 1032],
            Machine::Unknown(_) => return None,
        };
        let what = match kinds.iter().position(|&known| known == kind)? {
            0 if symbol == 0 => Use::Address(to()),
            0 => Use::Symbol(more()),
            1 => Use::Copy,
            2 | 3 => Use::Symbol(0),
            4 => Use::Address(to()),
            _ => Use::Starter(to()),
        };
        Some(Relocation {
            place,
            symbol: symbol as u32,
            what,
        })
    }

    /// The short form: an address, and then numbers whose bits say which of the next places also
    /// hold an address of this file.
    fn read_short(&mut self) {
        let (Some(start), Some(size)) = (self.position(SHORT), self.get(SHORT_SIZE)) else {
            return;
        };
        let word = self.fields.kind.address_size();
        let bits = word as u64 * 8 - 1;
        let mut next = 0_u64;
        let mut count = 0;
        for number in 0..usize::try_from(size).unwrap_or(0) / word {
            let Some(entry) = self.fields.word(start + number * word) else {
                break;
            };
            let mut places = Vec::new();
            if entry & 1 == 0 {
                places.push(entry);
                next = entry.wrapping_add(word as u64);
            } else {
                let set = (0..bits).filter(|bit| entry >> (bit + 1) & 1 == 1);
                places.extend(set.map(|bit| next.wrapping_add(bit * word as u64)));
                next = next.wrapping_add(bits * word as u64);
            }
            count += places.len();
            if count > MOST_SHORT {
                break;
            }
            for place in places.into_iter().filter_map(|p| from_base(p, self.base)) {
                let value = self.layout.position_of(place);
                let value = value.and_then(|position| self.fields.word(position));
                self.relocations.push(Relocation {
                    place,
                    symbol: 0,
                    what: Use::Address(value.and_then(|value| from_base(value, self.base))),
                });
            }
        }
    }

    fn find_starts(&mut self) {
        let ends = [(FIRST, "_init"), (LAST, "_fini")].into_iter();
        let ends = ends.filter_map(|(kind, name)| Some((self.address(kind)?, name)));
        self.ends = ends.collect();
        let mut starts: Vec<u32> = self.ends.iter().map(|end| end.0).collect();
        for (list, size) in LISTS {
            let (Some(list), Some(size)) = (self.address(list), self.get(size)) else {
                continue;
            };
            let Some(position) = self.layout.position_of(list) else {
                continue;
            };
            let word = self.fields.kind.address_size();
            let count = (usize::try_from(size).unwrap_or(0) / word).min(MOST_LIBRARIES);
            let values = (0..count).map_while(|n| self.fields.word(position + n * word));
            // 0 and -1 only fill the list. Often the real values are written by the loader.
            starts.extend(
                values
                    .filter(|&value| value != 0)
                    .filter_map(|value| from_base(value, self.base)),
            );
            let size = (count * word) as u32;
            let written = self.relocations.iter().filter_map(|r| match r.what {
                Use::Address(Some(to)) if r.place.wrapping_sub(list) < size => Some(to),
                _ => None,
            });
            starts.extend(written);
        }
        self.starts = starts;
    }

    /// How many symbols there are. Without a table of sections only the lists for searching tell.
    fn count_symbols(&self) -> Option<usize> {
        if let Some(count) = self.symbol_count {
            return Some(count);
        }
        let number = |position| self.fields.half(position);
        if let Some(hash) = self.position(HASH) {
            return Some(number(hash + 4)? as usize);
        }
        // The newer list has a filter, the first symbol for each of many groups, and then one
        // number for each symbol. An odd one is the last of its group.
        let hash = self.position(NEW_HASH)?;
        let (groups, first, filter) = (number(hash)?, number(hash + 4)?, number(hash + 8)?);
        let word = self.fields.kind.address_size();
        let groups_start = hash + 16 + filter as usize * word;
        let chains = groups_start + groups as usize * 4;
        let mut last = 0;
        for group in 0..groups as usize {
            last = last.max(number(groups_start + group * 4)?);
        }
        if last < first {
            return Some(first as usize);
        }
        while number(chains + (last - first) as usize * 4)? & 1 == 0 {
            last += 1;
        }
        Some(last as usize + 1)
    }

    /// The symbols that this file shares with others.
    pub fn read_symbols(&self, reader: &mut NameReader) -> Result<Vec<Symbol>, Error> {
        let (Some(start), Some(names)) = (self.position(SYMBOLS), self.position(NAMES)) else {
            return match self.get(SYMBOLS) {
                Some(_) => Err(Error::TooShort),
                None => Ok(Vec::new()),
            };
        };
        let count = self.count_symbols().unwrap_or(0);
        symbols::read(self.fields, self.base, (start, count), names, reader)
    }

    /// The libraries, each with the functions that come from it.
    pub fn read_libraries(
        &self,
        reader: &mut NameReader,
        symbols: &[Symbol],
    ) -> Result<Vec<Library>, Error> {
        let needed = self.entries.iter().filter(|entry| entry.0 == LIBRARY);
        let needed: Vec<u32> = needed.filter_map(|e| e.1.try_into().ok()).collect();
        if needed.is_empty() {
            return Ok(Vec::new());
        }
        let names = self.position(NAMES).ok_or(Error::TooShort)?;
        let names: Result<Vec<_>, _> = needed.iter().map(|&n| reader.read(names, n)).collect();
        let libraries = names?;
        let versions = self.read_versions(reader, &libraries);
        let table = self.position(VERSIONS);

        let mut functions = Vec::new();
        let mut is_listed = vec![false; symbols.len()];
        for relocation in self.relocations.iter().filter(|r| r.what == Use::Symbol(0)) {
            let place = relocation.symbol as usize;
            let Some(symbol) = symbols.get(place) else {
                continue;
            };
            if symbol.address.is_some()
                || symbol.name.is_empty()
                || is_listed[place]
                || OPTIONAL.contains(&symbol.name.as_str())
            {
                continue;
            }
            is_listed[place] = true;
            let version = table.and_then(|table| read_u16(self.fields.bytes, table + place * 2));
            let library = version.and_then(|version| versions.get(&(version & 0x7FFF)));
            let only = (libraries.len() == 1).then_some(0);
            functions.push((
                library.copied().or(only),
                super::readable(&symbol.name),
                relocation.place,
            ));
        }
        Ok(super::group(libraries, functions))
    }

    /// For the number of each version the library that it belongs to.
    fn read_versions(&self, reader: &mut NameReader, libraries: &[String]) -> HashMap<u16, usize> {
        let mut versions = HashMap::new();
        let (Some(mut at), Some(names)) = (self.position(NEEDED_VERSIONS), self.position(NAMES))
        else {
            return versions;
        };
        let bytes = self.fields.bytes;
        let count = self.get(NEEDED_COUNT).unwrap_or(0) as usize;
        let mut left = MOST_LIBRARIES;
        for _ in 0..count.min(MOST_LIBRARIES) {
            let (Some(inner), Some(file), Some(first), Some(next)) = (
                read_u16(bytes, at + 2),
                read_u32(bytes, at + 4),
                read_u32(bytes, at + 8),
                read_u32(bytes, at + 12),
            ) else {
                break;
            };
            let name = reader.read(names, file).unwrap_or_default();
            let library = libraries.iter().position(|library| *library == name);
            let mut place = at + first as usize;
            for _ in 0..inner {
                let (Some(number), Some(next)) =
                    (read_u16(bytes, place + 6), read_u32(bytes, place + 12))
                else {
                    break;
                };
                versions.extend(library.map(|library| (number, library)));
                left -= 1;
                if next == 0 || left == 0 {
                    break;
                }
                place += next as usize;
            }
            if next == 0 || left == 0 {
                break;
            }
            at += next as usize;
        }
        versions
    }
}
