//! What a called function does with the stack in 32-bit programs.
//!
//! Many functions there remove their arguments themselves, and some helpers of the compiler prepare
//! the stack for the function that calls them. Without knowing this, no place on the stack is
//! known after the first call.

use iced_x86::{FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::arguments::count_arguments;
use crate::analysis::Program;
use crate::analysis::code::listing::instruction_at;
use crate::analysis::code::{ReferenceKind, removed_by};
use crate::pe::Format;

/// So many jumps to other functions are followed.
const MOST_JUMPS: usize = 4;
/// The helpers of the compiler are short.
const LONGEST_HELPER: u32 = 200;
/// The libraries of C. Their functions leave the arguments on the stack.
const C_LIBRARIES: [&str; 5] = [
    "msvcr",
    "ucrtbase",
    "vcruntime",
    "msvcp_win",
    "api-ms-win-crt-",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stack {
    Unknown,
    /// Removes so many bytes of arguments.
    Cleans(u16),
    /// Takes as many bytes as `eax` says, for the variables of the function that calls it.
    Takes,
    /// Makes `ebp` point to the variables of the function that calls it. Both are counted from the
    /// top of the stack before the call. `top`: where it is afterwards.
    Frame {
        base: i64,
        top: Option<i64>,
    },
}

/// The place that a call really leads to, if it goes to a jump first.
pub fn behind_jumps(program: &Program, mut address: u32) -> u32 {
    for _ in 0..MOST_JUMPS {
        let next = instruction_at(program, address)
            .filter(|instruction| {
                matches!(
                    instruction.flow_control(),
                    FlowControl::UnconditionalBranch | FlowControl::IndirectBranch
                )
            })
            .and_then(|_| program.code.jumps_from(address).next());
        match next {
            Some(next) => address = next,
            None => break,
        }
    }
    address
}

/// What the function at an address does with the stack. Only for 32-bit programs.
pub fn stack_after(program: &Program, address: u32) -> Stack {
    let address = behind_jumps(program, address);
    match read_helper(program, address) {
        Some(stack) => stack,
        None => cleaned_by(program, address, MOST_JUMPS).map_or(Stack::Unknown, Stack::Cleans),
    }
}

/// How many bytes of arguments a function removes.
fn cleaned_by(program: &Program, address: u32, jumps: usize) -> Option<u16> {
    let function = program.code.function_at(address);
    let Some(function) = function.filter(|function| function.start == address) else {
        return cleaned_by_import(program, address);
    };
    if let Some(cleaned) = program.code.cleaned_by(function) {
        return Some(cleaned);
    }
    // It ends with a jump to another function, which returns for it.
    let references = program.code.references_from(function.start, function.end);
    let mut outside = references.iter().filter(|reference| {
        reference.kind == ReferenceKind::Jump
            && !(function.start..function.end).contains(&reference.to)
    });
    let next = outside.next()?.to;
    cleaned_by(program, next, jumps.checked_sub(1)?)
}

fn cleaned_by_import(program: &Program, address: u32) -> Option<u16> {
    let library = program.library_at(address)?;
    if program.header.format == Format::Linux {
        return Some(0);
    }
    if let Some(count) = count_arguments(program.header.format, &program.name_of(address)?) {
        return Some(u16::from(count) * 4);
    }
    let is_start = |start: &&str| {
        let name = library.name.get(..start.len());
        name.is_some_and(|name| name.eq_ignore_ascii_case(start))
    };
    C_LIBRARIES.iter().any(is_start).then_some(0)
}

/// Follows a helper of the compiler from its first to its last instruction. Nothing for other
/// functions.
fn read_helper(program: &Program, start: u32) -> Option<Stack> {
    let function = program.code.function_at(start)?;
    if function.start != start || function.end - start > LONGEST_HELPER {
        return None;
    }
    // Where these point to, counted from the top of the stack before the call. The call itself
    // has put the address for the way back there.
    let mut top = Some(-4_i64);
    let (mut eax, mut ebp) = (None, None);
    let mut is_helper = false;

    let mut address = start;
    while address < function.end {
        let instruction = instruction_at(program, address)?;
        address += instruction.len() as u32;
        let to = match instruction.op0_kind() {
            OpKind::Register if instruction.op_count() > 0 => instruction.op0_register(),
            _ => Register::None,
        };
        match (instruction.mnemonic(), to) {
            (Mnemonic::Push, _) => top = top.map(|top| top - 4),
            (Mnemonic::Pop, _) => {
                top = top.map(|top| top + 4);
                match to {
                    Register::EBP => ebp = None,
                    Register::EAX => eax = None,
                    _ => {}
                }
            }
            (Mnemonic::Xchg, Register::EAX) if instruction.op1_register() == Register::ESP => {
                return Some(Stack::Takes);
            }
            (Mnemonic::Ret, _) => {
                let removed = removed_by(&instruction);
                return match ebp {
                    Some(base) => Some(Stack::Frame {
                        base,
                        top: top.map(|top| top + 4 + i64::from(removed)),
                    }),
                    None => is_helper.then_some(Stack::Unknown),
                };
            }
            (Mnemonic::Call | Mnemonic::Jmp | Mnemonic::Leave, _) => return None,
            (_, Register::ESP) => {
                // Only helpers take an amount that is not fixed.
                is_helper |= instruction.op1_kind() != OpKind::Immediate8to32;
                top = None;
            }
            (_, Register::EAX) => eax = place_of(&instruction, top, eax),
            (_, Register::EBP) => ebp = place_of(&instruction, top, eax),
            _ => {}
        }
    }
    None
}

/// The place on the stack that an instruction puts into a register.
fn place_of(instruction: &Instruction, top: Option<i64>, eax: Option<i64>) -> Option<i64> {
    match instruction.mnemonic() {
        Mnemonic::Lea
            if instruction.memory_base() == Register::ESP
                && instruction.memory_index() == Register::None =>
        {
            Some(top? + i64::from(instruction.memory_displacement32() as i32))
        }
        Mnemonic::Mov if instruction.op1_kind() == OpKind::Register => {
            match instruction.op1_register() {
                Register::EAX => eax,
                Register::ESP => top,
                _ => None,
            }
        }
        _ => None,
    }
}
