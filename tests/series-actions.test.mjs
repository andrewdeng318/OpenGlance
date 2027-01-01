import assert from 'node:assert/strict';
import test from 'node:test';
import { actionDraft, actionRows, githubActionStatus, githubDestination } from '../src/lib/series-actions.ts';
import { approvalItems, carryItems, followUpIds } from '../src/lib/series-api.ts';
import {
  addAgendaDraftItem,
  calendarBrief,
  createAgendaDraft,
  matchReason,
  MAX_AGENDA_ITEMS,
  MAX_AGENDA_TEXT,
  remainingAgenda,
  removeAgendaDraftItem,
  updateAgendaDraftItem,
} from '../src/lib/calendar-brief.ts';

test('existing issue URLs stay separate from destinations that can create issues', () => {
  assert.deepEqual(githubDestination('demo/north'), {repo:'demo/north', number:null});
  assert.deepEqual(githubDestination(' https://github.com/demo/north/issues/42/ '), {repo:'demo/north', number:42});
  for (const url of ['demo/north#42', 'https://github.com/demo/north/pull/42',
    'https://github.com/demo/north/issues/0', 'https://example.org/demo/north/issues/42']) {
    assert.equal(githubDestination(url), null);
  }
});

test('saved GitHub status alone cannot close a blocker or reopen a completed action', () => {
  assert.equal(githubActionStatus({closed:true, closeReason:'completed'}, false), null);
  assert.equal(githubActionStatus({closed:false}, false), null);
});

test('GitHub closure requires explicit completion before an action can adopt it', () => {
  assert.equal(githubActionStatus({closed: true, closeReason: 'completed'}, true), 'closed');
  for (const closeReason of ['duplicate', 'not_planned', undefined, 'unknown']) {
    assert.equal(githubActionStatus({closed: true, closeReason}, true), null);
  }
  assert.equal(githubActionStatus({closed: null}, true), null);
  assert.equal(githubActionStatus({closed: false}, true), 'open');
});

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

test('agenda draft supports edit, add, dismiss, bounds, and scoped carryover without mutating brief', () => {
  const en = (_, english) => english;
  const brief = {
    version: 'v3',
    rows: [
      { key: 'conflict', text: 'Scope split', label: 'conflicting', sources: [{ sessionId: 'b', startedAt: '2026-11-02T10:00:00Z' }] },
      { key: 'open', text: 'Assign owner', label: 'open', sources: [{ sessionId: 'a', startedAt: '2026-11-01T10:00:00Z' }] },
      { key: 'retired', text: 'Old plan', label: 'retired', sources: [{ sessionId: 'a', startedAt: '2026-11-01T10:00:00Z' }] },
    ],
    agenda: [
      { key: 'conflict', text: 'Resolve disagreement: Scope split' },
      { key: 'open', text: 'Check progress and ownership: Assign owner' },
    ],
  };
  assert.equal(matchReason(true, en), 'Exact title match');
  assert.equal(matchReason(false, en), 'Title contains project name');
  const initial = createAgendaDraft(brief);
  const edited = updateAgendaDraftItem(initial, initial[0].id, 'Private reworded topic');
  assert.equal(brief.agenda[0].text, 'Resolve disagreement: Scope split');
  assert.equal(edited[0].text, 'Private reworded topic');
  const withCustom = addAgendaDraftItem(edited, '  Personal reminder  ', 'custom-1');
  assert.equal(withCustom.length, 3);
  assert.equal(withCustom[2].key, null);
  assert.equal(withCustom[2].text, 'Personal reminder');
  assert.equal(addAgendaDraftItem(withCustom, '   ', 'blank').length, 3);
  const dismissed = removeAgendaDraftItem(withCustom, initial[1].id);
  assert.deepEqual(remainingAgenda(brief, dismissed), { version: 'v3', keys: ['conflict'] });
  const allRemoved = removeAgendaDraftItem(dismissed, initial[0].id);
  assert.equal(remainingAgenda(brief, allRemoved), undefined);
  let capped = allRemoved;
  for (let i = 0; i < MAX_AGENDA_ITEMS + 4; i++) {
    capped = addAgendaDraftItem(capped, 'x'.repeat(MAX_AGENDA_TEXT + 25), `item-${i}`);
  }
  assert.equal(capped.length, MAX_AGENDA_ITEMS);
  assert.ok(capped.every(item => item.text.length <= MAX_AGENDA_TEXT));
  assert.deepEqual(createAgendaDraft(null), []);
  assert.equal(remainingAgenda(null, capped), undefined);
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
