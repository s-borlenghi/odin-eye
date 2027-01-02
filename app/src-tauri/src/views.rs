//! What the page gets, as JSON. Addresses are counted from the image base; the page adds it.

use std::collections::HashMap;
use std::path::Path;

use odin_eye::analysis::{
    Block, Function, Level, Line, Part, PartKind, ReferenceKind, RustLine, WayKind, find_signs,
    list_function, randomness, write_named_rust,
};
use odin_eye::pe::{Format, Kind, Machine, Section};
use serde::Serialize;

use crate::session::Session;

const MOST_LINKS: usize = 200;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    name: String,
    path: String,
    size: usize,
    sha256: String,
    /// The system that the program is for.
    system: &'static str,
    machine: String,
    is_library: bool,
    /// Missing if the compiler wrote something else there.
    time: Option<u32>,
    /// As text: JavaScript cannot hold all 64-bit numbers.
    image_base: String,
    address_size: usize,
    start: Option<u32>,
    /// Where the code of the author starts, if that is certain.
    main: Option<u32>,
    functions: usize,
    texts: usize,
    imports: usize,
    libraries: usize,
    exports: usize,
    sections: Vec<SectionView>,
    signs: Vec<SignView>,
    is_signed: bool,
    /// Who the file says signed it. Missing if that cannot be read.
    signer: Option<String>,
    problems: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SectionView {
    name: String,
    address: u32,
    memory_size: u32,
    file_position: u32,
    file_size: u32,
    rights: String,
    /// From 0 to 8. Missing if there was too much to read.
    randomness: Option<f64>,
}

#[derive(Serialize)]
struct SignView {
    level: &'static str,
    title: &'static str,
    reason: &'static str,
    found: Vec<String>,
}

/// The name of a file without its folder.
pub fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

impl Overview {
    pub fn new(session: &Session) -> Overview {
        let program = &session.program;
        let header = &program.header;
        let machine = match header.machine {
            Machine::X86 => "x86".to_string(),
            Machine::X64 => "x64".to_string(),
            Machine::Arm64 => "ARM64".to_string(),
            Machine::Unknown(number) => format!("unknown ({number:#06x})"),
        };
        let signs = find_signs(program).into_iter().map(|sign| SignView {
            level: match sign.level {
                Level::Note => "note",
                Level::Look => "look",
                Level::Warning => "warning",
            },
            title: sign.title,
            reason: sign.reason,
            found: sign.found,
        });
        Overview {
            name: file_name(&session.path),
            path: session.path.display().to_string(),
            size: program.bytes.len(),
            sha256: session.sha256.clone(),
            system: match header.format {
                Format::Windows => "Windows",
                Format::Linux => "Linux",
            },
            machine,
            is_library: header.is_library,
            time: program.has_real_time.then_some(header.time),
            image_base: format!("{:x}", header.image_base),
            address_size: header.kind.address_size(),
            start: (header.start_address != 0).then_some(header.start_address),
            main: program.main,
            functions: program.code.functions.len(),
            texts: program.texts.len(),
            imports: session.imports.len(),
            libraries: program.imports.len(),
            exports: program.exports.len(),
            sections: section_views(&program.sections, &program.bytes),
            signs: signs.collect(),
            is_signed: program.signature.is_some(),
            signer: program.signature.as_ref().and_then(|s| s.signer.clone()),
            problems: program.problems.clone(),
        }
    }
}

/// Reads each byte of the file at most once, even if sections share their bytes.
fn section_views(sections: &[Section], file: &[u8]) -> Vec<SectionView> {
    let mut left = file.len();
    let view = |section: &Section| {
        let bytes = section.bytes(file);
        let can_read = bytes.len() <= left;
        left -= if can_read { bytes.len() } else { 0 };
        let rights = [
            (section.can_read(), 'r'),
            (section.can_write(), 'w'),
            (section.can_run(), 'x'),
        ];
        SectionView {
            name: section.name.clone(),
            address: section.address,
            memory_size: section.memory_size,
            file_position: section.file_position,
            file_size: section.file_size,
            rights: rights
                .map(|(yes, letter)| if yes { letter } else { '-' })
                .iter()
                .collect(),
            randomness: can_read.then(|| randomness(bytes)),
        }
    };
    sections.iter().map(view).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionView {
    start: u32,
    /// How many bytes its code has, with all its parts.
    size: u32,
    name: String,
    /// It belongs to a well-known library and not to the author's own code.
    is_known: bool,
    lines: Vec<LineView>,
    blocks: Vec<BlockView>,
    is_cut: bool,
    callers: Links,
    callees: Links,
}

#[derive(Serialize)]
struct LineView {
    address: u32,
    bytes: String,
    /// Kind and text of each piece.
    parts: Vec<(&'static str, String)>,
    target: Option<u32>,
    note: Option<String>,
    comment: Option<String>,
}

#[derive(Serialize)]
struct BlockView {
    first: usize,
    end: usize,
    /// The next block and the kind of the way there.
    ways: Vec<(usize, &'static str)>,
}

#[derive(Serialize)]
struct RustLineView {
    depth: usize,
    text: String,
    /// The instruction that it was made from.
    address: Option<u32>,
    /// Where structures and fields stand in it.
    marks: Vec<RustMarkView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RustMarkView {
    at: usize,
    word: String,
    id: String,
    is_known: bool,
}

/// A word in the Rust view that stands for a variable, and what its name belongs to.
#[derive(Serialize)]
struct RustVariableView {
    word: String,
    id: String,
}

#[derive(Serialize)]
pub struct RustView {
    lines: Vec<RustLineView>,
    variables: Vec<RustVariableView>,
}

impl RustView {
    pub fn new(session: &Session, function: Function) -> RustView {
        let none = HashMap::new();
        let names = session.notes.variables.get(&function.start);
        let rust = write_named_rust(
            &session.program,
            function,
            names.unwrap_or(&none),
            &session.notes.structures,
        );
        let mut lines: Vec<_> = rust.lines.into_iter().map(RustLineView::from).collect();
        for mark in rust.marks {
            if let Some(line) = lines.get_mut(mark.line) {
                line.marks.push(RustMarkView {
                    at: mark.at,
                    word: mark.word,
                    id: mark.id,
                    is_known: mark.is_known,
                });
            }
        }
        let variables = rust.variables.into_iter();
        RustView {
            lines,
            variables: variables
                .map(|variable| RustVariableView {
                    word: variable.word,
                    id: variable.id,
                })
                .collect(),
        }
    }
}

impl From<RustLine> for RustLineView {
    fn from(line: RustLine) -> Self {
        RustLineView {
            depth: line.depth,
            text: line.text,
            address: line.address,
            marks: Vec::new(),
        }
    }
}

/// A name that leads to an address.
#[derive(Serialize)]
pub struct Link {
    pub address: u32,
    pub name: String,
}

/// The first of them, and how many there are.
#[derive(Serialize)]
pub struct Links {
    pub total: usize,
    pub rows: Vec<Link>,
}

impl FunctionView {
    pub fn new(session: &Session, function: Function) -> FunctionView {
        let listing = list_function(&session.program, function);
        let pieces = session.program.pieces_of(function);
        FunctionView {
            start: function.start,
            size: pieces.iter().map(|piece| piece.end - piece.start).sum(),
            name: name_at(session, function.start),
            is_known: session.program.is_library_function(function.start),
            lines: listing
                .lines
                .into_iter()
                .map(|line| line_view(session, line))
                .collect(),
            blocks: listing.blocks.into_iter().map(block_view).collect(),
            is_cut: listing.is_cut,
            callers: callers(session, function),
            callees: callees(session, &pieces),
        }
    }
}

fn line_view(session: &Session, line: Line) -> LineView {
    let bytes = session
        .program
        .layout
        .position_of(line.address)
        .and_then(|start| session.program.bytes.get(start..start + line.size as usize))
        .unwrap_or_default();
    let part = |part: Part| {
        let kind = match part.kind {
            PartKind::Mnemonic => "mnemonic",
            PartKind::Register => "register",
            PartKind::Number => "number",
            PartKind::Name => "name",
            PartKind::Keyword => "keyword",
            PartKind::Other => "other",
        };
        (kind, part.text)
    };
    LineView {
        address: line.address,
        bytes: hex(bytes),
        parts: line.parts.into_iter().map(part).collect(),
        target: line.target,
        note: line.note,
        comment: session.notes.comments.get(&line.address).cloned(),
    }
}

fn block_view(block: Block) -> BlockView {
    let way = |way: &odin_eye::analysis::Way| {
        let kind = match way.kind {
            WayKind::Next => "next",
            WayKind::Yes => "yes",
            WayKind::No => "no",
            WayKind::Jump => "jump",
        };
        (way.to, kind)
    };
    BlockView {
        first: block.first,
        end: block.end,
        ways: block.ways.iter().map(way).collect(),
    }
}

/// The functions that use this one.
pub fn callers(session: &Session, function: Function) -> Links {
    let code = &session.program.code;
    let mut starts: Vec<u32> = code
        .references_to(function.start)
        .iter()
        .filter_map(|reference| Some(code.function_at(reference.from)?.start))
        .filter(|&start| start != function.start)
        .collect();
    links(session, &mut starts)
}

/// The functions and imports that this one calls.
pub fn callees(session: &Session, pieces: &[Function]) -> Links {
    let code = &session.program.code;
    let is_inside = |to: u32| pieces.iter().any(|p| (p.start..p.end).contains(&to));
    let references = pieces
        .iter()
        .flat_map(|p| code.references_from(p.start, p.end));
    let mut targets: Vec<u32> = references
        .filter(|reference| !is_inside(reference.to) && reference.kind != ReferenceKind::Data)
        .map(|reference| reference.to)
        .filter(|&to| session.program.name_of(to).is_some())
        .collect();
    links(session, &mut targets)
}

fn links(session: &Session, addresses: &mut Vec<u32>) -> Links {
    addresses.sort_unstable();
    addresses.dedup();
    let link = |&address: &u32| Link {
        address,
        name: name_at(session, address),
    };
    Links {
        total: addresses.len(),
        rows: addresses.iter().take(MOST_LINKS).map(link).collect(),
    }
}

/// The name of an address, or of the function around it with the distance.
pub fn name_at(session: &Session, address: u32) -> String {
    let program = &session.program;
    program
        .name_of(address)
        .or_else(|| {
            let start = program.code.function_at(address)?.start;
            Some(format!(
                "{}+{:#x}",
                program.name_of(start)?,
                address - start
            ))
        })
        .unwrap_or_else(|| {
            let place = program.header.image_base.wrapping_add(address.into());
            match program.header.kind {
                Kind::Bits32 => format!("{:08x}", place as u32),
                Kind::Bits64 => format!("{place:x}"),
            }
        })
}

pub fn hex(bytes: &[u8]) -> String {
    let values: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    values.join(" ")
}
