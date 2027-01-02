//! Compilers move code that is rarely used away from its function, and often cut a function into
//! pieces that stand one after the other. Here they are put together again.

use super::{Function, ReferenceKind, arm, ends_way, listing::instruction_at};
use crate::analysis::Program;

/// A function in more pieces than this is shown without the others.
const MOST_PIECES: usize = 64;
/// No instruction is longer.
const LONGEST_INSTRUCTION: u32 = 15;

impl Program {
    /// A function and the parts that the compiler moved away from it, the function first.
    /// O(p log n) steps for p parts.
    pub fn pieces_of(&self, function: Function) -> Vec<Function> {
        let mut pieces = vec![function];
        if function.is_part {
            return pieces;
        }
        let mut place = 0;
        while let Some(&piece) = pieces.get(place) {
            place += 1;
            // A function that does not end with a jump goes on in the part behind it.
            let next = self.code.function_at(piece.end).into_iter();
            let next = next.filter(|_| self.goes_on(piece));
            let jumps = self.code.references_from(piece.start, piece.end).iter();
            let jumps = jumps.filter(|reference| reference.kind == ReferenceKind::Jump);
            let parts = jumps.filter_map(|jump| self.code.function_at(jump.to));
            for part in next.chain(parts).filter(|part| part.is_part) {
                if !pieces.contains(&part) && pieces.len() < MOST_PIECES {
                    pieces.push(part);
                }
            }
        }
        pieces[1..].sort_unstable_by_key(|piece| piece.start);
        pieces
    }

    /// The function that a part was moved away from. Several can share one; then it is the first.
    pub fn owner_of(&self, part: Function) -> Function {
        let mut owner = part;
        let mut seen = vec![part.start];
        while owner.is_part && seen.len() < MOST_PIECES {
            let mut from = self.code.jumps_into(owner);
            let before = owner.start.checked_sub(1);
            let before = || {
                self.code
                    .function_at(before?)
                    .filter(|f| f.end == owner.start)
            };
            let next = from.find(|function| !seen.contains(&function.start));
            let Some(next) = next.or_else(before) else {
                break;
            };
            seen.push(next.start);
            owner = next;
        }
        // Only if the way back is the same.
        match self.pieces_of(owner).contains(&part) {
            true => owner,
            false => part,
        }
    }

    /// Whether the code behind the last instruction of a function runs after it.
    fn goes_on(&self, function: Function) -> bool {
        if self.has_arm_code() {
            let last = function.end.saturating_sub(arm::SIZE);
            return arm::word_at(self, last).is_some_and(|word| !arm::way(word, 0).ends());
        }
        let first = function.end.saturating_sub(LONGEST_INSTRUCTION);
        let mut places = (first.max(function.start)..function.end).rev();
        let last = places.find_map(|place| Some((place, instruction_at(self, place)?)));
        last.is_some_and(|(place, instruction)| {
            place + instruction.len() as u32 == function.end && !ends_way(&instruction)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::analysis::code::testing::code_file;
    use crate::analysis::{Program, list_function, write_rust};
    use crate::pe::Kind;

    #[test]
    fn a_part_that_was_moved_away_is_put_back() {
        let code = [
            0x85, 0xC9, // test ecx, ecx
            0x75, 0x0C, // jne to the part
            0x31, 0xC0, 0xC3, // xor eax, eax; ret
            0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, // between functions
            0xB8, 7, 0, 0, 0, 0xC3, // mov eax, 7; ret
        ];
        let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        let [function, part] = program.code.functions[..] else {
            panic!("{:?}", program.code.functions);
        };
        assert!(part.is_part && part.start == 0x1110);
        assert_eq!(program.pieces_of(function), [function, part]);
        assert_eq!(program.owner_of(part), function);
        assert_eq!(program.owner_of(function), function);

        let listing = list_function(&program, function);
        let places: Vec<u32> = listing.lines.iter().map(|line| line.address).collect();
        assert_eq!(places, [0x1100, 0x1102, 0x1104, 0x1106, 0x1110, 0x1115]);
        assert_eq!(listing.blocks.len(), 3);
        assert_eq!(listing.blocks[0].ways.len(), 2);

        let lines: Vec<String> = write_rust(&program, function)
            .into_iter()
            .map(|line| line.text)
            .collect();
        let expected = [
            "fn start(ecx: u32) -> u32 {",
            "if ecx != 0 {",
            "return 7;",
            "}",
            "return 0;",
            "}",
        ];
        assert_eq!(lines, expected);
    }
}
