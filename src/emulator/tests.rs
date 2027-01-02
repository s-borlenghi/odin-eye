use super::*;
use crate::analysis::testing::{arm_file, code_file};
use crate::elf::testing::small_elf;

const START: u64 = 0x1100;

fn program(kind: Kind, code: &[u8]) -> Program {
    Program::read(code_file(kind, code)).unwrap()
}

/// Runs the code to its end, goes all the way back, and checks that nothing is left of it.
fn run(kind: Kind, code: &[u8], arguments: &[Argument]) -> (Program, Machine) {
    let program = program(kind, code);
    let mut machine = Machine::new(&program, START as u32, arguments).unwrap();
    let first = machine.registers.clone();
    let stack = |machine: &Machine| machine.look(&program, first.stack() - 64, 200);
    let before = stack(&machine);
    machine.run(&program, 10_000, |_| false);
    let (stop, last) = (machine.stop.clone(), machine.registers.clone());
    while machine.back() {}
    assert_eq!(machine.registers, first);
    assert_eq!(stack(&machine), before);
    assert_eq!(machine.steps, 0);
    machine.run(&program, 10_000, |_| false);
    assert_eq!((&machine.stop, &machine.registers), (&stop, &last));
    (program, machine)
}

fn crash(machine: &Machine) -> Fault {
    match machine.stop {
        Some(Stop::Crash { fault, .. }) => fault,
        ref stop => panic!("no crash: {stop:?}"),
    }
}

fn reason(machine: &Machine) -> Reason {
    match crash(machine) {
        Fault::Memory { reason, .. } => reason,
        fault => panic!("{fault:?}"),
    }
}

#[test]
fn a_function_gives_its_result() {
    // Adds the numbers from the first argument down to 1, and then the second argument.
    let code = [
        0x31, 0xC0, // xor eax, eax
        0x01, 0xC8, // add eax, ecx
        0xFF, 0xC9, // dec ecx
        0x75, 0xFA, // jne 1102
        0x01, 0xD0, // add eax, edx
        0xC3,
    ];
    let arguments = [Argument::Number(10), Argument::Number(3)];
    let (_, machine) = run(Kind::Bits64, &code, &arguments);
    assert_eq!(machine.stop, Some(Stop::End { result: 58 }));
    assert_eq!(machine.steps, 33);

    let code = [
        0x8B, 0x44, 0x24, 0x04, // mov eax, [esp+4]
        0x2B, 0x44, 0x24, 0x08, // sub eax, [esp+8]
        0xC2, 0x08, 0x00, // ret 8
    ];
    let (_, machine) = run(Kind::Bits32, &code, &arguments);
    assert_eq!(machine.stop, Some(Stop::End { result: 7 }));
    assert_eq!(machine.registers.stack(), machine.first_stack() + 12);
}

#[test]
fn texts_are_put_into_memory() {
    let code = [0x0F, 0xB7, 0x41, 0x02, 0x02, 0x02, 0xC3]; // movzx eax, word [rcx+2]; add al, [rdx]
    let arguments = ["L\"ab\"", "\"\u{1}\""].map(|text| text.parse().unwrap());
    let (_, machine) = run(Kind::Bits64, &code, &arguments);
    assert_eq!(
        machine.stop,
        Some(Stop::End {
            result: u64::from(b'b') + 1
        })
    );
}

#[test]
fn arguments_are_read_from_words() {
    let read = |text: &str| text.parse::<Argument>();
    assert_eq!(read(" 12 "), Ok(Argument::Number(12)));
    assert_eq!(read("0xff"), Ok(Argument::Number(255)));
    assert_eq!(read("-1"), Ok(Argument::Number(u64::MAX)));
    assert_eq!(read("\"a\\b\""), Ok(Argument::Text("a\\b".to_string())));
    assert_eq!(read("L\"\""), Ok(Argument::WideText(String::new())));
    for wrong in [
        "",
        "-",
        "abc",
        "0x",
        "+5",
        "--5",
        "\"",
        "1 2",
        "99999999999999999999",
    ] {
        assert_eq!(read(wrong), Err(()), "{wrong}");
    }
}

#[test]
fn says_why_it_would_crash() {
    let after = |kind, code: &[u8]| run(kind, code, &[]).1;
    // mov eax, [rcx]
    assert_eq!(
        reason(&after(Kind::Bits64, &[0x8B, 0x01, 0xC3])),
        Reason::Null
    );
    // div ecx
    assert_eq!(
        crash(&after(Kind::Bits64, &[0xF7, 0xF1, 0xC3])),
        Fault::Division
    );
    // mov [rip], eax: the code itself
    let machine = after(Kind::Bits64, &[0x89, 0x05, 0, 0, 0, 0, 0xC3]);
    assert_eq!(reason(&machine), Reason::OnlyReading);
    // jmp rsp
    assert_eq!(reason(&after(Kind::Bits64, &[0xFF, 0xE4])), Reason::NoCode);
    // int3
    let machine = after(Kind::Bits32, &[0xCC]);
    assert_eq!(crash(&machine), Fault::Interrupt { number: 3 });
    // movaps xmm0, [rsp]: behind a call, this is never a place that can be divided by 16
    let machine = after(Kind::Bits64, &[0x0F, 0x28, 0x04, 0x24, 0xC3]);
    assert!(matches!(crash(&machine), Fault::Alignment { .. }));
    // cpuid, and then an instruction that this processor does not have
    let machine = after(Kind::Bits64, &[0x0F, 0xA2, 0xC5, 0xF8, 0x77, 0xC3]);
    assert_eq!(crash(&machine), Fault::Unknown);
    assert_eq!(machine.steps, 1);
}

#[test]
fn a_function_that_calls_itself_fills_the_stack() {
    // call 1100
    let program = program(Kind::Bits64, &[0xE8, 0xFB, 0xFF, 0xFF, 0xFF]);
    let mut machine = Machine::new(&program, START as u32, &[]).unwrap();
    machine.run(&program, 1_000_000, |_| false);
    assert_eq!(reason(&machine), Reason::StackFull);
    // Only the last steps are remembered, and going back stops there.
    let steps = machine.steps;
    while machine.back() {}
    assert_eq!(steps - machine.steps, MOST_PAST as u64);
}

/// The first import has this name.
fn with_windows(name: &str, code: &[u8]) -> (Program, Machine) {
    let mut program = program(Kind::Bits64, code);
    program.imports[0].functions[0] = Function::Name(name.to_string());
    let machine = Machine::new(&program, START as u32, &[]).unwrap();
    (program, machine)
}

#[test]
fn memory_that_was_asked_for_is_watched() {
    let code = |last: [u8; 4]| {
        let mut code = vec![0xB9, 0x10, 0, 0, 0]; // mov ecx, 10h
        code.extend([0xFF, 0x15, 0x75, 0xFF, 0xFF, 0xFF]); // call [first import]
        code.extend(last);
        code.push(0xC3);
        code
    };
    let result = |last| {
        let (program, mut machine) = with_windows("malloc", &code(last));
        machine.run(&program, 100, |_| false);
        machine
    };
    let machine = result([0x8A, 0x40, 0x0F, 0x90]); // mov al, [rax+15]
    assert_eq!(machine.registers.general[0] as u8, NOT_FILLED);
    assert!(matches!(machine.stop, Some(Stop::End { .. })));
    let machine = result([0x8A, 0x40, 0x10, 0x90]); // mov al, [rax+16]
    assert_eq!(reason(&machine), Reason::Behind);
}

#[test]
fn memory_that_was_given_back_cannot_be_used() {
    // mov rcx, rax; call [first import]; mov al, [rcx]; ret
    let code = [
        0x48, 0x89, 0xC1, 0xFF, 0x15, 0x77, 0xFF, 0xFF, 0xFF, 0x8A, 0x01, 0xC3,
    ];
    let (program, mut machine) = with_windows("free", &code);
    let block = machine.ask_for_memory(16, 0).unwrap();
    machine.registers.general[0] = block;
    machine.memory.changes.clear();
    machine.run(&program, 100, |_| false);
    assert_eq!(reason(&machine), Reason::GivenBack);
    machine.back();
    machine.back();
    assert_eq!(machine.look(&program, block, 20).len(), 16);
}

#[test]
fn the_user_answers_for_windows() {
    // push 5; call [first import]; inc eax; ret
    let code = [0x6A, 0x05, 0xFF, 0x15, 0x80, 0x10, 0x40, 0, 0x40, 0xC3];
    let mut program = program(Kind::Bits32, &code);
    for (name, is_known, arguments, distance) in
        [("SetErrorMode", true, 1, 0), ("Open", false, 4, 4)]
    {
        program.imports[0].functions[0] = Function::Name(name.to_string());
        let mut machine = Machine::new(&program, START as u32, &[]).unwrap();
        let stack = machine.registers.stack();
        machine.run(&program, 100, |_| false);
        let Some(Stop::Question {
            arguments: found,
            is_known: known,
            ..
        }) = machine.stop.clone()
        else {
            panic!("{:?}", machine.stop);
        };
        assert_eq!((found[0], found.len(), known), (5, arguments, is_known));
        // It does not go on without an answer.
        machine.step(&program);
        assert_eq!(machine.steps, 2);

        machine.answer(&program, 41);
        assert_eq!(machine.stop, None);
        // A function of Windows takes its arguments from the stack, the others leave them there.
        assert_eq!(machine.registers.stack(), stack - distance);
        machine.step(&program);
        assert_eq!(machine.registers.general[0], 42);
        machine.back();
        machine.back();
        assert!(matches!(machine.stop, Some(Stop::Question { .. })));
    }
}

#[test]
fn a_function_can_end_with_a_jump_to_windows() {
    // jmp [first import]
    let (program, mut machine) = with_windows("Open", &[0xFF, 0x25, 0x7A, 0xFF, 0xFF, 0xFF]);
    machine.step(&program);
    machine.answer(&program, 7);
    assert_eq!(machine.stop, Some(Stop::End { result: 7 }));
    machine.back();
    assert!(matches!(machine.stop, Some(Stop::Question { .. })));
}

#[test]
fn copying_too_much_shows_where_the_memory_ends() {
    // mov r8d, -1; mov rcx, rsp; mov rdx, rsp; call [first import]
    let code = [
        0x41, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x48, 0x89, 0xE1, 0x48, 0x89, 0xE2, 0xFF, 0x15, 0x6E,
        0xFF, 0xFF, 0xFF,
    ];
    let (program, mut machine) = with_windows("memcpy", &code);
    machine.run(&program, 100, |_| false);
    let Some(Stop::Crash {
        fault: Fault::Memory { access, .. },
        inside,
    }) = &machine.stop
    else {
        panic!("{:?}", machine.stop);
    };
    assert_eq!((*access, inside.as_deref()), (Access::Read, Some("memcpy")));
}

#[test]
fn a_call_can_be_one_step() {
    let mut code = vec![0xE8, 0x0B, 0, 0, 0, 0xC3]; // 1100: call 1110; ret
    code.resize(0x10, 0xCC);
    code.extend([0x90, 0x90, 0xC3]);
    let program = program(Kind::Bits64, &code);
    let here = |machine: &Machine| machine.place_in_file(machine.registers.next);
    let mut machine = Machine::new(&program, START as u32, &[]).unwrap();
    machine.step_over(&program, 100, |_| false);
    assert_eq!((here(&machine), machine.steps), (Some(0x1105), 4));
    while machine.back() {}

    machine.step(&program);
    assert_eq!(here(&machine), Some(0x1110));
    machine.step(&program);
    machine.step_out(&program, 100, |_| false);
    assert_eq!(here(&machine), Some(0x1105));
    machine.step_out(&program, 100, |_| false);
    assert!(matches!(machine.stop, Some(Stop::End { .. })));
}

#[test]
fn a_repeated_instruction_can_be_very_long() {
    // mov edi, [the data]; mov ecx, 2000h; rep lodsb; ret
    let code = [
        0x48, 0x89, 0xE6, 0xFC, 0xB9, 0x80, 0, 0, 0, 0xF3, 0xAC, 0xC3,
    ];
    let (_, machine) = run(Kind::Bits64, &code, &[]);
    assert!(matches!(machine.stop, Some(Stop::End { .. })));
    assert_eq!(machine.registers.general[1], 0);
    assert_eq!(machine.registers.general[6], machine.first_stack() + 0x80);
}

#[test]
fn any_code_is_calculated_without_a_crash_of_the_tool() {
    let mut seed = 5_u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        seed >> 33
    };
    for round in 0..3000 {
        let code: Vec<u8> = (0..60).map(|_| next() as u8).collect();
        let kind = if round % 2 == 0 {
            Kind::Bits64
        } else {
            Kind::Bits32
        };
        let program = program(kind, &code);
        let arguments = [next(), next() % 100].map(Argument::Number);
        let Some(mut machine) = Machine::new(&program, START as u32, &arguments) else {
            continue;
        };
        let first = machine.registers.clone();
        machine.run(&program, 200, |_| false);
        machine.answer(&program, next());
        while machine.back() {}
        assert_eq!(machine.registers, first);
    }
}

#[test]
fn calculates_programs_for_linux() {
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
    let arguments = [Argument::Number(30), Argument::Number(12)];
    let start = |place| Machine::new(&program, place, &arguments).unwrap();

    let mut machine = start(0x1010);
    machine.run(&program, 100, |_| false);
    assert_eq!(machine.stop, Some(Stop::End { result: 42 }));

    // Through an address that the loader writes.
    let mut machine = start(0x1020);
    machine.step(&program);
    assert_eq!(machine.registers.general[0], STACK_GUARD);
    machine.run(&program, 100, |_| false);
    assert_eq!(machine.stop, Some(Stop::End { result: 42 }));

    let mut machine = start(0x1000);
    machine.run(&program, 100, |_| false);
    let Some(Stop::Question {
        name, arguments, ..
    }) = &machine.stop
    else {
        panic!("{:?}", machine.stop);
    };
    assert_eq!((name.as_str(), &arguments[..2]), ("Open", &[5, 7][..]));
    machine.answer(&program, 9);
    machine.run(&program, 100, |_| false);
    assert_eq!(machine.stop, Some(Stop::End { result: 9 }));
}

#[test]
fn damaged_programs_for_linux_do_no_harm() {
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
    for kind in [Kind::Bits32, Kind::Bits64] {
        let good = small_elf(kind, &code);
        // Bytes that say something: the rest is 0.
        for position in (0..good.len()).filter(|&position| good[position] != 0) {
            for value in [0, 0xFF] {
                let mut bytes = good.clone();
                bytes[position] = value;
                let Ok(program) = Program::read(bytes) else {
                    continue;
                };
                for function in program.code.functions.iter().take(4) {
                    crate::analysis::write_rust(&program, *function);
                    if let Some(mut machine) = Machine::new(&program, function.start, &[]) {
                        machine.run(&program, 50, |_| false);
                    }
                }
            }
        }
    }
}

#[test]
fn code_for_arm_is_refused() {
    let file = arm_file(&[0xD65F_03C0]);
    let program = Program::read(file).unwrap();
    assert!(Machine::new(&program, 0x1100, &[]).is_none());
}
