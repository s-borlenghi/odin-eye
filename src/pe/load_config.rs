//! What Windows needs to know to protect a running program. For us it says where many functions
//! start, and which places belong to the protection and not to the program.

use super::bytes::{read_u32, read_u64};
use super::{Header, Kind, Layout};

/// Where things stand in the block, for 32-bit and for 64-bit programs.
struct Places {
    cookie: usize,
    handlers: usize,
    check: usize,
    dispatch: usize,
    functions: usize,
    flags: usize,
    new_check: usize,
    new_dispatch: usize,
}

const PLACES_32: Places = Places {
    cookie: 60,
    handlers: 64,
    check: 72,
    dispatch: 76,
    functions: 80,
    flags: 88,
    new_check: 172,
    new_dispatch: 176,
};
const PLACES_64: Places = Places {
    cookie: 88,
    handlers: 96,
    check: 112,
    dispatch: 120,
    functions: 128,
    flags: 144,
    new_check: 280,
    new_dispatch: 288,
};

/// All addresses are counted from the image base.
#[derive(Debug, Default, PartialEq)]
pub struct LoadConfig {
    /// A random number. Functions put it on the stack to notice when something overwrites it.
    pub cookie: Option<u32>,
    /// Here stands the address of a function that checks whether the address in `rcx` may be
    /// called.
    pub checks: Vec<u32>,
    /// Here stands the address of a function that checks the address in `rax` and calls it.
    pub dispatches: Vec<u32>,
    /// Functions whose address is used somewhere.
    pub functions: Vec<u32>,
}

/// Reads the block. What is missing or damaged stays empty.
pub fn read_load_config(bytes: &[u8], header: &Header, layout: &Layout) -> LoadConfig {
    let mut config = LoadConfig::default();
    let block = header.load_config;
    let Some(start) = block.and_then(|block| layout.position_of(block.address)) else {
        return config;
    };
    let places = match header.kind {
        Kind::Bits32 => &PLACES_32,
        Kind::Bits64 => &PLACES_64,
    };
    // Older programs have a shorter block.
    let size = read_u32(bytes, start).unwrap_or(0) as usize;
    let word = header.kind.address_size();
    let number = |place: usize| {
        if place + word > size {
            return None;
        }
        match header.kind {
            Kind::Bits32 => read_u32(bytes, start + place).map(u64::from),
            Kind::Bits64 => read_u64(bytes, start + place),
        }
    };
    let address = |place: usize| {
        let address = number(place)?.checked_sub(header.image_base)?;
        u32::try_from(address).ok().filter(|&address| address != 0)
    };

    config.cookie = address(places.cookie);
    let checks = [places.check, places.new_check];
    config.checks = checks.into_iter().filter_map(address).collect();
    let dispatches = [places.dispatch, places.new_dispatch];
    config.dispatches = dispatches.into_iter().filter_map(address).collect();

    // Each entry of the second list can have more bytes behind its address.
    let more = match places.flags + 4 <= size {
        true => read_u32(bytes, start + places.flags).unwrap_or(0) >> 28,
        false => 0,
    };
    for (place, entry_size) in [(places.handlers, 4), (places.functions, 4 + more as usize)] {
        let (Some(list), Some(count)) = (address(place), number(place + word)) else {
            continue;
        };
        let Some(list) = layout.position_of(list) else {
            continue;
        };
        // The file ends the list, whatever the number says.
        let entries = (0..count).map_while(|entry| {
            let entry = usize::try_from(entry).ok()?.checked_mul(entry_size)?;
            read_u32(bytes, list.checked_add(entry)?)
        });
        config.functions.extend(entries);
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::bytes::testing::{put, small_file};
    use crate::pe::{Directory, read_sections};

    fn read(bytes: &[u8]) -> LoadConfig {
        let mut header = Header::read(bytes).unwrap();
        let layout = Layout::new(&read_sections(bytes, &header).unwrap());
        header.load_config = Some(Directory {
            address: 0x1100,
            size: 0x40,
        });
        read_load_config(bytes, &header, &layout)
    }

    #[test]
    fn reads_the_functions_and_the_places_of_the_protection() {
        let mut bytes = small_file(Kind::Bits32);
        put(&mut bytes, 0x300, &92_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 60, &0x40_1020_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 72, &0x40_1030_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 80, &0x40_1180_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 84, &2_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 88, &(1_u32 << 28).to_le_bytes());
        put(&mut bytes, 0x380, &0x1110_u32.to_le_bytes());
        put(&mut bytes, 0x385, &0x1120_u32.to_le_bytes());

        let config = read(&bytes);
        assert_eq!(config.cookie, Some(0x1020));
        assert_eq!(config.checks, [0x1030]);
        assert_eq!(config.dispatches, []);
        assert_eq!(config.functions, [0x1110, 0x1120]);

        // A short block ends before the list.
        put(&mut bytes, 0x300, &72_u32.to_le_bytes());
        assert_eq!(read(&bytes).functions, []);
    }

    #[test]
    fn a_wrong_number_of_functions_ends_with_the_file() {
        let mut bytes = small_file(Kind::Bits64);
        put(&mut bytes, 0x300, &148_u32.to_le_bytes());
        put(&mut bytes, 0x300 + 128, &0x1_4000_11F8_u64.to_le_bytes());
        put(&mut bytes, 0x300 + 136, &u64::MAX.to_le_bytes());
        assert_eq!(read(&bytes).functions.len(), 2);
    }
}
