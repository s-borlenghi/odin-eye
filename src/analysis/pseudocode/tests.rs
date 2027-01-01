use std::collections::HashMap;

use super::flow::{ARGUMENTS, Flow};
use super::lift::{Action, Block, lift};
use super::structure::{Ways, reached};
use super::value::*;
use super::*;
use crate::analysis::code::testing::code_file;
use crate::pe::Kind;

fn rust(kind: Kind, code: &[u8]) -> Vec<String> {
    rust_with(kind, code, "Open")
}

/// `import`: the name of the function that is called from another file.
fn rust_with(kind: Kind, code: &[u8], import: &str) -> Vec<String> {
    let mut program = Program::read(code_file(kind, code)).unwrap();
    program.set_name(0x1080, Some(import.to_string()));
    let lines = write_rust(&program, program.code.functions[0]);
    let lines = lines.iter();
    lines
        .map(|line| format!("{}{}", "  ".repeat(line.depth), line.text))
        .collect()
}

#[test]
fn puts_calculations_calls_and_conditions_together() {
    let code = [
        0x53, // push rbx
        0x48, 0x83, 0xEC, 0x20, // sub rsp, 20
        0xB9, 5, 0, 0, 0, // mov ecx, 5
        0xFF, 0x15, 0x70, 0xFF, 0xFF, 0xFF, // call [first import]
        0x8D, 0x58, 0x02, // lea ebx, [rax+2]
        0x85, 0xC0, // test eax, eax
        0x74, 0x04, // je over the next one
        0x89, 0x5C, 0x24, 0x08, // mov [rsp+8], ebx
        0x31, 0xC0, // xor eax, eax
        0x48, 0x83, 0xC4, 0x20, // add rsp, 20
        0x5B, 0xC3, // pop rbx; ret
    ];
    assert_eq!(
        rust(Kind::Bits64, &code),
        [
            "fn start() {",
            "  rax = Open(5);",
            "  ebx = eax + 2;",
            "  if eax != 0 {",
            "    local_20 = ebx;",
            "  }",
            "  return 0;",
            "}"
        ]
    );
}

#[test]
fn writes_loops_with_signed_conditions() {
    let code = [
        0x31, 0xC0, // xor eax, eax
        0x01, 0xC8, // add eax, ecx
        0xFF, 0xC9, // dec ecx
        0x83, 0xF9, 0xFF, // cmp ecx, -1
        0x7F, 0xF7, // jg to the add
        0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits64, &code),
        [
            "fn start(rcx) {",
            "  eax = 0;",
            "  loop {",
            "    eax += ecx;",
            "    ecx -= 1;",
            "    if (ecx as i32) <= -1 {",
            "      break;",
            "    }",
            "  }",
            "  return rax;",
            "}"
        ]
    );
}

#[test]
fn a_question_at_the_start_makes_a_while_loop() {
    let code = [
        0x31, 0xC0, // xor eax, eax
        0x39, 0xC8, // 1102: cmp eax, ecx
        0x73, 0x04, // jae to the ret
        0xFF, 0xC0, // inc eax
        0xEB, 0xF8, // jmp 1102
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[2..5], ["  while eax < ecx {", "    eax += 1;", "  }"]);
}

#[test]
fn a_question_keeps_its_answer_if_values_change() {
    // sub decides with the values from before.
    let code = [
        0x29, 0xC8, // sub eax, ecx
        0x72, 0x02, // jb over the next one
        0xFF, 0xC0, // inc eax
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[1], "  let is_1102 = eax < ecx;");
    assert_eq!(lines[2], "  eax -= ecx;");
    assert_eq!(lines[3], "  if !is_1102 {");
}

#[test]
fn a_comparison_can_serve_two_blocks() {
    let code = [
        0x83, 0xF9, 5, // cmp ecx, 5
        0x74, 0x03, // je to the first ret
        0x7F, 0x02, // jg to the second one
        0x90, 0xC3, 0xFF, 0xC0, 0xC3,
    ];
    let text = rust(Kind::Bits64, &code).join("\n");
    assert!(
        text.contains("ecx == 5") || text.contains("ecx != 5"),
        "{text}"
    );
    assert!(
        text.contains("ecx as i32 > 5") || text.contains("(ecx as i32) <= 5"),
        "{text}"
    );
}

#[test]
fn arguments_of_32_bit_programs_come_from_the_stack() {
    let code = [
        0x55, 0x8B, 0xEC, // push ebp; mov ebp, esp
        0x6A, 0x07, // push 7
        0xFF, 0x75, 0x08, // push [ebp+8]
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // call [first import]
        0x5D, 0xC3, // pop ebp; ret
    ];
    assert_eq!(
        rust(Kind::Bits32, &code),
        ["fn start(arg_4) {", "  return Open(arg_4, 7);", "}"]
    );
}

#[test]
fn unknown_instructions_stay_as_they_are() {
    let lines = rust(Kind::Bits64, &[0x0F, 0xA2, 0xC3]);
    assert_eq!(lines[1], "  asm!(\"cpuid\");");
}

/// Simple invented numbers, the same in each run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, most: u64) -> u64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % most
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len() as u64) as usize]
    }
}

#[test]
fn any_code_can_be_written() {
    let mut numbers = Numbers(9);
    for _ in 0..400 {
        let code: Vec<u8> = (0..0x100).map(|_| numbers.below(256) as u8).collect();
        for kind in [Kind::Bits32, Kind::Bits64] {
            let program = Program::read(code_file(kind, &code)).unwrap();
            for function in &program.code.functions {
                assert!(write_rust(&program, *function).len() >= 2);
            }
        }
    }
}

/// A processor for calculations, with invented memory.
struct Machine {
    registers: [u128; 64],
    flags: HashMap<u32, u128>,
    memory: HashMap<u64, u8>,
    calls: u64,
    /// Everything that can be seen from outside: address of the step, and values.
    seen: Vec<(u32, Vec<u128>)>,
}

fn mix(number: u64) -> u64 {
    let number = (number ^ number >> 31).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    number ^ number >> 29
}

impl Machine {
    fn new(seed: u64) -> Self {
        let mut registers = [0; 64];
        for (place, value) in registers.iter_mut().enumerate() {
            // Small numbers, so that addresses meet and questions have both answers.
            let number = mix(seed + place as u64 * 77);
            *value = u128::from(if number & 3 == 0 { number } else { number % 40 });
        }
        registers[RSP as usize] = 0x10_0000;
        Machine {
            registers,
            flags: HashMap::new(),
            memory: HashMap::new(),
            calls: 0,
            seen: Vec::new(),
        }
    }

    fn ask(&self, value: &Value) -> u128 {
        let narrow = |size: u8, number: u128| match size {
            16 => number,
            _ => number & u128::from(mask(size)),
        };
        let result = match value {
            Value::Number(number) => u128::from(*number),
            Value::Variable(Variable::Register(place)) => self.registers[*place as usize],
            Value::Variable(Variable::Flag(asker)) => self.flags[asker],
            Value::Stack(place) => u128::from(0x10_0000_u64.wrapping_add_signed(*place)),
            Value::Read { size, place } => {
                let place = self.ask(place) as u64;
                (0..u64::from(*size)).fold(0, |sum, byte| {
                    let place = place.wrapping_add(byte);
                    let there = self.memory.get(&place).copied();
                    let there = there.unwrap_or(mix(place ^ self.calls << 40) as u8);
                    sum | u128::from(there) << (byte * 8)
                })
            }
            Value::Cut { size, value } => narrow(*size, self.ask(value)),
            Value::Signed { from, to, value } => narrow(
                *to,
                u128::from(signed(*from, self.ask(value) as u64) as u64),
            ),
            Value::Insert {
                shift,
                size,
                whole,
                value,
            } => {
                let hole = u128::from(mask(*size)) << shift;
                self.ask(whole) & !hole | self.ask(value) << shift & hole
            }
            Value::Pair {
                operation,
                size,
                a,
                b,
            } => {
                let (a, b) = (self.ask(a), self.ask(b));
                assert!(
                    a <= mask(*size).into() && b <= mask(*size).into(),
                    "{value:?}"
                );
                operation.calculate(*size, a as u64, b as u64).into()
            }
            Value::Choose(parts) => {
                let place = if self.ask(&parts[0]) != 0 { 1 } else { 2 };
                self.ask(&parts[place])
            }
            Value::Unknown(text) => u128::from(text.len() as u64 & 1),
        };
        assert!(
            value.size() == 16 || result <= mask(value.size()).into(),
            "{value:?}"
        );
        result
    }

    /// Changes registers like a function would that is not known.
    fn disturb(&mut self, places: u64, seed: u64) {
        for place in (0..34).filter(|place| places >> place & 1 == 1) {
            self.registers[place] = u128::from(mix(seed + place as u64) % 50);
        }
    }

    fn run(&mut self, blocks: &[Block], ways: &[Ways]) {
        let mut block = 0;
        for _ in 0..60 {
            for step in &blocks[block].steps {
                let address = step.address;
                match &step.action {
                    Action::Set(Variable::Register(place), value) => {
                        self.registers[*place as usize] = self.ask(value);
                    }
                    Action::Set(Variable::Flag(asker), value) => {
                        self.flags.insert(*asker, self.ask(value));
                    }
                    Action::Write { size, place, value } => {
                        let (place, value) = (self.ask(place), self.ask(value));
                        for byte in 0..*size {
                            let there = (place as u64).wrapping_add(byte.into());
                            self.memory.insert(there, (value >> (byte * 8)) as u8);
                        }
                        self.seen.push((address, vec![place, value]));
                    }
                    Action::Call {
                        target,
                        arguments,
                        keeps_all,
                        ..
                    } => {
                        let mut values: Vec<u128> = arguments.iter().map(|a| self.ask(a)).collect();
                        if let lift::Target::Value(value) = target {
                            values.push(self.ask(value));
                        }
                        self.seen.push((address, values));
                        self.calls += 1;
                        if !keeps_all {
                            // rax, rcx, rdx, r8 to r11, xmm0 to xmm5
                            self.disturb(0x3F_0F07, self.calls * 1000);
                        }
                    }
                    Action::Return(value) => {
                        self.seen.push((address, vec![self.ask(value)]));
                        return;
                    }
                    Action::LeaveIf(question, _) => {
                        self.seen.push((address, vec![self.ask(question)]));
                    }
                    Action::Jump(value) => {
                        self.seen.push((address, vec![self.ask(value)]));
                        return;
                    }
                    Action::Raw {
                        reads,
                        writes,
                        changes_memory,
                        ..
                    } => {
                        let read = (0..34).filter(|place| reads >> place & 1 == 1);
                        let values = read.map(|place| self.registers[place]).collect();
                        self.seen.push((address, values));
                        self.calls += u64::from(*changes_memory);
                        self.disturb(*writes, address.into());
                    }
                    Action::Push(_) | Action::Pop(_) => unreachable!("only in 32-bit programs"),
                }
            }
            let answer = blocks[block]
                .question
                .as_ref()
                .map(|question| self.ask(question));
            block = match (&ways[block][..], answer) {
                ([], _) => return,
                ([next], _) => *next,
                ([yes, no, ..], answer) => {
                    if answer != Some(0) {
                        *yes
                    } else {
                        *no
                    }
                }
            };
        }
    }
}

/// Invented code from common instructions, with jumps to near places.
fn invent_code(numbers: &mut Numbers) -> Vec<u8> {
    let mut code = Vec::new();
    while code.len() < 0xE0 {
        // Register to register, or to the memory where a register points, with a short distance.
        let shape = *numbers.pick(&[0xC0, 0xC0, 0xC0, 0x40]);
        let mut operands = shape | numbers.below(0x40) as u8;
        if shape == 0x40 && operands & 7 == 4 {
            operands += 1;
        }
        let distance = (shape == 0x40).then(|| numbers.below(0x30) as u8);
        let near = numbers.below(24) as u8;
        let wide = numbers.below(16) as u8 | 0x40;
        let short = numbers.below(16) as u8;
        // The stack pointer only changes in ways that compilers use.
        let is_stack = operands & 7 == 4 || operands >> 3 & 7 == 4;
        match numbers.below(16) {
            _ if is_stack => {}
            0..6 => {
                let opcodes = [
                    0x01, 0x03, 0x29, 0x2B, 0x31, 0x21, 0x09, 0x39, 0x3B, 0x85, 0x89, 0x8B, 0x88,
                    0x8A, 0x38, 0x00, 0x63, 0x19, 0x11, 0x87,
                ];
                code.extend([wide, *numbers.pick(&opcodes), operands]);
                code.extend(distance);
            }
            6 => {
                // An operation with a small number; `/7` is cmp.
                code.extend([wide, 0x83, operands]);
                code.extend(distance);
                code.push(numbers.below(256) as u8);
            }
            7 => {
                code.extend([wide, 0xC1, operands]);
                code.extend(distance);
                code.push(numbers.below(70) as u8);
            }
            8 => {
                let opcodes = [
                    0xB6,
                    0xB7,
                    0xBE,
                    0xBF,
                    0xAF,
                    0x40 + short,
                    0x90 + short,
                    0xA3,
                    0xAB,
                ];
                code.extend([wide, 0x0F, *numbers.pick(&opcodes), operands]);
                code.extend(distance);
            }
            9 => code.extend([0x48, 0x89, 0x44 | (operands & 0x38), 0x24, near]),
            10 => code.extend([0x48, 0x8B, 0x44 | (operands & 0x18), 0x24, near]),
            11 => code.extend([0x48, 0x8D, 0x44 | (operands & 0x18), 0x24, near]),
            12 => code.extend([0x70 + short, near.wrapping_sub(12)]),
            13 => code.extend([0x99, 0xF7, *numbers.pick(&[0xF9, 0xE1, 0xEB, 0xE6])]),
            14 => code.extend([0xFF, 0xD0]),
            _ => code.extend([wide, 0xF7, 0xD0 | (operands & 0x0F)]),
        }
    }
    code.push(0xC3);
    code
}

/// The shorter steps must do the same as the ones that come straight from the instructions.
#[test]
fn simple_code_does_the_same_as_before() {
    let mut numbers = Numbers(5);
    let (mut events, mut before, mut after) = (0, 0, 0);
    for round in 0..3_000 {
        let program = Program::read(code_file(Kind::Bits64, &invent_code(&mut numbers))).unwrap();
        let listing = list_function(&program, program.code.functions[0]);
        let blocks = lift(&program, &listing);
        let ways: Vec<Ways> = listing
            .blocks
            .iter()
            .map(|block| block.ways.iter().map(|way| way.to).collect())
            .collect();
        let order = reached(&ways);
        let mut flow = Flow {
            blocks: blocks.clone(),
            ways: &ways,
            order: &order,
            is_64_bit: true,
        };
        flow.simplify();
        let count = |blocks: &[Block]| order.iter().map(|&b| blocks[b].steps.len()).sum::<usize>();
        before += count(&blocks);
        after += count(&flow.blocks);

        for seed in 0..6 {
            let mut plain = Machine::new(round * 100 + seed);
            let mut short = Machine::new(round * 100 + seed);
            plain.run(&blocks, &ways);
            short.run(&flow.blocks, &ways);
            // Saved registers are left out on purpose, and arguments are only guessed later.
            let kept: Vec<u32> = flow
                .blocks
                .iter()
                .flat_map(|b| &b.steps)
                .map(|s| s.address)
                .collect();
            let is_kept = |seen: &&(u32, Vec<u128>)| kept.contains(&seen.0);
            let plain: Vec<_> = plain.seen.iter().filter(is_kept).collect();
            assert_eq!(plain.len(), short.seen.len());
            for (plain, short) in plain.iter().zip(&short.seen) {
                assert_eq!(plain.0, short.0);
                let (long, short) = (&plain.1, &short.1);
                assert!(
                    short.ends_with(long),
                    "round {round}, {:#x}: {long:?} {short:?}",
                    plain.0
                );
            }
            events += plain.len();
        }
    }
    assert!(events > 50_000, "{events}");
    assert!(after < before * 9 / 10, "{after} of {before}");
    assert_eq!(ARGUMENTS.len(), 4);
}

#[test]
fn the_fifth_argument_stands_on_the_stack() {
    let code = [
        0x48, 0x83, 0xEC, 0x38, // sub rsp, 38
        0x45, 0x31, 0xC9, // xor r9d, r9d
        0xC7, 0x44, 0x24, 0x20, 7, 0, 0, 0, // mov dword [rsp+20], 7
        0xFF, 0x15, 0x6B, 0xFF, 0xFF, 0xFF, // call [first import]
        0x48, 0x83, 0xC4, 0x38, 0xC3, // add rsp, 38; ret
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[1..], ["  return Open(rcx, rdx, r8, 0, 7);", "}"]);
}

#[test]
fn neg_and_sbb_make_all_ones_unless_the_value_is_zero() {
    let code = [
        0xF7, 0xD9, // neg ecx
        0x1B, 0xC0, // sbb eax, eax
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(
        lines[1..3],
        ["  ecx = 0 - ecx;", "  return 0 - (ecx != 0) as u32;"]
    );
}

#[test]
fn a_switch_shows_its_numbers() {
    let mut code = vec![
        0x8B, 0x44, 0x24, 0x04, // 1100: mov eax, [esp+4]
        0x83, 0xF8, 0x02, // 1104: cmp eax, 2
        0x77, 0x07, // 1107: ja 1110
        0xFF, 0x24, 0x85, 0x20, 0x11, 0x40, 0, // 1109: jmp [eax*4+401120]
        0x31, 0xC0, 0xC3, // 1110: xor eax, eax; ret
        0xB0, 0x07, 0xC3, // 1113: mov al, 7; ret
        0x89, 0xC8, 0xC3, // 1116: mov eax, ecx; ret
    ];
    code.resize(0x20, 0xCC);
    for target in [0x40_1113_u32, 0x40_1116, 0x40_1113] {
        code.extend(target.to_le_bytes());
    }
    code.resize(0x100, 0xCC);
    let lines = rust(Kind::Bits32, &code);
    let has = |text: &str| assert!(lines.iter().any(|l| l.trim() == text), "{lines:#?}");
    has("match eax {");
    has("0 | 2 => {");
    has("1 => {");
}

#[test]
fn a_saved_register_is_no_argument() {
    // test eax, eax; je 1110; push esi; push 7; call [first import]; pop esi; ret; 1110: ret
    let code = [
        0x85, 0xC0, 0x74, 0x0C, 0x56, 0x6A, 0x07, 0xFF, 0x15, 0x80, 0x10, 0x40, 0x00, 0x5E, 0xC3,
        0xCC, 0xC3,
    ];
    let lines = rust(Kind::Bits32, &code);
    assert!(lines.iter().any(|l| l.contains("Open(7)")), "{lines:#?}");
}

#[test]
fn known_functions_get_as_many_arguments_as_they_take() {
    let code = [
        0x31, 0xD2, // xor edx, edx
        0xFF, 0x15, 0x78, 0xFF, 0xFF, 0xFF, // call [first import]
        0xC3,
    ];
    let lines = rust_with(Kind::Bits64, &code, "Sleep");
    assert_eq!(lines, ["fn start(rcx) {", "  return Sleep(rcx);", "}"]);
    let lines = rust(Kind::Bits64, &code);
    assert!(lines[1].ends_with("Open(rcx, 0);"), "{lines:#?}");
}

#[test]
fn what_was_pushed_for_a_later_call_waits_for_it() {
    let code = [
        0x6A, 0x07, // push 7
        0x6A, 0x05, // push 5
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // call [first import]
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // call [first import]
        0xC3,
    ];
    let lines = rust_with(Kind::Bits32, &code, "Sleep");
    assert_eq!(lines[1..], ["  Sleep(5);", "  return Sleep(7);", "}"]);
}

#[test]
fn the_stack_is_known_after_a_function_removed_its_arguments() {
    let code = [
        0x6A, 0x07, // 1100: push 7
        0xE8, 0x09, 0, 0, 0, // 1102: call 1110
        0x8B, 0x44, 0x24, 0x04, // 1107: mov eax, [esp+4]
        0xC3, // 110B: ret
        0xCC, 0xCC, 0xCC, 0xCC, // 110C
        0xC2, 0x04, 0x00, // 1110: ret 4
    ];
    let lines = rust(Kind::Bits32, &code);
    assert_eq!(lines[0], "fn start(arg_4) {");
    assert!(lines[1].ends_with("(7);"), "{lines:#?}");
    assert_eq!(lines[2], "  return arg_4;");
}

#[test]
fn what_an_unknown_function_removes_must_fit_to_the_return() {
    let call = [0x6A, 0x07, 0xFF, 0x15, 0x80, 0x10, 0x40, 0]; // push 7; call [first import]
    let fits = [&call[..], &[0x8B, 0x44, 0x24, 0x04, 0xC3]].concat(); // mov eax, [esp+4]; ret
    assert_eq!(rust(Kind::Bits32, &fits)[2], "  return arg_4;");

    // mov eax, [esp+4]; add esp, 4; ret
    let differs = [&call[..], &[0x8B, 0x44, 0x24, 0x04, 0x83, 0xC4, 0x04, 0xC3]].concat();
    let lines = rust(Kind::Bits32, &differs);
    assert!(lines[2].contains("esp + 4"), "{lines:#?}");
}

#[test]
fn helpers_that_prepare_the_stack_are_understood() {
    let code = [
        0x6A, 0x08, // 1100: push 8
        0xE8, 0x09, 0, 0, 0, // 1102: call 1110
        0x8B, 0x45, 0x08, // 1107: mov eax, [ebp+8]
        0xC9, 0xC3, // 110A: leave; ret
        0xCC, 0xCC, 0xCC, 0xCC, // 110C
        0x50, // 1110: push eax
        0x8D, 0x44, 0x24, 0x08, // 1111: lea eax, [esp+8]
        0x2B, 0x64, 0x24, 0x08, // 1115: sub esp, [esp+8]
        0x89, 0x28, // 1119: mov [eax], ebp
        0x8B, 0xE8, // 111B: mov ebp, eax
        0xC3, // 111D: ret
    ];
    let lines = rust(Kind::Bits32, &code);
    assert_eq!(lines[0], "fn start(arg_4) {", "{lines:#?}");
    assert!(lines.contains(&"  return arg_4;".to_string()), "{lines:#?}");
}
