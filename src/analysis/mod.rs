//! Finds out what is in a program: functions, texts, who uses what, and warning signs.
//!
//! Everything is prepared once, in O(n) steps for a file of n bytes, plus sorting. After that each
//! question is a binary search. All addresses are counted from the image base.

mod arm;
mod code;
mod compare;
mod difference;
mod known;
mod listing;
mod packed;
mod program;
mod pseudocode;
mod search;
mod signs;
mod start;
mod texts;

#[cfg(test)]
pub(crate) use code::testing;
pub use code::{Code, Function, Reference, ReferenceKind};
pub use compare::{Comparison, Only, Pair, compare};
pub use difference::{Change, ChangedLine, show_difference};
pub use known::{Print, prints, recognise};
pub use listing::{Block, Line, Listing, Part, PartKind, Way, WayKind, list_function};
pub use program::Program;
pub use pseudocode::{
    Names, Rust, RustLine, RustVariable, count_arguments, names_of, write_named_rust, write_rust,
};
pub use search::{Pattern, PatternError};
pub use signs::{Level, Sign, find_signs, randomness};
pub use texts::{Text, find_texts, text_at};
