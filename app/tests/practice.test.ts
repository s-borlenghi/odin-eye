import assert from 'node:assert/strict';
import { test } from 'node:test';
import { answerOf, currentStep, isDone, isRightAnswer, parsePractice, TASKS } from '../src/guide/practice.ts';

test('a task is done when the user has the right thing open', () => {
  const open = { kind: 'open', start: 0x10e8 } as const;
  assert.ok(isDone(open, { page: 'code', style: 'list', start: 0x10e8 }));
  assert.ok(!isDone(open, { page: 'code', style: 'list', start: 0x1134 }));
  // The function that was open before does not count on another page.
  assert.ok(!isDone(open, { page: 'texts', style: 'list', start: 0x10e8 }));

  const rust = { kind: 'style', start: 0x1134, style: 'rust' } as const;
  assert.ok(isDone(rust, { page: 'code', style: 'rust', start: 0x1134 }));
  // The view stays as it was, so another function can be shown as Rust already.
  assert.ok(!isDone(rust, { page: 'code', style: 'rust', start: 0x10e8 }));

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

test('the next step follows what is on the page, also backwards', () => {
  const { steps } = TASKS.find(({ title }) => title === 'Follow a text')!;
  const menu = '[data-page="texts"]';
  const stepOn = (...places: string[]) => currentStep(steps, (place) => places.includes(place));
  assert.equal(stepOn(menu), 0);
  assert.equal(stepOn(menu, '.list-page'), 1);
  assert.equal(stepOn(menu, '.list-page', steps[2]!.needs!), 2);
  // Another page was opened.
  assert.equal(stepOn(menu, '.code-page'), 0);
  assert.equal(currentStep([], () => true), 0);
});

test('the app can show each answer, and it is right', () => {
  for (const { title, done } of TASKS) {
    const answer = answerOf(done);
    if (done.kind === 'answer') assert.ok(isRightAnswer(done.answers, answer!), title);
    if (done.kind === 'choice') assert.ok(answer, title);
  }
});

test('damaged progress of the tutorial means a new start', () => {
  const first = { task: 0, isSolved: false, isOpen: false, solved: [], isGuided: true };
  for (const stored of [null, '', 'x', 'null', '[]', '{"task":99}', '{"task":-1}', '{"task":1.5}', '{"task":"2"}']) {
    assert.deepEqual(parsePractice(stored), first, String(stored));
  }
  assert.deepEqual(parsePractice('{"task":3,"isSolved":false,"isOpen":true,"solved":[1,1,99,"x"],"isGuided":false}'),
    { task: 3, isSolved: false, isOpen: true, solved: [1], isGuided: false });
});

test('progress from before version 3.1 stays', () => {
  assert.deepEqual(parsePractice('{"task":3,"isSolved":true,"isOpen":true}').solved, [0, 1, 2, 3]);
  assert.deepEqual(parsePractice('{"task":3,"isSolved":false}').solved, [0, 1, 2]);
});
