use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use super::flow::Flow;
use super::lift::{Action, Block, Step, lift};
use super::rules::Rules;
use super::stack::Stack;
use super::structure::{Ways, reached};
use super::value::*;
use super::variables::{QUESTION, Variables};
use super::*;
use crate::analysis::code::testing::{arm_file, code_file};
use crate::elf::testing::small_elf;
use crate::pe::{Format, Kind};

fn rust(kind: Kind, code: &[u8]) -> Vec<String> {
    rust_with(kind, code, "Open")
}

/// `import`: the name of the function that is called from another file.
fn rust_with(kind: Kind, code: &[u8], import: &str) -> Vec<String> {
    let mut program = Program::read(code_file(kind, code)).unwrap();
    program.set_name(0x1080, Some(import.to_string()));
    rust_of(&program)
}

fn rust_of(program: &Program) -> Vec<String> {
    let lines = write_rust(program, program.code.functions[0]);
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
            "  eax = Open(5);",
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
fn registers_can_be_arguments_of_32_bit_functions() {
    let code = [
        0x51, 0x52, // push ecx; push edx
        0xFF, 0x15, 0x80, 0x10, 0x40, 0,    // call [first import]
        0xC3, // ret
    ];
    assert_eq!(
        rust(Kind::Bits32, &code),
        ["fn start(ecx, edx) {", "  return Open(edx, ecx);", "}"]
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
    registers: [u128; PLACES as usize],
    flags: HashMap<u32, u128>,
    memory: HashMap<u64, u8>,
    calls: u64,
    /// The registers that a call may change.
    changed: Places,
    /// Takes the arguments of 32-bit calls from the stack, as the processor does.
    sees_stack: bool,
    /// Where the saved registers stand that are left out on purpose.
    hidden: HashSet<u64>,
    /// Something read such a place through an address that is not known before.
    found_hidden: Cell<bool>,
    /// Places on the stack that were given free and not filled again.
    lost: HashSet<u64>,
    /// Something read such a place, so the program works with an accidental value.
    found_lost: Cell<bool>,
    /// The variables of the finished code, and what each of them holds.
    variables: Option<Variables>,
    held: HashMap<u32, u128>,
    /// Everything that can be seen from outside: address of the step, and values.
    seen: Vec<(u32, Vec<u128>)>,
}

fn mix(number: u64) -> u64 {
    let number = (number ^ number >> 31).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    number ^ number >> 29
}

impl Machine {
    fn new(seed: u64) -> Self {
        let mut registers = [0; PLACES as usize];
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
            changed: Rules::WINDOWS.changed,
            sees_stack: false,
            hidden: HashSet::new(),
            found_hidden: Cell::new(false),
            lost: HashSet::new(),
            found_lost: Cell::new(false),
            variables: None,
            held: HashMap::new(),
            seen: Vec::new(),
        }
    }

    /// Until something is written there, each call may change what the memory holds. Only the
    /// function itself uses its part of the stack.
    fn byte(&self, place: u64) -> u8 {
        let is_own = (0xF_0000..0x10_0000).contains(&place);
        let calls = if is_own { 0 } else { self.calls };
        let there = self.memory.get(&place).copied();
        there.unwrap_or(mix(place ^ calls << 40) as u8)
    }

    /// What is below the top of the stack is lost: Windows may write there at any time.
    fn lose_below_top(&mut self, old: u128) {
        let top = self.registers[RSP as usize];
        let places = old..top.min(old + 0x1000);
        self.lost.extend(places.map(|place| place as u64));
    }

    fn write(&mut self, place: u64, size: u8, value: u128) {
        for byte in 0..size {
            let there = place.wrapping_add(byte.into());
            self.memory.insert(there, (value >> (byte * 8)) as u8);
            self.lost.remove(&there);
        }
    }

    fn ask(&self, value: &Value) -> u128 {
        let narrow = |size: u8, number: u128| match size {
            16 => number,
            _ => number & u128::from(mask(size)),
        };
        let result = match value {
            Value::Number(number) => u128::from(*number),
            Value::Decimal { bits, .. } => u128::from(*bits),
            Value::Convert {
                how,
                from,
                to,
                value,
            } => how.calculate(*from, *to, self.ask(value) as u64).into(),
            Value::Variable(Variable::Register(place)) => self.registers[*place as usize],
            Value::Variable(Variable::Flag(asker)) => self.flags[asker],
            Value::Stack(place) => u128::from(0x10_0000_u64.wrapping_add_signed(*place)),
            Value::Read { size, place: there } => {
                let place = self.ask(there) as u64;
                let is_lost = |byte| self.lost.contains(&place.wrapping_add(byte));
                if (0..u64::from(*size)).any(is_lost) {
                    self.found_lost.set(true);
                }
                let is_hidden = |byte| self.hidden.contains(&place.wrapping_add(byte));
                if !matches!(**there, Value::Stack(_)) && (0..u64::from(*size)).any(is_hidden) {
                    self.found_hidden.set(true);
                }
                (0..u64::from(*size)).fold(0, |sum, byte| {
                    sum | u128::from(self.byte(place.wrapping_add(byte))) << (byte * 8)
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
    fn disturb(&mut self, places: Places, seed: u64) {
        for place in (0..PLACES as usize).filter(|place| places >> place & 1 == 1) {
            self.registers[place] = u128::from(mix(seed + place as u64) % 50);
        }
    }

    /// What a step reads from its variables must be what the registers hold.
    fn check_variables(&self, key: (usize, usize)) {
        for (place, variable) in self.variables.iter().flat_map(|all| all.all_read(key)) {
            let register = self.registers[usize::from(*place)];
            assert_eq!(self.held.get(variable), Some(&register), "{key:?} {place}");
        }
    }

    fn fill_variables(&mut self, key: Option<(usize, usize)>) {
        let Some(all) = &self.variables else { return };
        let written = key.map_or(all.all_first(), |key| all.all_written(key));
        let values = written
            .iter()
            .map(|&(place, variable)| (variable, self.registers[usize::from(place)]));
        self.held.extend(values);
    }

    fn run(&mut self, blocks: &[Block], ways: &[Ways]) {
        let mut block = 0;
        self.fill_variables(None);
        for _ in 0..60 {
            for (place, step) in blocks[block].steps.iter().enumerate() {
                let key = (block, place);
                self.check_variables(key);
                let address = step.address;
                let top = self.registers[RSP as usize];
                match &step.action {
                    Action::Set(Variable::Register(place), value) => {
                        self.registers[*place as usize] = self.ask(value);
                    }
                    Action::Set(Variable::Flag(asker), value) => {
                        self.flags.insert(*asker, self.ask(value));
                    }
                    Action::Write { size, place, value } => {
                        let (place, value) = (self.ask(place), self.ask(value));
                        self.write(place as u64, *size, value);
                        self.seen.push((address, vec![place, value]));
                    }
                    Action::Call {
                        target,
                        arguments,
                        keeps_all,
                        stack,
                        ..
                    } => {
                        if let Stack::Cleans(size) = stack {
                            // In 32-bit programs the arguments are on the stack.
                            let top = self.registers[RSP as usize];
                            let there = |place: u128| {
                                let place = Value::Number((top + place * 4) as u64);
                                self.ask(&read(4, place))
                            };
                            let values = match self.sees_stack {
                                true => (0..MOST_PUSHED).map(there).collect(),
                                false => arguments.iter().map(|a| self.ask(a)).collect(),
                            };
                            self.seen.push((address, values));
                            self.calls += 1;
                            // eax, ecx, edx, xmm0 to xmm7, mm0 to mm7
                            self.disturb(0x07 | 0xFF << XMM0 | 0xFF << MM0, self.calls * 1000);
                            self.registers[RSP as usize] += u128::from(*size);
                            self.lose_below_top(top);
                            self.fill_variables(Some(key));
                            continue;
                        }
                        let mut values: Vec<u128> = arguments.iter().map(|a| self.ask(a)).collect();
                        if let lift::Target::Value(value) = target {
                            values.push(self.ask(value));
                        }
                        self.seen.push((address, values));
                        self.calls += 1;
                        if !keeps_all {
                            self.disturb(self.changed, self.calls * 1000);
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
                        let read = (0..FLOAT as usize).filter(|place| reads >> place & 1 == 1);
                        let values = read.map(|place| self.registers[place]).collect();
                        self.seen.push((address, values));
                        self.calls += u64::from(*changes_memory);
                        self.disturb(*writes, address.into());
                    }
                    Action::Say {
                        values,
                        size,
                        result,
                        changes_memory,
                        ..
                    } => {
                        let all: Vec<u128> = values.iter().map(|value| self.ask(value)).collect();
                        // Any answer will do, as long as the same values always lead to it.
                        let sum = all.iter().fold(u64::from(address), |sum, value| {
                            mix(sum ^ *value as u64 ^ (*value >> 64) as u64)
                        });
                        if *changes_memory {
                            self.seen.push((address, all));
                            self.calls += 1;
                        }
                        if let Some(place) = result {
                            self.registers[*place as usize] = (sum & mask(*size)).into();
                        }
                    }
                    Action::Do { values, size, .. } => {
                        let all = values.iter().map(|value| self.ask(value)).collect();
                        self.seen.push((address, all));
                        self.calls += 1;
                        // The answer is not always used, so it is found by the instruction.
                        if let Action::Do {
                            result: Some(place),
                            ..
                        } = step.action
                        {
                            let answer = mix(self.calls * 1000) & mask(*size);
                            self.registers[place as usize] = answer.into();
                        }
                    }
                    Action::Push(value) => {
                        let value = self.ask(value);
                        self.registers[RSP as usize] -= 4;
                        let place = self.registers[RSP as usize];
                        self.write(place as u64, 4, value);
                        self.seen.push((address, vec![place, value]));
                    }
                    Action::Pop(place) => {
                        let top = self.registers[RSP as usize];
                        let value = self.ask(&read(4, Value::Number(top as u64)));
                        self.registers[RSP as usize] += 4;
                        self.registers[*place as usize] = value;
                    }
                }
                self.lose_below_top(top);
                self.fill_variables(Some(key));
            }
            self.check_variables((block, QUESTION));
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

/// A few instructions with the older decimal numbers. They leave nothing in the pile. `place`: the
/// register with the address of the numbers.
fn invent_floats(numbers: &mut Numbers, place: u8) -> Vec<u8> {
    let mut code = Vec::new();
    let mut near = || numbers.below(6) as u8 * 8;
    let places = [near(), near(), near(), near()];
    let mut height = 0;
    for near in places {
        // fld qword, fld dword, fild dword, fild qword
        let load: [u8; 2] =
            *numbers.pick(&[[0xDD, 0x40], [0xD9, 0x40], [0xDB, 0x40], [0xDF, 0x68]]);
        code.extend([load[0], load[1] | place, near]);
        height += 1;
        match numbers.below(8) {
            // Calculates with a number in memory.
            0 | 1 => {
                let operation = *numbers.pick(&[0, 8, 0x20, 0x28, 0x30, 0x38]);
                let start = *numbers.pick(&[0xD8, 0xDC, 0xDA]);
                code.extend([start, 0x40 | operation | place, near]);
            }
            // Calculates with the one below, and takes one away.
            2 if height > 1 => {
                let operation = *numbers.pick(&[0xC1, 0xC9, 0xE1, 0xE9, 0xF1, 0xF9]);
                code.extend([0xDE, operation]);
                height -= 1;
            }
            // fxch, fadd st(1), st, fsub st, st(1), fst st(1), fld st(1)
            3 if height > 1 && height < 7 => {
                let two: [u8; 2] = *numbers.pick(&[
                    [0xD9, 0xC9],
                    [0xDC, 0xC1],
                    [0xD8, 0xE1],
                    [0xDD, 0xD1],
                    [0xD9, 0xC1],
                ]);
                code.extend(two);
                height += u8::from(two == [0xD9, 0xC1]);
            }
            // fchs, fabs, fsqrt, fld1, fldz
            4 => {
                let second = *numbers.pick(&[0xE0, 0xE1, 0xFA, 0xE8, 0xEE]);
                code.extend([0xD9, second]);
                height += u8::from(matches!(second, 0xE8 | 0xEE));
            }
            // fcom qword; fnstsw ax; test ah, number; jump over fchs
            5 | 6 => {
                let bits = *numbers.pick(&[1, 4, 5, 0x40, 0x41, 0x44, 0x45]);
                let jump = 0x74 + numbers.below(2) as u8 + numbers.below(2) as u8 * 6;
                code.extend([0xDC, 0x50 | place, near, 0xDF, 0xE0, 0xF6, 0xC4, bits]);
                code.extend([jump, 2, 0xD9, 0xE0]);
            }
            // fucomi st, st(1); jump over fabs
            7 if height > 1 => {
                let jump = 0x72 + numbers.below(10) as u8;
                if !matches!(jump, 0x78 | 0x79) {
                    code.extend([0xDB, 0xE9, jump, 2, 0xD9, 0xE1]);
                }
            }
            _ => {}
        }
    }
    for number in 0..height {
        // fstp qword, fstp dword, fistp dword
        let store: [u8; 2] = *numbers.pick(&[[0xDD, 0x58], [0xD9, 0x58], [0xDB, 0x58]]);
        code.extend([store[0], store[1] | place, 0x40 + number * 8]);
    }
    code
}

/// An instruction that calculates with several numbers at once in `xmm0` and `xmm1`, or in
/// `mm0` and `mm1`. `place`: a register with an address.
fn invent_wide(numbers: &mut Numbers, place: u8) -> Vec<u8> {
    let registers = 0xC0 | numbers.below(2) as u8 | (numbers.below(2) as u8) << 3;
    let operands = match numbers.below(3) {
        0 => vec![registers & 8 | 0x40 | place, numbers.below(4) as u8 * 0x10],
        _ => vec![registers],
    };
    let with_number = [&[0x66, 0x0F, 0x70][..], &[0x0F, 0xC6], &[0x66, 0x0F, 0xC4]];
    let simple = [
        &[0x0F, 0x58][..],
        &[0x0F, 0x59],
        &[0x0F, 0x14],
        &[0x0F, 0x54],
        &[0x0F, 0x57],
        &[0x0F, 0x6F],
        &[0x0F, 0xFE],
        &[0x66, 0x0F, 0xFE],
        &[0x66, 0x0F, 0xFA],
        &[0x66, 0x0F, 0x62],
        &[0x66, 0x0F, 0xEB],
        &[0x66, 0x0F, 0x6F],
        &[0x66, 0x0F, 0xD6],
    ];
    match numbers.below(6) {
        0 => vec![0x66, 0x0F, 0x73, 0xD0 | registers & 1, 32], // psrlq xmm, 32
        1 => vec![0x66, 0x0F, 0xD7, registers & 0xC1 | (place & 3) << 3], // pmovmskb
        2 => {
            let last = numbers.below(256) as u8;
            [numbers.pick(&with_number), &operands[..], &[last]].concat()
        }
        _ => [numbers.pick(&simple), &operands[..]].concat(),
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
        let pointer = *numbers.pick(&[0, 1, 2, 3, 6, 7]);
        match numbers.below(23) {
            _ if is_stack => {}
            20 if code.len() < 0x90 => code.extend(invent_floats(numbers, pointer)),
            21 | 22 => code.extend(invent_wide(numbers, pointer)),
            // Calculates with decimal numbers, or copies and compares them.
            18 => {
                let start: &[u8] = numbers.pick(&[&[0xF3][..], &[0xF2], &[]]);
                let opcodes: &[u8] = match start {
                    [] => &[0x28, 0x2F, 0x57, 0x54, 0x14, 0x5A],
                    _ => &[0x10, 0x11, 0x58, 0x59, 0x5C, 0x5D, 0x5F, 0x51, 0x5A],
                };
                let first = operands & 0xCF; // xmm0 or xmm1
                code.extend([start, &[0x0F, *numbers.pick(opcodes), first]].concat());
                code.extend(distance);
            }
            19 => {
                // cvtsi2sd, cvttsd2si, movd, movq
                let start = *numbers.pick(&[0xF2, 0xF3, 0x66]);
                let opcodes: &[u8] = match start {
                    0x66 => &[0x6E, 0x7E],
                    _ => &[0x2A, 0x2C],
                };
                let wide = [0x48, 0x40][numbers.below(2) as usize];
                let opcode = *numbers.pick(opcodes);
                let whole = if opcode == 0x2C {
                    operands & 0xDF
                } else {
                    operands & 0xCF
                };
                code.extend([start, wide, 0x0F, opcode, whole]);
                code.extend(distance);
            }
            16 => {
                // lock xadd, lock cmpxchg, lock add
                let opcode: &[u8] = numbers.pick(&[&[0x0F, 0xC1][..], &[0x0F, 0xB1], &[0x01]]);
                let there = operands & 0x3F | 0x40;
                if there & 7 != 4 {
                    code.extend([&[0xF0, wide], opcode, &[there, near]].concat());
                }
            }
            17 => code.extend([0xF3, 0x48, *numbers.pick(&[0xA5, 0xAB])]), // rep movsq, rep stosq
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

/// The instructions and the lines made from them, to find the reason of a difference.
fn describe(program: &Program, listing: &crate::analysis::Listing) -> String {
    let instructions = listing.lines.iter().map(|line| {
        let parts = line.parts.iter().map(|part| part.text.as_str());
        format!("{:x} {}", line.address, parts.collect::<String>())
    });
    let lines = write_rust(program, program.code.functions[0]);
    let lines = lines.into_iter().map(|line| match line.address {
        Some(address) => format!("{address:x}: {}", line.text),
        None => line.text,
    });
    instructions.chain(lines).collect::<Vec<_>>().join("\n")
}

/// What is no decimal number has many forms. Processors change one bit of some of them when they
/// calculate with them, so this bit does not count.
fn quiet(value: u128) -> u128 {
    match value as u32 {
        small if f32::from_bits(small).is_nan() => value | 1 << 22,
        _ => value,
    }
}

/// What was compared.
#[derive(Default)]
struct Sums {
    /// What can be seen from outside.
    events: usize,
    /// Steps before and after they were made shorter.
    before: usize,
    after: usize,
    excused: usize,
}

/// The shorter steps must do the same as the ones that come straight from the instructions. Runs
/// the first function of a program with several values.
fn compare_steps(program: &Program, round: u64, sums: &mut Sums) {
    let listing = list_function(program, program.code.functions[0]);
    let blocks = lift(program, &listing, &|address| {
        count_stack_arguments(program, address)
    });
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
        is_arm: program.has_arm_code(),
        rules: rules_for(program),
        shown: HashSet::new(),
        gives_decimal: false,
        unsure: 0,
    };
    flow.simplify();
    let count = |blocks: &[Block]| order.iter().map(|&b| blocks[b].steps.len()).sum::<usize>();
    sums.before += count(&blocks);
    sums.after += count(&flow.blocks);

    for seed in 0..6 {
        let mut plain = Machine::new(round * 100 + seed);
        let mut short = Machine::new(round * 100 + seed);
        plain.changed = rules_for(program).changed;
        short.changed = plain.changed;
        plain.run(&blocks, &ways);
        // Saved registers are left out on purpose, and arguments are only guessed later.
        let kept: Vec<u32> = flow
            .blocks
            .iter()
            .flat_map(|b| &b.steps)
            .map(|s| s.address)
            .collect();
        let is_kept = |seen: &&(u32, Vec<u128>)| kept.contains(&seen.0);
        let (plain, hidden): (Vec<_>, Vec<_>) = plain.seen.iter().partition(is_kept);
        let places = hidden.iter().map(|seen| seen.1[0] as u64);
        short.hidden = places.flat_map(|place| place..place + 8).collect();
        short.variables = Some(Variables::find(&flow));
        short.run(&flow.blocks, &ways);
        // A real program does not go from one variable to a saved register.
        if short.found_hidden.get() {
            sums.excused += 1;
            continue;
        }
        assert_eq!(plain.len(), short.seen.len());
        for (plain, short) in plain.iter().zip(&short.seen) {
            assert_eq!(plain.0, short.0);
            let (long, short) = (&plain.1, &short.1);
            let long_end = long.iter().rev().map(|&value| quiet(value));
            let mut is_same = short.iter().rev().map(|&value| quiet(value)).zip(long_end);
            assert!(
                short.len() >= long.len() && is_same.all(|(a, b)| a == b),
                "round {round}, {:#x}: {long:?} {short:?}\n{}",
                plain.0,
                describe(program, &listing)
            );
        }
        sums.events += plain.len();
    }
}

#[test]
fn simple_code_does_the_same_as_before() {
    let mut numbers = Numbers(13);
    let mut sums = Sums::default();
    for round in 0..4_500 {
        let code = code_file(Kind::Bits64, &invent_code(&mut numbers));
        let mut program = Program::read(code).unwrap();
        // The rules for calls are others, the code is the same.
        if round % 3 == 2 {
            program.header.format = Format::Linux;
        }
        compare_steps(&program, round, &mut sums);
    }
    let Sums {
        events,
        before,
        after,
        excused,
    } = sums;
    assert!(events > 50_000, "{events}");
    assert!(after < before * 9 / 10, "{after} of {before}");
    assert!(excused < 60, "{excused}");
}

/// Instructions for ARM with invented registers: the numbers of the registers are left out here.
fn invent_arm_code(numbers: &mut Numbers) -> Vec<u32> {
    // Three registers at the bits 0, 5 and 16
    const THREE: [u32; 30] = [
        0x8B00_0000, // add x, x, x
        0x0B00_0000, // add w, w, w
        0xCB00_0000, // sub x, x, x
        0x4B00_0000, // sub w, w, w
        0xAB00_0000, // adds x, x, x
        0x2B00_0000, // adds w, w, w
        0xEB00_0000, // subs x, x, x
        0x6B00_0000, // subs w, w, w
        0x8A00_0000, // and x, x, x
        0x2A00_0000, // orr w, w, w
        0xCA00_0000, // eor x, x, x
        0xEA00_0000, // ands x, x, x
        0x0A20_0000, // bic w, w, w
        0x8B20_C000, // add x, x, w, sxtw
        0x0B20_1C00, // add w, w, w, uxtb 7
        0x9B00_2800, // madd x, x, x, x10
        0x1B00_A800, // msub w, w, w, w10
        0x9BA0_7C00, // umull x, w, w
        0x9B40_7C00, // smulh x, x, x
        0x9AC0_0800, // udiv x, x, x
        0x1AC0_0C00, // sdiv w, w, w
        0x9AC0_2000, // lsl x, x, x
        0x1AC0_2800, // asr w, w, w
        0x1AC0_2C00, // ror w, w, w
        0x9A00_0000, // adc x, x, x
        0xBA00_0000, // adcs x, x, x
        0xDA00_0000, // sbc x, x, x
        0x7A00_0000, // sbcs w, w, w
        0x93C0_1000, // extr x, x, x, 4
        0xF820_6800, // str x, [x, x]
    ];
    // Two registers at the bits 0 and 5
    const TWO: [u32; 16] = [
        0x5AC0_1000, // clz w, w
        0xDAC0_0C00, // rev x, x
        0x5AC0_0000, // rbit w, w
        0x1300_1C00, // sxtb w, w
        0x9340_7C00, // sxtw x, w
        0xD344_3C00, // ubfx x, x, 4, 12
        0x331D_0800, // bfi w, w, 3, 3
        0x9240_1C00, // and x, x, 0xff
        0x3200_0400, // orr w, w, 3
        0x7200_0C00, // ands w, w, 15
        0x1E22_0000, // scvtf s, w
        0x1E78_0000, // fcvtzs w, d
        0x9E66_0000, // fmov x, d
        0x1E60_C000, // fabs d, d
        0xF840_8400, // ldr x, [x], 8
        0x781F_EC00, // strh w, [x, -2]!
    ];
    // Three large registers
    const LARGE: [u32; 7] = [
        0x1E60_2800, // fadd d, d, d
        0x1E20_0800, // fmul s, s, s
        0x1E60_1800, // fdiv d, d, d
        0x1F40_2800, // fmadd d, d, d, d10
        0x1E20_4C00, // fcsel s, s, s, mi
        0x1E60_0400, // fccmp d, d, 0, eq
        0x4EA0_8400, // add v.4s, v.4s, v.4s
    ];
    const REGISTERS: [u32; 12] = [0, 1, 2, 3, 4, 5, 8, 9, 10, 19, 20, 31];
    const SPARE: u32 = 11;
    let mut code = vec![
        0xD100_83FF, // sub sp, sp, 32
        0xF900_03FD, // str x29, [sp]
        0xF900_07FE, // str x30, [sp, 8]
        0xF900_0BF4, // str x20, [sp, 16]
        0xF900_0FF3, // str x19, [sp, 24]
    ];
    while code.len() < 52 {
        let d = *numbers.pick(&REGISTERS);
        let n = *numbers.pick(&REGISTERS[..11]);
        let m = *numbers.pick(&REGISTERS);
        let condition = numbers.below(14) as u32;
        let small = numbers.below(64) as u32;
        let size = numbers.below(4) as u32;
        let near = 1 + numbers.below(6) as u32;
        code.push(match numbers.below(20) {
            0..7 => {
                let word = *numbers.pick(&THREE);
                // For those with `sxtw` or `uxtb`, 31 is the stack pointer. Compilers set it with care.
                let d = if word >> 21 & 0xF9 == 0x59 {
                    d.min(SPARE)
                } else {
                    d
                };
                word | d | n << 5 | m << 16
            }
            7 | 8 => numbers.pick(&TWO) | d.min(SPARE) | n << 5,
            9 => numbers.pick(&LARGE) | (d % 4) | (n % 4) << 5 | (m % 4) << 16,
            // add, adds, sub or subs with a number
            10 => 0x9100_0000 | size << 29 | small << 10 | n << 5 | d.min(SPARE),
            // ldr or str with a fixed distance
            11 | 12 => {
                0x3900_0000 | size << 30 | (small & 1) << 22 | (small / 8) << 10 | n << 5 | d
            }
            // The same with the stack
            13 => 0xF900_03E0 | (small & 1) << 22 | (small % 4) << 10 | d,
            // csel, csinc, csinv or csneg
            14 => {
                0x9A80_0000
                    | (size & 1) << 30
                    | (size >> 1) << 10
                    | m << 16
                    | condition << 12
                    | n << 5
                    | d
            }
            // ccmp with a number
            15 => 0x7A40_0800 | (small & 31) << 16 | condition << 12 | n << 5 | (small / 4),
            // b.cond, cbz, tbnz
            16 => 0x5400_0000 | near << 5 | condition,
            17 => 0xB400_0000 | (size & 1) << 24 | near << 5 | n,
            18 => 0x3700_0000 | (small & 31) << 19 | near << 5 | n,
            _ => 0xD63F_0000 | n << 5, // blr x
        });
    }
    code.extend([
        0xA941_4FF4, // ldp x20, x19, [sp, 16]
        0xA8C2_7BFD, // ldp x29, x30, [sp], 32
        0xD65F_03C0, // ret
        0xD65F_03C0, // ret, for the last jumps
        0xD65F_03C0,
        0xD65F_03C0,
        0xD65F_03C0,
    ]);
    code
}

#[test]
fn simple_arm_code_does_the_same_as_before() {
    let mut numbers = Numbers(17);
    let mut sums = Sums::default();
    for round in 0..1_000 {
        let program = Program::read(arm_file(&invent_arm_code(&mut numbers))).unwrap();
        compare_steps(&program, round, &mut sums);
    }
    let Sums {
        events,
        before,
        after,
        excused,
    } = sums;
    assert!(events > 30_000, "{events}");
    assert!(after < before * 9 / 10, "{after} of {before}");
    assert!(excused < 20, "{excused}");
}

#[test]
fn any_arm_code_can_be_written() {
    let mut numbers = Numbers(5);
    for _ in 0..3_000 {
        // Three of four words have the upper bits of a known instruction.
        let words = (0..40).map(|_| {
            let word = numbers.below(1 << 32) as u32;
            let known = *numbers.pick(&[0x0E00_0000, 0x1E20_0000, 0x3800_0000, 0x9A00_0000, 0]);
            word & 0xE1DF_FFFF | known
        });
        let words: Vec<u32> = words.collect();
        let program = Program::read(arm_file(&words)).unwrap();
        for &function in &program.code.functions {
            write_rust(&program, function);
        }
    }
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
    assert_eq!(lines[1], "  return 0 - (ecx != 0) as u32;");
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
    assert_eq!(
        lines,
        [
            "fn start(milliseconds) {",
            "  return Sleep(milliseconds);",
            "}"
        ]
    );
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
    assert!(
        lines.iter().any(|line| line.contains("esp + 4")),
        "{lines:#?}"
    );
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

#[test]
fn the_check_of_windows_does_not_hide_what_is_called() {
    // mov rax, rdx; call [first import]; ret
    let code = [0x48, 0x8B, 0xC2, 0xFF, 0x15, 0x77, 0xFF, 0xFF, 0xFF, 0xC3];
    let mut program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    program.load_config.dispatches = vec![0x1080];
    assert_eq!(rust_of(&program)[1], "  return call(rdx)();");

    // push 7; mov ecx, esi; call [first import]; call esi; ret
    let code = [
        0x6A, 0x07, 0x8B, 0xCE, 0xFF, 0x15, 0x80, 0x10, 0x40, 0, 0xFF, 0xD6, 0xC3,
    ];
    let mut program = Program::read(code_file(Kind::Bits32, &code)).unwrap();
    program.load_config.checks = vec![0x1080];
    let lines = rust_of(&program);
    assert!(lines.contains(&"  Open(esi);".to_string()), "{lines:#?}");
    assert!(
        lines.contains(&"  return call(esi)(7);".to_string()),
        "{lines:#?}"
    );
}

/// So many arguments are compared.
const MOST_PUSHED: u128 = 60;

/// The same for 32-bit programs: with values on the stack, and functions that remove them or not.
fn invent_code_32(numbers: &mut Numbers) -> Vec<u8> {
    let mut code = vec![0x83, 0xEC, 0x10]; // sub esp, 10
    while code.len() < 0xD8 {
        let place = numbers.below(8) as u8;
        let other = numbers.below(8) as u8;
        let near = numbers.below(12) as u8 * 4;
        // The stack pointer only changes in ways that compilers use.
        if place == 4 || other == 4 {
            continue;
        }
        let call = |code: &mut Vec<u8>, target: u8| {
            let distance = i32::from(target) - code.len() as i32 - 5;
            code.push(0xE8);
            code.extend(distance.to_le_bytes());
        };
        match numbers.below(22) {
            20 if code.len() < 0x88 => code.extend(invent_floats(numbers, place)),
            21 => code.extend(invent_wide(numbers, place)),
            0..4 => code.push(0x50 + place),
            4..6 => code.extend([0x6A, near]),
            6..8 => code.push(0x58 + place),
            8 => code.extend([0xFF, 0x15, 0x80, 0x10, 0x40, 0]), // Sleep, one argument
            9 => call(&mut code, 0xF0),                          // two arguments
            10 => {
                call(&mut code, 0xF4);
                code.extend([0x83, 0xC4, numbers.below(4) as u8 * 4]);
            }
            11 => {
                call(&mut code, 0xF4);
                code.extend([0x59].repeat(numbers.below(3) as usize));
                // Compilers do not use what they take away like this.
                code.extend([0x31, 0xC9]); // xor ecx, ecx
            }
            12 => code.extend([0x89, 0x44 | place << 3, 0x24, near]),
            13 => code.extend([0x8B, 0x44 | place << 3, 0x24, near]),
            14 => code.extend([0x70 + numbers.below(16) as u8, near.wrapping_sub(20)]),
            15 => code.extend([0xFF, 0x70 | place, near]), // push [place+near]
            _ => {
                let opcodes = [0x01, 0x03, 0x29, 0x31, 0x21, 0x39, 0x85, 0x89, 0x8B];
                code.extend([*numbers.pick(&opcodes), 0xC0 | place << 3 | other]);
            }
        }
    }
    code.push(0xC3);
    code.resize(0xF0, 0xCC);
    code.extend([0xC2, 0x08, 0x00, 0xCC, 0xC3]);
    code
}

#[test]
fn simple_32_bit_code_does_the_same_as_before() {
    let mut numbers = Numbers(7);
    let (mut events, mut calls, mut found, mut pushes) = (0, 0, 0, [0, 0]);
    let mut excused = 0;
    for round in 0..1_500 {
        let code = invent_code_32(&mut numbers);
        let mut program = Program::read(code_file(Kind::Bits32, &code)).unwrap();
        program.set_name(0x1080, Some("Sleep".to_string()));
        let listing = list_function(&program, program.code.functions[0]);
        let blocks = lift(&program, &listing, &|address| {
            count_stack_arguments(&program, address)
        });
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
            is_64_bit: false,
            is_arm: false,
            rules: rules_for(&program),
            shown: HashSet::new(),
            gives_decimal: false,
            unsure: 0,
        };
        flow.simplify();

        let steps = |blocks: &[Block]| {
            let steps = blocks.iter().flat_map(|block| &block.steps);
            steps.cloned().collect::<Vec<_>>()
        };
        let is_push = |step: &&Step| matches!(step.action, Action::Push(_));
        pushes[0] += steps(&blocks).iter().filter(is_push).count();
        pushes[1] += steps(&flow.blocks).iter().filter(is_push).count();
        let is_event = |step: &&Step| !matches!(step.action, Action::Set(..) | Action::Pop(_));
        let steps = steps(&flow.blocks);
        let kept: Vec<u32> = steps.iter().filter(is_event).map(|s| s.address).collect();

        for seed in 0..4 {
            let mut plain = Machine::new(round * 100 + seed);
            for register in &mut plain.registers[..16] {
                *register &= 0xFFFF_FFFF;
            }
            plain.sees_stack = true;
            let mut short = Machine::new(0);
            short.registers = plain.registers;
            plain.run(&blocks, &ways);
            short.variables = Some(Variables::find(&flow));
            short.run(&flow.blocks, &ways);
            let found_lost = plain.found_lost.get();
            let plain = plain.seen.iter().filter(|seen| kept.contains(&seen.0));
            let plain: Vec<_> = plain.collect();
            let mut pairs = plain.iter().zip(&short.seen);
            let is_same = plain.len() == short.seen.len()
                && pairs.all(|(long, short)| long.0 == short.0 && long.1.starts_with(&short.1));
            // Nobody can rely on an accidental value.
            if !is_same && found_lost {
                excused += 1;
                continue;
            }
            let text = || describe(&program, &listing);
            let places = |seen: &mut dyn Iterator<Item = u32>| {
                seen.map(|place| format!("{place:x}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let long = places(&mut plain.iter().map(|seen| seen.0));
            let few = places(&mut short.seen.iter().map(|seen| seen.0));
            assert!(long == few, "round {round}:\n{long}\n{few}\n{}", text());
            for (plain, short) in plain.iter().zip(&short.seen) {
                let (long, short) = (&plain.1, &short.1);
                assert!(
                    long.starts_with(short),
                    "round {round}, {:#x}: {long:?} {short:?} {}",
                    plain.0,
                    text()
                );
                calls += usize::from(long.len() == MOST_PUSHED as usize);
                found += usize::from(long.len() == MOST_PUSHED as usize && short.len() < 7);
            }
            events += plain.len();
        }
    }
    assert!(events > 30_000, "{events}");
    assert!(excused < 5, "{excused}");
    assert!(found > calls / 2, "{found} of {calls}");
    assert!(pushes[1] < pushes[0] / 2, "{pushes:?}");
}

#[test]
fn a_constant_can_go_over_the_stack() {
    // push 5; pop eax; ret
    let lines = rust(Kind::Bits32, &[0x6A, 0x05, 0x58, 0xC3]);
    assert_eq!(lines[1], "  return 5;");
}

#[test]
fn arguments_can_come_from_two_blocks() {
    let code = [
        0x85, 0xC0, // 1100: test eax, eax
        0x74, 0x04, // 1102: je 1108
        0x6A, 0x01, // 1104: push 1
        0xEB, 0x02, // 1106: jmp 110A
        0x6A, 0x02, // 1108: push 2
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // 110A: call [first import]
        0xC3,
    ];
    let lines = rust_with(Kind::Bits32, &code, "Sleep");
    for line in [
        "milliseconds = 1;",
        "milliseconds = 2;",
        "return Sleep(milliseconds);",
    ] {
        assert!(lines.iter().any(|l| l.trim() == line), "{lines:#?}");
    }
}

#[test]
fn a_function_gets_only_the_arguments_that_it_looks_at() {
    let code = [
        0x6A, 0x07, // 1100: push 7
        0xE8, 0x09, 0, 0, 0, // 1102: call 1110
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // 1107: call [first import]
        0xC3, 0xCC, 0xCC, // 110D: ret
        0x31, 0xC0, 0xC3, // 1110: xor eax, eax; ret
    ];
    let lines = rust_with(Kind::Bits32, &code, "Sleep");
    assert!(lines[1].ends_with("();"), "{lines:#?}");
    assert_eq!(lines[2], "  return Sleep(7);");
}

#[test]
fn a_question_can_be_decided_in_two_blocks() {
    let code = [
        0x85, 0xC9, // 1100: test ecx, ecx
        0x74, 0x05, // 1102: je 1109
        0x83, 0xFA, 0x05, // 1104: cmp edx, 5
        0xEB, 0x03, // 1107: jmp 110C
        0x83, 0xFA, 0x07, // 1109: cmp edx, 7
        0xB8, 0, 0, 0, 0, // 110C: mov eax, 0
        0x0F, 0x95, 0xC0, 0xC3, // 1111: setne al; ret
    ];
    let lines = rust(Kind::Bits32, &code);
    for line in [
        "is_1111 = edx != 5;",
        "is_1111 = edx != 7;",
        "return is_1111;",
    ] {
        assert!(lines.iter().any(|l| l.trim() == line), "{lines:#?}");
    }
}

#[test]
fn what_the_processor_does_in_one_go_looks_like_a_call() {
    let code = [
        0xB9, 1, 0, 0, 0, // mov ecx, 1
        0xF0, 0x0F, 0xC1, 0x4A, 0x08, // lock xadd [rdx+8], ecx
        0xF0, 0xFF, 0x0A, // lock dec dword [rdx]
        0x75, 0x07, // jne over the next ones
        0xB9, 7, 0, 0, 0, // mov ecx, 7
        0xCD, 0x29, // int 29
        0x8B, 0xC1, // mov eax, ecx
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    for line in [
        "ecx = atomic_add::<u32>(rdx + 8, 1);",
        "atomic_subtract::<u32>(rdx, 1);",
        "fast_fail(7);",
        "return ecx;",
    ] {
        assert!(lines.iter().any(|l| l.trim() == line), "{lines:#?}");
    }
    // mov ecx, 4; xor eax, eax; rep stosd; ret
    let lines = rust(
        Kind::Bits32,
        &[0xB9, 4, 0, 0, 0, 0x31, 0xC0, 0xF3, 0xAB, 0xC3],
    );
    assert_eq!(lines[1], "  fill::<u32>(edi, 0, 4);");
}

/// Compilers put `int3` behind a call that never comes back.
#[test]
fn filling_behind_a_call_is_left_out() {
    // call [first import]; int3
    let lines = rust(Kind::Bits64, &[0xFF, 0x15, 0x7A, 0xFF, 0xFF, 0xFF, 0xCC]);
    assert_eq!(lines.len(), 4, "{lines:#?}");
    assert!(lines[2].contains("unreachable!"));
    // int3; ret
    let lines = rust(Kind::Bits64, &[0xCC, 0xC3]);
    assert!(lines[1].contains("int3"), "{lines:#?}");
}

/// Puts the number 2.5 behind the code, where nothing can change it.
fn with_number(code: &[u8]) -> Vec<u8> {
    let mut code = code.to_vec();
    code.resize(0x80, 0xCC);
    code.extend(2.5_f64.to_le_bytes());
    code.extend([0, 0, 0, 0, 0, 0, 0, 0x80]); // only the sign of an f64
    code.extend([0; 8]);
    code
}

#[test]
fn decimal_numbers_are_calculated() {
    let code = [
        0xF2, 0x0F, 0x2A, 0xC9, // 1100: cvtsi2sd xmm1, ecx
        0xF2, 0x0F, 0x59, 0x0D, 0x74, 0, 0, 0, // 1104: mulsd xmm1, [1180]
        0xF2, 0x0F, 0x58, 0x0A, // 110C: addsd xmm1, [rdx]
        0xF2, 0x0F, 0x11, 0x0A, // 1110: movsd [rdx], xmm1
        0xF2, 0x0F, 0x2C, 0xC1, // 1114: cvttsd2si eax, xmm1
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &with_number(&code));
    assert_eq!(
        lines[1..4],
        [
            "  xmm1 = ecx as i32 as f64 * 2.5 + read::<f64>(rdx);",
            "  write::<f64>(rdx, xmm1);",
            "  return xmm1 as i32 as u32;",
        ]
    );
}

#[test]
fn a_decimal_result_is_given_back() {
    let code = [
        0x0F, 0x57, 0x05, 0x81, 0, 0, 0, // 1100: xorps xmm0, [1188]
        0xF2, 0x0F, 0x51, 0xC0, // 1107: sqrtsd xmm0, xmm0
        0xF2, 0x0F, 0x58, 0xC1, // 110B: addsd xmm0, xmm1
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &with_number(&code));
    assert_eq!(
        lines,
        [
            "fn start(xmm0, xmm1) {",
            "  return (-xmm0).sqrt() + xmm1;",
            "}"
        ]
    );
}

#[test]
fn the_sign_of_a_decimal_number_can_be_taken_alone() {
    let code = [
        0x0F, 0x54, 0x05, 0x81, 0, 0, 0, // 1100: andps xmm0, [1188]
        0xF2, 0x0F, 0x11, 0x01, // 1107: movsd [rcx], xmm0
        0xF2, 0x0F, 0x58, 0xC1, // 110B: addsd xmm0, xmm1
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &with_number(&code));
    assert!(lines[1].contains("0x8000000000000000"), "{lines:#?}");
}

/// The flags say "less" too if one of both is no number.
#[test]
fn comparing_decimal_numbers_is_exact() {
    let compare = |jump: &[u8]| {
        let start = [0x66, 0x0F, 0x2F, 0xC1]; // comisd xmm0, xmm1
        let end = [0x0F, 0x0B, 0xC3]; // ud2; ret
        rust(Kind::Bits64, &[&start, jump, &end].concat()).join("\n")
    };
    for (jump, question) in [
        (0x77, "if xmm0 > xmm1 {"),
        (0x73, "if xmm0 >= xmm1 {"),
        (0x72, "if !(xmm0 >= xmm1) {"),
        (0x76, "if !(xmm0 > xmm1) {"),
        (0x7A, "if (xmm0.is_nan() || xmm1.is_nan()) {"),
        (0x74, "if !((xmm0 < xmm1) | (xmm0 > xmm1)) {"),
    ] {
        let text = compare(&[jump, 2]);
        assert!(text.contains(question), "{jump:x}: {text}");
    }
    // jp; jne: the program asks on its own.
    let text = compare(&[0x7A, 4, 0x75, 2]);
    assert!(text.contains("xmm0 == xmm1"), "{text}");
    // jne; jp to the same place, and to another one.
    let text = compare(&[0x75, 4, 0x7A, 2]);
    assert!(text.contains("xmm0 == xmm1"), "{text}");
    let text = compare(&[0x75, 4, 0x7A, 0]);
    assert!(!text.contains("xmm0 == xmm1"), "{text}");
}

/// A register for decimal numbers can hold more than one of them.
#[test]
fn the_other_numbers_of_a_large_register_are_not_forgotten() {
    let code = [
        0x0F, 0x28, 0xC1, // movaps xmm0, xmm1
        0xF3, 0x0F, 0x58, 0xC2, // addss xmm0, xmm2
        0x0F, 0x29, 0x01, // movaps [rcx], xmm0
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[1], "  xmm0 = xmm1;", "{lines:#?}");
    assert_eq!(lines[2], "  xmm0 = xmm1 + xmm2;");
    assert_eq!(lines[3], "  write::<u128>(rcx, xmm0);");
}

#[test]
fn single_copies_are_translated() {
    // movsd; stosb; ret
    let lines = rust(Kind::Bits32, &[0xA5, 0xAA, 0xC3]);
    assert_eq!(
        lines[1..3],
        [
            "  write::<u32>(edi, read::<u32>(esi));",
            "  write::<u8>(edi + 4, al);"
        ]
    );
}

/// A saved register whose place something else reads. Without the first line nobody would know
/// what the place holds.
#[test]
fn a_saved_register_that_is_read_stays() {
    let code = [
        0x55, // push ebp
        0x8B, 0x1C, 0x24, // mov ebx, [esp]
        0x5D, // pop ebp
        0x8B, 0xC3, // mov eax, ebx
        0xC3,
    ];
    let lines = rust(Kind::Bits32, &code);
    assert_eq!(lines[1..3], ["  local_4 = ebp;", "  return local_4;"]);
    // push ebp; push eax; call [first import]; mov ebp, [esp]; pop ecx; push ebp; pop edi;
    // mov eax, edi; ret
    let code = [
        0x55, 0x50, 0xFF, 0x15, 0x80, 0x10, 0x40, 0, 0x8B, 0x2C, 0x24, 0x59, 0x55, 0x5F, 0x8B,
        0xC7, 0xC3,
    ];
    let lines = rust_with(Kind::Bits32, &code, "Sleep");
    assert!(
        !lines.contains(&"  local_4 = local_4;".to_string()),
        "{lines:?}"
    );
}

/// The old value of a place cannot be used any more after something else was written there.
#[test]
fn an_argument_that_is_changed_on_the_stack_is_not_changed_twice() {
    let code = [
        0x52, // push edx
        0x8B, 0x04, 0x24, // mov eax, [esp]
        0x33, 0xC1, // xor eax, ecx
        0x31, 0x0C, 0x24, // xor [esp], ecx
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // call [first import]
        0xC3,
    ];
    let lines = rust_with(Kind::Bits32, &code, "Sleep");
    assert!(
        lines.contains(&"  return Sleep(milliseconds);".to_string()),
        "{lines:#?}"
    );
}

/// The address of a place on the stack can be in any register.
#[test]
fn a_place_that_is_read_through_another_register_is_kept() {
    let code = [
        0x48, 0x8D, 0x5C, 0x24, 0x10, // lea rbx, [rsp+10]
        0x48, 0x89, 0x54, 0x24, 0x20, // mov [rsp+20], rdx
        0x45, 0x31, 0xC9, // xor r9d, r9d
        0xFF, 0x15, 0x6D, 0xFF, 0xFF, 0xFF, // call [first import]
        0x48, 0x8B, 0x43, 0x10, // mov rax, [rbx+10]
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert!(
        lines.iter().any(|line| line.contains("= rdx;")),
        "{lines:#?}"
    );
}

#[test]
fn a_calculated_address_on_the_stack_makes_hidden_registers_unsure() {
    let code = [
        0x48, 0x89, 0x5C, 0x24, 0x10, // mov [rsp+10], rbx
        0x48, 0x8D, 0x44, 0x24, 0xE0, // lea rax, [rsp-20]
        0x0F, 0xB6, 0x04, 0x08, // movzx eax, byte [rax+rcx]
        0xC3,
    ];
    let note = |registers: &str| {
        format!(
            "  // Not shown: the saved {registers}. An address on the stack is calculated and could lead there."
        )
    };
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[1], note("rbx"), "{lines:#?}");
    // push esi; push edi; lea eax, [esp-20]; movzx eax, byte [eax+ecx]; pop edi; pop esi; ret
    let code = [
        0x56, 0x57, 0x8D, 0x44, 0x24, 0xE0, 0x0F, 0xB6, 0x04, 0x08, 0x5F, 0x5E, 0xC3,
    ];
    let lines = rust(Kind::Bits32, &code);
    assert_eq!(lines[1], note("esi, edi"), "{lines:#?}");
    // A number that is mixed with the address leads nowhere: mov [rsp+10], rbx; xor rcx, rsp
    let code = [
        0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x33, 0xCC, 0x48, 0x8B, 0xC1, 0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert!(!lines.iter().any(|line| line.contains("//")), "{lines:#?}");
}

/// The same register for two things: these are two variables. A loop keeps its own.
#[test]
fn a_register_can_hold_several_variables() {
    let code = [
        0x8B, 0x01, // 1100: mov eax, [rcx]
        0x89, 0x02, // 1102: mov [rdx], eax
        0x89, 0x42, 0x04, // 1104: mov [rdx+4], eax
        0x8B, 0x41, 0x08, // 1107: mov eax, [rcx+8]
        0x83, 0xC0, 0x01, // 110A: add eax, 1
        0x83, 0xF8, 0x64, // 110D: cmp eax, 64
        0x72, 0xF8, // 1110: jb 110A
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    for line in [
        "eax = read::<u32>(rcx);",
        "eax_2 = read::<u32>(rcx + 8);",
        "eax_2 += 1;",
        "return rax_2;",
    ] {
        assert!(lines.iter().any(|l| l.trim() == line), "{line}: {lines:#?}");
    }
}

#[test]
fn variables_get_names_from_windows_and_from_the_user() {
    let code = [
        0xFF, 0x15, 0x7A, 0xFF, 0xFF, 0xFF, // 1100: call [first import]
        0x48, 0x89, 0xC3, // 1106: mov rbx, rax
        0x48, 0x89, 0x03, // 1109: mov [rbx], rax
        0x89, 0x1D, 0, 0, 0, 0, // 110C: mov [1112], ebx
        0x48, 0x8B, 0xC6, // 1112: mov rax, rsi
        0xC3,
    ];
    let program = |name: &str| {
        let mut program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
        program.set_name(0x1080, Some(name.to_string()));
        program
    };
    let written = |program: &Program, names: &[(&str, &str)]| {
        let names = names
            .iter()
            .map(|(id, name)| (id.to_string(), name.to_string()));
        write_named_rust(program, program.code.functions[0], &names.collect())
    };
    let has = |rust: &Rust, text: &str| {
        let lines: Vec<&str> = rust.lines.iter().map(|line| line.text.as_str()).collect();
        assert!(
            lines.iter().any(|line| line.contains(text)),
            "{text}: {lines:#?}"
        );
    };
    let heap = program("GetProcessHeap");
    let first = written(&heap, &[]);
    has(&first, "heap = GetProcessHeap();");
    has(&first, "heap as u32");
    let variable = first.variables.iter().find(|v| v.word == "heap").unwrap();
    let id = variable.id.clone();
    has(
        &written(&heap, &[(&id, "my heap")]),
        "my_heap = GetProcessHeap();",
    );
    // A name that is a register or a word of Rust would be misleading.
    has(
        &written(&heap, &[(&id, "rcx")]),
        "rcx_value = GetProcessHeap();",
    );
    // No variable has this any more, so it changes nothing.
    assert_eq!(written(&heap, &[("9@77", "old")]).lines, first.lines);
}

#[test]
fn older_decimal_numbers_are_calculated() {
    let code = [
        0xDD, 0x44, 0x24, 0x04, // fld qword [esp+4]
        0xDC, 0x0D, 0x80, 0x11, 0x40, 0, // fmul qword [401180], which is 2.5
        0xD9, 0xFA, // fsqrt
        0xDC, 0x64, 0x24, 0x0C, // fsub qword [esp+0C]
        0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits32, &with_number(&code)),
        [
            "fn start(arg_4, arg_c) {",
            "  return (arg_4 * 2.5).sqrt() - arg_c;",
            "}"
        ]
    );
}

#[test]
fn the_order_of_older_decimal_numbers_counts() {
    // fld [ecx]; fld [edx]; an operation that takes one away; fstp [ecx]
    let rest_of = |operation: u8| {
        let code = [0xDD, 0x01, 0xDD, 0x02, 0xDE, operation, 0xDD, 0x19, 0xC3];
        rust(Kind::Bits32, &code)[1].clone()
    };
    let line =
        |a, sign, b| format!("  write::<f64>(ecx, read::<f64>({a}) {sign} read::<f64>({b}));");
    assert_eq!(rest_of(0xE9), line("ecx", "-", "edx")); // fsubp
    assert_eq!(rest_of(0xE1), line("edx", "-", "ecx")); // fsubrp
    assert_eq!(rest_of(0xF9), line("ecx", "/", "edx")); // fdivp
    assert_eq!(rest_of(0xF1), line("edx", "/", "ecx")); // fdivrp
}

#[test]
fn a_comparison_over_a_detour_is_one_question() {
    let question = |bits: u8, jump: u8| {
        let code = [
            0xDD, 0x01, // fld qword [ecx]
            0xDC, 0x1A, // fcomp qword [edx]
            0xDF, 0xE0, // fnstsw ax
            0xF6, 0xC4, bits, // test ah, bits
            jump, 0x02, // over the next one
            0x89, 0x11, // mov [ecx], edx
            0x31, 0xC0, 0xC3, // xor eax, eax; ret
        ];
        let lines = rust(Kind::Bits32, &code);
        let found = lines.iter().find(|line| line.contains("if "));
        found.cloned().unwrap_or_default()
    };
    let (a, b) = ("read::<f64>(ecx)", "read::<f64>(edx)");
    // The line inside runs if the jump is not taken.
    assert_eq!(question(0x05, 0x7A), format!("  if {a} < {b} {{")); // jp
    assert_eq!(question(0x44, 0x7A), format!("  if {a} == {b} {{"));
    assert_eq!(question(0x41, 0x75), format!("  if {a} > {b} {{")); // jne
    assert_eq!(question(0x01, 0x75), format!("  if {a} >= {b} {{"));
    assert_eq!(question(0x41, 0x74), format!("  if !({a} > {b}) {{")); // je
}

#[test]
fn a_called_function_can_give_back_an_older_decimal_number() {
    let code = [
        0xFF, 0x15, 0x80, 0x10, 0x40, 0, // call [401080]
        0xDC, 0x0D, 0x80, 0x11, 0x40, 0, // fmul qword [401180]
        0xDD, 0x1D, 0, 0x20, 0x40, 0, // fstp qword [402000]
        0xC3,
    ];
    let lines = rust_with(Kind::Bits32, &with_number(&code), "rand_number");
    assert_eq!(
        lines[1..3],
        [
            "  float_1 = rand_number();",
            "  write::<f64>(0x402000, float_1 * 2.5);"
        ]
    );
}

#[test]
fn a_pile_that_is_not_certain_stays_as_it_is() {
    // One way puts a number there and the other one does not.
    let code = [
        0x85, 0xC9, // test ecx, ecx
        0x74, 0x02, // je over the next one
        0xD9, 0xE8, // fld1
        0xFF, 0xC1, // inc ecx
        0xC3,
    ];
    let lines = rust(Kind::Bits32, &code);
    assert!(
        lines.contains(&"    asm!(\"fld1\");".to_string()),
        "{lines:#?}"
    );
}

/// The first line of 64-bit code, and after it `movups [rcx], xmm0`.
fn first_line(code: &[u8]) -> String {
    let code = [code, &[0x0F, 0x11, 0x01, 0xC3]].concat();
    rust(Kind::Bits64, &code)[1].clone()
}

#[test]
fn calculations_with_several_numbers_are_described() {
    let lines: [(&[u8], &str); 20] = [
        (&[0x0F, 0x58, 0xC1], "f32x4(xmm0) + f32x4(xmm1)"),
        (&[0x66, 0x0F, 0x59, 0xC1], "f64x2(xmm0) * f64x2(xmm1)"),
        (&[0x0F, 0x5E, 0x02], "f32x4(xmm0) / read::<f32x4>(rdx)"),
        (&[0x66, 0x0F, 0xFA, 0xC1], "i32x4(xmm0) - i32x4(xmm1)"),
        (&[0x66, 0x0F, 0xEF, 0xC1], "xmm0 ^ xmm1"),
        (&[0x66, 0x0F, 0xDF, 0xC1], "!xmm0 & xmm1"),
        (
            &[0x66, 0x0F, 0x74, 0xC1],
            "mask(i8x16(xmm0) == i8x16(xmm1))",
        ),
        (&[0x66, 0x0F, 0x76, 0xC0], "u128::MAX"),
        (&[0x66, 0x0F, 0x72, 0xE0, 5], "i32x4(xmm0) >> 5"),
        (&[0x66, 0x0F, 0x73, 0xD8, 8], "xmm0 >> 64"),
        (
            &[0x66, 0x0F, 0x70, 0xC1, 0x1B],
            "pick(u32x4(xmm1), [3, 2, 1, 0])",
        ),
        (
            &[0x0F, 0xC6, 0xC1, 0x44],
            "pick(f32x4(xmm0), f32x4(xmm1), [0, 1, 4, 5])",
        ),
        (&[0x0F, 0xC6, 0xC0, 0x55], "pick(f32x4(xmm0), [1, 1, 1, 1])"),
        (
            &[0x0F, 0x12, 0xC1],
            "pick(f32x4(xmm0), f32x4(xmm1), [6, 7, 2, 3])",
        ),
        (
            &[0x66, 0x0F, 0x60, 0xC1],
            "interleave_low(u8x16(xmm0), u8x16(xmm1))",
        ),
        (
            &[0x66, 0x0F, 0x67, 0xC1],
            "narrow(i16x8(xmm0), i16x8(xmm1)) as u8x16",
        ),
        (&[0x0F, 0x5B, 0xC1], "i32x4(xmm1) as f32x4"),
        (
            &[0x0F, 0x16, 0x02],
            "with_number(u64x2(xmm0), 1, read::<u64>(rdx))",
        ),
        (
            &[0x66, 0x0F, 0xC4, 0xC2, 3],
            "with_number(u16x8(xmm0), 3, dx)",
        ),
        (&[0x66, 0x0F, 0x38, 0xDC, 0xC1], "cpu::aesenc(xmm0, xmm1)"),
    ];
    for (code, expected) in lines {
        let line = first_line(code);
        let value = line.split_once(" = ").map_or("", |(_, value)| value);
        assert_eq!(value, format!("{expected};"), "{line}");
    }
}

#[test]
fn newer_instructions_with_three_operands_are_described() {
    // vaddps xmm0, xmm1, xmm2
    assert_eq!(
        first_line(&[0xC5, 0xF0, 0x58, 0xC2]),
        "  xmm0 = f32x4(xmm1) + f32x4(xmm2);"
    );
    // vmulsd xmm0, xmm1, xmm2; movsd [rcx], xmm0
    let code = [0xC5, 0xF3, 0x59, 0xC2, 0xF2, 0x0F, 0x11, 0x01, 0xC3];
    assert_eq!(rust(Kind::Bits64, &code)[1], "  xmm0 = xmm1 * xmm2;");
    // vmovups ymm0, [rcx]; vmovups [rdx], ymm0; vzeroupper
    let code = [
        0xC5, 0xFC, 0x10, 0x01, 0xC5, 0xFC, 0x11, 0x02, 0xC5, 0xF8, 0x77, 0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits64, &code)[1..3],
        ["  ymm0 = read::<u256>(rcx);", "  write::<u256>(rdx, ymm0);"]
    );
}

#[test]
fn a_constant_shows_its_numbers() {
    let code = [
        0x0F, 0x59, 0x05, 0x79, 0, 0, 0, // 1100: mulps xmm0, [1180]
        0x0F, 0x11, 0x01, 0xC3, // movups [rcx], xmm0
    ];
    let mut code = code.to_vec();
    code.resize(0x80, 0xCC);
    for _ in 0..4 {
        code.extend(1.5_f32.to_le_bytes());
    }
    assert_eq!(
        rust(Kind::Bits64, &code)[1],
        "  xmm0_2 = f32x4(xmm0) * f32x4::splat(1.5);"
    );
}

#[test]
fn a_description_that_nobody_needs_is_left_out() {
    // addps xmm0, xmm1; xorps xmm0, xmm0; movups [rcx], xmm0
    let code = [0x0F, 0x58, 0xC1, 0x0F, 0x57, 0xC0, 0x0F, 0x11, 0x01, 0xC3];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[1..3], ["  write::<u128>(rcx, 0);", "  return 0;"]);
}

#[test]
fn words_for_bits_are_those_of_rust() {
    let lines: [(&[u8], &str); 5] = [
        (&[0x0F, 0xC8], "  return eax.swap_bytes();"),
        (&[0xF3, 0x0F, 0xB8, 0xC1], "  return ecx.count_ones();"),
        (&[0x0F, 0xBC, 0xC1], "  return ecx.trailing_zeros();"),
        (&[0x0F, 0xA4, 0xC8, 4], "  return eax << 4 | ecx >> 0x1c;"),
        (&[0xC4, 0xE2, 0x70, 0xF2, 0xC2], "  return !ecx & edx;"),
    ];
    for (code, expected) in lines {
        let lines = rust(Kind::Bits64, &[code, &[0xC3]].concat());
        // A described value has a name before it is given back.
        let text = lines[1..lines.len() - 1].join("\n");
        let text = text.replace("  eax_2 = ", "  return ");
        let text = text.replace("  eax = ", "  return ");
        assert!(text.starts_with(expected), "{text}");
    }
}

/// From the file to the text: the arguments are in other registers, and the small functions that
/// only lead to a library have the names of their targets.
#[test]
fn writes_programs_for_linux() {
    let code = [
        0xBF, 5, 0, 0, 0, // mov edi, 5
        0xBE, 7, 0, 0, 0, // mov esi, 7
        0xE8, 0xF1, 3, 0, 0,    // call the stub of `Open`
        0xC3, // ret
        0x8D, 0x04, 0x37, 0xC3, // 1010: lea eax, [rdi+rsi]; ret
        0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, //
        0x64, 0x48, 0x8B, 0x04, 0x25, 0x28, 0, 0, 0, // 1020: mov rax, fs:[28]
        0xFF, 0x25, 0xD9, 7, 0, 0, 0xCC, // jmp [1808], which holds 1010
    ];
    let program = Program::read(small_elf(Kind::Bits64, &code)).unwrap();
    assert_eq!(program.main, Some(0x1020));
    let rust = |place| {
        let function = program.code.function_at(place).unwrap();
        let lines = write_rust(&program, function);
        lines.into_iter().map(|line| line.text).collect::<Vec<_>>()
    };
    assert_eq!(rust(0x1000), ["fn start() {", "return Open(5, 7);", "}"]);
    assert_eq!(
        rust(0x1010),
        ["fn inner(rdi, rsi) {", "return edi + esi;", "}"]
    );
    assert_eq!(rust(0x1020), ["fn main() {", "return inner();", "}"]);
}

/// Only the lowest byte of `r8` is written. The rest is never looked at, so the function does not
/// get `r8` from its caller.
#[test]
fn a_register_that_is_partly_written_is_no_argument() {
    let code = [
        0x31, 0xC0, // xor eax, eax
        0x44, 0x8A, 0x04, 0x01, // mov r8b, [rcx+rax]
        0x41, 0x80, 0xF0, 0xA5, // xor r8b, a5
        0x44, 0x88, 0x04, 0x02, // mov [rdx+rax], r8b
        0x48, 0xFF, 0xC0, // inc rax
        0x48, 0x83, 0xF8, 0x19, // cmp rax, 19
        0x75, 0xEB, // jne to the mov
        0xC3,
    ];
    let text = rust(Kind::Bits64, &code);
    assert_eq!(text[0], "fn start(rcx, rdx) {");
    assert_eq!(
        text[3],
        "    write::<u8>(rdx + rax, read::<u8>(rcx + rax) ^ 0xa5);"
    );
    // Here the whole register is given back, so its old value counts.
    let code = [0x8A, 0x01, 0xC3]; // mov al, [rcx]; ret
    let text = rust(Kind::Bits64, &code);
    assert_eq!(text[1], "  return rax & !0xff | read::<u8>(rcx);");
}
