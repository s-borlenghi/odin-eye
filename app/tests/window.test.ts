import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isBrowserKey } from '../src/lib/browser.ts';
import { buildDate, fullAddress, size } from '../src/lib/format.ts';
import { back, forward, start, visit } from '../src/lib/history.ts';
import { isShortcut, systemOf } from '../src/lib/system.ts';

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

test('the keys of the browser do nothing of their own', () => {
  const press = { ctrlKey: false, metaKey: false, altKey: false, key: 'r' };
  assert.ok(isBrowserKey({ ...press, key: 'F5' }, 'windows'));
  assert.ok(isBrowserKey({ ...press, ctrlKey: true }, 'linux'));
  assert.ok(isBrowserKey({ ...press, ctrlKey: true, key: 'P' }, 'windows'));
  assert.ok(isBrowserKey({ ...press, metaKey: true }, 'mac'));
  assert.ok(!isBrowserKey({ ...press, ctrlKey: true, key: 'f' }, 'mac'), 'this moves the cursor on a Mac');
  // Writing, copying and AltGr still work.
  assert.ok(!isBrowserKey(press, 'windows'));
  assert.ok(!isBrowserKey({ ...press, ctrlKey: true, altKey: true }, 'windows'));
  for (const key of ['a', 'c', 'v', 'x', 'z']) assert.ok(!isBrowserKey({ ...press, ctrlKey: true, key }, 'windows'));
});
