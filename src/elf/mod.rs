//! Reads the ELF format: programs (often without an ending), libraries (`.so`) for Linux.
//!
//! The result has the same form as for a Windows program, so the rest of the tool does not need to
//! know the difference. Addresses are counted from the first one that the file takes in memory.
//!
//! The map of the format: <https://refspecs.linuxfoundation.org/elf/gabi4+/contents.html>

mod dynamic;
mod frames;
mod header;
mod names;
mod stubs;
mod symbols;
#[cfg(test)]
pub(crate) mod testing;

use std::collections::{HashMap, HashSet};

use crate::pe::{Contents, Error, Export, Extra, Library, LoadConfig, TableEntry};
use dynamic::{Dynamic, Use};
use header::Parts;
pub use names::readable;
use symbols::{NameReader, Symbol};

/// The name of the library for functions if the file does not say where they come from.
pub const UNKNOWN_LIBRARY: &str = "(library not named)";

/// Functions that the compiler and its library put into every program.
const OF_THE_COMPILER: &[&str] = &[
    "_start",
    "_start_c",
    "_init",
    "_fini",
    "_dl_relocate_static_pie",
    "deregister_tm_clones",
    "register_tm_clones",
    "__do_global_dtors_aux",
    "frame_dummy",
    "__libc_csu_init",
    "__libc_csu_fini",
];

pub fn is_elf(bytes: &[u8]) -> bool {
    bytes.starts_with(header::LETTERS)
}

/// Reads the lists of a program for Linux. Damaged lists are left out, and `problems` says so.
pub fn read(bytes: &[u8]) -> Result<Contents, Error> {
    let Parts {
        mut header,
        base,
        fixed,
        sections,
        tables,
        layout,
        file_layout,
        dynamic,
        frames,
        thread_data,
        end,
        mut problems,
    } = header::read(bytes)?;
    let kind = header.kind;
    let dynamic = Dynamic::read(
        bytes,
        (kind, &header.machine),
        base,
        &file_layout,
        dynamic,
        &tables,
    );
    header.is_library = dynamic.is_library(header.is_library);
    if header.is_library {
        // Nothing starts there. Some linkers still write where the code begins.
        header.start_address = 0;
    }

    let mut reader = NameReader::new(bytes);
    let used = dynamic.read_symbols(&mut reader).unwrap_or_else(|error| {
        problems.push(format!(
            "The list of shared functions cannot be read: {error}."
        ));
        Vec::new()
    });
    let own = symbols::read_own(bytes, kind, base, &tables, &mut reader).unwrap_or_else(|error| {
        problems.push(format!("The list of names cannot be read: {error}."));
        Vec::new()
    });
    let imports = dynamic
        .read_libraries(&mut reader, &used)
        .unwrap_or_else(|error| {
            problems.push(format!("The import list cannot be read: {error}."));
            Vec::new()
        });

    let mut extra = Extra {
        end: Some(end),
        lists: lists_in(&tables),
        thread_data,
        ..Extra::default()
    };
    let mut addresses = Vec::new();
    let mut slots: HashMap<u32, String> = HashMap::new();
    let mut starts = dynamic.starts.clone();
    for relocation in &dynamic.relocations {
        let symbol = used.get(relocation.symbol as usize);
        match relocation.what {
            Use::Address(Some(to)) => addresses.push((relocation.place, to)),
            Use::Starter(Some(to)) => starts.push(to),
            Use::Symbol(more) => {
                let Some(symbol) = symbol else { continue };
                if let Some(address) = symbol.address {
                    addresses.push((relocation.place, address.wrapping_add(more as u32)));
                }
                if !symbol.name.is_empty() && more == 0 {
                    slots.insert(relocation.place, readable(&symbol.name));
                }
            }
            // The library puts a variable of its own here.
            Use::Copy => {
                if let Some(symbol) = symbol.filter(|symbol| !symbol.name.is_empty()) {
                    extra.names.insert(relocation.place, readable(&symbol.name));
                }
            }
            Use::Address(None) | Use::Starter(None) => {}
        }
    }

    let mut functions = frames.map_or(Vec::new(), |place| {
        frames::read(bytes, kind, base, &file_layout, place)
    });
    add_symbols(&mut functions, own.iter().chain(&used));
    let found = stubs::find(bytes, &header, base, &tables, dynamic.slots_start);
    // These are read before each use of a function or variable, and nobody can change them.
    let slots_table = tables.iter().find(|table| table.name == ".got");
    let slots_table = slots_table.and_then(|table| {
        let start = header::from_base(table.address, base)?;
        Some((start, u32::try_from(table.size).ok()?))
    });
    // A program with a fixed place has the addresses there already, and the loader changes nothing.
    if let Some((start, size)) = slots_table.filter(|_| base != 0) {
        let mut written: HashSet<u32> = addresses.iter().map(|address| address.0).collect();
        written.extend(slots.keys());
        let is_inside = |address: u32| {
            let mut parts = sections.iter();
            parts.any(|part| address.wrapping_sub(part.address) < part.memory_size)
        };
        for place in (0..size).step_by(kind.address_size()) {
            let slot = start.saturating_add(place);
            let value = file_layout
                .position_of(slot)
                .and_then(|position| header::Fields { bytes, kind }.word(position));
            let to = value.and_then(|value| header::from_base(value, base));
            if let Some(to) = to.filter(|&to| is_inside(to) && !written.contains(&slot)) {
                addresses.push((slot, to));
            }
        }
    }
    let is_fixed = |place: u32| {
        let mut parts = [fixed, slots_table].into_iter().flatten();
        parts.any(|(start, size)| place.wrapping_sub(start) < size)
    };
    let pointers = addresses
        .iter()
        .copied()
        .filter(|(place, _)| is_fixed(*place));
    extra.pointers = pointers.collect();

    let in_stubs = |address: u32| {
        let mut tables = tables.iter().filter(|table| table.is_stubs());
        tables.any(|table| {
            let start = table.address.wrapping_sub(base) as u32;
            address.wrapping_sub(start) < table.size as u32
        })
    };
    functions.retain(|function| !in_stubs(function.start));
    for stub in &found {
        functions.push(stub.function);
        extra.not_own.push(stub.function.start);
        let Some(slot) = stub.slot else { continue };
        if stub.is_hidden {
            extra.jumps.push((stub.jump, slot));
        }
        if let Some(name) = slots.get(&slot) {
            extra.names.insert(stub.function.start, name.clone());
        }
    }
    let listed: HashSet<u32> = imports
        .iter()
        .flat_map(|l| l.slots.iter().copied())
        .collect();
    let own_slots: HashSet<u32> = addresses.iter().map(|address| address.0).collect();
    let others = slots
        .iter()
        .filter(|(slot, _)| !listed.contains(slot) && !own_slots.contains(slot));
    extra.other_slots = others.map(|(&slot, name)| (slot, name.clone())).collect();
    extra.other_slots.sort_unstable();
    extra.names.extend(slots);
    for symbol in used.iter().chain(&own) {
        name_symbol(&mut extra, symbol);
    }
    for &(address, name) in &dynamic.ends {
        let name = || name.to_string();
        extra.names.entry(address).or_insert_with(name);
        extra.not_own.push(address);
    }
    starts.extend(
        own.iter()
            .filter(|s| s.is_function)
            .filter_map(|s| s.address),
    );
    extra.not_own.sort_unstable();
    extra.not_own.dedup();

    for function in &mut functions {
        // The compiler moved code away that is rarely used.
        let name = extra.names.get(&function.start);
        function.is_part = name.is_some_and(|name| name.contains(".cold"));
    }

    Ok(Contents {
        exports: exports(&used),
        imports,
        functions: crate::pe::sort_entries(functions),
        starts,
        addresses,
        load_config: LoadConfig::default(),
        has_real_time: false,
        signature: None,
        problems,
        header,
        sections,
        layout,
        extra,
    })
}

/// Where the lists are in the file, sorted and without overlaps.
fn lists_in(tables: &[header::Table]) -> Vec<(u32, u32)> {
    let lists = tables.iter().filter(|t| t.is_list() && t.has_bytes());
    let mut lists: Vec<(u32, u32)> = lists
        .map(|t| {
            let end = t.position.saturating_add(t.size);
            (clip(t.position), clip(end))
        })
        .collect();
    lists.sort_unstable();
    lists.dedup_by(|next, last| {
        let touches = next.0 <= last.1;
        if touches {
            last.1 = last.1.max(next.1);
        }
        touches
    });
    lists
}

fn clip(position: u64) -> u32 {
    position.try_into().unwrap_or(u32::MAX)
}

fn name_symbol(extra: &mut Extra, symbol: &Symbol) {
    let Some(address) = symbol.address.filter(|_| !symbol.name.is_empty()) else {
        return;
    };
    if symbol.is_function {
        if symbol.name == "main" {
            extra.main = Some(address);
        }
        if OF_THE_COMPILER.contains(&symbol.name.as_str()) {
            extra.not_own.push(address);
        }
    }
    extra
        .names
        .entry(address)
        .or_insert_with(|| readable(&symbol.name));
}

/// Functions that have a size in the list of names, but are in no other table.
fn add_symbols<'a>(functions: &mut Vec<TableEntry>, symbols: impl Iterator<Item = &'a Symbol>) {
    functions.sort_by_key(|function| function.start);
    let known: HashSet<u32> = functions.iter().map(|function| function.start).collect();
    let mut new = Vec::new();
    for symbol in symbols.filter(|symbol| symbol.is_function) {
        let Some(start) = symbol.address else {
            continue;
        };
        let end = start.saturating_add(symbol.size);
        let before = functions.partition_point(|function| function.start <= start);
        let is_inside = functions[..before].last().is_some_and(|f| start < f.end);
        if end > start && !is_inside && !known.contains(&start) {
            new.push(TableEntry {
                start,
                end,
                is_part: false,
            });
        }
    }
    functions.extend(new);
}

fn exports(symbols: &[Symbol]) -> Vec<Export> {
    let symbols = symbols.iter().enumerate();
    let exports = symbols.filter_map(|(number, symbol)| {
        Some(Export {
            name: Some(symbol.name.clone()),
            number: number as u32,
            address: symbol.address.filter(|_| symbol.is_offered)?,
            forward: None,
        })
    });
    exports.collect()
}

/// The functions that come from libraries, in the order in which the file names these.
fn group(libraries: Vec<String>, functions: Vec<(Option<usize>, String, u32)>) -> Vec<Library> {
    let mut groups: Vec<Library> = libraries
        .into_iter()
        .chain([UNKNOWN_LIBRARY.to_string()])
        .map(|name| Library {
            name,
            functions: Vec::new(),
            slots: Vec::new(),
            is_delayed: false,
        })
        .collect();
    let last = groups.len() - 1;
    for (library, name, slot) in functions {
        let group = &mut groups[library.unwrap_or(last).min(last)];
        group.functions.push(crate::pe::Function::Name(name));
        group.slots.push(slot);
    }
    if groups[last].functions.is_empty() {
        groups.pop();
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use crate::pe::bytes::testing::put;
    use crate::pe::{Format, Function, Kind, Machine};

    const KINDS: [Kind; 2] = [Kind::Bits32, Kind::Bits64];

    fn check_all(contents: &Contents, kind: Kind) {
        let header = &contents.header;
        assert_eq!(header.format, Format::Linux);
        assert_eq!(header.kind, kind);
        assert_eq!(header.image_base, BASE);
        assert_eq!(header.start_address, CODE);
        assert!(!header.is_library);

        let second = SLOTS + kind.address_size() as u32;
        assert_eq!(
            contents.imports,
            [Library {
                name: "libtest.so.1".to_string(),
                functions: vec![Function::Name("Open".to_string())],
                slots: vec![SLOTS],
                is_delayed: false,
            }]
        );
        assert_eq!(contents.exports.len(), 1);
        assert_eq!(contents.exports[0].name.as_deref(), Some("inner"));
        assert_eq!(contents.exports[0].address, 0x1010);
        assert_eq!(contents.addresses, [(second, 0x1010), (ARRAY, 0x1010)]);
        assert!(contents.starts.contains(&0x1010));
        assert_eq!(contents.extra.names[&SLOTS], "Open");
        assert_eq!(contents.extra.names[&second], "inner");
    }

    #[test]
    fn reads_everything() {
        for kind in KINDS {
            let bytes = small_elf(kind, &[0xC3]);
            let contents = read(&bytes).unwrap();
            check_all(&contents, kind);
            assert_eq!(contents.problems, [""; 0]);
            let machines = [Machine::X86, Machine::X64];
            assert!(machines.contains(&contents.header.machine));

            let names: Vec<_> = contents.sections.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(names[..3], [".text", ".plt", ".got"]);
            assert!(!names.contains(&".symtab"));
            assert!(contents.sections[0].can_run() && !contents.sections[0].can_write());
            assert!(contents.sections[2].can_write() && !contents.sections[2].can_run());
            let bss = contents.sections.iter().find(|s| s.name == ".bss").unwrap();
            assert_eq!((bss.file_size, bss.memory_size), (0, 0x80));

            let entry = |start, end, is_part| TableEntry {
                start,
                end,
                is_part,
            };
            assert_eq!(
                contents.functions,
                [
                    entry(0x1000, 0x1010, false),
                    entry(0x1010, 0x1020, false),
                    entry(0x1020, 0x1030, false),
                    entry(0x1030, 0x1040, true),
                    entry(STUBS, STUBS + 16, false),
                ]
            );
            assert_eq!(contents.extra.main, Some(0x1020));
            assert_eq!(contents.extra.names[&STUBS], "Open");
            assert_eq!(contents.extra.not_own, [STUBS]);
            assert_eq!(contents.extra.end, Some(bytes.len()));
        }
    }

    #[test]
    fn needs_no_list_of_sections() {
        for kind in KINDS {
            let mut bytes = small_elf(kind, &[0xC3]);
            let place = if kind == Kind::Bits64 {
                TABLE_START
            } else {
                32
            };
            put(&mut bytes, place, &[0; 4]);
            // Now only the list for searching says how many symbols there are.
            put(&mut bytes, 0x680, &[1, 0, 0, 0, 3, 0, 0, 0]);
            let entry = 0x1A00 + 10 * 2 * kind.address_size();
            put(&mut bytes, entry, &[4]);
            let hash = (BASE as u32 + 0x680).to_le_bytes();
            put(&mut bytes, entry + kind.address_size(), &hash);

            let contents = read(&bytes).unwrap();
            check_all(&contents, kind);
            assert_eq!(contents.problems, [""; 0]);
            let names: Vec<_> = contents.sections.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(names, ["load1", "load2"]);
            assert_eq!(contents.extra.main, None);
        }
    }

    #[test]
    fn counts_symbols_with_the_newer_list() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        put(&mut bytes, TABLE_START, &[0; 4]);
        // One group that starts with symbol 1, one word of filter, and the numbers of two symbols.
        for (place, number) in [1_u32, 1, 1, 0, 0, 0, 1, 2, 3].iter().enumerate() {
            put(&mut bytes, 0x680 + place * 4, &number.to_le_bytes());
        }
        put(&mut bytes, 0x1AA0, &0x6FFF_FEF5_u64.to_le_bytes());
        put(&mut bytes, 0x1AA8, &(BASE + 0x680).to_le_bytes());
        check_all(&read(&bytes).unwrap(), Kind::Bits64);
    }

    #[test]
    fn does_not_trust_a_list_of_sections_that_lies() {
        let good = small_elf(Kind::Bits64, &[0xC3]);
        // The code would stand elsewhere in the file, or not be where the program starts.
        for (place, value) in [(24, 0x1100_u64), (16, BASE + 0x1100), (32, 0)] {
            let mut bytes = good.clone();
            put(&mut bytes, 0x1B40 + place, &value.to_le_bytes());
            let contents = read(&bytes).unwrap();
            assert_eq!(contents.problems.len(), 1, "{place}");
            assert_eq!(contents.sections[0].name, "load1");
        }
    }

    #[test]
    fn finds_functions_with_the_short_table_in_front_of_the_clean_up_data() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        put(&mut bytes, TABLE_START, &[0; 4]);
        put(&mut bytes, 0x980, &[1, 0x1B, 3, 0x3B]);
        put(&mut bytes, 0x984, &(0x900_i32 - 0x984).to_le_bytes());
        // It takes the place of the second part, which is not needed here.
        put(&mut bytes, 0x78, &0x6474_E550_u32.to_le_bytes());
        put(&mut bytes, 0x78 + 16, &(BASE + 0x980).to_le_bytes());
        let contents = read(&bytes).unwrap();
        let starts: Vec<_> = contents.functions.iter().map(|f| f.start).collect();
        assert_eq!(starts, [0x1000, 0x1010]);
    }

    #[test]
    fn reads_the_short_form_of_addresses() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        // One address, and then bits for the next places: the first and the third.
        put(&mut bytes, 0x780, &(BASE + 0x1900).to_le_bytes());
        put(&mut bytes, 0x788, &0b1011_u64.to_le_bytes());
        for place in [0x1900, 0x1908, 0x1910, 0x1918] {
            put(&mut bytes, place, &(BASE + 0x1020).to_le_bytes());
        }
        for (place, value) in [(0x1AA0, 36), (0x1AB0, 35)] {
            put(&mut bytes, place, &u64::to_le_bytes(value));
        }
        put(&mut bytes, 0x1AA8, &(BASE + 0x780).to_le_bytes());
        put(&mut bytes, 0x1AB8, &16_u64.to_le_bytes());
        let contents = read(&bytes).unwrap();
        let expected = [(0x1900, 0x1020), (0x1908, 0x1020), (0x1918, 0x1020)];
        assert_eq!(contents.addresses[2..], expected);
    }

    #[test]
    fn a_program_with_a_fixed_place_has_its_addresses_already() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        // The loader does nothing with the second place: kind 0.
        put(&mut bytes, 0x720, &0_u64.to_le_bytes());
        let slot = 0x1808;
        put(&mut bytes, slot, &(BASE + 0x1010).to_le_bytes());
        let contents = read(&bytes).unwrap();
        assert_eq!(contents.extra.pointers.get(&0x1808), Some(&0x1010));
        // No place of this program.
        put(&mut bytes, slot, &(BASE + 0x9_0000).to_le_bytes());
        let contents = read(&bytes).unwrap();
        assert_eq!(contents.extra.pointers.get(&0x1808), None);
    }

    #[test]
    fn says_why_other_files_cannot_be_read() {
        let good = small_elf(Kind::Bits64, &[0xC3]);
        let refused = |place: usize, value: u8| {
            let mut bytes = good.clone();
            bytes[place] = value;
            matches!(read(&bytes), Err(Error::OtherFile(_)))
        };
        // The other order of bytes, an object file, the memory of a crash, and no part to load.
        assert!(refused(5, 2) && refused(16, 1) && refused(16, 4) && refused(56, 0));
        assert_eq!(read(b"\x7FELF").unwrap_err(), Error::TooShort);
        assert_eq!(read(&good[..0x50]).unwrap_err(), Error::TooShort);
    }

    #[test]
    fn a_library_has_a_name_of_its_own() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        bytes[16] = 3;
        // Without a loader it is a library, unless it says that it is a program.
        let header = read(&bytes).unwrap().header;
        assert!(header.is_library);
        assert_eq!(header.start_address, 0);
        put(&mut bytes, 0x1AA0, &0x6FFF_FFFB_u64.to_le_bytes());
        put(&mut bytes, 0x1AA8, &0x0800_0000_u64.to_le_bytes());
        assert!(!read(&bytes).unwrap().header.is_library);
    }
}
