//! Finds `main`: where the code of the author starts.
//!
//! The start address of a program leads to code that the compiler added. It prepares everything,
//! calls `main` and then ends the program. Without names, `main` is found by what stands around
//! its call. If that is not certain, there is no answer: a wrong one would mislead.

use iced_x86::{FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::Program;
use super::code::{Function, ReferenceKind};
use super::listing::instruction_at;
use crate::pe::{Format, Kind};

/// The code of the compiler is not longer than this.
const LONGEST_START: u32 = 0x1000;
/// How many functions are looked at that the start leads to.
const MOST_CANDIDATES: usize = 24;
/// How soon after `main` the program ends.
const MOST_STEPS_TO_EXIT: usize = 9;

/// The first bytes of a program file and of its header.
const MZ: u64 = 0x5A4D;
const PE: u64 = 0x4550;

/// The function that the author wrote as `main` or `WinMain`.
/// `named` is the function that the file itself calls `main`.
pub fn find_main(program: &Program, named: Option<u32>) -> Option<u32> {
    if program.header.is_library || program.header.start_address == 0 {
        return None;
    }
    if let Some(main) = named {
        return Some(rust_main(program, main).unwrap_or(main));
    }
    let first = program.code.function_at(program.header.start_address)?;
    if program.header.format == Format::Linux {
        let main = given_to_library(program, first)?;
        return Some(rust_main(program, main).unwrap_or(main));
    }
    let mut candidates = vec![first];
    let mut place = 0;
    while let Some(&function) = candidates.get(place) {
        place += 1;
        let instructions = read(program, function);
        if let Some(main) = called_as_main(program, &instructions) {
            return Some(rust_main(program, main).unwrap_or(main));
        }
        if let Some(main) = given_to_cygwin(program, &instructions) {
            return Some(main);
        }
        // Only the first two levels: deeper down, others call something like `exit` too.
        if function != first {
            continue;
        }
        let targets = instructions.iter().filter_map(|i| target(program, i));
        for function in targets.filter_map(|target| program.code.function_at(target)) {
            if candidates.len() < MOST_CANDIDATES && !candidates.contains(&function) {
                candidates.push(function);
            }
        }
    }
    None
}

fn read(program: &Program, function: Function) -> Vec<Instruction> {
    let end = function
        .end
        .min(function.start.saturating_add(LONGEST_START));
    let mut instructions = Vec::new();
    let mut address = function.start;
    while address < end {
        let instruction = instruction_at(program, address);
        address += instruction.map_or(1, |i| (i.len() as u32).max(1));
        instructions.extend(instruction);
    }
    instructions
}

fn is_call(instruction: &Instruction) -> bool {
    let flow = instruction.flow_control();
    matches!(flow, FlowControl::Call | FlowControl::IndirectCall)
}

/// The function in this file that an instruction calls or jumps to.
fn target(program: &Program, instruction: &Instruction) -> Option<u32> {
    let is_near = matches!(
        instruction.flow_control(),
        FlowControl::Call | FlowControl::UnconditionalBranch
    );
    let place = is_near.then(|| instruction.near_branch_target())?;
    let address = match program.header.kind {
        Kind::Bits32 => (place as u32).wrapping_sub(program.header.image_base as u32),
        Kind::Bits64 => place
            .wrapping_sub(program.header.image_base)
            .try_into()
            .ok()?,
    };
    program.code.function_at(address).map(|_| address)
}

fn called_as_main(program: &Program, instructions: &[Instruction]) -> Option<u32> {
    let calls: Vec<usize> = (0..instructions.len())
        .filter(|&place| is_call(&instructions[place]))
        .collect();
    // Since 2015, the code from Microsoft asks right after `main` whether this is a .NET program.
    for two in calls.windows(2) {
        let next = target(program, &instructions[two[1]]);
        if next.is_some_and(|next| asks_for_dotnet(program, next)) {
            return target(program, &instructions[two[0]]);
        }
    }
    // Others give the result of `main` to `exit`.
    for two in calls.windows(2) {
        let between = &instructions[two[0] + 1..two[1]];
        let keeps_result = between.iter().any(|instruction| {
            matches!(instruction.mnemonic(), Mnemonic::Mov | Mnemonic::Push)
                && (0..instruction.op_count()).any(|operand| {
                    instruction.op_kind(operand) == OpKind::Register
                        && instruction.op_register(operand) == Register::EAX
                        && (operand > 0 || instruction.mnemonic() == Mnemonic::Push)
                })
        });
        if keeps_result
            && between.len() < MOST_STEPS_TO_EXIT
            && is_exit(program, &instructions[two[1]])
            && let Some(main) = target(program, &instructions[two[0]])
        {
            return Some(main);
        }
    }
    None
}

/// Programs for Cygwin and MSYS give the address of `main` to a small function. It hands over to
/// the library of Cygwin, which calls `main`.
fn given_to_cygwin(program: &Program, instructions: &[Instruction]) -> Option<u32> {
    let place = instructions.iter().position(is_call)?;
    let starter = program
        .code
        .function_at(target(program, &instructions[place])?)?;
    let calls = program.code.references_from(starter.start, starter.end);
    let mut calls = calls.iter().filter(|r| r.kind == ReferenceKind::Call);
    // `_dll_crt0`, or `dll_crt0__FP11per_process` in older programs.
    let is_cygwin = calls.any(|call| {
        let name = program.name_of(call.to);
        name.is_some_and(|name| name.contains("dll_crt0"))
    });
    if !is_cygwin {
        return None;
    }
    let first = program.code.function_at(program.header.start_address)?;
    let references = program.code.references_from(first.start, first.end);
    let mut given = references.iter().filter(|reference| {
        let function = program.code.function_at(reference.to);
        reference.kind == ReferenceKind::Address
            && function.is_some_and(|function| function.start == reference.to)
    });
    given.next().map(|reference| reference.to)
}

/// Programs for Linux start with a small function that gives the address of `main` to the C library
/// as the first argument. The library of musl has one more function in between.
fn given_to_library(program: &Program, first: Function) -> Option<u32> {
    let mut function = first;
    for _ in 0..2 {
        let instructions = read(program, function);
        let place = instructions.iter().position(|instruction| {
            is_call(instruction)
                || instruction.flow_control() == FlowControl::UnconditionalBranch
                || instruction.flow_control() == FlowControl::IndirectBranch
        })?;
        let mut before = instructions[..place].iter().rev();
        let argument = before.find(|instruction| match program.header.kind {
            Kind::Bits32 => instruction.mnemonic() == Mnemonic::Push,
            Kind::Bits64 => {
                instruction.op0_kind() == OpKind::Register
                    && instruction.op0_register().full_register() == Register::RDI
            }
        });
        let header = &program.header;
        let address = argument.and_then(|instruction| {
            let place = match instruction.op_kind(instruction.op_count().checked_sub(1)?) {
                OpKind::Memory if instruction.mnemonic() == Mnemonic::Lea => {
                    instruction.memory_displacement64()
                }
                // Programs with a fixed place have the address itself.
                OpKind::Immediate32to64 | OpKind::Immediate64 => instruction.immediate(1),
                OpKind::Immediate32 => instruction.immediate32().into(),
                _ => return None,
            };
            u32::try_from(place.checked_sub(header.image_base)?).ok()
        });
        let main = address.and_then(|address| {
            let function = program.code.function_at(address)?;
            (function.start == address).then_some(address)
        });
        if main.is_some() {
            return main;
        }
        let next = target(program, &instructions[place])?;
        function = program.code.function_at(next)?;
    }
    None
}

fn is_exit(program: &Program, instruction: &Instruction) -> bool {
    let header = &program.header;
    let mut targets = super::code::targets(instruction, header.image_base, header.kind);
    let name = targets
        .next()
        .and_then(|(address, _)| program.name_of(address));
    name.is_some_and(|name| matches!(name.as_str(), "exit" | "_exit" | "ExitProcess"))
}

/// A small function that reads the header of its own file, after it asked Windows where that is.
fn asks_for_dotnet(program: &Program, address: u32) -> bool {
    let Some(function) = program.code.function_at(address) else {
        return false;
    };
    if function.start != address || function.end - function.start > 0x100 {
        return false;
    }
    let instructions = read(program, function);
    let has = |number: u64| {
        instructions.iter().any(|instruction| {
            let count = instruction.op_count();
            count == 2
                && !matches!(
                    instruction.op1_kind(),
                    OpKind::Register | OpKind::Memory | OpKind::NearBranch32 | OpKind::NearBranch64
                )
                && instruction.immediate(1) & 0xFFFF_FFFF == number
        })
    };
    let references = program.code.references_from(function.start, function.end);
    let mut calls = references
        .iter()
        .filter(|reference| reference.kind == ReferenceKind::Call);
    let asks = calls.any(|call| {
        let name = program.name_of(call.to);
        name.is_some_and(|name| name.starts_with("GetModuleHandle"))
    });
    asks && has(MZ) && has(PE)
}

/// In Rust programs `main` is again code of the compiler. It only hands over the real one.
fn rust_main(program: &Program, main: u32) -> Option<u32> {
    let function = program.code.function_at(main)?;
    if function.end - function.start > 0x80 || !is_rust(program) {
        return None;
    }
    let references = program.code.references_from(function.start, function.end);
    let mut handed_over = references.iter().filter(|reference| {
        let target = program.code.function_at(reference.to);
        reference.kind == ReferenceKind::Address && target.is_some_and(|t| t.start == reference.to)
    });
    match (handed_over.next(), handed_over.next()) {
        (Some(only), None) => Some(only.to),
        _ => None,
    }
}

/// The library of Rust leaves the names of its files in every program.
fn is_rust(program: &Program) -> bool {
    let mut texts = program.texts.iter();
    texts.any(|text| {
        let text = text.read(&program.bytes, 2000);
        text.contains("/rustc/")
            || text.contains("library\\std\\src")
            || text.contains("library/std/src")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::code::testing::code_file;

    /// call 1110; then what follows, and a function at 1110.
    fn program(after: &[u8], more: &[u8]) -> Program {
        let mut code = vec![0xE8, 0x0B, 0, 0, 0];
        code.extend(after);
        code.resize(0x10, 0xCC);
        code.push(0xC3);
        code.resize(0x20, 0xCC);
        code.extend(more);
        code.resize(0x100, 0xCC);
        Program::read(code_file(Kind::Bits64, &code)).unwrap()
    }

    #[test]
    fn main_is_called_before_the_question_for_dotnet() {
        let after = [
            0x89, 0xC3, // mov ebx, eax
            0xE8, 0x14, 0, 0, 0, // call 1120
            0xC3,
        ];
        let question = [
            0xFF, 0x15, 0x5A, 0xFF, 0xFF, 0xFF, // call [first import]
            0xB9, 0x4D, 0x5A, 0, 0, // mov ecx, 5A4D
            0x81, 0x38, 0x50, 0x45, 0, 0, // cmp dword ptr [rax], 4550
            0xC3,
        ];
        let mut program = program(&after, &question);
        assert_eq!(find_main(&program, None), None);
        program.set_name(0x1080, Some("GetModuleHandleW".to_string()));
        assert_eq!(find_main(&program, None), Some(0x1110));
    }

    #[test]
    fn main_is_given_to_the_library_of_cygwin() {
        let mut code = vec![
            0x48, 0x8D, 0x0D, 0x19, 0, 0, 0, // 1100: lea rcx, [1120]
            0xE8, 0x04, 0, 0, 0, // 1107: call 1110
            0xC3, 0xCC, 0xCC, 0xCC, // 110C: ret
            0xFF, 0x15, 0x6A, 0xFF, 0xFF, 0xFF, // 1110: call [first import]
            0xC3,
        ];
        code.resize(0x20, 0xCC);
        code.extend([0x53, 0x5B, 0xC3]); // 1120: push rbx; pop rbx; ret
        code.resize(0x100, 0xCC);
        let mut program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        assert_eq!(find_main(&program, None), None);
        program.set_name(0x1080, Some("_dll_crt0".to_string()));
        assert_eq!(find_main(&program, None), Some(0x1120));
    }

    #[test]
    fn main_gives_its_result_to_exit() {
        let after = [
            0x89, 0xC1, // mov ecx, eax
            0xFF, 0x15, 0x73, 0xFF, 0xFF, 0xFF, // call [first import]
        ];
        let mut program = program(&after, &[]);
        assert_eq!(find_main(&program, None), None);
        program.set_name(0x1080, Some("exit".to_string()));
        assert_eq!(find_main(&program, None), Some(0x1110));
    }
}
