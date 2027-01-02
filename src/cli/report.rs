//! Turns what was found in a file into text.

use std::fmt::Write;

use odin_eye::analysis::{Comparison, Only, Program, find_signs};
use odin_eye::pe::{
    Error, Export, Format, Function, Header, Kind, Library, Machine, Section, Signature,
};

use odin_eye::read_contents;

use super::options::Options;

pub fn write(bytes: Vec<u8>, options: &Options) -> Result<String, Error> {
    // Finding `main` and the signs needs the code. The rest is quick.
    let (program, contents);
    let (found, header, sections, imports, exports, problems) = if options.header || options.signs {
        program = Program::read(bytes)?;
        let p = &program;
        (
            Some(p),
            &p.header,
            &p.sections,
            &p.imports,
            &p.exports,
            &p.problems,
        )
    } else {
        contents = read_contents(&bytes)?;
        let c = &contents;
        (
            None,
            &c.header,
            &c.sections,
            &c.imports,
            &c.exports,
            &c.problems,
        )
    };
    let mut parts = Vec::new();

    if let (true, Some(program)) = (options.header, found) {
        parts.push(header_text(program));
    }
    if options.sections {
        parts.push(sections_text(sections, header));
    }
    if options.imports {
        parts.push(imports_text(imports));
    }
    if options.exports {
        parts.push(exports_text(exports, header));
    }
    if let (true, Some(program)) = (options.signs, found) {
        parts.push(signs_text(program));
    }
    if !problems.is_empty() {
        let lines = problems.iter().map(|problem| format!("  {problem}\n"));
        parts.push(format!("Problems\n{}", lines.collect::<String>()));
    }
    Ok(parts.join("\n"))
}

// Writing into a String cannot fail, so the results of `writeln!` are ignored below.

/// An address as it is in memory, like the app and other tools show it.
fn full(header: &Header, address: u32) -> u64 {
    let place = header.image_base.wrapping_add(address.into());
    match header.kind {
        Kind::Bits32 => place & 0xFFFF_FFFF,
        Kind::Bits64 => place,
    }
}

fn header_text(program: &Program) -> String {
    let header = &program.header;
    let machine = machine_name(&header.machine);
    let bits = match header.kind {
        Kind::Bits32 => 32,
        Kind::Bits64 => 64,
    };

    let mut text = String::from("Header\n");
    let _ = writeln!(text, "  File size      {} bytes", program.bytes.len());
    let _ = writeln!(text, "  Machine        {machine}, {bits}-bit");
    let _ = writeln!(text, "  System         {}", system_name(header.format));
    if header.format == Format::Windows {
        let _ = writeln!(text, "  PE header at   {:#x}", header.position);
    }
    let _ = writeln!(text, "  Image base     {:#x}", header.image_base);
    let start = match header.start_address {
        0 => "none".to_string(),
        start => format!("{:#x}", full(header, start)),
    };
    let _ = writeln!(text, "  Start address  {start}");
    if let Some(main) = program.main {
        let _ = writeln!(
            text,
            "  Main function  {:#x} (the start is code of the compiler)",
            full(header, main)
        );
    }
    if header.format == Format::Linux {
        return text;
    }
    let signature = match &program.signature {
        None => "none in the file".to_string(),
        Some(Signature { signer: None }) => "the signer cannot be read".to_string(),
        Some(Signature { signer: Some(name) }) => {
            format!("{name} (not checked: anyone can copy a signature)")
        }
    };
    let _ = writeln!(text, "  Signature      {signature}");
    text
}

pub fn system_name(format: Format) -> &'static str {
    match format {
        Format::Windows => "Windows",
        Format::Linux => "Linux",
    }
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

fn sections_text(sections: &[Section], header: &Header) -> String {
    let width = format!("{:08x}", full(header, u32::MAX)).len();
    let mut text = format!("Sections ({})\n", sections.len());
    let _ = writeln!(
        text,
        "  name      {:width$}  in memory  in file   size      rights",
        "address"
    );
    for section in sections {
        let rights = rights(section);
        let _ = writeln!(
            text,
            "  {:<8}  {:0width$x}  {:08x}   {:08x}  {:08x}  {rights}",
            section.name,
            full(header, section.address),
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

fn exports_text(exports: &[Export], header: &Header) -> String {
    let mut text = format!("Exports ({})\n", exports.len());
    for export in exports {
        let name = export.name.as_deref().unwrap_or("(no name)");
        let _ = match &export.forward {
            Some(other) => writeln!(text, "  #{:<5} {name} -> {other}", export.number),
            None => writeln!(
                text,
                "  #{:<5} {name} at {:#x}",
                export.number,
                full(header, export.address)
            ),
        };
    }
    text
}

/// What is different in two versions of a program.
pub fn write_comparison(comparison: &Comparison, old: &Program, new: &Program) -> String {
    let changed: Vec<_> = comparison
        .pairs
        .iter()
        .filter(|p| p.likeness < 100)
        .collect();
    let mut text = format!(
        "Functions\n  {} the same, {} changed, {} new, {} gone\n",
        comparison.pairs.len() - changed.len(),
        changed.len(),
        comparison.added.len(),
        comparison.removed.len(),
    );
    let name = |program: &Program, start| program.name_of(start).unwrap_or_default();
    if !changed.is_empty() {
        let _ = writeln!(
            text,
            "\nChanged functions\n  alike  old        new        name"
        );
    }
    for pair in changed {
        let (before, after) = (full(&old.header, pair.old), full(&new.header, pair.new));
        let name = name(new, pair.new);
        let _ = writeln!(
            text,
            "  {:>4}%  {before:08x}  {after:08x}  {name}",
            pair.likeness
        );
    }
    for (title, program, starts) in [
        ("New functions", new, &comparison.added),
        ("Functions that are gone", old, &comparison.removed),
    ] {
        if !starts.is_empty() {
            let _ = writeln!(text, "\n{title}");
        }
        for &start in starts {
            let _ = writeln!(
                text,
                "  {:08x}  {}",
                full(&program.header, start),
                name(program, start)
            );
        }
    }
    for (title, only) in [
        ("Imports", &comparison.imports),
        ("Exports", &comparison.exports),
        ("Texts", &comparison.texts),
    ] {
        text.push_str(&only_text(title, only));
    }
    text
}

fn only_text(title: &str, only: &Only) -> String {
    if only.added.is_empty() && only.removed.is_empty() {
        return String::new();
    }
    let mut text = format!("\n{title}\n");
    for (sign, names) in [('+', &only.added), ('-', &only.removed)] {
        for name in names {
            // Texts can hold anything, also commands for the terminal.
            let _ = writeln!(text, "  {sign} {}", name.escape_debug());
        }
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
