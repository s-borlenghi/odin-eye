//! Finds where the functions end that are in no table.

use iced_x86::{FlowControl, Instruction};

use super::intel::{decoder_at, decoder_start};
use super::*;
use crate::pe::Kind;
use crate::pe::bytes::read_u32;

pub struct Measurer<'a> {
    pub bytes: &'a [u8],
    pub kind: Kind,
    pub image_base: u64,
    pub is_arm: bool,
}

impl Measurer<'_> {
    /// All functions, sorted by their start. `starts` are those that are not in the table.
    pub fn find_ends(&self, code: &Code, starts: &[u32]) -> Vec<Function> {
        let mut functions = code.functions.clone();
        functions.extend(starts.iter().map(|&start| Function {
            start,
            end: 0,
            is_part: false,
        }));
        functions.sort_by_key(|function| function.start);
        for place in 0..functions.len() {
            let next = functions.get(place + 1).map_or(u32::MAX, |f| f.start);
            let function = &mut functions[place];
            if function.end == 0 {
                function.end = self.end_of(code, function.start, next);
            }
        }

        // What is left is only reached by a jump: another function that is called at the very end,
        // or a part that the compiler moved away.
        let mut parts: Vec<Function> = Vec::new();
        for (place, reference) in code.to_order.iter().enumerate() {
            let start = reference.to;
            if reference.kind != ReferenceKind::Jump
                || place > 0 && code.to_order[place - 1].to == start
                || !code.is_instruction(start)
                || parts.last().is_some_and(|part| start < part.end)
            {
                continue;
            }
            let after = functions.partition_point(|function| function.start <= start);
            if functions[..after].last().is_some_and(|f| start < f.end) {
                continue;
            }
            if functions.len() + parts.len() >= MOST_FUNCTIONS {
                break;
            }
            let next = functions.get(after).map_or(u32::MAX, |f| f.start);
            let mut jumps = code.references_to(start).iter();
            let is_part = jumps.all(|jump| self.is_conditional(code, jump.from));
            parts.push(Function {
                start,
                end: self.end_of(code, start, next),
                is_part,
            });
        }
        functions.append(&mut parts);
        functions.sort_by_key(|function| function.start);
        functions
    }

    fn read(&self, code: &Code, address: u32) -> Option<Instruction> {
        let range = &code.ranges[find_range(&code.ranges, address)?];
        let is_start = range.is_start(address);
        is_start
            .then(|| decoder_at(self.bytes, self.kind, self.image_base, range, address).decode())
    }

    fn is_conditional(&self, code: &Code, address: u32) -> bool {
        if self.is_arm {
            let word = self.word(code, address);
            return word.is_some_and(|word| matches!(arm::way(word, 0), arm::Way::Branch(_)));
        }
        self.read(code, address)
            .is_some_and(|i| i.flow_control() == FlowControl::ConditionalBranch)
    }

    /// The same for ARM.
    fn word(&self, code: &Code, address: u32) -> Option<u32> {
        let range = &code.ranges[find_range(&code.ranges, address)?];
        let position = range.position + (address - range.address) as usize;
        range
            .is_start(address)
            .then(|| read_u32(self.bytes, position))?
    }

    /// Reads from the start as long as something before leads on, at most until `next`.
    fn end_of(&self, code: &Code, start: u32, next: u32) -> u32 {
        let Some(place) = find_range(&code.ranges, start) else {
            return start + 1;
        };
        let range = &code.ranges[place];
        let next = next.min(range.end());
        // The furthest address that something leads to.
        let mut wanted = start;
        // The same, but only for the cases of a `switch`: they surely belong to the function.
        let mut last_case = start;
        let mut end = start + 1;
        let mut address = start;
        let mut decoder = decoder_at(self.bytes, self.kind, self.image_base, range, start);
        while address <= wanted && address < next {
            if !range.is_start(address) {
                // Between functions there is filling. Inside of them there can be tables.
                let position = range.position + (address - range.address) as usize;
                if self.bytes[position] == 0xCC && !range.is_known(address) && address > last_case {
                    break;
                }
                address += 1;
                continue;
            }
            let (size, is_end, jumps, is_indirect);
            if self.is_arm {
                let word = self.word(code, address).unwrap_or_default();
                let way = arm::way(word, 0);
                (size, is_end) = (arm::SIZE, way.ends());
                jumps = way != arm::Way::Next && !way.is_call();
                is_indirect = matches!(way, arm::Way::JumpTo(_));
            } else {
                let position = (address - range.address) as usize + range.position;
                let begin = decoder_start(range, start);
                if decoder.set_position(position - begin).is_err() {
                    break;
                }
                decoder.set_ip(self.image_base.wrapping_add(address.into()));
                let instruction = decoder.decode();
                let flow = instruction.flow_control();
                (size, is_end) = (instruction.len() as u32, ends_way(&instruction));
                jumps = !matches!(
                    flow,
                    FlowControl::Next | FlowControl::Call | FlowControl::IndirectCall
                );
                is_indirect = flow == FlowControl::IndirectBranch;
            }
            if jumps {
                let inside = code.jumps_from(address).filter(|&to| to < next);
                wanted = wanted.max(inside.max().unwrap_or(0));
                if is_indirect {
                    last_case = last_case.max(wanted);
                }
            }
            address = address.saturating_add(size.max(1));
            end = address;
            if !is_end {
                wanted = wanted.max(address);
            }
        }
        end.min(next).max(start + 1)
    }
}
