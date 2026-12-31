import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { test } from 'node:test';
import { buildDate, fullAddress, size } from '../src/lib/format.ts';
import { type Box, layOut, toPath } from '../src/lib/graph.ts';
import { LESSONS } from '../src/guide/lessons.ts';
import { parseProgress } from '../src/guide/progress.ts';
import { Pieces } from '../src/lib/pieces.ts';
import { colourWords } from '../src/lib/rust.ts';
import { back, forward, start, visit } from '../src/lib/history.ts';
import { Talk } from '../src/lib/talk.ts';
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
  assert.deepEqual(parseProgress('{"done":["look",5],"withAi":1}', 'start'),
    { lesson: 'start', done: ['look'], withAi: false });
  for (const stored of [null, 'null', '{', '[]', '5']) {
    assert.deepEqual(parseProgress(stored, 'start'), { lesson: 'start', done: [], withAi: false });
  }
});

test('each picture of the guide exists', () => {
  const images = LESSONS.flatMap(({ parts }) => parts).filter((part) => part.kind === 'image');
  assert.ok(images.length > 0);
  for (const { name } of images) {
    assert.ok(existsSync(new URL(`../public/guide/${name}.webp`, import.meta.url)), name);
  }
});

test('an answer is kept for its own question only', async () => {
  const talk = new Talk();
  talk.start('a', 'What is this?');
  let arrive = (_: string) => {};
  const asked = talk.ask(() => new Promise((resolve) => { arrive = resolve; }));
  assert.ok(talk.about('a').isAsking);
  assert.equal(talk.about('b').prompt, '', 'another file starts with nothing');
  // Nobody listens now, as when another page is shown.
  arrive('A clock.');
  await asked;
  assert.deepEqual(talk.about('a'), { prompt: 'What is this?', answer: 'A clock.', isAsking: false });

  const late = talk.ask(() => new Promise((resolve) => { arrive = resolve; }));
  talk.start('a', 'And this?');
  arrive('Too late.');
  await late;
  assert.equal(talk.about('a').answer, '');

  await assert.rejects(talk.ask(() => Promise.reject(new Error('no internet'))));
  assert.ok(!talk.about('a').isAsking);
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
