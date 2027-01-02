//! Finds `main`: where the code of the author starts.
//!
//! The start address of a program leads to code that the compiler added. It prepares everything,
//! calls `main` and then ends the program. Without names, `main` is found by what stands around
//! its call. If that is not certain, there is no answer: a wrong one would mislead.

use iced_x86::{FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::Program;
use super::arm::{self, Way};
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
        let main = match program.has_arm_code() {
            true => given_on_arm(program, first)?,
            false => given_to_library(program, first)?,
        };
        return Some(rust_main(program, main).unwrap_or(main));
    }
    if program.has_arm_code() {
        return called_on_arm(program, first);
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
    name.is_some_and(|name| ends(&name))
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
        // `mov w8, 5A4D`
        let mut words = arm_words(program, function);
        if program.has_arm_code() {
            return words.any(|(_, word)| {
                arm::bits(word, 23, 8) == 0xA5 && u64::from(arm::bits(word, 5, 16)) == number
            });
        }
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

/// The instructions of a function for ARM, with their addresses.
fn arm_words(program: &Program, function: Function) -> impl Iterator<Item = (u32, u32)> {
    let end = function.start.saturating_add(LONGEST_START);
    let addresses = (function.start..function.end.min(end)).step_by(arm::SIZE as usize);
    addresses.filter_map(|address| Some((address, arm::word_at(program, address)?)))
}

/// The function that an instruction refers to, also through a place that holds its address.
fn function_from(program: &Program, address: u32) -> Option<u32> {
    let references = program.code.references_from(address, address + arm::SIZE);
    references.iter().find_map(|reference| {
        let place = program.pointers.get(&reference.to);
        let place = *place.unwrap_or(&reference.to);
        let function = program.code.function_at(place)?;
        (function.start == place).then_some(place)
    })
}

fn leads_inside(program: &Program, address: u32, function: Function) -> bool {
    let mut targets = program.code.jumps_from(address);
    targets.any(|to| to > address && to < function.end)
}

/// The same as `given_to_library` for ARM: the first argument is in `x0`.
fn given_on_arm(program: &Program, first: Function) -> Option<u32> {
    let mut function = first;
    for _ in 0..2 {
        let mut given = None;
        let mut next = None;
        for (address, word) in arm_words(program, function) {
            match arm::way(word, 0) {
                // Sometimes the function jumps over nothing first.
                Way::Jump(_) if leads_inside(program, address, function) => {}
                Way::Call(_) | Way::Jump(_) => {
                    next = function_from(program, address);
                    break;
                }
                Way::Next if arm::register_at(word, 0) == 0 => {
                    given = function_from(program, address).or(given);
                }
                _ => {}
            }
        }
        if given.is_some() {
            return given;
        }
        function = program.code.function_at(next?)?;
    }
    None
}

/// The same as `called_as_main` for ARM, in the first two levels of functions.
fn called_on_arm(program: &Program, first: Function) -> Option<u32> {
    let mut candidates = vec![first];
    let mut place = 0;
    while let Some(&function) = candidates.get(place) {
        place += 1;
        let words: Vec<(u32, u32)> = arm_words(program, function).collect();
        let calls: Vec<usize> = (0..words.len())
            .filter(|&place| arm::way(words[place].1, 0).is_call())
            .collect();
        let target = |place: usize| function_from(program, words[place].0);
        for two in calls.windows(2) {
            if target(two[1]).is_some_and(|next| asks_for_dotnet(program, next)) {
                return target(two[0]);
            }
        }
        for two in calls.windows(2) {
            // The result stays in `w0`, or is copied from there.
            let mut between = words[two[0] + 1..two[1]].iter();
            let keeps_result = two[1] - two[0] == 1
                || between.any(|(_, word)| matches!(word & 0xFFFF_FFE0, 0x2A00_03E0 | 0xAA00_03E0));
            let references = program
                .code
                .references_from(words[two[1]].0, words[two[1]].0 + arm::SIZE);
            let mut names = references.iter().filter_map(|r| program.name_of(r.to));
            if keeps_result && two[1] - two[0] <= MOST_STEPS_TO_EXIT && names.any(|n| ends(&n)) {
                return target(two[0]);
            }
        }
        if function != first {
            continue;
        }
        for (address, word) in words {
            if matches!(arm::way(word, 0), Way::Call(_) | Way::Jump(_))
                && let Some(to) = function_from(program, address)
                && let Some(function) = program.code.function_at(to)
                && candidates.len() < MOST_CANDIDATES
                && !candidates.contains(&function)
            {
                candidates.push(function);
            }
        }
    }
    None
}

/// The name of a function that ends the program.
fn ends(name: &str) -> bool {
    matches!(name, "exit" | "_exit" | "ExitProcess")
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
    use crate::analysis::code::testing::{arm_file, code_file};
    use crate::elf::testing::small_arm_elf;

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

    #[test]
    fn main_on_arm_gives_its_result_to_exit() {
        let code = [
            0x9400_0006, // bl 1f
            0x2A00_03F3, // mov w19, w0
            0x9000_0008, // adrp x8, slot
            0xF940_4108, // ldr x8, [x8, :lo12:slot]
            0xD63F_0100, // blr x8
            0xD65F_03C0, // ret
            0x5280_00E0, // mov w0, 7
            0xD65F_03C0, // ret
        ];
        let mut program = Program::read(arm_file(&code)).unwrap();
        assert_eq!(find_main(&program, None), None);
        program.set_name(0x1080, Some("exit".to_string()));
        assert_eq!(find_main(&program, None), Some(0x1118));
    }

    #[test]
    fn main_on_arm_is_called_before_the_question_for_dotnet() {
        let code = [
            0x9400_0005, // bl 1f
            0x2A00_03F3, // mov w19, w0
            0x9400_0005, // bl 2f
            0x2A13_03E0, // mov w0, w19
            0xD65F_03C0, // ret
            0x5280_00E0, // mov w0, 7
            0xD65F_03C0, // ret
            0xA9BF_7BFD, // stp x29, x30, [sp, -16]!
            0x9000_0008, // adrp x8, slot
            0xF940_4108, // ldr x8, [x8, :lo12:slot]
            0xD280_0000, // mov x0, 0
            0xD63F_0100, // blr x8
            0x528B_49A9, // mov w9, 0x5a4d
            0x7940_000A, // ldrh w10, [x0]
            0x6B09_015F, // cmp w10, w9
            0x5288_AA09, // mov w9, 0x4550
            0x1A9F_17E0, // cset w0, eq
            0xA8C1_7BFD, // ldp x29, x30, [sp], 16
            0xD65F_03C0, // ret
        ];
        let mut program = Program::read(arm_file(&code)).unwrap();
        assert_eq!(find_main(&program, None), None);
        program.set_name(0x1080, Some("GetModuleHandleW".to_string()));
        assert_eq!(find_main(&program, None), Some(0x1114));
    }

    #[test]
    fn main_on_arm_is_given_to_the_library() {
        let mut code = vec![
            0x9000_0000, // adrp x0, main
            0x9101_0000, // add x0, x0, :lo12:main
            0x9400_00FE, // bl stub
            0xD65F_03C0, // ret
        ];
        code.resize(16, 0xD503_201F);
        code.extend([0x5280_00E0, 0xD65F_03C0]); // 1040: mov w0, 7; ret
        let program = Program::read(small_arm_elf(&code)).unwrap();
        // The list of names calls 1020 `main`, but here only the start counts.
        assert_eq!(find_main(&program, None), Some(0x1040));
        let stub = program.code.function_at(0x1400).unwrap();
        assert_eq!(program.name_of(stub.start).as_deref(), Some("Open"));
    }
}
