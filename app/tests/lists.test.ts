import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Pieces } from '../src/lib/pieces.ts';
import { scrollTo, seenRows } from '../src/lib/visibleRows.ts';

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
