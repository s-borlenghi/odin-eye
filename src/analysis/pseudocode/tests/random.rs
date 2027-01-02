//! Invented random programs: every step must do the same as the instructions.

use super::*;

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
    types: Types,
    /// How many fields and items of lists were compared with their address.
    spots: usize,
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
            types: Types::default(),
            spots: 0,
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
            // A copy may hold only the bytes that something looks at.
            let size = self
                .variables
                .as_ref()
                .and_then(|all| all.label_of(*variable));
            let bytes = match size.map_or(8, |label| label.size) {
                size if *place < XMM0 || size <= 4 => mask(size.max(1)).into(),
                _ => u128::MAX,
            };
            let held = self.held.get(variable).map(|held| held & bytes);
            assert_eq!(held, Some(register & bytes), "{key:?} {place}");
        }
    }

    /// A field or an item of a list must be the place whose address it replaces.
    fn check_spots(&mut self, key: (usize, usize), value: &Value) {
        let Some(variables) = &self.variables else {
            return;
        };
        let mut found = 0;
        value.each(&mut |part| {
            let Value::Read { size, place } = part else {
                return;
            };
            let Some(spot) = self.types.spot(place, *size, variables, key) else {
                return;
            };
            let (index, offset) = match spot.what {
                What::Field => (0, spot.field.offset),
                What::Item { index, more } => (
                    index.map_or(0, |index| self.ask(index) as i64),
                    more * i64::from(spot.field.size),
                ),
            };
            let sum = (self.ask(spot.base) as i64)
                .wrapping_add(index.wrapping_mul(spot.field.size.into()))
                .wrapping_add(offset);
            let word = mask(self.types.word());
            assert_eq!(sum as u64 & word, self.ask(place) as u64 & word, "{part:?}");
            found += 1;
        });
        self.spots += found;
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
                for value in values_in(&step.action) {
                    self.check_spots(key, value);
                }
                if let Action::Write { size, place, .. } = &step.action {
                    self.check_spots(key, &read(*size, place.clone()));
                }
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
    /// Fields and items of lists.
    spots: usize,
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
    // Every other time as if all ends had a label.
    let all = 0..(round % 2) as usize * blocks.len();
    let labels: HashSet<usize> = all.collect();
    let (mut split, mut split_ways) = (blocks.clone(), ways.clone());
    split_ends(&mut split, &mut split_ways, &labels);
    split_entries(&mut split, &mut split_ways);
    let order = reached(&split_ways);
    let mut flow = Flow {
        blocks: split.clone(),
        ways: &split_ways,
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
    sums.before += count(&split);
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
        let variables = Variables::find(&flow);
        short.types = Types::find(&flow, &variables, 8, &no_origin(&Known::default()));
        short.variables = Some(variables);
        short.run(&flow.blocks, &split_ways);
        sums.spots += short.spots;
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
        spots,
    } = sums;
    assert!(spots > 100, "{spots}");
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
        spots,
    } = sums;
    assert!(spots > 100, "{spots}");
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
    let (mut excused, mut spots) = (0, 0);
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
        // Every other time as if all ends had a label.
        let all = 0..(round % 2) as usize * blocks.len();
        let labels: HashSet<usize> = all.collect();
        let (mut split, mut split_ways) = (blocks.clone(), ways.clone());
        split_ends(&mut split, &mut split_ways, &labels);
        split_entries(&mut split, &mut split_ways);
        let order = reached(&split_ways);
        let mut flow = Flow {
            blocks: split.clone(),
            ways: &split_ways,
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
        let mut kept: Vec<u32> = steps.iter().filter(is_event).map(|s| s.address).collect();
        // Of a block that is there twice, one can show as an argument what the other one pushes.
        let count = |blocks: &[Block], address: u32, wanted: &dyn Fn(&&Step) -> bool| {
            let steps = blocks.iter().flat_map(|block| &block.steps);
            steps
                .filter(|step| wanted(step) && step.address == address)
                .count()
        };
        kept.retain(|&address| {
            let pushed = count(&split, address, &is_push);
            pushed == 0 || pushed == count(&flow.blocks, address, &is_event)
        });

        for seed in 0..4 {
            let mut plain = Machine::new(round * 100 + seed);
            for register in &mut plain.registers[..16] {
                *register &= 0xFFFF_FFFF;
            }
            plain.sees_stack = true;
            let mut short = Machine::new(0);
            short.registers = plain.registers;
            plain.run(&blocks, &ways);
            let variables = Variables::find(&flow);
            short.types = Types::find(&flow, &variables, 4, &no_origin(&Known::default()));
            short.variables = Some(variables);
            short.run(&flow.blocks, &split_ways);
            spots += short.spots;
            let found_lost = plain.found_lost.get();
            let plain = plain.seen.iter().filter(|seen| kept.contains(&seen.0));
            let plain: Vec<_> = plain.collect();
            short.seen.retain(|seen| kept.contains(&seen.0));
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
    assert!(spots > 100, "{spots}");
    assert!(excused < 5, "{excused}");
    assert!(found > calls / 2, "{found} of {calls}");
    assert!(pushes[1] < pushes[0] / 2, "{pushes:?}");
}

fn no_origin(known: &Known) -> Origin<'_> {
    Origin {
        known,
        function: 0,
        is_part: false,
        base: 0,
    }
}
