import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type Box, layOut, toPath } from '../src/lib/code/graph.ts';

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
