//! Looks inside program files. It only reads them: nothing in a file is ever run.
//!
//! - [`pe`] reads the file format.
//! - [`analysis`] finds functions, texts and references in it.
//! - [`emulator`] calculates its code step by step, on an invented processor.

pub mod analysis;
pub mod emulator;
pub mod pe;
