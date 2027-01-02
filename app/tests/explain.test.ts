import assert from 'node:assert/strict';
import { test } from 'node:test';
import { explain, hasTable } from '../src/lib/code/explain.ts';

/** What the line does. The words that are explained after it are left out. */
const first = (line: string, isTable = false) => explain(line, isTable)[0];

test('a question is said in words', () => {
  assert.equal(first('if rax == 0 {'), 'The lines inside only run if this is true: rax is equal to 0.');
  assert.equal(first('} else if (ecx as i32) < -1 && !is_12 {'),
    'If nothing above was true, the lines inside run if this is true: ecx is less than -1, and is_12 is not true.');
  assert.equal(first('while rcx & 3 != 0 || is_12 {'),
    'The lines inside repeat as long as this is true: rcx has a bit that is also set in 3, or is_12 is true.');
  // Only the whole number would be a wrong answer here.
  assert.equal(first('if rax as u8 == 2 {'), 'The lines inside only run if this is true: rax as u8 is equal to 2.');
  assert.equal(first('if (eax as i32 + 5) > 2 {'), 'The lines inside only run if this is true: eax as i32 + 5 is greater than 2.');
});

test('calls say what is called and what Windows does then', () => {
  assert.deepEqual(explain('GetProcAddress(1, "a), (b");'), [
    'Calls the function GetProcAddress.',
    'Looks for a function in a library by its name. It does not show in the imports.',
    'It probably gets: 1, "a), (b".',
  ]);
  assert.equal(explain('rax = CreateFileW(1);')[1], 'Opens or creates a file or a device.');
  assert.match(explain('// Not shown: the saved rbx, rsi. An address on the stack is calculated and could lead there.')[0]!, /^The saved registers rbx, rsi are not shown/);
  assert.equal(explain('_o_malloc(8);')[1], 'Asks for memory.');
  assert.equal(explain('return sub_1000();')[1], 'Calls the function sub_1000.');
  assert.deepEqual(explain('call(0x1000)(7);'), ['Calls the function 0x1000.', 'It probably gets: 7.']);
  assert.equal(first('call(rax + 8)();'), 'Calls a function whose address is only known while the program runs: rax + 8.');
  // These only look like calls.
  assert.equal(first('rax = multiply_high(rax, 3);'), 'Keeps multiply_high(rax, 3) in rax.');
  assert.equal(first('rax = read::<u64>(rcx);'), 'Keeps read::<u64>(rcx) in rax.');
});

test('values that are kept, written or given back', () => {
  assert.equal(first('write::<u32>(rcx + 8, if a == 1 { 2 } else { 3 });'),
    'Writes if a == 1 { 2 } else { 3 } into memory. The address is rcx + 8.');
  assert.equal(first('eax = (if ecx == 0 { 1 } else { 2 }) as u32;'),
    'Keeps 1 in eax if this is true: ecx is equal to 0. If not, it keeps 2.');
  assert.equal(first('rcx >>= 2;'), 'Moves the bits of rcx to the right by 2. Each step halves the number.');
  assert.equal(first('return 1;'), 'The function ends here and gives back 1.');
  assert.equal(first('1 | 4..=6 => {'), 'This runs if the value is 1, 4–6.');
  assert.equal(first('break \'to_1000;'), 'Skips the rest and goes on behind the end of the group to_1000.');
});

test('the words of a line are explained once', () => {
  assert.deepEqual(explain('local_8 = f(&local_10, arg_4, eax, eax);').slice(3), [
    'Registers, where the processor keeps values while it works: eax.',
    'Variables of this function: local_8.',
    'Values from the caller: arg_4.',
    'Not the value, but the address where it is: &local_10.',
  ]);
  assert.equal(explain('if is_12 {')[1], 'Answers to questions that were asked further up: is_12.');
  // Texts and instructions are no words of Rust.
  assert.equal(explain('puts("eax local_8");').length, 3);
  assert.equal(explain('asm!("mov eax, 1");').length, 1);
});

test('decimal numbers and steps in one go', () => {
  assert.equal(first('xmm0 += 2.5;'), 'Adds 2.5 to xmm0.');
  assert.equal(first('xmm0 = f64::from_bits(rax);'), 'Keeps f64::from_bits(rax) in xmm0.');
  assert.equal(first('write::<f64>(rdx, xmm1 * 2.5);'), 'Writes xmm1 * 2.5 into memory. The address is rdx.');
  assert.equal(first('if (xmm0.is_nan() || xmm1.is_nan()) {'),
    'The lines inside only run if this is true: xmm0 is no valid number, or xmm1 is no valid number.');
  assert.ok(explain('return (-xmm0).sqrt();').includes('.sqrt(): the square root.'));
  assert.deepEqual(explain('eax = atomic_add::<u32>(rcx + 8, 1);').slice(0, 2),
    ['Adds 1 to the number in memory at rcx + 8. No other thread can come between.', 'eax gets the number that was there before.']);
  assert.equal(first('copy::<u32>(rsi, &local_8, 6);'),
    'Copies numbers in memory from rsi to &local_8. How many: 6. Bytes of each one: 4.');
  assert.equal(first('fill::<u8>(rdi, 0, 0x40);'),
    'Writes 0 into memory again and again, from rdi on. How many times: 0x40. Bytes of each one: 1.');
  assert.equal(first('fast_fail(7);'), 'Ends the program at once, because something is badly wrong. The number says what: 7.');
});

test('functions that are written as numbered parts', () => {
  const lines = ['fn a() {', 'let mut next = 0x10;', 'loop {'].map((text) => ({ text }));
  assert.ok(hasTable(lines));
  assert.equal(first('0x10 => {', true), 'The part that `next` calls 0x10.');
  assert.ok(!hasTable(lines.slice(2)));
});

test('strange and very long lines are no problem', () => {
  for (const line of ['', '(', '")', 'call(', 'f("', 'a = (((;', `if ${'('.repeat(1900)} {`, `f(${'"\\'.repeat(1900)}`]) explain(line);
  assert.deepEqual(explain(`if ${'('.repeat(1_000_000)} {`), []);
  assert.ok(first(`rax = ${'a'.repeat(500)};`)!.length < 100);
});

test('a part of a register can change alone', () => {
  assert.ok(explain('return rax & !0xff | bl;').some((line) => line.includes('Bytes that change here: 1.')));
  assert.ok(!explain('eax = ecx & !0xf0;').some((line) => line.includes('Bytes that change here')));
});

test('groups of numbers and older decimal numbers', () => {
  const lines = explain('xmm0_2 = pick(f32x4(xmm0), f32x4(xmm1), [0, 1, 4, 5]);');
  assert.equal(lines[0], 'Calculates with several numbers at once, and keeps the result in xmm0_2.');
  assert.ok(lines.some((line) => line.startsWith('f32x4: the same bytes, seen as a group of 4 numbers of the kind f32.')));
  assert.ok(lines.some((line) => line.startsWith('pick(a, b, […])')));
  assert.ok(!explain('xmm0 = interleave_low(u8x16(xmm0), u8x16(xmm1));').some((line) => line.startsWith('low(')));
  assert.ok(explain('float_1 = read::<f64>(ecx) * 2.5;').some((line) => line.includes('older part of the processor: float_1.')));
  // A function with such a name is still a function.
  assert.equal(first('eax = pick(ecx, 2);'), 'Calls the function pick.');
  assert.equal(first('float_1 = cpu::sin(float_1);'), 'Keeps cpu::sin(float_1) in float_1.');
  assert.equal(first('atomic_set_bit::<u32>(rcx, 3);'), 'Sets bit 3 of the number in memory at rcx to 1. No other thread can come between.');
});

test('structures, lists and types', () => {
  assert.deepEqual(explain('struct A { field_0: u32, field_10: &mut [u16] } // rcx, rax_2'), [
    'A structure: values that stand side by side in memory. Odin Eye found it in the way this function uses an address.',
    '&mut [u16]: the address of a list. Bytes of each value in it: 2.',
  ]);
  assert.equal(first('field_18: &mut B,'), 'A field of the structure. It begins 0x18 bytes behind the start, and its type is &mut B.');
  assert.deepEqual(explain('fn start(rcx: &mut A, edx: u32) -> u32 {').slice(0, 2), [
    'The function starts here. It probably gets these values: rcx: &mut A, edx: u32.',
    'It gives back a value of this type: u32.',
  ]);
  assert.equal(explain('fn start() {').length, 1);
  assert.deepEqual(explain('return;'), ['The function ends here. It gives back nothing.']);
  // What is changed can be a part of something.
  assert.equal(first('rcx.field_8 = 5;'), 'Keeps 5 in rcx.field_8.');
  assert.equal(first('rcx.field_8.field_10 += edx;'), 'Adds edx to rcx.field_8.field_10.');
  assert.equal(first('rdx[r8 - 1] = 0;'), 'Keeps 0 in rdx[r8 - 1].');
  assert.equal(first('rax[rcx + 2] |= 1;'), 'Sets those bits of rax[rcx + 2] that are set in 1.');
  assert.equal(first('if rax[rcx & 3] == 5 {'), 'The lines inside only run if this is true: rax[rcx & 3] is equal to 5.');
  assert.match(explain('eax = rcx.field_10;')[2]!, /^\.field_10: the value 0x10 bytes behind the address/);
  // The same for names that the user gave.
  const marks = [{ word: 'health', id: 'field 1@start 2c' }, { word: 'player', id: 'struct 1@start' }];
  assert.match(explain('eax = rcx.health;', false, marks)[2]!, /^\.health: the value 0x2c bytes behind the address/);
  assert.match(explain('health: u32,', false, marks)[0]!, /^A field of the structure\. It begins 0x2c bytes/);
  assert.ok(explain('fn start(rcx: &mut player) {', false, marks).includes('&mut player: the address of a structure player.'));
  assert.ok(!explain('eax = rcx.health;').some((note) => note.startsWith('.health')));
});
