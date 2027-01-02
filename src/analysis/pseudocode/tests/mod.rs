//! Fixed examples: the text that is expected for some lines of code.

mod random;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use super::calls::rules::Rules;
use super::calls::stack::Stack;
use super::flow::{Flow, values_in};
use super::lift::{Action, Block, Step, lift};
use super::structure::{Ways, reached};
use super::types::{Types, What};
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
            "fn start() -> u32 {",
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
            "fn start(ecx: u32) -> u64 {",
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
        ["fn start(arg_4: u32) {", "  return Open(arg_4, 7);", "}"]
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
        [
            "fn start(ecx: u32, edx: u32) {",
            "  return Open(edx, ecx);",
            "}"
        ]
    );
}

#[test]
fn unknown_instructions_stay_as_they_are() {
    let lines = rust(Kind::Bits64, &[0x0F, 0xA2, 0xC3]);
    assert_eq!(lines[1], "  asm!(\"cpuid\");");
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
            "fn start(milliseconds: u64) {",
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
    assert_eq!(lines[0], "fn start(arg_4: u32) -> u32 {");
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
    assert_eq!(lines[0], "fn start(arg_4: u32) -> u32 {", "{lines:#?}");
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
            "fn start(xmm0: f64, xmm1: f64) -> f64 {",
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
fn a_structure_can_lead_to_others_and_to_lists() {
    let code = [
        0x48, 0x8B, 0x41, 0x08, // mov rax, [rcx+8]
        0x8B, 0x14, 0x90, // mov edx, [rax+rdx*4]
        0x03, 0x50, 0x04, // add edx, [rax+4]
        0x4C, 0x8B, 0x41, 0x10, // mov r8, [rcx+10]
        0x41, 0x89, 0x50, 0x18, // mov [r8+18], edx
        0xF2, 0x0F, 0x10, 0x49, 0x20, // movsd xmm1, [rcx+20]
        0xF2, 0x0F, 0x58, 0xC9, // addsd xmm1, xmm1
        0xF2, 0x41, 0x0F, 0x11, 0x48, 0x20, // movsd [r8+20], xmm1
        0x0F, 0xB6, 0x41, 0x10, // movzx eax, byte [rcx+10]
        0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits64, &code),
        [
            "struct A { field_8: &mut [u32], field_10: &mut B, field_20: f64 } // rcx",
            "struct B { field_18: u32, field_20: f64 } // r8",
            "fn start(rcx: &mut A, rdx: u64) -> u8 {",
            "  rax = rcx.field_8;",
            "  r8 = rcx.field_10;",
            "  r8.field_18 = rax[rdx] + rax[1];",
            "  xmm1 = rcx.field_20;",
            "  r8.field_20 = xmm1 + xmm1;",
            "  return rcx.field_10 as u8;",
            "}"
        ]
    );
}

/// The address moves on by less than the distance of the fields: that is a list with steps.
#[test]
fn what_does_not_fit_is_no_structure() {
    let code = [
        0x8B, 0x01, // 1100: mov eax, [rcx]
        0x03, 0x41, 0x04, // 1102: add eax, [rcx+4]
        0x48, 0x83, 0xC1, 0x04, // 1105: add rcx, 4
        0x85, 0xC0, // 1109: test eax, eax
        0x75, 0xF3, // 110B: jne 1100
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[0], "fn start(rcx: u64) -> u64 {", "{lines:#?}");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("read::<u32>(rcx + 4)"))
    );
    // With a step over both, each round has its own structure.
    let mut code = code;
    code[8] = 8;
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[0], "struct A { field_0: u32, field_4: u32 } // rcx");
    // The same place can be used in two sizes, and only the whole is a field.
    let code = [
        0x48, 0x8B, 0x41, 0x08, // mov rax, [rcx+8]
        0xC6, 0x41, 0x08, 0x01, // mov byte [rcx+8], 1
        0x66, 0x89, 0x41, 0x0C, // mov [rcx+0C], ax
        0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits64, &code),
        [
            "struct A { field_8: u64 } // rcx",
            "fn start(rcx: &mut A) -> u64 {",
            "  rax = rcx.field_8;",
            "  write::<u8>(rcx + 8, 1);",
            "  write::<u16>(rcx + 0xc, ax);",
            "  return rax;",
            "}"
        ]
    );
}

#[test]
fn a_function_without_a_result_gives_nothing_back() {
    let code = [
        0x85, 0xC9, // test ecx, ecx
        0x74, 0x05, // je over the next one
        0xB8, 1, 0, 0, 0,    // mov eax, 1
        0xC3, // ret
        0xC3, // ret
    ];
    // Only one of the two ways writes eax, so nobody can rely on it.
    let code = [&code[..3], &[6], &code[4..]].concat();
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[0], "fn start(ecx: u32) {", "{lines:#?}");
    assert!(lines.iter().any(|line| line.trim() == "return;"));
    assert!(!lines.iter().any(|line| line.contains("rax")), "{lines:#?}");
}

#[test]
fn single_copies_are_translated() {
    // movsd; stosb; ret
    let lines = rust(Kind::Bits32, &[0xA5, 0xAA, 0xC3]);
    assert_eq!(
        lines,
        [
            "struct A { field_0: u32, field_4: u8 } // edi",
            "fn start() {",
            "  edi.field_0 = read::<u32>(esi);",
            "  edi.field_4 = al;",
            "  return;",
            "}"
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
        "eax = rcx.field_0;",
        "eax_2 = rcx.field_8;",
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
        write_named_rust(
            program,
            program.code.functions[0],
            &names.collect(),
            &Known::default(),
        )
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
            "fn start(arg_4: f64, arg_c: f64) -> f64 {",
            "  return (arg_4 * 2.5).sqrt() - arg_c;",
            "}"
        ]
    );
}

#[test]
fn a_division_by_a_constant_is_shown_as_one() {
    let code = [
        0xB8, 0x93, 0x24, 0x49, 0x92, // mov eax, 92492493
        0xF7, 0xE9, // imul ecx
        0x01, 0xCA, // add edx, ecx
        0xC1, 0xFA, 0x02, // sar edx, 2
        0x89, 0xD0, // mov eax, edx
        0xC1, 0xE8, 0x1F, // shr eax, 1f
        0x01, 0xD0, // add eax, edx
        0xC3,
    ];
    let expected = [
        "fn start(ecx: u32) -> u32 {",
        "  return (ecx as i32 / 7) as u32;",
        "}",
    ];
    assert_eq!(rust(Kind::Bits64, &code), expected);
}

#[test]
fn results_stand_where_they_are_decided() {
    // Looks for a number in a list. All ways out share one end.
    let code = [
        0x48, 0x8B, 0x01, // mov rax, [rcx]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x0D, // je to the end
        0x39, 0x10, // cmp [rax], edx
        0x74, 0x0B, // je to the ret
        0x48, 0x8B, 0x40, 0x10, // mov rax, [rax+10]
        0x48, 0x85, 0xC0, // test rax, rax
        0x75, 0xF3, // jne to the cmp
        0x31, 0xC0, // xor eax, eax
        0xC3,
    ];
    assert_eq!(
        rust(Kind::Bits64, &code),
        [
            "struct A { field_0: u32, field_10: &mut A } // rax",
            "fn start(rcx: u64, edx: u32) -> &mut A {",
            "  rax = read::<u64>(rcx);",
            "  if rax == 0 {",
            "    return 0;",
            "  }",
            "  while rax.field_0 != edx {",
            "    rax = rax.field_10;",
            "    if rax == 0 {",
            "      return 0;",
            "    }",
            "  }",
            "  return rax;",
            "}",
        ]
    );
}

#[test]
fn a_loop_with_two_entries_gets_one() {
    let code = [
        0x31, 0xC0, // xor eax, eax
        0x85, 0xC9, // test ecx, ecx
        0x74, 0x03, // je into the loop
        0x83, 0xC0, 0x05, // add eax, 5
        0x01, 0xD0, // add eax, edx
        0xFF, 0xC9, // dec ecx
        0x75, 0xF7, // jne to the add 5
        0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert!(
        lines.iter().any(|line| line.contains("loop {")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("match")),
        "{lines:?}"
    );
}

#[test]
fn the_protection_of_the_stack_is_left_out() {
    let code = [
        0x48, 0x83, 0xEC, 0x28, // sub rsp, 28
        0xB8, 5, 0, 0, 0, // mov eax, 5
        0x48, 0x8B, 0x4C, 0x24, 0x20, // mov rcx, [rsp+20]
        0x48, 0x33, 0xCC, // xor rcx, rsp
        0xFF, 0x15, 0x69, 0xFF, 0xFF, 0xFF, // call [first import]
        0x48, 0x83, 0xC4, 0x28, // add rsp, 28
        0xC3,
    ];
    let lines = rust_with(Kind::Bits64, &code, "__security_check_cookie");
    assert_eq!(lines, ["fn start() -> u32 {", "  return 5;", "}"]);
}

#[test]
fn a_copy_is_no_new_variable() {
    let code = [
        0x53, // push rbx
        0x48, 0x83, 0xEC, 0x20, // sub rsp, 20
        0x48, 0x89, 0xCB, // mov rbx, rcx
        0xFF, 0x15, 0x72, 0xFF, 0xFF, 0xFF, // call [first import]
        0x48, 0x8B, 0x03, // mov rax, [rbx]
        0x48, 0x83, 0xC4, 0x20, // add rsp, 20
        0x5B, 0xC3,
    ];
    let lines = rust(Kind::Bits64, &code);
    assert_eq!(lines[2], "  return read::<u64>(rcx);", "{lines:?}");
    // A name that the user gave to the copy before still counts.
    let mut program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    program.set_name(0x1080, Some("Open".to_string()));
    let names = [("3@1105".to_string(), "list".to_string())].into();
    let named = write_named_rust(
        &program,
        program.code.functions[0],
        &names,
        &Known::default(),
    );
    assert!(named.lines[2].text.contains("list"), "{:?}", named.lines);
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
        [
            "fn inner(edi: u32, esi: u32) -> u32 {",
            "return edi + esi;",
            "}"
        ]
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
    assert_eq!(text[0], "fn start(rcx: u64, rdx: u64) -> u64 {");
    assert_eq!(
        text[3],
        "    write::<u8>(rdx + rax, read::<u8>(rcx + rax) ^ 0xa5);"
    );
    // Here the whole register is given back, so its old value counts.
    let code = [0x8A, 0x01, 0xC3]; // mov al, [rcx]; ret
    let text = rust(Kind::Bits64, &code);
    assert_eq!(text[1], "  return rax & !0xff | read::<u8>(rcx);");
}

/// Three functions: the first one takes an address from the data and gives it to both others.
/// Each of them uses other fields.
const PLAYERS: [u8; 62] = [
    0x48, 0x83, 0xEC, 0x28, // 1100: sub rsp, 28
    0x48, 0x8B, 0x0D, 0xB5, 0xFF, 0xFF, 0xFF, // 1104: mov rcx, [10C0]
    0xE8, 0x10, 0, 0, 0, // 110B: call 1120
    0x48, 0x8B, 0x0D, 0xA9, 0xFF, 0xFF, 0xFF, // 1110: mov rcx, [10C0]
    0xE8, 0x14, 0, 0, 0, // 1117: call 1130
    0x48, 0x83, 0xC4, // add rsp, 28 (and over the next function)
    0x28, // 111F
    0xC7, 0x41, 0x10, 5, 0, 0, 0, // 1120: mov [rcx+10], 5
    0x8B, 0x41, 0x20, // 1127: mov eax, [rcx+20]
    0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, // 112A: ret
    0xF3, 0x0F, 0x10, 0x41, 0x24, // 1130: movss xmm0, [rcx+24]
    0xF3, 0x0F, 0x11, 0x41, 0x28, // 1135: movss [rcx+28], xmm0
    0x8B, 0x41, 0x20, // 113A: mov eax, [rcx+20]
    0xC3, // 113D: ret
];

fn lines_with(program: &Program, address: u32, known: &Known) -> (Vec<String>, Vec<RustMark>) {
    let function = program.code.function_at(address).unwrap();
    let rust = write_named_rust(program, function, &HashMap::new(), known);
    let lines = rust.lines.into_iter().map(|line| line.text).collect();
    (lines, rust.marks)
}

/// Gives a name to a word, as if it was pressed in the finished text.
fn press(program: &Program, known: &mut Known, address: u32, word: &str, name: &str) -> bool {
    let (_, marks) = lines_with(program, address, known);
    let id = marks.into_iter().find(|mark| mark.word == word).unwrap().id;
    let function = program.code.function_at(address).unwrap();
    known.rename(program, function, &id, name)
}

#[test]
fn a_named_structure_is_known_in_other_functions() {
    let program = Program::read(code_file(Kind::Bits64, &PLAYERS)).unwrap();
    let mut known = Known::default();
    assert!(press(&program, &mut known, 0x1120, "A", "Player"));
    assert!(press(&program, &mut known, 0x1120, "field_20", "health"));
    let (lines, marks) = lines_with(&program, 0x1120, &known);
    // What another function found is shown here as well.
    assert_eq!(
        lines[0],
        "struct Player { field_10: u32, health: u32, field_24: f32, field_28: f32 } // rcx"
    );
    assert_eq!(lines[1], "fn sub_140001120(rcx: &mut Player) -> u32 {");
    assert_eq!(lines[2], "rcx.field_10 = 5;");
    assert_eq!(lines[3], "return rcx.health;");
    for mark in &marks {
        assert!(lines[mark.line][mark.at..].starts_with(&mark.word));
    }
    assert_eq!(marks.last().unwrap().id, "field 1@start 20");

    let (lines, _) = lines_with(&program, 0x1130, &known);
    assert_eq!(lines[1], "fn sub_140001130(rcx: &mut Player) {");
    assert!(
        lines.iter().any(|line| line == "return rcx.health;"),
        "{lines:#?}"
    );
    let (lines, _) = lines_with(&program, 0x1100, &known);
    assert!(lines[0].starts_with("struct Player {"), "{lines:#?}");

    // Another name counts everywhere.
    press(&program, &mut known, 0x1130, "Player", "Hero");
    assert!(lines_with(&program, 0x1120, &known).0[1].contains("&mut Hero"));
    // It can be another one in a single function.
    let id = "struct 1@start";
    let function = program.code.function_at(0x1130).unwrap();
    assert!(known.take_out(&program, function, id));
    assert!(!known.take_out(&program, function, id));
    assert!(lines_with(&program, 0x1130, &known).0[1].contains("&mut A"));
    assert!(lines_with(&program, 0x1120, &known).0[1].contains("&mut Hero"));
    // The same name again brings it back.
    press(&program, &mut known, 0x1130, "A", "Hero");
    assert!(lines_with(&program, 0x1130, &known).0[1].contains("&mut Hero"));
    assert_eq!((known.structures.len(), known.count()), (1, 2));

    // Without a name the fields keep theirs, and without any name nothing is left.
    press(&program, &mut known, 0x1130, "Hero", "");
    assert!(lines_with(&program, 0x1120, &known).0[3].contains("rcx.health"));
    press(&program, &mut known, 0x1130, "health", "");
    assert_eq!(known, Known::default());
}

#[test]
fn a_field_can_have_a_name_without_its_structure() {
    let program = Program::read(code_file(Kind::Bits64, &PLAYERS)).unwrap();
    let mut known = Known::default();
    press(&program, &mut known, 0x1130, "field_24", "type");
    press(&program, &mut known, 0x1130, "field_28", "type");
    press(&program, &mut known, 0x1130, "field_20", "field_99");
    let (lines, _) = lines_with(&program, 0x1130, &known);
    assert_eq!(
        lines[0],
        "struct A { field_10: u32, field_99_value: u32, type_value: f32, type_value_2: f32 } // rcx"
    );
    assert!(lines_with(&program, 0x1120, &known).0[3].contains("field_99_value"));
    for word in ["type_value_2", "type_value", "field_99_value"] {
        press(&program, &mut known, 0x1120, word, "");
    }
    assert_eq!(known, Known::default());
    assert!(!known.rename(&program, program.code.functions[0], "field x 1", "a"));
    assert!(!known.rename(
        &program,
        program.code.functions[0],
        "struct 1@start.zz",
        "a"
    ));
}

#[test]
fn a_structure_inside_of_another_one_has_a_name_too() {
    let code = [
        0x48, 0x8B, 0x41, 0x08, // mov rax, [rcx+8]
        0x4C, 0x8B, 0x41, 0x10, // mov r8, [rcx+10]
        0x41, 0x89, 0x50, 0x18, // mov [r8+18], edx
        0x48, 0x8B, 0x49, 0x18, // mov rcx, [rcx+18]
        0x89, 0x51, 0x0C, // mov [rcx+0C], edx
        0xC3,
    ];
    let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    let mut known = Known::default();
    let (before, _) = lines_with(&program, 0x1100, &known);
    press(&program, &mut known, 0x1100, "B", "Weapon");
    press(&program, &mut known, 0x1100, "field_c", "count");
    let (lines, _) = lines_with(&program, 0x1100, &known);
    assert_eq!(before.len(), lines.len());
    assert!(lines[0].contains("field_10: &mut Weapon"), "{lines:#?}");
    // The others keep their letters.
    assert!(lines[0].starts_with("struct A {") && lines[2].starts_with("struct C {"));
    assert!(
        lines.iter().any(|line| line.ends_with(".count = edx;")),
        "{lines:#?}"
    );
}

/// The second address is calculated from the first one, which fits no structure without a name.
#[test]
fn two_structures_with_the_same_name_do_not_disappear() {
    let code = [
        0x0F, 0xB7, 0x41, 0x04, // movzx eax, word [rcx+4]
        0x8B, 0x51, 0x3C, // mov edx, [rcx+3C]
        0x48, 0x01, 0xCA, // add rdx, rcx
        0x89, 0x42, 0x10, // mov [rdx+10], eax
        0x89, 0x42, 0x18, // mov [rdx+18], eax
        0xC3,
    ];
    let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    let mut known = Known::default();
    press(&program, &mut known, 0x1100, "A", "Header");
    press(&program, &mut known, 0x1100, "B", "Header");
    let (lines, _) = lines_with(&program, 0x1100, &known);
    assert!(lines[0].starts_with("struct Header {"), "{lines:#?}");
    assert!(lines[1].contains("rcx: &mut Header"), "{lines:#?}");
}

/// The end is written twice, and then the result is no variable of its own any more.
#[test]
fn what_is_shown_can_be_renamed_also_behind_a_copied_end() {
    let code = [
        0x48, 0x8B, 0x51, 0x08, // 1100: mov rdx, [rcx+8]
        0x83, 0x7A, 0x10, 0x05, // 1104: cmp dword [rdx+10], 5
        0x72, 0x0C, // 1108: jb 1116
        0x48, 0x83, 0xC2, 0x28, // 110A: add rdx, 28
        0x4C, 0x39, 0xC2, // 110E: cmp rdx, r8
        0x75, 0xF1, // 1111: jne 1104
        0x31, 0xC0, // 1113: xor eax, eax
        0xC3, // 1115: ret
        0x48, 0x89, 0xD0, // 1116: mov rax, rdx
        0xEB, 0xFA, // 1119: jmp 1115
    ];
    let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    let function = program.code.function_at(0x1100).unwrap();
    for mark in lines_with(&program, 0x1100, &Known::default()).1 {
        let mut known = Known::default();
        assert!(
            known.rename(&program, function, &mark.id, "mine"),
            "{mark:?}"
        );
        let (_, marks) = lines_with(&program, 0x1100, &known);
        assert!(marks.iter().any(|mark| mark.word == "mine"), "{mark:?}");
    }
}

/// A function that takes anything does not make everything the same.
#[test]
fn what_is_only_passed_on_gets_no_name() {
    let mut code = PLAYERS;
    // 1130: mov rax, rcx; ret
    code[0x30..0x34].copy_from_slice(&[0x48, 0x89, 0xC8, 0xC3]);
    let program = Program::read(code_file(Kind::Bits64, &code)).unwrap();
    let mut known = Known::default();
    press(&program, &mut known, 0x1120, "A", "Player");
    assert!(!known.places.contains_key(&0x1130), "{known:?}");
    assert!(known.places.contains_key(&0x1100), "{known:?}");
}

#[test]
fn knowledge_of_others_is_added_without_replacing() {
    let program = Program::read(code_file(Kind::Bits64, &PLAYERS)).unwrap();
    let (mut mine, mut other) = (Known::default(), Known::default());
    press(&program, &mut mine, 0x1120, "A", "Player");
    press(&program, &mut other, 0x1130, "A", "Hero");
    press(&program, &mut other, 0x1130, "field_24", "speed");
    assert_eq!(mine.add(other.clone()), (1, 1));
    assert_eq!(mine.structures.len(), 1);
    assert!(lines_with(&program, 0x1130, &mine).0[0].contains("speed: f32"));
    let mut empty = Known::default();
    assert_eq!(empty.add(other.clone()), (2, 0));
    assert_eq!(empty, other);
}
