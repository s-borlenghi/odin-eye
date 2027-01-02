//! Searches the memory of the program in the debugger for values, and changes or holds them.

use std::collections::BTreeMap;
use std::sync::MutexGuard;

use odin_eye_debugger::State;
use odin_eye_debugger::search::{Found, Kind, Match, Wanted, decimal, whole};
use serde::{Deserialize, Serialize};

use crate::debug::{Debugging, Look, debugging, not_started};
use crate::session::Session;
use crate::values::number_text;

const SHOWN_MATCHES: usize = 200;
const LONGEST_TEXT: usize = 200;

/// What the user is looking for.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Text,
    /// With two bytes for each letter, as Windows writes most texts.
    Wide,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Question {
    Is,
    Any,
    Changed,
    Same,
    Grown,
    Shrunk,
}

/// What the page needs to remember about the last search.
#[derive(Default)]
pub struct Hunt {
    of: Option<(Sort, Kind)>,
    found: Found,
    held: BTreeMap<u64, (Sort, Kind)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    /// Nothing before the first search.
    sort: Option<Sort>,
    count: usize,
    /// There was too much memory for all of it.
    is_cut: bool,
    /// Only the first ones.
    rows: Vec<MatchView>,
    held: Vec<MatchView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchView {
    address: String,
    /// The name of the place, if it is in a file.
    name: Option<String>,
    /// The value at the last search, or the one that is held.
    old: String,
    /// Nothing if the memory is gone.
    now: Option<String>,
    is_held: bool,
    /// How many bytes of it can be watched.
    size: u8,
}

/// A new search, or one in what was found before.
pub fn search(
    session: &Session,
    sort: Sort,
    question: Question,
    value: &str,
    is_new: bool,
) -> Result<MemoryView, String> {
    let debugging = running(session)?;
    let mut hunt = hunt_of(debugging);
    if is_new {
        let (kind, wanted) = match (question, sort) {
            (Question::Is, _) => wanted(sort, value)?,
            (_, Sort::Text | Sort::Wide) => return Err(NO_TEXT.to_string()),
            _ => (kind_of(sort, 0), Wanted::Any),
        };
        hunt.found = debugging.debugger.search(kind, wanted);
        hunt.of = Some((sort, kind));
    } else {
        let (sort, old) = hunt.of.ok_or("Search for a value first.")?;
        let wanted = match question {
            Question::Is => {
                let (kind, wanted) = wanted(sort, value)?;
                if kind != old {
                    return Err("The text must be as long as the one before.".to_string());
                }
                wanted
            }
            Question::Any => Wanted::Any,
            Question::Changed => Wanted::Changed,
            Question::Same => Wanted::Same,
            Question::Grown => Wanted::Grown,
            Question::Shrunk => Wanted::Shrunk,
        };
        hunt.found = debugging.debugger.search_again(wanted);
    }
    drop(hunt);
    view(session)
}

/// What was found, with the values as they are now.
pub fn view(session: &Session) -> Result<MemoryView, String> {
    let debugging = running(session)?;
    let hunt = hunt_of(debugging);
    let now = debugging.debugger.look();
    let look = Look {
        session,
        debugging,
        now: &now,
    };
    let row = |sort: Sort, found: Match| MatchView {
        name: look
            .module_around(found.address)
            .map(|_| look.name(found.address)),
        address: number_text(found.address),
        old: text_of(sort, &found.old),
        now: (!found.new.is_empty()).then(|| text_of(sort, &found.new)),
        is_held: hunt.held.contains_key(&found.address),
        size: watched_size(sort, found.address),
    };
    let rows = hunt.of.map(|(sort, _)| {
        let found = debugging.debugger.matches(SHOWN_MATCHES).into_iter();
        found.map(|found| row(sort, found)).collect()
    });
    // The old value of a place that is held is the one that it should have.
    let wishes: BTreeMap<u64, &Vec<u8>> = now.held.iter().map(|(at, bytes)| (*at, bytes)).collect();
    let held = hunt.held.iter().map(|(&address, &(sort, kind))| {
        let new = debugging.debugger.read(address, kind.size());
        let new = if new.len() == kind.size() {
            new
        } else {
            Vec::new()
        };
        let old = wishes.get(&address).map_or(&new, |&wish| wish).clone();
        row(sort, Match { address, old, new })
    });
    Ok(MemoryView {
        sort: hunt.of.map(|(sort, _)| sort),
        count: hunt.found.count,
        is_cut: hunt.found.is_cut,
        rows: rows.unwrap_or_default(),
        held: held.collect(),
    })
}

/// Writes a new value. A place that is held keeps the new one from now on.
pub fn change(session: &Session, address: &str, value: &str) -> Result<MemoryView, String> {
    let debugging = running(session)?;
    let address = address_in(address)?;
    let hunt = hunt_of(debugging);
    let (sort, kind) = sort_at(&hunt, address)?;
    let bytes = bytes_for(sort, kind, value)?;
    if !debugging.debugger.write(address, &bytes) {
        return Err("This memory cannot be changed.".to_string());
    }
    if hunt.held.contains_key(&address) {
        debugging.debugger.hold(address, Some(bytes));
        debugging.debugger.settle();
    }
    drop(hunt);
    view(session)
}

/// Keeps a value as it is now, or lets it go.
pub fn hold(session: &Session, address: &str, is_held: bool) -> Result<MemoryView, String> {
    let debugging = running(session)?;
    let address = address_in(address)?;
    let mut hunt = hunt_of(debugging);
    if is_held {
        let of = sort_at(&hunt, address)?;
        let bytes = debugging.debugger.read(address, of.1.size());
        if bytes.len() != of.1.size() {
            return Err("This memory cannot be changed.".to_string());
        }
        debugging.debugger.hold(address, Some(bytes));
        debugging.debugger.settle();
        let held = debugging.debugger.look().held;
        if !held.iter().any(|&(place, _)| place == address) {
            return Err("No more values can be held.".to_string());
        }
        hunt.held.insert(address, of);
    } else {
        debugging.debugger.hold(address, None);
        hunt.held.remove(&address);
    }
    drop(hunt);
    view(session)
}

/// The value of a place as the user looked for it. Without a search, as a whole number.
pub fn text_at(debugging: &Debugging, address: u64, size: u8, value: u64) -> String {
    let hunt = hunt_of(debugging);
    let sort = match sort_at(&hunt, address) {
        Ok((Sort::F32, _)) if size == 4 => Sort::F32,
        Ok((Sort::F64, _)) if size == 8 => Sort::F64,
        _ => Sort::U64,
    };
    text_of(sort, &value.to_le_bytes()[..usize::from(size.min(8))])
}

/// Of a text only the first letter.
fn watched_size(sort: Sort, address: u64) -> u8 {
    match sort {
        Sort::U8 | Sort::Text => 1,
        Sort::Wide if address % 2 == 1 => 1,
        Sort::U16 | Sort::Wide => 2,
        Sort::U32 | Sort::F32 => 4,
        Sort::U64 | Sort::F64 => 8,
    }
}

const NO_TEXT: &str = "Write the text to search for.";

fn running(session: &Session) -> Result<&Debugging, String> {
    let debugging = debugging(session)?;
    match debugging.debugger.look().state {
        State::Ended { .. } | State::Left => Err(not_started()),
        _ => Ok(debugging),
    }
}

fn hunt_of(debugging: &Debugging) -> MutexGuard<'_, Hunt> {
    let hunt = debugging.hunt.lock();
    hunt.unwrap_or_else(|broken| broken.into_inner())
}

fn sort_at(hunt: &Hunt, address: u64) -> Result<(Sort, Kind), String> {
    let of = hunt.held.get(&address).copied().or(hunt.of);
    of.ok_or_else(|| "Search for a value first.".to_string())
}

fn address_in(text: &str) -> Result<u64, String> {
    let digits = text.strip_prefix("0x").unwrap_or(text);
    u64::from_str_radix(digits, 16).map_err(|_| "This memory cannot be changed.".to_string())
}

fn kind_of(sort: Sort, length: usize) -> Kind {
    match sort {
        Sort::U8 => Kind::Whole(1),
        Sort::U16 => Kind::Whole(2),
        Sort::U32 => Kind::Whole(4),
        Sort::U64 => Kind::Whole(8),
        Sort::F32 => Kind::Decimal(4),
        Sort::F64 => Kind::Decimal(8),
        Sort::Text | Sort::Wide => Kind::Bytes(length),
    }
}

fn wanted(sort: Sort, value: &str) -> Result<(Kind, Wanted), String> {
    if let Sort::F32 | Sort::F64 = sort {
        let (number, half) = decimal_in(value)?;
        let wanted = Wanted::Between(number - half, number + half);
        return Ok((kind_of(sort, 0), wanted));
    }
    let bytes = bytes_in(sort, value)?;
    if bytes.is_empty() {
        return Err(NO_TEXT.to_string());
    }
    Ok((kind_of(sort, bytes.len()), Wanted::Is(bytes)))
}

/// A new value for a place. A text may be shorter than the old one, and the rest becomes zero.
fn bytes_for(sort: Sort, kind: Kind, value: &str) -> Result<Vec<u8>, String> {
    let mut bytes = bytes_in(sort, value)?;
    if bytes.len() > kind.size() {
        return Err("The new text must not be longer than the old one.".to_string());
    }
    bytes.resize(kind.size(), 0);
    Ok(bytes)
}

fn bytes_in(sort: Sort, value: &str) -> Result<Vec<u8>, String> {
    let size = match sort {
        Sort::Text | Sort::Wide if value.len() > LONGEST_TEXT => {
            return Err("The text is too long.".to_string());
        }
        Sort::Text => return Ok(value.as_bytes().to_vec()),
        Sort::Wide => return Ok(value.encode_utf16().flat_map(u16::to_le_bytes).collect()),
        Sort::F32 => return Ok((decimal_in(value)?.0 as f32).to_le_bytes().to_vec()),
        Sort::F64 => return Ok(decimal_in(value)?.0.to_le_bytes().to_vec()),
        _ => kind_of(sort, 0).size(),
    };
    let value = value.trim().to_ascii_lowercase();
    let number = match value.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16).ok().map(i128::from),
        None => value.parse::<i128>().ok(),
    };
    let number = number.ok_or("This is no number, for example 5 or 0x1f.")?;
    // The same bytes can be a number below zero or a big one.
    let all = 1_i128 << (size * 8);
    if !(-all / 2..all).contains(&number) {
        return Err("This number is too big for the chosen size.".to_string());
    }
    Ok(number.to_le_bytes()[..size].to_vec())
}

/// A decimal number, and half of its last digit: programs show rounded numbers.
fn decimal_in(text: &str) -> Result<(f64, f64), String> {
    let text = text.trim().replace(',', ".");
    let is_plain = |letter: char| letter.is_ascii_digit() || "+-.".contains(letter);
    let number = text.parse::<f64>().ok();
    let number = number.filter(|_| text.chars().all(is_plain));
    let number = number.ok_or("This is no decimal number, for example 99.5.")?;
    let digits = text.split_once('.').map_or(0, |(_, digits)| digits.len());
    Ok((number, 0.5 / 10_f64.powi(digits.min(300) as i32)))
}

fn text_of(sort: Sort, bytes: &[u8]) -> String {
    let text = match sort {
        Sort::F32 => return (decimal(bytes) as f32).to_string(),
        Sort::F64 => return decimal(bytes).to_string(),
        Sort::Text => String::from_utf8_lossy(bytes).into_owned(),
        Sort::Wide => {
            let pairs = bytes.as_chunks().0.iter();
            let letters: Vec<u16> = pairs.map(|&pair| u16::from_le_bytes(pair)).collect();
            String::from_utf16_lossy(&letters)
        }
        _ => return whole(bytes).to_string(),
    };
    let shown = text.trim_end_matches('\0').chars();
    shown
        .map(|letter| if letter.is_control() { '.' } else { letter })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_numbers_as_people_write_them() {
        let bytes = |sort, text| bytes_in(sort, text).ok();
        assert_eq!(bytes(Sort::U16, " -1 "), Some(vec![0xFF, 0xFF]));
        assert_eq!(bytes(Sort::U16, "65535"), Some(vec![0xFF, 0xFF]));
        assert_eq!(bytes(Sort::U32, "0x1F"), Some(vec![0x1F, 0, 0, 0]));
        assert_eq!(
            bytes(Sort::U64, "18446744073709551615"),
            Some(vec![0xFF; 8])
        );
        for (sort, text) in [(Sort::U8, "256"), (Sort::U8, "-129"), (Sort::U32, "5.5")] {
            assert_eq!(bytes(sort, text), None, "{text}");
        }
        assert_eq!(
            bytes(Sort::F32, "99,5"),
            Some(99.5_f32.to_le_bytes().to_vec())
        );
        for text in ["", "inf", "nan", "1e5", "."] {
            assert_eq!(bytes(Sort::F64, text), None, "{text}");
        }
        assert_eq!(decimal_in("12.3"), Ok((12.3, 0.05)));
        assert_eq!(bytes(Sort::Wide, "Od"), Some(b"O\0d\0".to_vec()));
    }

    #[test]
    fn a_new_text_only_fills_the_place_of_the_old_one() {
        let new = |text| bytes_for(Sort::Text, Kind::Bytes(4), text).ok();
        assert_eq!(new("ab"), Some(b"ab\0\0".to_vec()));
        assert_eq!(new("abcde"), None);
        assert_eq!(text_of(Sort::Text, b"a\x1bb\0"), "a.b");
        assert_eq!(text_of(Sort::U8, &[200]), "200");
        assert_eq!(text_of(Sort::U32, &[0xFF; 4]), "-1");
    }
}
