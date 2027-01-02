//! Turns what was found in a file into JSON, for other programs.
//!
//! Names stay as the library gives them: unusual bytes are written as `\x1b`. Only ASCII leaves
//! this module, so the result is also safe to print.

use std::fmt::Write;

use odin_eye::analysis::{Comparison, Only, Program, Sign, find_signs};
use odin_eye::pe::{Error, Export, Function, Library, Section, Signature};

use crate::options::Options;
use crate::report::{machine_name, rights, system_name};

/// One object. Parts that were not asked for are missing. Damaged lists are empty, and `problems`
/// says why.
pub fn write(bytes: Vec<u8>, options: &Options) -> Result<String, Error> {
    let program = Program::read(bytes)?;
    let mut parts = Vec::new();
    if options.header {
        parts.push(("header", header(&program)));
        let signature = program.signature.as_ref();
        parts.push(("signature", signature.map_or("null".to_string(), signer)));
    }
    if options.sections {
        parts.push(("sections", list(program.sections.iter().map(section))));
    }
    if options.imports {
        parts.push(("imports", list(program.imports.iter().map(library))));
    }
    if options.exports {
        parts.push(("exports", list(program.exports.iter().map(export))));
    }
    if options.signs {
        parts.push(("signs", list(find_signs(&program).iter().map(sign))));
    }
    parts.push(("problems", list(program.problems.iter().map(|p| text(p)))));
    Ok(object(&parts) + "\n")
}

/// What is different in two versions of a program. Functions that are the same are only counted.
pub fn write_comparison(comparison: &Comparison, old: &Program, new: &Program) -> String {
    let changed: Vec<_> = comparison
        .pairs
        .iter()
        .filter(|p| p.likeness < 100)
        .collect();
    let name = |program: &Program, start| text(&program.name_of(start).unwrap_or_default());
    let alone = |program: &Program, starts: &[u32]| {
        list(starts.iter().map(|&start| {
            object(&[
                ("address", start.to_string()),
                ("name", name(program, start)),
            ])
        }))
    };
    object(&[
        ("same", (comparison.pairs.len() - changed.len()).to_string()),
        (
            "changed",
            list(changed.iter().map(|pair| {
                object(&[
                    ("oldAddress", pair.old.to_string()),
                    ("newAddress", pair.new.to_string()),
                    ("name", name(new, pair.new)),
                    ("likeness", pair.likeness.to_string()),
                ])
            })),
        ),
        ("added", alone(new, &comparison.added)),
        ("removed", alone(old, &comparison.removed)),
        ("imports", only(&comparison.imports)),
        ("exports", only(&comparison.exports)),
        ("texts", only(&comparison.texts)),
    ]) + "\n"
}

fn only(only: &Only) -> String {
    let names = |names: &[String]| list(names.iter().map(|name| text(name)));
    object(&[
        ("added", names(&only.added)),
        ("removed", names(&only.removed)),
    ])
}

fn header(program: &Program) -> String {
    let header = &program.header;
    let main = program.main;
    object(&[
        ("size", program.bytes.len().to_string()),
        ("system", text(system_name(header.format))),
        ("machine", text(&machine_name(&header.machine))),
        ("bits", (header.kind.address_size() * 8).to_string()),
        ("isLibrary", header.is_library.to_string()),
        ("time", header.time.to_string()),
        ("hasRealTime", program.has_real_time.to_string()),
        // As text: many programs cannot hold all 64-bit numbers.
        ("imageBase", text(&format!("{:#x}", header.image_base))),
        ("startAddress", header.start_address.to_string()),
        (
            "mainAddress",
            main.map_or("null".to_string(), |main| main.to_string()),
        ),
    ])
}

fn section(section: &Section) -> String {
    object(&[
        ("name", text(&section.name)),
        ("address", section.address.to_string()),
        ("memorySize", section.memory_size.to_string()),
        ("filePosition", section.file_position.to_string()),
        ("fileSize", section.file_size.to_string()),
        ("rights", text(&rights(section))),
    ])
}

/// A function is a text, or a number if it is asked for by number.
fn library(library: &Library) -> String {
    let functions = library.functions.iter().map(|function| match function {
        Function::Name(name) => text(name),
        Function::Number(number) => number.to_string(),
    });
    object(&[
        ("library", text(&library.name)),
        ("isDelayed", library.is_delayed.to_string()),
        ("functions", list(functions)),
    ])
}

fn export(export: &Export) -> String {
    object(&[
        ("name", optional(&export.name)),
        ("number", export.number.to_string()),
        ("address", export.address.to_string()),
        ("forward", optional(&export.forward)),
    ])
}

/// `isChecked` is always false. It is there so that nobody takes the name for a proof.
fn signer(signature: &Signature) -> String {
    object(&[
        ("signer", optional(&signature.signer)),
        ("isChecked", false.to_string()),
    ])
}

fn sign(sign: &Sign) -> String {
    object(&[
        ("level", text(&format!("{:?}", sign.level).to_lowercase())),
        ("title", text(sign.title)),
        ("reason", text(sign.reason)),
        ("found", list(sign.found.iter().map(|name| text(name)))),
    ])
}

fn object(fields: &[(&str, String)]) -> String {
    let fields = fields.iter();
    let fields: Vec<_> = fields
        .map(|(name, value)| format!("\"{name}\":{value}"))
        .collect();
    format!("{{{}}}", fields.join(","))
}

fn list(values: impl Iterator<Item = String>) -> String {
    format!("[{}]", values.collect::<Vec<_>>().join(","))
}

fn optional(name: &Option<String>) -> String {
    name.as_deref().map_or("null".to_string(), text)
}

fn text(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' | '\\' => out.extend(['\\', letter]),
            ' '..='~' => out.push(letter),
            _ => {
                for half in letter.encode_utf16(&mut [0; 2]) {
                    // Writing into a String cannot fail.
                    let _ = write!(out, "\\u{half:04x}");
                }
            }
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_cannot_end_the_json_or_command_the_terminal() {
        assert_eq!(text(r#"a"b\x1b"#), r#""a\"b\\x1b""#);
        assert_eq!(
            text("\x1b\n\u{7f}é😀"),
            r#""\u001b\u000a\u007f\u00e9\ud83d\ude00""#
        );
    }

    #[test]
    fn puts_values_together() {
        let numbers = list([1, 2].iter().map(i32::to_string));
        assert_eq!(
            object(&[("a", numbers), ("b", text(""))]),
            r#"{"a":[1,2],"b":""}"#
        );
        assert_eq!(list(std::iter::empty()), "[]");
    }
}
