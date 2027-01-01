//! Turns what was found in a file into text.

use std::fmt::Write;

use odin_eye::analysis::{Program, find_signs};
use odin_eye::pe::{
    self, Error, Export, Function, Header, Kind, Library, Machine, Section, Signature,
};

use crate::options::Options;

pub fn write(bytes: Vec<u8>, options: &Options) -> Result<String, Error> {
    let header = Header::read(&bytes)?;
    let mut parts = Vec::new();

    if options.header {
        parts.push(header_text(&header, &bytes));
    }
    let sections = pe::read_sections(&bytes, &header)?;
    let layout = pe::Layout::new(&sections);
    if options.sections {
        parts.push(sections_text(&sections));
    }
    if options.imports {
        let mut libraries = pe::read_imports(&bytes, &header, &layout)?;
        libraries.extend(pe::read_delayed_imports(&bytes, &header, &layout)?);
        parts.push(imports_text(&libraries));
    }
    if options.exports {
        parts.push(exports_text(&pe::read_exports(&bytes, &header, &layout)?));
    }
    if options.signs {
        parts.push(signs_text(&Program::read(bytes)?));
    }
    Ok(parts.join("\n"))
}

// Writing into a String cannot fail, so the results of `writeln!` are ignored below.

fn header_text(header: &Header, bytes: &[u8]) -> String {
    let machine = machine_name(&header.machine);
    let bits = match header.kind {
        Kind::Bits32 => 32,
        Kind::Bits64 => 64,
    };

    let mut text = String::from("Header\n");
    let _ = writeln!(text, "  File size      {} bytes", bytes.len());
    let _ = writeln!(text, "  Machine        {machine}, {bits}-bit");
    let _ = writeln!(text, "  PE header at   {:#x}", header.position);
    let _ = writeln!(text, "  Image base     {:#x}", header.image_base);
    let _ = writeln!(text, "  Start address  {:#x}", header.start_address);
    let signature = match pe::read_signature(bytes, header) {
        None => "none in the file".to_string(),
        Some(Signature { signer: None }) => "the signer cannot be read".to_string(),
        Some(Signature { signer: Some(name) }) => {
            format!("{name} (not checked: anyone can copy a signature)")
        }
    };
    let _ = writeln!(text, "  Signature      {signature}");
    text
}

pub fn machine_name(machine: &Machine) -> String {
    match machine {
        Machine::X86 => "x86".to_string(),
        Machine::X64 => "x64".to_string(),
        Machine::Arm64 => "ARM64".to_string(),
        Machine::Unknown(number) => format!("unknown ({number:#06x})"),
    }
}

/// What the program may do with a section, such as `r-x`.
pub fn rights(section: &Section) -> String {
    [
        (section.can_read(), 'r'),
        (section.can_write(), 'w'),
        (section.can_run(), 'x'),
    ]
    .iter()
    .map(|&(allowed, letter)| if allowed { letter } else { '-' })
    .collect()
}

fn sections_text(sections: &[Section]) -> String {
    let mut text = format!("Sections ({})\n", sections.len());
    let _ = writeln!(
        text,
        "  name      address   in memory  in file   size      rights"
    );
    for section in sections {
        let rights = rights(section);
        let _ = writeln!(
            text,
            "  {:<8}  {:08x}  {:08x}   {:08x}  {:08x}  {rights}",
            section.name,
            section.address,
            section.memory_size,
            section.file_position,
            section.file_size
        );
    }
    text
}

fn imports_text(libraries: &[Library]) -> String {
    let total: usize = libraries
        .iter()
        .map(|library| library.functions.len())
        .sum();
    let mut text = format!(
        "Imports ({} libraries, {total} functions)\n",
        libraries.len()
    );

    for library in libraries {
        let later = if library.is_delayed {
            ", loaded later"
        } else {
            ""
        };
        let count = library.functions.len();
        let _ = writeln!(text, "  {} ({count}{later})", library.name);
        for function in &library.functions {
            let _ = match function {
                Function::Name(name) => writeln!(text, "    {name}"),
                Function::Number(number) => writeln!(text, "    #{number}"),
            };
        }
    }
    text
}

fn exports_text(exports: &[Export]) -> String {
    let mut text = format!("Exports ({})\n", exports.len());
    for export in exports {
        let name = export.name.as_deref().unwrap_or("(no name)");
        let _ = match &export.forward {
            Some(other) => writeln!(text, "  #{:<5} {name} -> {other}", export.number),
            None => writeln!(
                text,
                "  #{:<5} {name} at {:#x}",
                export.number, export.address
            ),
        };
    }
    text
}

fn signs_text(program: &Program) -> String {
    let signs = find_signs(program);
    let mut text = format!("Signs ({})\n", signs.len());
    for sign in signs {
        let _ = writeln!(text, "  {:?}: {}", sign.level, sign.title);
        let _ = writeln!(text, "    {}", sign.reason);
        let _ = writeln!(text, "    Found: {}", sign.found.join(", "));
    }
    text
}
