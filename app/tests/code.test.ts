import assert from 'node:assert/strict';
import { test } from 'node:test';
import { foldSame, nextChange } from '../src/lib/code/difference.ts';
import { lineAt } from '../src/lib/code/range.ts';
import { colourWords, kindOfId, namedIn, wordsIn } from '../src/lib/code/rust.ts';

test('words of Rust get their colours', () => {
  const line = 'eax = Open("a // \\" b", 0x10); // why';
  const words = colourWords(line);
  assert.equal(words.map(([, word]) => word).join(''), line);
  const kinds = new Map(words.map(([kind, word]) => [word, kind]));
  assert.equal(kinds.get('eax'), 'register');
  assert.equal(kinds.get('Open'), 'name');
  assert.equal(kinds.get('"a // \\" b"'), 'text');
  assert.equal(kinds.get('0x10'), 'number');
  assert.equal(kinds.get('// why'), 'keyword');
});

test('a variable of a line is found once, also if it is written in two widths', () => {
  const variables = new Map([['rcx', '1@start'], ['ecx', '1@start'], ['file', '0@10'], ['text', '2@10']]);
  const words = (text: string) => namedIn({ depth: 0, text, address: null, marks: [] }, variables).map(({ word }) => word);
  assert.deepEqual(words('file = Open(ecx, rcx, "text"); // text'), ['file', 'ecx']);
  assert.deepEqual(words('return 5;'), []);
  assert.deepEqual(colourWords('rax_2 = 1;')[0], ['register', 'rax_2']);
});

test('the same word can be a variable and fields of two structures', () => {
  const mark = (at: number, word: string, id: string) => ({ at, word, id, isKnown: true });
  const line = {
    depth: 0, text: 'count.count = rdx.count;', address: null,
    marks: [mark(6, 'count', 'field 1@start 8'), mark(18, 'count', 'field 2@start 8')],
  };
  const words = wordsIn(line, new Map([['count', '1@start']])).filter(({ id }) => id);
  assert.deepEqual(words.map(({ id }) => id), ['1@start', 'field 1@start 8', 'field 2@start 8']);
  assert.deepEqual(words.map(({ id }) => kindOfId(id!)), ['variable', 'field', 'field']);
});

test('only changes and the lines around them are shown', () => {
  const line = (change: 'same' | 'removed' | 'added') => ({ change });
  const same = (count: number) => Array.from({ length: count }, () => line('same'));
  const lines = [...same(20), line('removed'), line('added'), ...same(9), line('added'), ...same(20)];
  const rows = foldSame(lines, false);
  const shown = rows.map((row) => (row.kind === 'fold' ? row.count : row.line.change[0]));
  assert.deepEqual(shown, ['s', 15, 's', 's', 's', 's', 'r', 'a', ...Array(9).fill('s'), 'a', 's', 's', 's', 's', 16]);
  // Nothing is lost, and without a change nothing is hidden.
  assert.equal(rows.reduce((sum, row) => sum + (row.kind === 'fold' ? row.count : 1), 0), lines.length);
  assert.equal(foldSame(lines, true).length, lines.length);
  assert.equal(foldSame(same(30), false).length, 30);
  assert.deepEqual(foldSame([], false), []);

  assert.equal(nextChange(rows, -1, 1), 6);
  assert.equal(nextChange(rows, 6, 1), 17);
  assert.equal(nextChange(rows, 17, 1), 6);
  assert.equal(nextChange(rows, 17, -1), 6);
  assert.equal(nextChange(rows, 6, -1), 17);
  assert.equal(nextChange(foldSame(same(5), false), -1, 1), undefined);
});

test('the line of an address is found, also if a part of the function stands before it', () => {
  const lines = [0x1100, 0x1102, 0x1110, 0x1080, 0x1085].map((address) => ({ address }));
  assert.equal(lineAt(lines, 0x1102), 1);
  assert.equal(lineAt(lines, 0x1103), 1);
  assert.equal(lineAt(lines, 0x1087), 4);
  assert.equal(lineAt(lines, 0x1200), -1);
  assert.equal(lineAt([], 0x1100), -1);
});
