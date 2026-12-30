import assert from 'node:assert/strict';
import test from 'node:test';
import { actionDraft, actionRows } from '../src/lib/series-actions.ts';
import { approvalItems, carryItems, followUpIds } from '../src/lib/series-api.ts';
import { calendarBrief } from '../src/lib/calendar-brief.ts';

test('calendar brief uses dated approved sources and keeps edited agenda separate', () => {
  const en = (_, english) => english;
  const data = {
    sources: ['a', 'b', 'later'].map((sessionId, index) => ({
      sessionId, startedAt: `2026-11-0${index + 1}T11:00:00Z`, status: 'ready',
    })),
    items: ['plan', 'budget', 'owner', 'done', 'draft', 'unknown'].map(key =>
      ({key, text: key, sources: key === 'unknown' ? ['later'] : ['a', 'b', 'later']})),
    approved: {
      version: 'v2', sourceIds: ['a', 'b'], openSources: { owner: ['a'] },
      labels: {plan:'current', budget:'conflicting', owner:'open', done:'open', draft:'check', unknown:'current'},
    },
    previous: { sourceIds: ['a'], labels: {plan:'current', budget:'current'} },
  };
  const {rows, agenda} = calendarBrief(data, en);
  assert.deepEqual(rows.map(row => row.key), ['plan', 'budget', 'owner']);
  assert.deepEqual(rows[0].sources.map(source => source.sessionId), ['b', 'a']);
  assert.equal(rows[1].change, 'Reclassified');
  assert.equal(rows[2].sources[0].startedAt, data.sources[0].startedAt);
  assert.deepEqual(agenda.map(entry => entry.key), ['budget', 'owner', 'plan']);
  agenda[0].text = 'Local edits';
  assert.equal(rows[1].text, 'budget');
  assert.equal(calendarBrief({...data, approved:null}, en), null);
  assert.equal(calendarBrief({...data, sources:[]}, en), null);
});

test('agenda and follow-up picker use only still-open approved mentions', () => {
  const items = [
    {key: 'old', sources: ['a']}, {key: 'repeat', sources: ['a', 'b', 'later']},
    {key: 'decision', sources: ['a']}, {key: 'conflict', sources: ['c']},
  ];
  const approved = {
    sourceIds: ['a', 'b', 'c'], openSources: {repeat: ['b']},
    labels: {old: 'open', repeat: 'open', decision: 'current', conflict: 'conflicting'},
  };
  assert.deepEqual(followUpIds({items, approved}), ['c','b']);
  assert.deepEqual(approvalItems(items, approved.labels, {}, {old:['a'], repeat:['a']}), [
    {key: 'repeat', sources: ['b', 'later']}, items[2], items[3],
  ]);
  assert.deepEqual(carryItems(items, approved), [
    {key: 'repeat', sources: ['b']}, items[2], items[3],
  ]);
});

test('a local follow-up groups repeated mentions, excludes closed actions and preserves unknown owners', () => {
  const data = {
    sources: ['a','b','c','later'].map(sessionId => ({sessionId,status: 'ready'})),
    items: [{key:'k',sources:['a','b','later']},{key:'l',sources:['b','c']},{key:'x',sources:['a']}],
  };
  const board = { actions: {
    incomplete: {keys:['x'],sessions:['a'],needsRelink:true,title:'Missing source',status:'open'},
    first: {keys:['k','l'],sessions:['a','b','c'],title:'Demo',owner:null,due:'2026-11-07',status:'blocked',reason:'Need access'},
    second: {keys:['x'],sessions:['a'],title:'Closed entry',owner:'Morgan',due:null,status:'closed'},
  }};
  const rows = actionRows(data, board, '2026-12-01');
  const draft = actionDraft('Pilot', rows, {open:true,blocked:true,flagMissingOwners:true,overdueOnly:false}, false);
  assert.match(draft, /Demo · Owner unconfirmed · 2026-11-07 · Overdue \[M1, M2, M3\]/);
  assert.match(draft, /Need access/);
  assert.doesNotMatch(draft, /Closed entry|Morgan|Missing source/);
});
