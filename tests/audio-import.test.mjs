import assert from 'node:assert/strict';
import test from 'node:test';
import { assignSpeaker } from '../src/lib/audio-import.ts';

test('group corrections stay scoped and unknown speakers remain independent', () => {
  const candidate = { turns: [0, 1, 0, null, null].map(cluster => ({ cluster })) };
  const grouped = assignSpeaker(candidate, {}, 0, ' Maya ', true);
  assert.deepEqual(grouped, { 0: 'Maya', 2: 'Maya' });
  const corrected = assignSpeaker(candidate, grouped, 2, 'Lin', false);
  assert.equal(grouped[2], 'Maya');
  assert.deepEqual(assignSpeaker(candidate, corrected, 3, 'Sam', true),
    { 0: 'Maya', 2: 'Lin', 3: 'Sam' });
  assert.deepEqual(assignSpeaker(candidate, corrected, 0, '', true), {});
});
