import assert from 'node:assert/strict';
import test from 'node:test';
import { assignSpeaker, localMinute, meetingStart } from '../src/lib/audio-import.ts';

test('the local review preserves an unchanged archive instant and accepts an edited start', () => {
  const original = '2026-11-01T06:23:44.123456Z';
  const date = new Date(original);
  const expected = [date.getHours(),date.getMinutes()].map(n=>String(n).padStart(2,'0')).join(':');
  assert.equal(localMinute(original).slice(-5),expected);
  assert.equal(meetingStart(localMinute(original),original),original);
  const edited = '2026-12-02T09:30';
  assert.equal(meetingStart(edited,original),new Date(2026,11,2,9,30).toISOString());
  assert.equal(meetingStart(edited),meetingStart(edited,original));
});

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
