//! Everything that the lists of a file say, in one form for all kinds of programs.

use std::collections::HashMap;

use super::bytes::{read_u32, read_u64};
use super::{
    Error, Export, Header, Kind, Layout, Library, LoadConfig, Section, Signature, TableEntry,
    has_real_time, read_delayed_imports, read_exports, read_function_table, read_imports,
    read_load_config, read_relocations, read_sections, read_signature,
};

#[derive(Debug)]
pub struct Contents {
    pub header: Header,
    pub sections: Vec<Section>,
    pub layout: Layout,
    /// Also the libraries that are loaded later; they come last.
    pub imports: Vec<Library>,
    pub exports: Vec<Export>,
    /// Where functions start and end, sorted and without overlaps.
    pub functions: Vec<TableEntry>,
    /// More places where functions start.
    pub starts: Vec<u32>,
    /// The places in data that hold an address, and the address.
    pub addresses: Vec<(u32, u32)>,
    pub load_config: LoadConfig,
    /// The time in the header can be a time.
    pub has_real_time: bool,
    /// Only what the file says. Nobody checked it.
    pub signature: Option<Signature>,
    /// What could not be read. Malware is often damaged on purpose; the rest is still useful.
    pub problems: Vec<String>,
    pub extra: Extra,
}

/// What only some kinds of files say.
#[derive(Debug, Default)]
pub struct Extra {
    /// Names of functions and other places.
    pub names: HashMap<u32, String>,
    /// Functions that do not belong to the author, sorted.
    pub not_own: Vec<u32>,
    /// Where `main` is.
    pub main: Option<u32>,
    /// Jumps whose target one instruction alone does not show: from where, and to where.
    pub jumps: Vec<(u32, u32)>,
    /// Of `addresses` those that the program cannot change.
    pub pointers: HashMap<u32, u32>,
    /// More places for the addresses of imported functions, with their names.
    pub other_slots: Vec<(u32, String)>,
    pub thread_data: Option<ThreadData>,
    /// Parts of the file with long lists of numbers: from where, and to where. Sorted.
    pub lists: Vec<(u32, u32)>,
    /// The first byte of the file that belongs to none of its parts.
    pub end: Option<usize>,
}

/// The variables that each thread has for itself, and what stands in them at the start.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThreadData {
    pub address: u32,
    /// The rest is zero.
    pub file_size: u32,
    pub memory_size: u32,
    pub align: u32,
}

impl Contents {
    /// Reads the lists of a Windows program.
    pub fn read(bytes: &[u8]) -> Result<Contents, Error> {
        let header = Header::read(bytes)?;
        let sections = read_sections(bytes, &header)?;
        let layout = Layout::new(&sections);

        let mut problems = Vec::new();
        let mut imports = read_imports(bytes, &header, &layout).unwrap_or_else(|error| {
            problems.push(format!("The import list cannot be read: {error}."));
            Vec::new()
        });
        match read_delayed_imports(bytes, &header, &layout) {
            Ok(delayed) => imports.extend(delayed),
            Err(error) => problems.push(format!(
                "The list of libraries that are loaded later cannot be read: {error}."
            )),
        }
        let exports = read_exports(bytes, &header, &layout).unwrap_or_else(|error| {
            problems.push(format!("The export list cannot be read: {error}."));
            Vec::new()
        });
        let load_config = read_load_config(bytes, &header, &layout);
        Ok(Contents {
            imports,
            exports,
            functions: read_function_table(bytes, &header, &layout),
            starts: load_config.functions.clone(),
            addresses: addresses_in(bytes, &header, &layout),
            load_config,
            has_real_time: has_real_time(bytes, &header, &layout),
            signature: read_signature(bytes, &header),
            problems,
            extra: Extra::default(),
            header,
            sections,
            layout,
        })
    }
}

/// What stands in the places of the relocation table, counted from the image base.
fn addresses_in(bytes: &[u8], header: &Header, layout: &Layout) -> Vec<(u32, u32)> {
    let places = read_relocations(bytes, header, layout).into_iter();
    let addresses = places.filter_map(|place| {
        let position = layout.position_of(place)?;
        let address = match header.kind {
            Kind::Bits32 => read_u32(bytes, position)?.wrapping_sub(header.image_base as u32),
            Kind::Bits64 => {
                let address = read_u64(bytes, position)?.wrapping_sub(header.image_base);
                address.try_into().ok()?
            }
        };
        Some((place, address))
    });
    addresses.collect()
}
