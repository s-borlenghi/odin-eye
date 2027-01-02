//! Searches the memory of a program for a value, and searches again in what was found.
//!
//! Each page with a match is kept as it was, with one bit for each place in it that still fits. So
//! the next search can ask what has changed, also if nothing is known about the value at first.
//! O(n) steps for n bytes of memory, and later only for the pages that are left.

use crate::frames::Memory;

const PAGE: usize = 4096;
/// So much is read at once.
const CHUNK: usize = 256 * PAGE;
/// Pages that do not fit in here are left out, and the result says so.
const MOST_KEPT: usize = 1 << 30;

/// What stands in memory.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// A whole number of 1, 2, 4 or 8 bytes. All but the one of 1 byte can be below zero.
    Whole(u8),
    /// An `f32` or `f64`, by its bytes.
    Decimal(u8),
    /// A text, or anything else of this length.
    Bytes(usize),
}

impl Kind {
    pub fn size(self) -> usize {
        match self {
            Kind::Whole(size) | Kind::Decimal(size) => size.clamp(1, 8).into(),
            Kind::Bytes(size) => size.clamp(1, PAGE),
        }
    }

    /// Compilers put numbers at multiples of their size. Texts can begin anywhere.
    fn step(self) -> usize {
        match self {
            Kind::Bytes(_) => 1,
            _ => self.size(),
        }
    }

    fn order(self, old: &[u8], new: &[u8]) -> Option<std::cmp::Ordering> {
        match self {
            Kind::Whole(_) => Some(whole(new).cmp(&whole(old))),
            Kind::Decimal(_) => decimal(new).partial_cmp(&decimal(old)),
            Kind::Bytes(_) => None,
        }
    }
}

/// The whole number in these bytes, at most 8 of them. A single byte is hardly ever below zero.
pub fn whole(bytes: &[u8]) -> i64 {
    if let [byte] = bytes {
        return i64::from(*byte);
    }
    let size = bytes.len().clamp(1, 8);
    let bytes = bytes.iter().take(8).rev();
    let number = bytes.fold(0_u64, |sum, &byte| sum << 8 | u64::from(byte));
    let shift = 64 - size as u32 * 8;
    (number << shift) as i64 >> shift
}

/// The `f32` or `f64` in these bytes.
pub fn decimal(bytes: &[u8]) -> f64 {
    match (bytes.first_chunk::<8>(), bytes.first_chunk::<4>()) {
        (Some(&bytes), _) => f64::from_le_bytes(bytes),
        (None, Some(&bytes)) => f32::from_le_bytes(bytes).into(),
        _ => f64::NAN,
    }
}

/// Which places fit.
#[derive(Debug, Clone, PartialEq)]
pub enum Wanted {
    /// Exactly these bytes.
    Is(Vec<u8>),
    /// A decimal number from the first to the last one. What a program shows is often rounded.
    Between(f64, f64),
    /// The value is not known yet.
    Any,
    // Compared with the last search.
    Changed,
    Same,
    Grown,
    Shrunk,
}

impl Wanted {
    fn fits(&self, kind: Kind, old: Option<&[u8]>, new: &[u8]) -> bool {
        use std::cmp::Ordering::{Greater, Less};
        let order = || old.and_then(|old| kind.order(old, new));
        match self {
            Wanted::Is(bytes) => new == bytes,
            Wanted::Between(first, last) => (*first..=*last).contains(&decimal(new)),
            Wanted::Any => true,
            Wanted::Changed => old.is_some_and(|old| old != new),
            Wanted::Same => old.is_some_and(|old| old == new),
            Wanted::Grown => order() == Some(Greater),
            Wanted::Shrunk => order() == Some(Less),
        }
    }
}

struct Page {
    address: u64,
    /// As it was at the last search. A text can go on behind the end of the page.
    bytes: Vec<u8>,
    /// One bit for each step.
    marks: Vec<u64>,
    count: usize,
}

impl Page {
    fn places(&self) -> impl Iterator<Item = usize> {
        self.marks.iter().enumerate().flat_map(|(place, &bits)| {
            let all = (0..64).filter(move |bit| bits >> bit & 1 == 1);
            all.map(move |bit| place * 64 + bit)
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub address: u64,
    /// The bytes at the last search.
    pub old: Vec<u8>,
    /// The bytes now. Empty if the memory is gone.
    pub new: Vec<u8>,
}

/// How many places were found.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Found {
    pub count: usize,
    /// There was too much memory for all of it.
    pub is_cut: bool,
}

pub struct Search {
    pub kind: Kind,
    pages: Vec<Page>,
    is_cut: bool,
}

impl Search {
    /// Looks through areas of memory: their addresses and sizes.
    pub fn new(memory: &impl Memory, areas: &[(u64, u64)], kind: Kind, wanted: &Wanted) -> Search {
        Search::within(memory, areas, kind, wanted, MOST_KEPT)
    }

    fn within(
        memory: &impl Memory,
        areas: &[(u64, u64)],
        kind: Kind,
        wanted: &Wanted,
        most: usize,
    ) -> Search {
        let mut search = Search {
            kind,
            pages: Vec::new(),
            is_cut: false,
        };
        let mut kept = 0;
        let more = kind.size() - kind.step();
        for &(start, size) in areas {
            let end = start.saturating_add(size);
            let mut place = start;
            while place < end {
                let rest = (end - place).min(CHUNK as u64) as usize;
                let long = (end - place).min((CHUNK + more) as u64) as usize;
                let mut bytes = vec![0; long];
                let is_read = memory.read(place, &mut bytes);
                for first in (0..rest).step_by(PAGE) {
                    let last = (first + PAGE + more).min(long);
                    let address = place + first as u64;
                    // One page that cannot be read must not hide the others.
                    if !is_read && !memory.read(address, &mut bytes[first..last]) {
                        continue;
                    }
                    let Some(page) = mark(address, &bytes[first..last], kind, wanted) else {
                        continue;
                    };
                    if kept + page.bytes.len() > most {
                        search.is_cut = true;
                        return search;
                    }
                    kept += page.bytes.len();
                    search.pages.push(page);
                }
                place += rest as u64;
            }
        }
        search
    }

    /// Keeps only the places that fit now.
    pub fn again(&mut self, memory: &impl Memory, wanted: &Wanted) {
        let (size, step, kind) = (self.kind.size(), self.kind.step(), self.kind);
        self.pages.retain_mut(|page| {
            let mut new = vec![0; page.bytes.len()];
            if !memory.read(page.address, &mut new) {
                return false;
            }
            let mut marks = vec![0; page.marks.len()];
            let mut count = 0;
            for place in page.places() {
                let range = place * step..place * step + size;
                let (Some(old), Some(new)) = (page.bytes.get(range.clone()), new.get(range)) else {
                    continue;
                };
                if wanted.fits(kind, Some(old), new) {
                    marks[place / 64] |= 1 << (place % 64);
                    count += 1;
                }
            }
            page.bytes = new;
            page.marks = marks;
            page.count = count;
            count > 0
        });
    }

    pub fn found(&self) -> Found {
        Found {
            count: self.pages.iter().map(|page| page.count).sum(),
            is_cut: self.is_cut,
        }
    }

    /// The first places that were found, and what stands there now.
    pub fn first(&self, memory: &impl Memory, most: usize) -> Vec<Match> {
        let (size, step) = (self.kind.size(), self.kind.step());
        let pages = self.pages.iter();
        let places = pages.flat_map(|page| page.places().map(move |place| (page, place * step)));
        let found = places.take(most).map(|(page, place)| {
            let address = page.address + place as u64;
            let mut new = vec![0; size];
            if !memory.read(address, &mut new) {
                new.clear();
            }
            Match {
                address,
                old: page
                    .bytes
                    .get(place..place + size)
                    .unwrap_or_default()
                    .to_vec(),
                new,
            }
        });
        found.collect()
    }
}

/// The page with its matches. Nothing if there are none.
fn mark(address: u64, bytes: &[u8], kind: Kind, wanted: &Wanted) -> Option<Page> {
    let (size, step) = (kind.size(), kind.step());
    let mut marks = vec![0; (PAGE / step).div_ceil(64)];
    let mut count = 0;
    for (place, value) in bytes.windows(size).step_by(step).enumerate() {
        if wanted.fits(kind, None, value) {
            marks[place / 64] |= 1 << (place % 64);
            count += 1;
        }
    }
    (count > 0).then(|| Page {
        address,
        bytes: bytes.to_vec(),
        marks,
        count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::Table;

    /// Two areas of invented memory. The page at 0x12000 cannot be read.
    struct Small(Vec<u8>);

    impl Memory for Small {
        fn read(&self, address: u64, bytes: &mut [u8]) -> bool {
            let Some(start) = address.checked_sub(0x10000).map(|place| place as usize) else {
                return false;
            };
            let end = start + bytes.len();
            let is_gone = start < 0x3000 && end > 0x2000;
            match self.0.get(start..end) {
                Some(there) if !is_gone => bytes.copy_from_slice(there),
                _ => return false,
            }
            true
        }

        fn table_around(&self, _: u64) -> Option<Table> {
            None
        }
    }

    const AREAS: [(u64, u64); 2] = [(0x10000, 0x4000), (0x15000, 0x1000)];

    impl Small {
        fn new() -> Small {
            Small(vec![0; 0x6000])
        }

        fn put(&mut self, address: usize, bytes: &[u8]) {
            let start = address - 0x10000;
            self.0[start..start + bytes.len()].copy_from_slice(bytes);
        }
    }

    fn places(search: &Search, memory: &Small) -> Vec<u64> {
        let found = search.first(memory, 100);
        found.iter().map(|found| found.address).collect()
    }

    #[test]
    fn finds_a_number_and_follows_it() {
        let mut memory = Small::new();
        for place in [0x10010, 0x11FFC, 0x13000, 0x15FFC] {
            memory.put(place, &100_u32.to_le_bytes());
        }
        // Not at a multiple of its size, and in an area that is not asked for.
        memory.put(0x10101, &100_u32.to_le_bytes());
        memory.put(0x14000, &100_u32.to_le_bytes());
        let hundred = Wanted::Is(100_u32.to_le_bytes().to_vec());
        let mut search = Search::new(&memory, &AREAS, Kind::Whole(4), &hundred);
        assert_eq!(
            places(&search, &memory),
            [0x10010, 0x11FFC, 0x13000, 0x15FFC]
        );
        memory.put(0x11FFC, &99_u32.to_le_bytes());
        memory.put(0x13000, &(-5_i32).to_le_bytes());
        memory.put(0x15FFC, &101_u32.to_le_bytes());
        search.again(&memory, &Wanted::Changed);
        assert_eq!(search.found().count, 3);
        // What was found is compared with the last search, not with the first one.
        memory.put(0x15FFC, &100_u32.to_le_bytes());
        search.again(&memory, &Wanted::Shrunk);
        assert_eq!(places(&search, &memory), [0x15FFC]);
        memory.put(0x15FFC, &7_u32.to_le_bytes());
        let found = search.first(&memory, 1);
        assert_eq!((whole(&found[0].old), whole(&found[0].new)), (100, 7));
    }

    #[test]
    fn a_number_below_zero_is_smaller() {
        let mut memory = Small::new();
        let mut search = Search::new(&memory, &AREAS, Kind::Whole(2), &Wanted::Any);
        // Three pages of the first area can be read, and the second one.
        assert_eq!(search.found().count, 4 * PAGE / 2);
        memory.put(0x10020, &(-1_i16).to_le_bytes());
        memory.put(0x10030, &1_i16.to_le_bytes());
        search.again(&memory, &Wanted::Shrunk);
        assert_eq!(places(&search, &memory), [0x10020]);
        search.again(&memory, &Wanted::Same);
        assert_eq!(search.found().count, 1);
        search.again(&memory, &Wanted::Changed);
        assert_eq!(search.found(), Found::default());
    }

    #[test]
    fn finds_decimal_numbers_that_are_shown_rounded() {
        let mut memory = Small::new();
        memory.put(0x10040, &99.96_f32.to_le_bytes());
        memory.put(0x10044, &f32::NAN.to_le_bytes());
        let about = Wanted::Between(99.95, 100.05);
        let mut search = Search::new(&memory, &AREAS, Kind::Decimal(4), &about);
        assert_eq!(places(&search, &memory), [0x10040]);
        memory.put(0x10040, &120.5_f32.to_le_bytes());
        search.again(&memory, &Wanted::Grown);
        assert_eq!(search.found().count, 1);
    }

    #[test]
    fn finds_a_text_over_the_end_of_a_page() {
        let mut memory = Small::new();
        memory.put(0x10FFE, b"Odin");
        memory.put(0x15003, b"Odin");
        // It would end behind the area.
        memory.put(0x13FFE, b"Odin");
        let wanted = Wanted::Is(b"Odin".to_vec());
        let mut search = Search::new(&memory, &AREAS, Kind::Bytes(4), &wanted);
        assert_eq!(places(&search, &memory), [0x10FFE, 0x15003]);
        memory.put(0x11000, b"xx");
        search.again(&memory, &wanted);
        assert_eq!(places(&search, &memory), [0x15003]);
    }

    #[test]
    fn says_when_there_is_too_much() {
        let memory = Small::new();
        let search = Search::within(&memory, &AREAS, Kind::Whole(1), &Wanted::Any, 2 * PAGE);
        assert_eq!(
            (search.found().count, search.found().is_cut),
            (2 * PAGE, true)
        );
    }
}
