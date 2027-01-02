//! Finds out what is in a program: functions, texts, who uses what, and warning signs.
//!
//! Everything is prepared once, in O(n) steps for a file of n bytes, plus sorting. After that each
//! question is a binary search. All addresses are counted from the image base.

mod code;
mod program;
mod pseudocode;
mod recognise;
mod search;
mod texts;
mod versions;

pub use code::listing::{Block, Line, Listing, Part, PartKind, Way, WayKind, list_function};
#[cfg(test)]
pub(crate) use code::testing;
pub use code::{Code, Function, Reference, ReferenceKind};
pub use program::Program;
pub use pseudocode::known::{Known, KnownField, KnownStructure};
pub use pseudocode::{
    Names, Rust, RustLine, RustMark, RustVariable, count_arguments, names_of, write_named_rust,
    write_rust,
};
pub use recognise::known::{Print, prints, recognise};
pub use recognise::signs::{Level, Sign, find_signs, randomness};
pub use search::{Pattern, PatternError};
pub use texts::{Text, find_texts, text_at};
pub use versions::compare::{Comparison, Only, Pair, compare};
pub use versions::difference::{Change, ChangedLine, show_difference};
