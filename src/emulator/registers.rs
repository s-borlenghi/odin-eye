//! What the invented processor remembers.

use iced_x86::Register;

pub const CARRY: u64 = 1;
pub const PARITY: u64 = 1 << 2;
pub const HALF: u64 = 1 << 4;
pub const ZERO: u64 = 1 << 6;
pub const SIGN: u64 = 1 << 7;
pub const BACKWARDS: u64 = 1 << 10;
pub const OVERFLOW: u64 = 1 << 11;
/// Everything that a calculation says about its result.
pub const RESULT: u64 = CARRY | PARITY | HALF | ZERO | SIGN | OVERFLOW;

const STACK: usize = 4;
/// Where the first arguments are in 64-bit programs for Windows: `rcx`, `rdx`, `r8` and `r9`.
pub const ON_WINDOWS: &[usize] = &[1, 2, 8, 9];
/// The same for Linux: `rdi`, `rsi`, `rdx`, `rcx`, `r8` and `r9`.
pub const ON_LINUX: &[usize] = &[7, 6, 2, 1, 8, 9];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Registers {
    /// In the order of the processor: `rax`, `rcx`, `rdx`, `rbx`, `rsp`, `rbp`, `rsi`, `rdi`, `r8`…
    pub general: [u64; 16],
    /// `xmm0` to `xmm15`.
    pub decimals: [u128; 16],
    pub flags: u64,
    /// The address of the next instruction.
    pub next: u64,
    /// Where the thread's own data is: the start of `gs` (64-bit) or `fs` (32-bit)
    /// on Windows, and the other way round on Linux.
    pub thread: u64,
}

impl Registers {
    pub fn stack(&self) -> u64 {
        self.general[STACK]
    }

    pub fn set_stack(&mut self, address: u64, size: usize) {
        self.general[STACK] = address & mask(size);
    }

    pub fn has(&self, flag: u64) -> bool {
        self.flags & flag != 0
    }

    pub fn set(&mut self, flag: u64, is_on: bool) {
        match is_on {
            true => self.flags |= flag,
            false => self.flags &= !flag,
        }
    }

    /// The value of a register for whole numbers, or 0 for others.
    pub fn read(&self, register: Register) -> u64 {
        let (place, distance) = place_of(register);
        match self.general.get(place) {
            Some(value) if register.is_gpr() => value >> distance & mask(register.size()),
            _ => 0,
        }
    }

    /// Writing 4 bytes clears the upper half. Writing fewer keeps the rest.
    pub fn write(&mut self, register: Register, value: u64) {
        let (place, distance) = place_of(register);
        let size = register.size();
        if let Some(old) = self.general.get_mut(place) {
            let value = value & mask(size);
            *old = match size {
                4 | 8 => value,
                _ => *old & !(mask(size) << distance) | value << distance,
            };
        }
    }
}

/// The number of the whole register, and where this part starts in it.
fn place_of(register: Register) -> (usize, u32) {
    match register {
        Register::AH => (0, 8),
        Register::CH => (1, 8),
        Register::DH => (2, 8),
        Register::BH => (3, 8),
        _ => (register.full_register().number(), 0),
    }
}

/// All bits of a number with so many bytes.
pub fn mask(size: usize) -> u64 {
    match size {
        8.. => u64::MAX,
        size => (1 << (size * 8)) - 1,
    }
}
