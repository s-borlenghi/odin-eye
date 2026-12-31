//! Reads the PE format: Windows programs (`.exe`), libraries (`.dll`) and drivers (`.sys`).
//!
//! The map of the format: <https://learn.microsoft.com/windows/win32/debug/pe-format>

mod bytes;
mod error;
mod headers;
mod imports;
mod sections;

pub use error::Error;
pub use headers::{Header, Kind, Machine};
pub use imports::{Function, Library, read_imports};
pub use sections::{Section, file_position_of, read_sections};
