//! Shows the machine code of one function, and the ways through it.

use iced_x86::{Formatter, FormatterOutput, FormatterTextKind, Instruction, IntelFormatter};

use super::{Function, arm, decoder, ends_way, targets};
use crate::analysis::Program;

const MOST_LINES: usize = 20_000;
const LONGEST_NOTE: usize = 120;

/// What a piece of a line is, so that it can have a colour.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum PartKind {
    Mnemonic,
    Register,
    Number,
    Name,
    Keyword,
    Other,
}

#[derive(Debug, PartialEq)]
pub struct Part {
    pub kind: PartKind,
    pub text: String,
}

#[derive(Debug)]
pub struct Line {
    pub address: u32,
    pub size: u32,
    pub parts: Vec<Part>,
    /// The address that it refers to, if it is in the file.
    pub target: Option<u32>,
    /// The name or text that is there.
    pub note: Option<String>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum WayKind {
    /// The next block follows directly.
    Next,
    /// The condition is true.
    Yes,
    /// The condition is false.
    No,
    Jump,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Way {
    /// The place of the next block in the list of blocks.
    pub to: usize,
    pub kind: WayKind,
}

/// Lines that always run one after the other.
#[derive(Debug, PartialEq)]
pub struct Block {
    pub first: usize,
    /// The place after the last line.
    pub end: usize,
    pub ways: Vec<Way>,
}

#[derive(Debug)]
pub struct Listing {
    pub lines: Vec<Line>,
    pub blocks: Vec<Block>,
    /// The function has more lines than are shown.
    pub is_cut: bool,
}

/// How a line goes on.
struct Flow {
    /// Several for a `switch`.
    targets: Vec<u32>,
    goes_on: bool,
}

/// Reads the code of a function, with the parts that the compiler moved away from it behind it.
/// O(n log n) steps for n lines.
pub fn list_function(program: &Program, function: Function) -> Listing {
    let mut formatter = IntelFormatter::new();
    let options = formatter.options_mut();
    options.set_hex_prefix("0x");
    options.set_hex_suffix("");
    options.set_uppercase_hex(false);
    options.set_space_after_operand_separator(true);
    options.set_branch_leading_zeros(false);
    options.set_small_hex_numbers_in_decimal(true);

    let mut lines = Vec::new();
    let mut flows = Vec::new();
    for piece in program.pieces_of(function) {
        list_piece(program, piece, &mut formatter, &mut lines, &mut flows);
    }
    Listing {
        blocks: find_blocks(&lines, &flows),
        is_cut: lines.len() == MOST_LINES,
        lines,
    }
}

fn list_piece(
    program: &Program,
    function: Function,
    formatter: &mut IntelFormatter,
    lines: &mut Vec<Line>,
    flows: &mut Vec<Flow>,
) {
    let mut address = function.start;
    while address < function.end && lines.len() < MOST_LINES {
        let Some(position) = program.layout.position_of(address) else {
            break;
        };
        let Some(bytes) = program.bytes.get(position..) else {
            break;
        };
        let bytes = &bytes[..bytes.len().min((function.end - address) as usize)];
        // A damaged section can end after the file does.
        if bytes.is_empty() {
            break;
        }
        if !program.code.is_instruction(address) {
            let size = data_size(program, address, bytes.len());
            lines.push(data_line(address, &bytes[..size]));
            flows.push(Flow {
                targets: Vec::new(),
                goes_on: false,
            });
            address += size as u32;
            continue;
        }

        if let Some(word) = arm::word_at(program, address) {
            lines.push(arm_line(program, address, word));
            flows.push(Flow {
                targets: program.code.jumps_from(address).collect(),
                goes_on: !arm::way(word, 0).ends(),
            });
            address += arm::SIZE;
            continue;
        }

        let header = &program.header;
        let instruction = decoder(bytes, header.kind, header.image_base, address).decode();
        let mut line = Line {
            address,
            size: instruction.len() as u32,
            parts: Vec::new(),
            target: None,
            note: None,
        };
        for (target, _) in targets(&instruction, header.image_base, header.kind) {
            if program.name_of(target).is_none() && program.layout.position_of(target).is_none() {
                continue;
            }
            line.target = line.target.or(Some(target));
            line.note = line.note.or_else(|| note_for(program, target));
        }
        formatter.format(&instruction, &mut Parts(&mut line.parts));
        flows.push(Flow {
            targets: program.code.jumps_from(address).collect(),
            goes_on: !ends_way(&instruction),
        });
        address += line.size;
        lines.push(line);
    }
}

fn arm_line(program: &Program, address: u32, word: u32) -> Line {
    let place = program.header.image_base.wrapping_add(address.into());
    let mut line = Line {
        address,
        size: arm::SIZE,
        parts: arm::write_text(word, place),
        target: None,
        note: None,
    };
    // The cases of a `switch` are no single target.
    if program.code.switch_at(address).is_none() {
        for reference in program.code.references_from(address, address + arm::SIZE) {
            let target = reference.to;
            if program.name_of(target).is_some() || program.layout.position_of(target).is_some() {
                line.target = line.target.or(Some(target));
                line.note = line.note.or_else(|| note_for(program, target));
            }
        }
    }
    line
}

/// The instruction of an Intel or AMD processor at an address, if one was found there.
pub(in crate::analysis) fn instruction_at(program: &Program, address: u32) -> Option<Instruction> {
    if program.has_arm_code() || !program.code.is_instruction(address) {
        return None;
    }
    let header = &program.header;
    let bytes = program.bytes.get(program.layout.position_of(address)?..)?;
    Some(decoder(bytes, header.kind, header.image_base, address).decode())
}

/// How many bytes until the next instruction, at most 16 for one line.
fn data_size(program: &Program, address: u32, most: usize) -> usize {
    (1..most.clamp(1, 16))
        .find(|&size| program.code.is_instruction(address + size as u32))
        .unwrap_or(most.clamp(1, 16))
}

fn data_line(address: u32, bytes: &[u8]) -> Line {
    let values: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |kind, text| Part { kind, text };
    Line {
        address,
        size: bytes.len() as u32,
        parts: vec![
            part(PartKind::Keyword, "bytes ".to_string()),
            part(PartKind::Number, values.join(" ")),
        ],
        target: None,
        note: None,
    }
}

/// What stands at an address: a name, or else a text.
fn note_for(program: &Program, address: u32) -> Option<String> {
    program.name_of(address).or_else(|| {
        let text = program.text_at(address)?;
        Some(format!("\"{}\"", text.read(&program.bytes, LONGEST_NOTE)))
    })
}

fn find_blocks(lines: &[Line], flows: &[Flow]) -> Vec<Block> {
    // The pieces of a function do not always stand in the order of their addresses.
    let mut places: Vec<usize> = (0..lines.len()).collect();
    places.sort_by_key(|&place| lines[place].address);
    let line_at = |address| {
        let found = places.binary_search_by_key(&address, |&place| lines[place].address);
        found.ok().map(|found| places[found])
    };
    let is_behind = |line: usize| {
        let before = &lines[line - 1];
        before.address + before.size == lines[line].address
    };

    let mut is_first = vec![false; lines.len()];
    for (place, flow) in flows.iter().enumerate() {
        is_first[place] |= place == 0;
        for target in flow.targets.iter().copied().filter_map(line_at) {
            is_first[target] = true;
        }
        let next = place + 1;
        if next < lines.len() && (!flow.targets.is_empty() || !flow.goes_on || !is_behind(next)) {
            is_first[next] = true;
        }
    }
    let firsts: Vec<usize> = (0..lines.len()).filter(|&place| is_first[place]).collect();
    let block_at = |line| firsts.binary_search(&line).ok();

    let mut blocks = Vec::new();
    for (place, &first) in firsts.iter().enumerate() {
        let end = firsts.get(place + 1).copied().unwrap_or(lines.len());
        let flow = &flows[end - 1];
        let mut ways = Vec::new();
        let targets = flow.targets.iter().copied();
        for to in targets.filter_map(line_at).filter_map(block_at) {
            let kind = if flow.goes_on {
                WayKind::Yes
            } else {
                WayKind::Jump
            };
            ways.push(Way { to, kind });
        }
        if flow.goes_on && end < lines.len() && is_behind(end) {
            let kind = if !flow.targets.is_empty() {
                WayKind::No
            } else {
                WayKind::Next
            };
            ways.push(Way {
                to: place + 1,
                kind,
            });
        }
        blocks.push(Block { first, end, ways });
    }
    blocks
}

/// Collects the pieces of a line.
struct Parts<'a>(&'a mut Vec<Part>);

impl FormatterOutput for Parts<'_> {
    fn write(&mut self, text: &str, kind: FormatterTextKind) {
        let kind = match kind {
            FormatterTextKind::Mnemonic | FormatterTextKind::Prefix => PartKind::Mnemonic,
            FormatterTextKind::Register => PartKind::Register,
            FormatterTextKind::Number | FormatterTextKind::SelectorValue => PartKind::Number,
            FormatterTextKind::LabelAddress | FormatterTextKind::FunctionAddress => PartKind::Name,
            FormatterTextKind::Keyword => PartKind::Keyword,
            _ => PartKind::Other,
        };
        match self.0.last_mut() {
            Some(last) if last.kind == kind => last.text.push_str(text),
            _ => self.0.push(Part {
                kind,
                text: text.to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::code::testing::code_file;
    use crate::pe::Kind;
    use crate::pe::testing::put;

    fn text(line: &Line) -> String {
        line.parts.iter().map(|part| part.text.as_str()).collect()
    }

    #[test]
    fn shows_lines_names_and_ways() {
        let code = [
            0x85, 0xC0, // 1100: test eax, eax
            0x74, 0x07, // 1102: je 110B
            0xFF, 0x15, 0x76, 0xFF, 0xFF, 0xFF, // 1104: call [first import]
            0xC3, // 110A: ret
            0xEB, 0xF3, // 110B: jmp 1100
        ];
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        let listing = list_function(&program, program.code.functions[0]);

        let lines: Vec<String> = listing.lines.iter().map(text).collect();
        assert_eq!(lines[0], "test eax, eax");
        assert_eq!(lines[1], "je short 0x14000110b");
        assert_eq!(lines[3], "ret");
        assert_eq!(listing.lines[2].target, Some(0x1080));
        assert_eq!(listing.lines[2].note.as_deref(), Some("Open"));

        let way = |to, kind| Way { to, kind };
        let ways: Vec<_> = listing.blocks.iter().map(|b| b.ways.clone()).collect();
        assert_eq!(
            ways,
            [
                vec![way(2, WayKind::Yes), way(1, WayKind::No)],
                vec![],
                vec![way(0, WayKind::Jump)]
            ]
        );
    }

    #[test]
    fn nothing_goes_on_after_a_stop() {
        // je 1103; int3; ret
        let program = Program::read(code_file(Kind::Bits64, &[0x74, 0x01, 0xCC, 0xC3])).unwrap();
        let listing = list_function(&program, program.code.functions[0]);
        assert_eq!(listing.blocks.len(), 3);
        assert!(listing.blocks[1].ways.is_empty());
    }

    #[test]
    fn shows_data_between_the_code() {
        // jmp over two bytes that are no code
        let code = [0xEB, 0x02, 0xAA, 0xBB, 0xC3];
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        let listing = list_function(&program, program.code.functions[0]);
        assert_eq!(text(&listing.lines[1]), "bytes aa bb");
        assert_eq!(listing.lines[2].address, 0x1104);
    }

    #[test]
    fn a_function_after_the_end_of_the_file_is_empty() {
        // The section says that it is twice as big as what the file holds.
        let mut bytes = code_file(Kind::Bits64, &[0xC3]);
        put(&mut bytes, 0x40 + 24 + 240 + 16, &0x400_u32.to_le_bytes());
        let program = Program::read(bytes).unwrap();
        let function = Function {
            start: 0x1200,
            end: 0x1210,
            is_part: false,
        };
        assert!(list_function(&program, function).lines.is_empty());
    }
}
