//! Finds out which functions are not finished yet, from the stack.
//!
//! In 64-bit programs each function that uses the stack has a description of how to undo that, for
//! errors. In 32-bit programs there is none: many functions keep the address of the frame before
//! theirs in `ebp`, and for the rest the stack is searched for addresses behind a call.

use iced_x86::{Code, Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

use crate::Registers;

const MOST_FRAMES: usize = 64;
/// The end of a function has not more instructions.
const LONGEST_END: usize = 16;
/// How many places of the stack are searched in 32-bit programs.
const MOST_SEARCHED: u64 = 512;
/// A description can be a part of another one.
const MOST_PARTS: usize = 8;
const RSP: usize = 4;
const RBP: usize = 5;

/// A function that is not finished.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// The next instruction there.
    pub next: u64,
    /// Where the top of the stack is when it goes on.
    pub stack: u64,
}

/// What is needed from the program.
pub trait Memory {
    /// Fills all bytes, or returns `false`.
    fn read(&self, address: u64, bytes: &mut [u8]) -> bool;
    /// The start of the file in memory that an address is in, and its table of functions.
    fn table_around(&self, address: u64) -> Option<Table>;

    fn number(&self, address: u64, size: usize) -> Option<u64> {
        let mut bytes = [0; 8];
        self.read(address, &mut bytes[..size])
            .then(|| u64::from_le_bytes(bytes))
    }
}

/// `first` and `count` are about the descriptions of functions. Without any, both are 0.
#[derive(Debug, Clone, Copy)]
pub struct Table {
    pub base: u64,
    pub first: u64,
    pub count: u32,
}

/// The newest function first. O(f log n) steps for f frames and n functions.
pub fn find_frames(memory: &impl Memory, registers: &Registers, is_64_bit: bool) -> Vec<Frame> {
    let mut frames = vec![Frame {
        next: registers.next,
        stack: registers.general[RSP],
    }];
    let mut now = registers.clone();
    while frames.len() < MOST_FRAMES {
        let is_first = frames.len() == 1;
        let found = match is_64_bit {
            true => undo(memory, &mut now, is_first),
            false => frame_before(memory, &mut now, is_first),
        };
        // The stack only shrinks when functions end. Anything else is a wrong guess.
        let last = frames[frames.len() - 1];
        if found.is_none() || now.general[RSP] <= last.stack {
            break;
        }
        // No program goes back to where nothing is.
        if !memory.read(now.next, &mut [0]) {
            break;
        }
        frames.push(Frame {
            next: now.next,
            stack: now.general[RSP],
        });
    }
    frames
}

/// Makes the registers those of the function that called this one.
fn undo(memory: &impl Memory, now: &mut Registers, is_first: bool) -> Option<()> {
    let table = memory.table_around(now.next);
    let entry = table.and_then(|table| entry_around(memory, table, now.next));
    if let (Some(table), Some((start, info))) = (table, entry) {
        if is_first && undo_end(memory, now, table).is_some() {
            return Some(());
        }
        let inside = now.next - table.base - u64::from(start);
        let is_back = undo_start(memory, now, table, info, inside)?;
        if is_back {
            return Some(());
        }
    }
    go_back(memory, now)
}

fn go_back(memory: &impl Memory, now: &mut Registers) -> Option<()> {
    now.next = memory.number(now.general[RSP], 8)?;
    now.general[RSP] += 8;
    Some(())
}

/// The start of the function around an address and the place of its description.
fn entry_around(memory: &impl Memory, table: Table, address: u64) -> Option<(u32, u32)> {
    let wanted = u32::try_from(address.checked_sub(table.base)?).ok()?;
    let (mut low, mut high) = (0, table.count);
    while low < high {
        let middle = low + (high - low) / 2;
        let mut entry = [0; 12];
        if !memory.read(table.first + u64::from(middle) * 12, &mut entry) {
            return None;
        }
        let number = |place: usize| {
            let bytes = [0, 1, 2, 3].map(|byte| entry[place * 4 + byte]);
            u32::from_le_bytes(bytes)
        };
        if wanted < number(0) {
            high = middle;
        } else if wanted >= number(1) {
            low = middle + 1;
        } else {
            return Some((number(0), number(2)));
        }
    }
    None
}

/// Undoes what the start of a function did to the stack. `inside`: how far the function has come.
/// Returns whether the address to go back to was found already.
fn undo_start(
    memory: &impl Memory,
    now: &mut Registers,
    table: Table,
    mut info: u32,
    mut inside: u64,
) -> Option<bool> {
    for _ in 0..MOST_PARTS {
        let place = table.base + u64::from(info);
        let mut head = [0; 4];
        if !memory.read(place, &mut head) {
            return None;
        }
        let count = usize::from(head[2]);
        let mut codes = vec![0; count * 2];
        if !memory.read(place + 4, &mut codes) {
            return None;
        }
        let (frame, distance) = (usize::from(head[3] & 15), u64::from(head[3] >> 4) * 16);
        let (flags, start_size) = (head[0] >> 3, u64::from(head[1]));
        let word = |place: usize| {
            let bytes = codes.get(place * 2..place * 2 + 2)?;
            Some(u64::from(u16::from_le_bytes([bytes[0], bytes[1]])))
        };
        let long = |place: usize| Some(word(place)? | word(place + 1)? << 16);

        let mut at = 0;
        while at < count {
            let (offset, code) = (u64::from(codes[at * 2]), codes[at * 2 + 1]);
            let (kind, extra) = (code & 15, usize::from(code >> 4));
            // The instructions behind the next one have not run yet.
            let is_done = inside >= start_size || offset <= inside;
            let length = match kind {
                0 | 2 | 3 | 10 => 1,
                1 if extra == 0 => 2,
                1 => 3,
                4 | 6 | 8 => 2,
                5 | 9 => 3,
                _ => return None,
            };
            if is_done {
                match kind {
                    0 => {
                        now.general[extra] = memory.number(now.general[RSP], 8)?;
                        now.general[RSP] += 8;
                    }
                    1 | 2 => {
                        let size = match (kind, extra) {
                            (1, 0) => word(at + 1)? * 8,
                            (1, _) => long(at + 1)?,
                            _ => extra as u64 * 8 + 8,
                        };
                        now.general[RSP] = now.general[RSP].wrapping_add(size);
                    }
                    3 => now.general[RSP] = now.general[frame].wrapping_sub(distance),
                    4 | 5 => {
                        // Counted from where the stack is after all of the start.
                        let base = match frame {
                            0 => now.general[RSP],
                            _ => now.general[frame].wrapping_sub(distance),
                        };
                        let far = if kind == 4 {
                            word(at + 1)? * 8
                        } else {
                            long(at + 1)?
                        };
                        now.general[extra] = memory.number(base.wrapping_add(far), 8)?;
                    }
                    10 => {
                        // The system interrupted the program here.
                        let first = now.general[RSP].wrapping_add(extra as u64 * 8);
                        now.next = memory.number(first, 8)?;
                        now.general[RSP] = memory.number(first.wrapping_add(24), 8)?;
                        return Some(true);
                    }
                    _ => {}
                }
            }
            at += length;
        }
        if flags & 4 == 0 {
            return Some(false);
        }
        // The description goes on in that of another part. All of that one has run.
        let next = place + 4 + (count as u64).next_multiple_of(2) * 2;
        info = u32::try_from(memory.number(next + 8, 4)?).ok()?;
        inside = u64::MAX;
    }
    None
}

/// If the function is at its end already, only the rest of it must be undone.
fn undo_end(memory: &impl Memory, now: &mut Registers, table: Table) -> Option<()> {
    let mut after = now.clone();
    let mut is_moved = false;
    let mut address = now.next;
    for _ in 0..LONGEST_END {
        let instruction = instruction_at(memory, address, 64)?;
        address = instruction.next_ip();
        match instruction.mnemonic() {
            Mnemonic::Pop => {
                let place = place_of(instruction.op0_register())?;
                after.general[place] = memory.number(after.general[RSP], 8)?;
                after.general[RSP] += 8;
            }
            Mnemonic::Add if !is_moved && instruction.op0_register() == Register::RSP => {
                if instruction.op1_kind() == OpKind::Register {
                    return None;
                }
                after.general[RSP] = after.general[RSP].wrapping_add(instruction.immediate(1));
            }
            Mnemonic::Lea if !is_moved && instruction.op0_register() == Register::RSP => {
                let base = place_of(instruction.memory_base())?;
                if instruction.memory_index() != Register::None {
                    return None;
                }
                let base = after.general[base];
                after.general[RSP] = base.wrapping_add(instruction.memory_displacement64());
            }
            Mnemonic::Ret => {
                go_back(memory, &mut after)?;
                *now = after;
                return Some(());
            }
            // The last call of a function can be a jump: the other one goes back to the caller.
            // Jumps through a pointer have a mark for Windows, and those of a `match` have none.
            Mnemonic::Jmp
                if is_moved
                    || (instruction.op0_kind() != OpKind::NearBranch64
                        && memory.number(instruction.ip(), 1)? & 0xF8 == 0x48)
                    || (instruction.op0_kind() == OpKind::NearBranch64
                        && is_start(memory, table, instruction.near_branch_target())) =>
            {
                go_back(memory, &mut after)?;
                *now = after;
                return Some(());
            }
            _ => return None,
        }
        is_moved = true;
    }
    None
}

/// Whether a function starts here, and not only a piece of one that the compiler put elsewhere.
/// Small functions have no description, but pieces always have one.
fn is_start(memory: &impl Memory, table: Table, address: u64) -> bool {
    let Some((start, info)) = entry_around(memory, table, address) else {
        return true;
    };
    let flags = memory.number(table.base + u64::from(info), 1);
    table.base + u64::from(start) == address && flags.is_some_and(|flags| flags >> 3 & 4 == 0)
}

/// The same for 32-bit programs, as far as that can be known.
fn frame_before(memory: &impl Memory, now: &mut Registers, is_first: bool) -> Option<()> {
    let (top, base) = (now.general[RSP], now.general[RBP]);
    let back_at = |place: u64| {
        let address = memory.number(place, 4)?;
        is_behind_call(memory, address).then_some(address)
    };
    // At its first instructions and at its end a function has no frame.
    if is_first && let Some(instruction) = instruction_at(memory, now.next, 32) {
        let distance = match instruction.code() {
            Code::Push_r32 if instruction.op0_register() == Register::EBP => Some(0),
            Code::Mov_r32_rm32 | Code::Mov_rm32_r32
                if instruction.op0_register() == Register::EBP
                    && instruction.op1_register() == Register::ESP =>
            {
                Some(4)
            }
            Code::Retnd | Code::Retnd_imm16 => Some(0),
            // The call before the address to go back to led exactly here.
            _ if was_called(memory, back_at(top), now.next) => Some(0),
            _ => None,
        };
        if let Some(distance) = distance
            && let Some(back) = back_at(top + distance)
        {
            if distance == 4 {
                now.general[RBP] = memory.number(top, 4)?;
            }
            now.next = back;
            now.general[RSP] = top + distance + 4;
            return Some(());
        }
    }
    if base >= top
        && let Some(back) = back_at(base.wrapping_add(4))
    {
        now.next = back;
        now.general[RSP] = base + 8;
        now.general[RBP] = memory.number(base, 4)?;
        return Some(());
    }
    let mut places = (0..MOST_SEARCHED).map(|place| top.wrapping_add(place * 4));
    let (place, back) = places.find_map(|place| Some((place, back_at(place)?)))?;
    now.next = back;
    now.general[RSP] = place + 4;
    Some(())
}

/// Whether an address is code right behind a call.
fn is_behind_call(memory: &impl Memory, address: u64) -> bool {
    memory.table_around(address).is_some() && calls_before(memory, address).next().is_some()
}

/// The instructions before an address that can be calls. How long they are is not known.
fn calls_before(memory: &impl Memory, address: u64) -> impl Iterator<Item = Instruction> {
    [5, 2, 3, 6, 7].into_iter().filter_map(move |length| {
        let call = instruction_at(memory, address.checked_sub(length)?, 32)?;
        (call.mnemonic() == Mnemonic::Call && call.len() as u64 == length).then_some(call)
    })
}

/// Whether the call before `back` leads to `function`.
fn was_called(memory: &impl Memory, back: Option<u64>, function: u64) -> bool {
    let calls = back.into_iter().flat_map(|back| calls_before(memory, back));
    let mut targets = calls.filter_map(|call| match call.op0_kind() {
        OpKind::NearBranch32 => Some(call.near_branch_target()),
        // Imported functions: their address stands at a fixed place.
        OpKind::Memory if call.memory_base() == Register::None => {
            memory.number(call.memory_displacement64(), 4)
        }
        _ => None,
    });
    targets.any(|target| target == function)
}

/// The instruction at an address. `bits`: 32 or 64.
pub fn instruction_at(memory: &impl Memory, address: u64, bits: u32) -> Option<Instruction> {
    let mut bytes = [0; 15];
    // At the end of a part of memory there can be fewer.
    let mut sizes = (1..=bytes.len()).rev();
    let size = sizes.find(|&size| memory.read(address, &mut bytes[..size]))?;
    let mut decoder = Decoder::with_ip(bits, &bytes[..size], address, DecoderOptions::NONE);
    let instruction = decoder.decode();
    (!instruction.is_invalid()).then_some(instruction)
}

fn place_of(register: Register) -> Option<usize> {
    register.is_gpr64().then(|| register.number())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Code at 0x1000, and its table, the stack at 0x8000.
    struct Invented(Vec<(u64, Vec<u8>)>, u32);

    impl Memory for Invented {
        fn read(&self, address: u64, bytes: &mut [u8]) -> bool {
            self.0.iter().any(|(start, part)| {
                let Some(from) = address.checked_sub(*start).map(|from| from as usize) else {
                    return false;
                };
                let found = part.get(from..from + bytes.len());
                found
                    .inspect(|found| bytes.copy_from_slice(found))
                    .is_some()
            })
        }

        fn table_around(&self, address: u64) -> Option<Table> {
            (0x1000..0x4000).contains(&address).then_some(Table {
                base: 0x1000,
                first: 0x3000,
                count: self.1,
            })
        }
    }

    fn numbers(numbers: &[u64], size: usize) -> Vec<u8> {
        let bytes = numbers
            .iter()
            .flat_map(|n| n.to_le_bytes()[..size].to_vec());
        bytes.collect()
    }

    #[test]
    fn finds_the_functions_of_a_64_bit_program() {
        let code = [
            0x53, // push rbx
            0x48, 0x83, 0xEC, 0x20, // sub rsp, 20
            0x90, 0x90, // in the middle
            0x48, 0x83, 0xC4, 0x20, // add rsp, 20
            0x5B, 0xC3, // pop rbx; ret
        ];
        let entry = numbers(&[0, code.len() as u64, 0x1000], 4);
        // Two codes: the last instruction comes first.
        let info = vec![1, 5, 2, 0, 5, 0x32, 1, 0x30];
        let stack = numbers(&[1, 2, 3, 4, 0xB0B, 0x3800, 0, 0], 8);
        let memory = Invented(
            vec![
                (0x1000, code.to_vec()),
                (0x3000, entry),
                (0x2000, info),
                (0x8000, stack),
                (0x3800, vec![0xC3]),
            ],
            1,
        );
        let mut registers = Registers::default();
        // Wherever the function is, its caller is the same.
        for (inside, top) in [
            (0, 0x8028),
            (1, 0x8020),
            (5, 0x8000),
            (7, 0x8000),
            (11, 0x8020),
            (12, 0x8028),
        ] {
            registers.next = 0x1000 + inside;
            registers.general[RSP] = top;
            let frames = find_frames(&memory, &registers, true);
            let caller = Frame {
                next: 0x3800,
                stack: 0x8030,
            };
            assert_eq!(frames.get(1), Some(&caller), "{inside}");
        }
    }

    #[test]
    fn a_function_can_end_with_a_jump_to_another_one() {
        let code = [
            0x53, // push rbx
            0x48, 0x83, 0xEC, 0x20, // sub rsp, 20
            0xEB, 0x49, // jmp 1050, a piece of this function that stands elsewhere
            0x48, 0x83, 0xC4, 0x20, // add rsp, 20
            0x5B, // pop rbx
            0xE9, 0x2F, 0, 0, 0, // jmp 1040, another function
            0xE9, 0x4A, 0, 0, 0, // jmp 1060, one without a description
            0x48, 0xFF, 0xE0, // jmp rax, another function
        ];
        let size = code.len() as u64;
        let entries = [0, size, 0x1000, 0x40, 0x48, 0x1010, 0x50, 0x58, 0x1020];
        let stack = numbers(&[1, 2, 3, 4, 0xB0B, 0x3800, 0, 0], 8);
        let memory = Invented(
            vec![
                (0x1000, code.to_vec()),
                (0x3000, numbers(&entries, 4)),
                (0x2000, vec![1, 5, 2, 0, 5, 0x32, 1, 0x30]),
                (0x2010, vec![1, 0, 0, 0]),
                (0x2020, vec![0x21, 0, 0, 0]),
                (0x8000, stack),
                (0x3800, vec![0xC3]),
            ],
            3,
        );
        for (inside, top) in [
            (5, 0x8000),
            (7, 0x8000),
            (11, 0x8020),
            (12, 0x8028),
            (17, 0x8028),
            (22, 0x8028),
        ] {
            let mut registers = Registers {
                next: 0x1000 + inside,
                ..Registers::default()
            };
            registers.general[RSP] = top;
            let frames = find_frames(&memory, &registers, true);
            assert_eq!(frames.get(1).map(|f| f.next), Some(0x3800), "{inside}");
        }
    }

    #[test]
    fn finds_the_functions_of_a_32_bit_program() {
        let mut code = vec![0x90; 0x100];
        code[0x20..0x25].copy_from_slice(&[0xE8, 0, 0, 0, 0]); // call
        code[0x40..0x42].copy_from_slice(&[0xFF, 0xD0]); // call eax
        code[0x60..0x63].copy_from_slice(&[0x55, 0x8B, 0xEC]); // push ebp; mov ebp, esp
        let stack = numbers(&[7, 0x8010, 0x1025, 9, 0, 0x1042, 0, 0], 4);
        let memory = Invented(vec![(0x1000, code), (0x8000, stack)], 0);
        let places = |next, top, base| {
            let mut registers = Registers {
                next,
                ..Registers::default()
            };
            registers.general[RSP] = top;
            registers.general[RBP] = base;
            let frames = find_frames(&memory, &registers, false);
            frames.iter().map(|frame| frame.next).collect::<Vec<_>>()
        };
        assert_eq!(places(0x1080, 0x8000, 0x8004), [0x1080, 0x1025, 0x1042]);
        // Just called, and it never makes a frame. The one in ebp belongs to its caller.
        assert_eq!(places(0x1025, 0x8008, 0x8010), [0x1025, 0x1025, 0x1042]);
        assert_eq!(places(0x1060, 0x8008, 0x8010), [0x1060, 0x1025, 0x1042]);
        assert_eq!(places(0x1061, 0x8004, 0x9000), [0x1061, 0x1025, 0x1042]);
        // Without a frame the stack is searched.
        assert_eq!(places(0x1080, 0x8000, 0), [0x1080, 0x1025, 0x1042]);
    }

    #[test]
    fn a_damaged_stack_ends_the_search() {
        let memory = Invented(vec![(0x8000, vec![0xFF; 64])], 0);
        let mut registers = Registers::default();
        registers.general[RSP] = 0x8000;
        assert!(find_frames(&memory, &registers, true).len() <= 2);
        registers.general[RSP] = u64::MAX - 3;
        assert_eq!(find_frames(&memory, &registers, true).len(), 1);
        assert_eq!(find_frames(&memory, &registers, false).len(), 1);
    }
}
