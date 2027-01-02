//! How the names of structures stand in the file with the notes.

use std::collections::BTreeMap;

use odin_eye::analysis::{Known, KnownField, KnownStructure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::notes::{LONGEST_VARIABLE, cleaned};

/// The longest value that an instruction reads at once.
const LONGEST_FIELD: u8 = 64;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    all: BTreeMap<u32, Structure>,
    places: BTreeMap<u32, BTreeMap<String, u32>>,
    globals: BTreeMap<u32, u32>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Structure {
    name: String,
    fields: BTreeMap<u32, Field>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Field {
    #[serde(skip_serializing_if = "String::is_empty")]
    name: String,
    size: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    is_decimal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    leads: Option<u32>,
}

pub fn serialize<S: Serializer>(known: &Known, serializer: S) -> Result<S::Ok, S::Error> {
    let field = |field: &KnownField| Field {
        name: field.name.clone(),
        size: field.size,
        is_decimal: field.is_decimal,
        leads: field.leads,
    };
    let all = known.structures.iter().map(|(&number, known)| {
        let fields = known.fields.iter();
        let structure = Structure {
            name: known.name.clone(),
            fields: fields.map(|(&at, known)| (at, field(known))).collect(),
        };
        (number, structure)
    });
    let stored = Stored {
        all: all.collect(),
        places: known.places.clone(),
        globals: known.globals.clone(),
    };
    stored.serialize(serializer)
}

/// The file can come from others, so the names are cleaned.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Known, D::Error> {
    let stored = Stored::deserialize(deserializer)?;
    let field = |field: Field| KnownField {
        name: cleaned(&field.name, LONGEST_VARIABLE),
        size: field.size.min(LONGEST_FIELD),
        is_decimal: field.is_decimal && matches!(field.size, 4 | 8),
        leads: field.leads,
    };
    let all = stored.all.into_iter().filter(|(number, _)| *number > 0);
    let all = all.map(|(number, structure)| {
        let fields = structure.fields.into_iter();
        let known = KnownStructure {
            name: cleaned(&structure.name, LONGEST_VARIABLE),
            fields: fields.map(|(at, stored)| (at, field(stored))).collect(),
        };
        (number, known)
    });
    Ok(Known {
        structures: all.collect(),
        places: stored.places,
        globals: stored.globals,
    })
}
