//! Reads the PE format: Windows programs (`.exe`), libraries (`.dll`) and drivers (`.sys`).
//!
//! The map of the format: <https://learn.microsoft.com/windows/win32/debug/pe-format>

pub(crate) mod bytes;
mod contents;
mod debug;
mod error;
mod exports;
mod function_table;
mod headers;
mod imports;
mod layout;
mod load_config;
mod names;
mod other;
mod relocations;
mod sections;
mod signature;
#[cfg(test)]
pub(crate) mod testing;

pub use contents::{Contents, Extra, ThreadData};
pub use debug::has_real_time;
pub use error::Error;
pub use exports::{Export, read_exports};
pub use function_table::{TableEntry, read_function_table, sort_entries};
pub use headers::{Directory, Format, Header, Kind, Machine};
pub use imports::{Function, Library, read_delayed_imports, read_imports};
pub use layout::Layout;
pub use load_config::{LoadConfig, read_load_config};
pub use relocations::read_relocations;
pub use sections::{Section, flags_for, read_sections};
pub use signature::{Signature, belongs_to_file, read_signature};
