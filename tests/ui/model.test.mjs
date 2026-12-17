import assert from 'node:assert/strict';
import test from 'node:test';
import { matches, nextMatch, graphParts } from '../../ui/model.mjs';

const commit = { id: '1234abc', subject: 'Merge [feature]', author: 'Lê Minh', email: 'minh@example.invalid', date: '2026-12-17' };
test('search is literal, case-insensitive, and checks ref labels and email', () => {
  assert(matches(commit, ['FEATURE/Rust'], '[fea', '', '', ''));
  assert(matches(commit, ['FEATURE/Rust'], '/rust', 'MINH@', '2026-12-17', '2026-12-17'));
  assert(!matches(commit, [], '/rust', '', '', ''));
  assert(!matches(commit, [], '', '', '', '2026-12-16'));
});
test('search navigation wraps without resetting the graph selection', () => {
  assert.equal(nextMatch([2, 4, 7], 7, false), 2);
  assert.equal(nextMatch([2, 4, 7], 2, true), 7);
  assert.equal(nextMatch([2, 4, 7], 3, false), 4);
  assert.equal(nextMatch([], 3, false), undefined);
});
test('an unjoined crossing has an uninterrupted vertical and a broken horizontal', () => {
  assert.deepEqual(graphParts(79), { up: true, down: true, left: true, right: true, dot: false, end: false, crossing: true });
  assert.equal(graphParts(16).dot, true);
  assert.equal(graphParts(33).end, true);
});
