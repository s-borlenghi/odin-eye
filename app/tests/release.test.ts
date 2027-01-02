import assert from 'node:assert/strict';
import { test } from 'node:test';
import { nextVersion, stepFor } from '../scripts/release.ts';

test('the commit messages decide the next version', () => {
  assert.equal(nextVersion('0.1.0', stepFor(['Fix: a crash', 'Change: Add: is not at the start'])), '0.1.1');
  assert.equal(nextVersion('0.1.4', stepFor(['Fix: a crash', 'Add: a view'])), '0.2.0');
  assert.equal(nextVersion('0.9.3', 'major'), '1.0.0');
});
