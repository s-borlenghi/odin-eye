import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { foldSame, nextChange } from '../src/lib/difference.ts';
import { buildDate, fullAddress, size } from '../src/lib/format.ts';
import { type Box, layOut, toPath } from '../src/lib/graph.ts';
import { LESSONS } from '../src/guide/lessons.ts';
import { parseProgress } from '../src/guide/progress.ts';
import { Pieces } from '../src/lib/pieces.ts';
import { colourWords, variablesIn } from '../src/lib/rust.ts';
import { back, forward, start, visit } from '../src/lib/history.ts';
import { nextVersion, stepFor } from '../release.ts';
import { isShortcut, systemOf } from '../src/lib/system.ts';
import { scrollTo, seenRows } from '../src/lib/window.ts';

test('addresses keep all 64 bits', () => {
  assert.equal(fullAddress(0x1000, '140000000', 8), '140001000');
  assert.equal(fullAddress(0x1000, 'fffff80000000000', 8), 'fffff80000001000');
  assert.equal(fullAddress(0x1000, '400000', 4), '00401000');
  assert.equal(fullAddress(0x2000, 'fffff000', 4), '00001000');
});

test('sizes and dates are readable', () => {
  assert.equal(size(1536), '1.5 KB');
  assert.equal(buildDate(0), 'not given');
  assert.equal(buildDate(null), 'not given: there is only a check number');
  assert.equal(buildDate(1_700_000_000), '2023-11-14');
  assert.equal(buildDate(0xffff_ffff, 0), 'not a real date');
});

test('history goes back and forward', () => {
  let history = visit(visit(start('a'), 'b'), 'c');
  history = back(back(back(history)));
  assert.equal(history.now, 'a');
  history = forward(history);
  assert.equal(history.now, 'b');
  assert.deepEqual(visit(history, 'd').next, []);
});

test('only the rows that can be seen are drawn', () => {
  const seen = seenRows(1000, 20, 200, 2000);
  assert.ok(seen.first <= 100 && seen.end >= 110 && seen.end - seen.first < 40);
  assert.equal(seen.top, seen.first * 20);
});

test('very long lists reach their first and last row', () => {
  const count = 5_000_000;
  const { height } = seenRows(count, 24, 600, 0);
  assert.ok(height <= 15_000_000);
  assert.equal(seenRows(count, 24, 600, 0).first, 0);
  assert.equal(seenRows(count, 24, 600, height - 600).end, count);
  for (const row of [0, 1234567, count - 1]) {
    const seen = seenRows(count, 24, 600, scrollTo(row, count, 24, 600));
    assert.ok(seen.first <= row && row < seen.end, `row ${row}`);
  }
});

test('rows that can be seen are not forgotten when the user scrolls back', () => {
  const pieces = new Pieces<number>(4);
  const see = (...seen: number[]) => {
    for (const piece of seen) if (pieces.need(piece)) pieces.store(piece, [piece]);
    for (const piece of seen) assert.deepEqual(pieces.get(piece), [piece]);
  };
  for (const piece of [0, 1, 2, 3, 4]) see(piece);
  // Now 1 is the oldest one, and 0 is gone.
  see(0, 1);
});

test('a piece that could not be read is tried again', () => {
  const pieces = new Pieces<number>(4);
  assert.ok(pieces.need(0));
  assert.ok(!pieces.need(0), 'it is being read');
  pieces.forget(0);
  assert.ok(pieces.need(0));
});

const box = (...ways: Box['ways'][number][]): Box => ({ width: 100, height: 40, ways });

function overlaps(boxes: Box[]): boolean {
  const places = layOut(boxes).boxes;
  return boxes.some((a, i) => boxes.some((b, j) => i < j
    && places[i]!.x < places[j]!.x + b.width && places[j]!.x < places[i]!.x + a.width
    && places[i]!.y < places[j]!.y + b.height && places[j]!.y < places[i]!.y + a.height));
}

test('a branch stands under its condition and joins below', () => {
  const boxes = [box([2, 'yes'], [1, 'no']), box([3, 'jump']), box([3, 'next']), box()];
  const { boxes: places, lines } = layOut(boxes);
  assert.equal(places[1]!.y, places[2]!.y);
  assert.ok(places[0]!.y < places[1]!.y && places[1]!.y < places[3]!.y);
  assert.equal(lines.length, 4);
  assert.ok(!overlaps(boxes));
});

test('loops lead back up', () => {
  const { lines } = layOut([box([1, 'next']), box([1, 'yes'], [2, 'no']), box([0, 'jump'])]);
  const loops = lines.filter((line) => line.isBack);
  assert.equal(loops.length, 2);
  for (const { points } of loops) assert.ok(points.at(-1)!.y < points[0]!.y);
  assert.match(toPath(loops[0]!.points), /^M/);
});

test('large graphs do not overlap and do not take long', () => {
  const boxes = Array.from({ length: 600 }, (_, i) => {
    const ways: Box['ways'][number][] = [];
    if (i + 1 < 600) ways.push([i + 1, 'no']);
    if (i % 3 === 0) ways.push([(i * 7) % 600, 'yes']);
    return box(...ways);
  });
  const begin = performance.now();
  assert.ok(!overlaps(boxes));
  assert.ok(performance.now() - begin < 5000);
  assert.deepEqual(layOut([]).boxes, []);
});

test('a big function with many long ways can still be drawn', () => {
  // Each block can go straight to the last one, as when every step checks for an error.
  const boxes = Array.from({ length: 800 }, (_, i) => (i < 799 ? box([i + 1, 'no'], [799, 'yes']) : box()));
  assert.equal(layOut(boxes).boxes.length, 800);
});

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

test('each lesson can be found, and damaged progress is no problem', () => {
  const names = LESSONS.map(({ id }) => id);
  assert.equal(new Set(names).size, names.length);
  assert.ok(names.includes('signs'), 'the overview opens this lesson');
  assert.deepEqual(parseProgress('{"done":["look",5],"lesson":1}', 'start'),
    { lesson: 'start', done: ['look'] });
  for (const stored of [null, 'null', '{', '[]', '5']) {
    assert.deepEqual(parseProgress(stored, 'start'), { lesson: 'start', done: [] });
  }
});

test('each picture of the guide exists and has the size that the page expects', () => {
  const images = LESSONS.flatMap(({ parts }) => parts).filter((part) => part.kind === 'image');
  assert.ok(images.length > 0);
  for (const { name, size } of images) {
    const bytes = readFileSync(new URL(`../public/guide/${name}.webp`, import.meta.url));
    // The page keeps free space of this size until a picture is read. WebP has two kinds of head.
    const real = bytes.toString('latin1', 12, 16) === 'VP8X'
      ? [bytes.readUIntLE(24, 3) + 1, bytes.readUIntLE(27, 3) + 1]
      : [bytes.readUInt16LE(26) & 0x3fff, bytes.readUInt16LE(28) & 0x3fff];
    assert.deepEqual(size, real, name);
  }
});

test('the commit messages decide the next version', () => {
  assert.equal(nextVersion('0.1.0', stepFor(['Fix: a crash', 'Change: Add: is not at the start'])), '0.1.1');
  assert.equal(nextVersion('0.1.4', stepFor(['Fix: a crash', 'Add: a view'])), '0.2.0');
  assert.equal(nextVersion('0.9.3', 'major'), '1.0.0');
});

test('shortcuts work with Caps Lock and with the Cmd key', () => {
  const press = { ctrlKey: false, metaKey: false, altKey: false, key: 'o' };
  assert.ok(isShortcut({ ...press, ctrlKey: true }, 'o'));
  assert.ok(isShortcut({ ...press, ctrlKey: true, key: 'O' }, 'o'));
  assert.ok(isShortcut({ ...press, metaKey: true }, 'o'));
  assert.ok(!isShortcut(press, 'o'));
  // Some keyboards send Ctrl and Alt together for AltGr, which writes a letter.
  assert.ok(!isShortcut({ ...press, ctrlKey: true, altKey: true }, 'o'));
});

test('each system is known by its web view', () => {
  assert.equal(systemOf('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36'), 'windows');
  assert.equal(systemOf('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15'), 'mac');
  assert.equal(systemOf('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15'), 'linux');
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

test('a variable of a line is found once, also if it is written in two widths', () => {
  const variables = new Map([['rcx', '1@start'], ['ecx', '1@start'], ['file', '0@10'], ['text', '2@10']]);
  assert.deepEqual(variablesIn('file = Open(ecx, rcx, "text"); // text', variables), ['file', 'ecx']);
  assert.deepEqual(variablesIn('return 5;', variables), []);
  assert.deepEqual(colourWords('rax_2 = 1;')[0], ['register', 'rax_2']);
});
