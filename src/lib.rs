//! Looks inside program files. It only reads them: nothing in a file is ever run.
//!
//! - [`pe`] reads the files of Windows, and [`elf`] those of Linux.
//! - [`analysis`] finds functions, texts and references in it.
//! - [`emulator`] calculates its code step by step, on an invented processor.

pub mod analysis;
pub mod elf;
pub mod emulator;
pub mod pe;

/// Reads the lists of a file, for the system that it is made for. Code and texts are not looked
/// at, so this is quick.
pub fn read_contents(bytes: &[u8]) -> Result<pe::Contents, pe::Error> {
    match elf::is_elf(bytes) {
        true => elf::read(bytes),
        false => pe::Contents::read(bytes),
    }
}
