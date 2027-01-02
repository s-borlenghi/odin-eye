import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { GROUPS, LESSONS } from '../src/guide/lessons.ts';
import { parseProgress } from '../src/guide/progress.ts';

test('each lesson can be found, and damaged progress is no problem', () => {
  const names = LESSONS.map(({ id }) => id);
  assert.equal(new Set(names).size, names.length);
  assert.deepEqual(GROUPS.flatMap(({ lessons }) => lessons), names, 'each lesson belongs to one part');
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
