import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isDone, isRightAnswer, parsePractice, TASKS, whereToLook } from '../src/guide/practice.ts';

test('a task is done when the user has the right thing open', () => {
  const open = { kind: 'open', start: 0x10e8 } as const;
  assert.ok(isDone(open, { page: 'code', style: 'list', start: 0x10e8 }));
  assert.ok(!isDone(open, { page: 'code', style: 'list', start: 0x1134 }));
  // The function that was open before does not count on another page.
  assert.ok(!isDone(open, { page: 'texts', style: 'list', start: 0x10e8 }));

  const result = { kind: 'result', start: 0x10e8, value: '1' } as const;
  assert.ok(isDone(result, { page: 'emulator', style: 'list', result: { start: 0x10e8, value: '1' } }));
  assert.ok(!isDone(result, { page: 'emulator', style: 'list', result: { start: 0x10e8, value: '0' } }));
  assert.ok(!isDone(result, { page: 'emulator', style: 'list' }));

  const named = { kind: 'named', start: 0x10c2 } as const;
  assert.ok(isDone(named, { page: 'code', style: 'rust', name: 'show_secret' }));
  assert.ok(!isDone(named, { page: 'code', style: 'rust', name: 'sub_1400010c2' }));
  assert.ok(!isDone(named, { page: 'code', style: 'rust' }));
});

test('an answer is right in every usual form', () => {
  for (const answer of ['mimir', ' MIMIR ', '"Mimir"', 'MIMIR.']) assert.ok(isRightAnswer(['mimir'], answer), answer);
  for (const answer of ['', 'mimi', 'odin', '"']) assert.ok(!isRightAnswer(['mimir'], answer), answer);
});

test('the user is led from every page to the place of the task', () => {
  const find = (title: string) => TASKS.find((task) => task.title === title)!;
  assert.deepEqual(whereToLook(find('Follow a text'), 'home'), ['[data-page="texts"]']);
  assert.match(whereToLook(find('Follow a text'), 'texts')[0]!, /data-address/);
  // The emulator is reached through the code.
  assert.deepEqual(whereToLook(find('Prove it'), 'overview'), ['[data-page="code"]']);
  assert.deepEqual(whereToLook(find('Prove it'), 'code'), ['[data-tour="calculate"]']);
  assert.deepEqual(whereToLook(find('Your report'), 'code'), []);
  for (const { title, done } of TASKS) if (done.kind === 'choice') assert.ok(done.options[done.right], title);
});

test('damaged progress of the tutorial means a new start', () => {
  const first = { task: 0, isSolved: false, isOpen: false };
  for (const stored of [null, '', 'x', 'null', '[]', '{"task":99}', '{"task":-1}', '{"task":1.5}', '{"task":"2"}']) {
    assert.deepEqual(parsePractice(stored), first, String(stored));
  }
  assert.deepEqual(parsePractice('{"task":3,"isSolved":true,"isOpen":true}'), { task: 3, isSolved: true, isOpen: true });
});
