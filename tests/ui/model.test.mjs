import assert from 'node:assert/strict';
import test from 'node:test';
import { matches, nextMatch, graphParts, graphStrokes } from '../../ui/model.mjs';

import { parsePatch, splitPatch } from '../../ui/diff.mjs';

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


test('SVG batches same-colored lines but preserves crossings and marker positions', () => {
  const { edges, dots } = graphStrokes([3, 79, 12, 19, 0, 33, 3], 26);
  assert.equal(edges.size, 5);
  assert.equal(edges.get('lane-0'), 'M8 0V26M104 0V26');
  assert.equal(edges.get('cross'), 'M16 13H21M27 13H32M32 13H48');
  assert.deepEqual(dots, [{ style: 'lane-3', x: 56, dot: true }, { style: 'lane-5', x: 88, dot: false }]);
});

test('split diff pairs only change blocks and retains the exact source indices', () => {
  const entries = parsePatch([
    'rename from old', 'rename to new', '--- a/old', '+++ b/new',
    '@@ -3,2 +7,3 @@', '-one', '\\ No newline at end of file', '+uno', '+dos', ' three',
    '@@ -0,0 +10 @@', '+only', '',
  ].join('\n'));
  assert.deepEqual(entries.slice(0, 4).map(row => row.kind), ['meta', 'meta', 'meta', 'meta']);
  const remove = entries.find(row => row.kind === 'remove');
  assert.deepEqual([remove.hunk, remove.line, remove.rawIndex, remove.oldLine, remove.newLine], [0, 0, 5, 3, null]);
  assert.equal(remove.note, '\\ No newline at end of file');
  const rows = splitPatch(entries);
  assert.equal(rows[5].before.value, '-one');
  assert.equal(rows[5].after.value, '+uno');
  assert.equal(rows[6].after.value, '+dos');
  assert.equal(rows[7].before.oldLine, 4);
  assert.equal(rows[7].after.newLine, 9);
  assert.equal(rows[9].after.newLine, 10);
});

test('binary markers and malformed hunk headers cannot become selectable lines', () => {
  assert.deepEqual(parsePatch('Binary files differ\n@@@ -1 -1 +1 @@@\n+unparsed\n')
    .map(row => row.kind), ['meta', 'meta', 'meta']);
  assert.equal(parsePatch('@@ -0,0 +1 @@\n+' + 'a'.repeat(10000))[1].value.length, 10001);
});

test('two-way graph turns round without changing cell endpoints', () => {
  const { edges } = graphStrokes([5, 9, 6, 10], 26);
  assert.equal(edges.get('lane-0'), 'M8 0V9Q8 13 4 13H0');
  assert.equal(edges.get('lane-1'), 'M24 0V9Q24 13 28 13H32');
  assert.equal(edges.get('lane-2'), 'M40 26V17Q40 13 36 13H32');
  assert.equal(edges.get('lane-3'), 'M56 26V17Q56 13 60 13H64');
  assert.equal(graphStrokes([9], 4).edges.get('lane-0'), 'M8 0V0Q8 2 10 2H16');
});

test('junctions and marked bends still meet at the exact cell center', () => {
  const { edges, dots } = graphStrokes([13, 25], 26);
  assert.equal(edges.get('lane-0'), 'M0 13H16M8 0V13');
  assert.equal(edges.get('lane-1'), 'M24 13H32M24 0V13');
  assert.deepEqual(dots, [{ style: 'lane-1', x: 24, dot: true }]);
});
