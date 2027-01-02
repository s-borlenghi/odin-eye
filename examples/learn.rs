//! Makes `src/analysis/recognise/known.txt` from libraries of a compiler (`.lib` files). Only for people who
//! work on the project:
//!
//! `cargo run --release --example learn -- <64|32> <library>... <64|32> <library>... > known.txt`
//!
//! The list gets a number and a name for each function, and no code.

use std::collections::{BTreeMap, BTreeSet};

use odin_eye::analysis::prints;
use odin_eye::pe::Kind;

const CODE: u32 = 0x20;
const FUNCTION: u16 = 0x20;
const SYMBOL_SIZE: usize = 18;
/// For functions whose name is left out. Their fingerprint may not stand for another name.
const UNREADABLE: &str = "?";

fn main() {
    let mut kind = Kind::Bits64;
    let mut lists: BTreeMap<&str, List> = BTreeMap::new();
    for word in std::env::args().skip(1) {
        match word.as_str() {
            "64" => kind = Kind::Bits64,
            "32" => kind = Kind::Bits32,
            path => {
                let bytes = std::fs::read(path).expect("the library cannot be read");
                let list = lists
                    .entry(if kind == Kind::Bits64 { "64" } else { "32" })
                    .or_default();
                let count = objects(&bytes)
                    .filter_map(|object| learn(object, kind, list))
                    .count();
                eprintln!("{path}: {count} parts");
            }
        }
    }
    for (kind, list) in lists.iter().rev() {
        println!("{kind}");
        let known = list
            .names
            .iter()
            .filter(|(_, names)| names.len() == 1 && !names.contains(UNREADABLE));
        let mut first = BTreeSet::new();
        for (hash, names) in known {
            first.insert(list.first[hash]);
            println!("{hash:x} {}", names.iter().next().expect("there is one"));
        }
        for hash in first {
            println!("{hash:x}");
        }
    }
}

#[derive(Default)]
struct List {
    /// All names of functions with the same fingerprint. Only those with one name are useful.
    names: BTreeMap<u64, BTreeSet<String>>,
    /// How the function with this fingerprint begins.
    first: BTreeMap<u64, u64>,
}

/// The parts of a library: an archive of object files.
fn objects(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut place = 8;
    std::iter::from_fn(move || {
        let head = bytes.get(place..place + 60)?;
        let size: usize = std::str::from_utf8(&head[48..58])
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let object = bytes.get(place + 60..place + 60 + size)?;
        place += 60 + size.next_multiple_of(2);
        Some(object)
    })
}

/// Writes down all functions of an object file. Nothing if it is another kind of file.
fn learn(object: &[u8], kind: Kind, list: &mut List) -> Option<()> {
    let machine = if kind == Kind::Bits64 { 0x8664 } else { 0x14C };
    if read_u16(object, 0)? != machine {
        return None;
    }
    let section_count = read_u16(object, 2)? as usize;
    let symbols = read_u32(object, 8)? as usize;
    let symbol_count = read_u32(object, 12)? as usize;
    let texts = symbols + symbol_count * SYMBOL_SIZE;

    let mut functions: BTreeMap<usize, BTreeMap<usize, BTreeSet<String>>> = BTreeMap::new();
    let mut number = 0;
    while number < symbol_count {
        let symbol = object
            .get(symbols + number * SYMBOL_SIZE..)?
            .get(..SYMBOL_SIZE)?;
        number += 1 + symbol[17] as usize;
        let section = read_u16(symbol, 12)? as usize;
        if read_u16(symbol, 14)? != FUNCTION || section == 0 || section > section_count {
            continue;
        }
        let name = match read_u32(symbol, 0)? {
            0 => {
                let rest = object.get(texts + read_u32(symbol, 4)? as usize..)?;
                rest.split(|&byte| byte == 0).next()?
            }
            _ => symbol[..8].split(|&byte| byte == 0).next()?,
        };
        let names = functions
            .entry(section)
            .or_default()
            .entry(read_u32(symbol, 8)? as usize)
            .or_default();
        names.extend(readable(std::str::from_utf8(name).ok()?, kind));
    }

    for (section, starts) in functions {
        let head = object.get(20 + (section - 1) * 40..)?.get(..40)?;
        if read_u32(head, 36)? & CODE == 0 {
            continue;
        }
        let code = object
            .get(read_u32(head, 20)? as usize..)?
            .get(..read_u32(head, 16)? as usize)?;
        let relocations = object.get(read_u32(head, 24)? as usize..)?;
        let count = read_u16(head, 32)? as usize;
        let addresses: BTreeSet<usize> = (0..count)
            .filter_map(|place| Some(read_u32(relocations, place * 10)? as usize))
            .collect();
        let ends: Vec<usize> = starts.keys().skip(1).copied().chain([code.len()]).collect();
        for ((start, names), end) in starts.into_iter().zip(ends) {
            let mut code = code.get(start..end)?;
            // What fills the place up to the next function.
            while let [rest @ .., 0xCC | 0x90] = code {
                code = rest;
            }
            let prints: Vec<_> =
                prints(code, kind, |place, _| addresses.contains(&(start + place))).collect();
            let (Some(last), Some(first)) =
                (prints.last(), prints.iter().find(|print| print.is_first()))
            else {
                continue;
            };
            // Something that is no code stands in between, for example a table.
            if last.size != code.len() || !last.is_enough() {
                continue;
            }
            list.first.insert(last.hash, first.hash);
            // A function without a readable name still takes its fingerprint from the others.
            let names = if names.is_empty() {
                BTreeSet::from([UNREADABLE.to_string()])
            } else {
                names
            };
            list.names
                .entry(last.hash)
                .or_default()
                .extend(names.into_iter().take(1));
        }
    }
    Some(())
}

/// `std::vector::push_back` for a function of a template, or `std::swap` for one that is a
/// template itself. Only for the standard library: the rest of such a name is hard to read.
fn of_template(name: &str) -> Option<String> {
    if !name.contains("@std@@") {
        return None;
    }
    if let Some(rest) = name.strip_prefix("?$") {
        return Some(format!("std::{}", rest.split_once('@')?.0));
    }
    for (start, sign) in [("?0?$", ""), ("?1?$", "~")] {
        if let Some(rest) = name.strip_prefix(start) {
            let class = rest.split_once('@')?.0;
            return Some(format!("std::{class}::{sign}{class}"));
        }
    }
    let (function, rest) = name.split_once("@?$")?;
    Some(format!("std::{}::{function}", rest.split_once('@')?.0))
}

fn read_u16(bytes: &[u8], place: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(place..)?.first_chunk()?))
}

fn read_u32(bytes: &[u8], place: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(place..)?.first_chunk()?))
}

/// A name as people write it. Of templates, only the name is left. Nothing for unusual ones.
fn readable(name: &str, kind: Kind) -> Option<String> {
    let is_simple = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    if let Some(name) = name.strip_prefix('?') {
        if let Some(name) = of_template(name) {
            return is_simple(
                name.trim_start_matches('~')
                    .replace([':', '~'], "")
                    .as_str(),
            )
            .then_some(name);
        }
        let (names, _) = name.split_once("@@")?;
        let special = names.strip_prefix("?0").map(|rest| ("", rest));
        let special = special.or_else(|| names.strip_prefix("?1").map(|rest| ("~", rest)));
        let mut parts: Vec<String> = special
            .map_or(names, |(_, rest)| rest)
            .split('@')
            .map(str::to_string)
            .collect();
        if !parts.iter().all(|part| is_simple(part)) {
            return None;
        }
        if let Some((sign, _)) = special {
            parts.insert(0, format!("{sign}{}", parts[0]));
        }
        parts.reverse();
        return Some(parts.join("::"));
    }
    // 32-bit programs add a sign at the start, and sometimes the size of the arguments.
    let name = match kind {
        Kind::Bits32 => {
            let name = name.strip_prefix(['_', '@']).unwrap_or(name);
            name.split_once('@').map_or(name, |(name, _)| name)
        }
        Kind::Bits64 => name,
    };
    is_simple(name).then(|| name.to_string())
}
