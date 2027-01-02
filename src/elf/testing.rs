//! A tiny invented program for Linux, so that the tests need no real files.

use crate::pe::Kind;
use crate::pe::bytes::testing::put;

/// Where the file is in memory.
pub const BASE: u64 = 0x40_0000;
pub const CODE: u32 = 0x1000;
pub const STUBS: u32 = 0x1400;
pub const SLOTS: u32 = 0x1800;
pub const ARRAY: u32 = 0x1900;
/// The fields of the header that the tests change.
pub const TABLE_START: usize = 40;

struct Builder {
    bytes: Vec<u8>,
    kind: Kind,
}

impl Builder {
    fn words(&mut self, position: usize, words: &[u64]) {
        let size = self.kind.address_size();
        for (place, word) in words.iter().enumerate() {
            put(
                &mut self.bytes,
                position + place * size,
                &word.to_le_bytes()[..size],
            );
        }
    }

    fn halves(&mut self, position: usize, halves: &[u32]) {
        for (place, half) in halves.iter().enumerate() {
            put(&mut self.bytes, position + place * 4, &half.to_le_bytes());
        }
    }

    fn shorts(&mut self, position: usize, shorts: &[u16]) {
        for (place, short) in shorts.iter().enumerate() {
            put(&mut self.bytes, position + place * 2, &short.to_le_bytes());
        }
    }

    fn symbol(
        &mut self,
        position: usize,
        name: u32,
        info: u8,
        section: u16,
        value: u64,
        size: u64,
    ) {
        match self.kind {
            Kind::Bits32 => {
                self.halves(position, &[name, value as u32, size as u32]);
                self.bytes[position + 12] = info;
                self.shorts(position + 14, &[section]);
            }
            Kind::Bits64 => {
                self.halves(position, &[name]);
                self.bytes[position + 4] = info;
                self.shorts(position + 6, &[section]);
                self.words(position + 8, &[value, size]);
            }
        }
    }

    fn segment(&mut self, number: usize, kind: u32, flags: u32, address: u64, size: u64) {
        let place = address - BASE;
        match self.kind {
            Kind::Bits32 => {
                let at = 0x40 + number * 32;
                self.halves(at, &[kind]);
                self.words(at + 4, &[place, address, address, size, size]);
                self.halves(at + 24, &[flags, 0x1000]);
            }
            Kind::Bits64 => {
                let at = 0x40 + number * 56;
                self.halves(at, &[kind, flags]);
                self.words(at + 8, &[place, address, address, size, size, 0x1000]);
            }
        }
    }
}

/// The code stands at 0x1000 in the file and in memory, where the program also starts. It can call
/// `Open` from `libtest.so.1` through the small function at 0x1400, whose address is at 0x1800. At
/// 0x1808 (0x1804 in 32-bit programs) is the address of the function `inner`, which is at 0x1010.
/// The file offers `inner` to others. The list of names also has `main` at 0x1020, 16 bytes long,
/// and the clean-up data says that functions start at 0x1000 and 0x1010.
pub fn small_elf(kind: Kind, code: &[u8]) -> Vec<u8> {
    let mut file = Builder {
        bytes: vec![0; 0x2000],
        kind,
    };
    let (class, machine, head, segment, section, symbol) = match kind {
        Kind::Bits32 => (1, 3, 52, 32, 40, 16),
        Kind::Bits64 => (2, 62, 64, 56, 64, 24),
    };
    put(&mut file.bytes, 0, b"\x7FELF");
    put(&mut file.bytes, 4, &[class, 1, 1]);
    file.shorts(16, &[2, machine]);
    file.halves(20, &[1]);
    file.words(24, &[BASE + u64::from(CODE), 0x40, 0x1B00]);
    let sizes = if kind == Kind::Bits64 { 52 } else { 40 };
    file.shorts(sizes, &[head, segment, 3, section, 12, 11]);

    file.segment(0, 1, 5, BASE, 0x1800);
    file.segment(1, 1, 6, BASE + 0x1800, 0x300);
    file.segment(2, 2, 6, BASE + 0x1A00, 0x100);

    put(&mut file.bytes, CODE as usize, code);
    // jmp [0x401800]; in 64-bit programs counted from the next instruction.
    put(&mut file.bytes, STUBS as usize, &[0xFF, 0x25]);
    let slot = match kind {
        Kind::Bits32 => BASE as u32 + SLOTS,
        Kind::Bits64 => SLOTS - STUBS - 6,
    };
    file.halves(STUBS as usize + 2, &[slot]);
    put(&mut file.bytes, STUBS as usize + 6, &[0xCC; 10]);

    // The names, and the symbols that are shared.
    put(
        &mut file.bytes,
        0x400,
        b"\0Open\0inner\0libtest.so.1\0TEST_1\0main\0inner.cold\0",
    );
    let inner = BASE + 0x1010;
    file.symbol(0x500 + symbol, 1, 0x12, 0, 0, 0);
    file.symbol(0x500 + 2 * symbol, 6, 0x12, 1, inner, 16);
    // The first one has version 2, and that belongs to the library.
    file.shorts(0x600, &[0, 2, 1]);
    file.shorts(0x620, &[1, 1]);
    file.halves(0x624, &[12, 16, 0]);
    file.halves(0x630, &[0]);
    file.shorts(0x634, &[0, 2]);
    file.halves(0x638, &[25, 0]);

    // What the loader writes: two addresses of functions, and one of the file itself.
    let second = u64::from(SLOTS) + kind.address_size() as u64;
    let array = BASE + u64::from(ARRAY);
    match kind {
        Kind::Bits32 => {
            file.halves(0x700, &[BASE as u32 + SLOTS, 1 << 8 | 7]);
            file.halves(0x708, &[(BASE + second) as u32, 2 << 8 | 6]);
            file.halves(0x710, &[array as u32, 8]);
            file.halves(ARRAY as usize, &[inner as u32]);
        }
        Kind::Bits64 => {
            file.words(0x700, &[BASE + u64::from(SLOTS), 1 << 32 | 7, 0]);
            file.words(0x718, &[BASE + second, 2 << 32 | 6, 0]);
            file.words(0x730, &[array, 8, inner]);
        }
    }

    // All names, also for the author.
    file.symbol(0x800 + symbol, 32, 0x12, 1, BASE + 0x1020, 16);
    file.symbol(0x800 + 2 * symbol, 37, 0x02, 1, BASE + 0x1030, 16);

    // The clean-up data: how addresses are written, two functions, and the end.
    let frames = 0x900;
    file.halves(frames, &[16, 0]);
    put(&mut file.bytes, frames + 8, b"\x01zR\0\x01\x78\x10\x01\x1B");
    for (number, start) in [CODE, CODE + 0x10].into_iter().enumerate() {
        let at = frames + 20 + number * 20;
        let here = at as u32 + 8;
        file.halves(at, &[16, at as u32 + 4 - frames as u32, start - here, 16]);
    }

    let (long, size) = match kind {
        Kind::Bits32 => (17, 24),
        Kind::Bits64 => (7, 72),
    };
    let list = [
        (1, 12),
        (5, BASE + 0x400),
        (6, BASE + 0x500),
        (long, BASE + 0x700),
        (long + 1, size),
        (25, array),
        (27, kind.address_size() as u64),
        (0x6FFF_FFF0, BASE + 0x600),
        (0x6FFF_FFFE, BASE + 0x620),
        (0x6FFF_FFFF, 1),
    ];
    for (number, (what, value)) in list.into_iter().enumerate() {
        let size = kind.address_size();
        file.words(0x1A00 + number * 2 * size, &[what, value]);
    }

    put(
        &mut file.bytes,
        0xA00,
        b"\0.text\0.plt\0.got\0.dynsym\0.dynstr\0.symtab\0.eh_frame\0.dynamic\0.init_array\0.bss\0.names\0",
    );
    let symbols = symbol as u64;
    // Name, kind, flags, address, size, and the section that belongs to it.
    let tables: [(u32, u32, u64, u64, u64, u32); 11] = [
        (1, 1, 6, 0x1000, 0x400, 0),
        (7, 1, 6, 0x1400, 16, 0),
        (12, 1, 3, 0x1800, 16, 0),
        (17, 11, 2, 0x500, 3 * symbols, 5),
        (25, 3, 2, 0x400, 48, 0),
        (33, 2, 0, 0x800, 3 * symbols, 5),
        (41, 1, 2, 0x900, 64, 0),
        (51, 6, 3, 0x1A00, 0x100, 5),
        (60, 14, 3, 0x1900, 8, 0),
        (72, 8, 3, 0x1B00, 0x80, 0),
        (77, 3, 0, 0xA00, 84, 0),
    ];
    for (number, (name, what, flags, place, size, link)) in tables.into_iter().enumerate() {
        let at = 0x1B00 + (number + 1) * section as usize;
        let address = if flags == 0 { 0 } else { BASE + place };
        file.halves(at, &[name, what]);
        let size_of_word = kind.address_size();
        file.words(at + 8, &[flags, address, place, size]);
        file.halves(at + 8 + 4 * size_of_word, &[link]);
    }
    let end = 0x1B00 + 12 * section as usize;
    file.bytes.truncate(end);
    file.bytes
}

/// The same for ARM, where the kinds of the loader have other numbers.
pub fn small_arm_elf(words: &[u32]) -> Vec<u8> {
    let bytes = |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|w| w.to_le_bytes()).collect() };
    let mut file = small_elf(Kind::Bits64, &bytes(words));
    put(&mut file, 18, &[183, 0]);
    let stub = [
        0x9000_0010, // adrp x16, slot
        0xF944_0211, // ldr x17, [x16, :lo12:slot]
        0x9120_0210, // add x16, x16, :lo12:slot
        0xD61F_0220, // br x17
    ];
    put(&mut file, STUBS as usize, &bytes(&stub));
    for (place, kind) in [(0x708, 1026_u32), (0x720, 1025), (0x738, 1027)] {
        put(&mut file, place, &kind.to_le_bytes());
    }
    file
}
