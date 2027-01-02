//! The long lists: functions, texts, imports and exports.
//!
//! A list can have a million rows, so the page gets it in two steps. First only the numbers of the
//! rows that fit, in order: O(n), or O(n log n) if they are sorted. Then, while the user scrolls,
//! the contents of the few rows that can be seen.

use odin_eye::elf::readable;
use odin_eye::pe::Function;
use serde::{Deserialize, Serialize};

use crate::session::Session;

const LONGEST_TEXT: usize = 400;
const MOST_ROWS_AT_ONCE: usize = 1000;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum List {
    Functions,
    Texts,
    Imports,
    Exports,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    /// As in the file, by address.
    Place,
    Name,
    Size,
    Uses,
}

#[derive(Serialize)]
pub struct Row {
    /// Missing if it is not in memory while the program runs.
    address: Option<u32>,
    name: String,
    detail: String,
    size: u32,
    /// How many places refer to it.
    uses: usize,
}

/// The numbers of all rows whose name contains `query`, in upper or lower case.
/// With `is_short`, functions of well-known libraries and texts that no code uses are left out.
pub fn find(
    session: &Session,
    list: List,
    query: &str,
    order: Order,
    backwards: bool,
    is_short: bool,
) -> Vec<u32> {
    let program = &session.program;
    let count = match list {
        List::Functions => program.code.functions.len(),
        List::Texts => program.texts.len(),
        List::Imports => session.imports.len(),
        List::Exports => program.exports.len(),
    };
    let query = query.trim().to_lowercase();
    let mut rows: Vec<u32> = (0..count as u32).collect();
    if is_short {
        rows.retain(|&number| match list {
            List::Functions => {
                let function = program.code.functions.get(number as usize);
                function.is_some_and(|function| !program.is_library_function(function.start))
            }
            // Each question takes O(log n).
            List::Texts => {
                let text = program.texts.get(number as usize);
                let address = text.and_then(|text| program.layout.address_of(text.position));
                address.is_some_and(|address| program.uses_of(address).next().is_some())
            }
            List::Imports | List::Exports => true,
        });
    }
    if !query.is_empty() {
        rows.retain(|&number| {
            row(session, list, number).is_some_and(|row| {
                row.name.to_lowercase().contains(&query)
                    || row.detail.to_lowercase().contains(&query)
            })
        });
    }

    // Each key is made once for each row, not for each comparison.
    match order {
        Order::Place => {}
        Order::Name => rows.sort_by_cached_key(|&number| {
            row(session, list, number).map(|row| row.name.to_lowercase())
        }),
        Order::Size => {
            rows.sort_by_cached_key(|&number| row(session, list, number).map(|row| row.size));
        }
        Order::Uses => {
            rows.sort_by_cached_key(|&number| row(session, list, number).map(|row| row.uses));
        }
    }
    if backwards {
        rows.reverse();
    }
    rows
}

pub fn read(session: &Session, list: List, numbers: &[u32]) -> Vec<Row> {
    let numbers = numbers.iter().take(MOST_ROWS_AT_ONCE);
    numbers
        .filter_map(|&number| row(session, list, number))
        .collect()
}

fn row(session: &Session, list: List, number: u32) -> Option<Row> {
    let program = &session.program;
    let place = number as usize;
    let uses = |address| program.uses_of(address).count();
    Some(match list {
        List::Functions => {
            let function = program.code.functions.get(place)?;
            Row {
                address: Some(function.start),
                name: program.name_of(function.start)?,
                detail: match program.is_library_function(function.start) {
                    true => "library".to_string(),
                    false => String::new(),
                },
                size: function.end - function.start,
                uses: uses(function.start),
            }
        }
        List::Texts => {
            let text = program.texts.get(place)?;
            let address = program.layout.address_of(text.position);
            Row {
                address,
                name: text.read(&program.bytes, LONGEST_TEXT),
                detail: if text.wide { "wide" } else { "" }.to_string(),
                size: text.length,
                uses: address.map_or(0, uses),
            }
        }
        List::Imports => {
            let &(library, place) = session.imports.get(place)?;
            let library = program.imports.get(library as usize)?;
            let address = *library.slots.get(place as usize)?;
            Row {
                address: Some(address),
                name: match library.functions.get(place as usize)? {
                    Function::Name(name) => name.clone(),
                    Function::Number(number) => format!("#{number}"),
                },
                detail: library.name.clone(),
                size: 0,
                uses: uses(address),
            }
        }
        List::Exports => {
            let export = program.exports.get(place)?;
            Row {
                address: export.forward.is_none().then_some(export.address),
                name: match &export.name {
                    Some(name) => readable(name),
                    None => format!("#{}", export.number),
                },
                detail: match &export.forward {
                    Some(other) => format!("→ {other}"),
                    None => format!("#{}", export.number),
                },
                size: 0,
                uses: uses(export.address),
            }
        }
    })
}
