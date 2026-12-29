import assert from 'node:assert/strict';
import test from 'node:test';
import { actionDraft, actionRows } from '../src/lib/series-actions.ts';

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
