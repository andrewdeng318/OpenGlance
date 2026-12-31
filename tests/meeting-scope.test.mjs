import assert from 'node:assert/strict';
import test from 'node:test';
import {scopedSearch} from '../src/lib/meeting-scope.ts';
import {rankPassages, suggestPassages} from '../src/lib/evidence-ranking.ts';

const now = new Date(2026, 11, 16, 12);
const sources = [6, 7, 13, 14].map((day, i) => ({
  sessionId: 'm' + (i + 1), status: 'ready',
  startedAt: new Date(2026, 11, day, i === 2 ? 23 : 0, 30).toISOString(),
}));
const data = {
  sources, approved: {labels: {trial:'current'}},
  items: [
    {key:'old', heading:'Decision', text:'Pilot proposed for 2026-12-14', sources:['m1']},
    {key:'trial', heading:'Decision', text:'Pilot approved', sources:['m1','m2','m4']},
    {key:'budget', heading:'Finance', text:'Budget agreed', sources:['m3']},
    {key:'plan', heading:'Decision', text:'Pilot approved', sources:[], file:{id:'plan'}},
  ],
};
const search = (filter, question = '') => scopedSearch(data, filter, question, now);

test('the latest meeting preserves original numbers and limits recurrences, even for a cross-language question', () => {
  for (const q of ['What did we decide in the last meeting?', '上次会议试点有什么决定？']) {
    const result = search('', q);
    assert.deepEqual(result.meetings, [4]);
    assert.deepEqual(result.matches.map(r => [r.number,r.sources,r.label]), [[2,['m4'],'current']]);
    const ranked = rankPassages(result.matches, result.question, []);
    const chosen = new Set();
    suggestPassages(ranked, sources, new Set(), chosen);
    assert.deepEqual([...chosen], [2]);
  }
  assert.ok(search('', '上次会议讨论了什么？').summary);
  assert.ok(search('', 'What happened in the last meeting?').summary);
  assert.deepEqual(search('last meeting pilot').matches.map(r => r.number), [2]);
  assert.deepEqual(data.items[1].sources, ['m1','m2','m4']);
  const pending = [...sources.slice(0,-1), {...sources.at(-1),status:'pending'}];
  assert.deepEqual(scopedSearch({...data,sources:pending}, '上次会议', '').matches, []);
});

test('calendar weeks use local meeting dates and combine with the literal search and question', () => {
  for (const filter of ["last week's meetings", 'meetings last week', '上周的会议']) {
    const result = search(filter);
    assert.deepEqual(result.meetings, [2,3]);
    assert.deepEqual(result.matches.map(r => r.sources), [['m2'],['m3']]);
  }
  for (const filter of ['meeting:2026-12-07', 'meeting on 2026-12-07', '2026年12月7日的会议']) {
    assert.deepEqual(search(filter, '上周会议的试点预算是多少？').meetings, [2]);
    assert.deepEqual(search(filter, 'last meeting').matches, []);
  }
  assert.deepEqual(search('budget','上周会议').matches.map(r => r.number), [3]);
  assert.deepEqual(search('2026-12-14').matches.map(r => r.number), [1]);
  assert.equal(search('', 'Is the deadline 2026-12-14?').matches.length, 4);
});
