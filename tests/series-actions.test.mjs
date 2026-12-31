import assert from 'node:assert/strict';
import test from 'node:test';
import { actionDraft, actionRows } from '../src/lib/series-actions.ts';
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
  assert.equal(matchReason({exact:true, previous:false}, en), 'Exact title match');
  assert.equal(matchReason({exact:false, previous:true}, en), 'Matches a linked meeting title');
  assert.equal(matchReason({exact:false, previous:false}, en), 'Title contains project name');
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
  assert.deepEqual(remainingAgenda(brief, allRemoved), { version: 'v3', keys: [] });
  assert.equal(remainingAgenda({...brief, agenda: []}, allRemoved), undefined);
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

test('calendar preparation puts tracked blockers and deadlines ahead of newer notes without sharing private edits', () => {
  const en = (_, text) => text;
  const keys = ['device', 'loan', 'estimate', 'plan', 'notes', 'terms'];
  const sources = keys.map((key, i) => ({
    sessionId:'m'+i, startedAt:'2026-02-0'+(i+1)+'T08:00:00Z', status:'ready',
  }));
  const items = keys.map((key,i) => ({key, text:'Check '+key, sources:['m'+i]}));
  const openSources = Object.fromEntries(items.map(item => [item.key,item.sources]));
  const labels = Object.fromEntries(keys.map(key => [key, key === 'terms' ? 'conflicting' : 'open']));
  const approved = {version:'approved', sourceIds:sources.map(s=>s.sessionId), labels, openSources};
  const data = {revision:'alpha', sources, items, approved};
  approved.calendarActions = [
    {keys:['device','loan'], status:'blocked', owner:'Kai', reason:'Awaiting sample', due:'2026-03-10'},
    {keys:['estimate'], status:'open', owner:'Rae', due:'2026-02-01'},
    {keys:['plan'], status:'open', due:'2026-03-02'},
  ];
  const brief = calendarBrief(data, en, new Date(2026,2,1));
  assert.deepEqual(brief.agenda.map(entry=>entry.key), ['terms','loan','estimate']);
  assert.match(brief.agenda[1].text, /Check loan.*Kai.*2026-03-10.*Awaiting sample/);
  assert.match(brief.agenda[2].text, /Check estimate.*Rae.*2026-02-01.*Overdue/);
  assert.equal(brief.rows.find(r=>r.key==='loan').sources[0].sessionId, 'm1');
  const draft = createAgendaDraft(brief);
  assert.deepEqual(remainingAgenda(brief, removeAgendaDraftItem(draft, draft[1].id)),
    {version:'approved', keys:['terms','estimate']});
  assert.equal(items[1].text, 'Check loan');
  assert.ok(brief.rows.some(row => row.text === 'Check notes'));
});

test('repeated recap references leave space for other agenda topics without hiding evidence', () => {
  const en = (_, english) => english;
  const ids = ['a','b','c','d','e'];
  const sources = ids.map((sessionId,i) => ({sessionId,startedAt:'2026-12-'+(21+i)+'T10:00:00',status:'ready'}));
  const items = ids.map((key,i) => ({key,sources:[key],text:[
    'Collect pilot feedback','Send a project update','Confirm budget [T2].','Confirm budget [T9].','Confirm budget [T7].',
  ][i]}));
  const approved = {version:'v1',sourceIds:ids,labels:Object.fromEntries(ids.map(k=>[k,'open'])),
    openSources:Object.fromEntries(ids.map(k=>[k,[k]]))};
  const brief = calendarBrief({items,sources,approved},en);
  assert.deepEqual(brief.agenda.map(item=>item.key),['e','b','a']);
  assert.match(brief.agenda[0].text,/Confirm budget \[T7\]/);
  assert.deepEqual(brief.rows.map(row=>row.text),items.map(item=>item.text).reverse());
  const draft = createAgendaDraft(brief);
  assert.deepEqual(remainingAgenda(brief,removeAgendaDraftItem(draft,draft[0].id)),{version:'v1',keys:['b','a']});
  approved.comparisons = {d:{mode:'separate',primary:'e'}};
  approved.labels.c = 'check';
  assert.deepEqual(calendarBrief({items,sources,approved},en).agenda.map(item=>item.key),['e','d','b']);
});

test('one reviewed disagreement keeps both sources and leaves room for blockers and overdue work', () => {
  const ids = ['loan','price','first','latest'];
  const sources = ids.map((sessionId,i) => ({sessionId,startedAt:'2026-12-'+(20+i)+'T09:00:00',status:'ready'}));
  const items = ids.map((key,i) => ({key,sources:[key],text:[
    'Borrow a device','Review the price','Invite eight [T2]','Invite twelve [T7]',
  ][i]}));
  const approved = {version:'brief',sourceIds:ids,labels:{first:'conflicting',latest:'conflicting',loan:'open',price:'open'},
    openSources:{loan:['loan'],price:['price']},comparisons:{latest:{primary:'first',mode:'disputed'}},
    calendarActions:[{keys:['loan'],status:'blocked',reason:'Waiting for a device'},
      {keys:['price'],status:'open',due:'2026-12-24'}]};
  const preview = () => calendarBrief({items,sources,approved}, (_,english)=>english, new Date(2026,11,31));
  const brief = preview();
  assert.deepEqual(brief.agenda.map(i=>i.key), ['latest','loan','price']);
  assert.match(brief.agenda[0].text,/Invite twelve \[T7\].*Invite eight \[T2\]/);
  assert.deepEqual(brief.rows.map(row=>row.key), ['latest','first','price','loan']);
  const drafts = createAgendaDraft(brief);
  const reworded = updateAgendaDraftItem(drafts,drafts[0].id,'Private discussion');
  assert.deepEqual(remainingAgenda(brief,reworded), {version:'brief',keys:['latest','first','loan','price']});
  for (const shortened of [removeAgendaDraftItem(drafts,drafts[0].id),updateAgendaDraftItem(drafts,drafts[0].id,' ')]) {
    assert.deepEqual(remainingAgenda(brief,shortened), {version:'brief',keys:['loan','price']});
  }
  const cleared = drafts.map(item => ({...item, text: ''}));
  assert.deepEqual(remainingAgenda(brief,cleared), {version:'brief',keys:[]});
  approved.comparisons.latest.mode = 'separate';
  assert.deepEqual(preview().agenda.map(i=>i.key), ['latest','first','loan']);
  approved.comparisons.latest.mode = 'disputed';
  items[2].text = 'Long proposal '.repeat(16);
  assert.deepEqual(preview().agenda.map(i=>i.key), ['latest','first','loan']);
});

test('separate deliveries of the same note keep their own agenda sources and owners', () => {
  const sources = ['a','b','c','d'].map((sessionId, i) => ({
    sessionId, startedAt:'2026-02-0'+(i+1)+'T08:00:00Z', status:'ready',
  }));
  const ids = sources.map(s=>s.sessionId);
  const items = [{key:'quote',text:'Send pilot quote',sources:ids}];
  const approved = {version:'v',sourceIds:ids,labels:{quote:'open'},openSources:{quote:ids},
    calendarActions:[
      {keys:['quote'],coveredSources:{quote:['a','b']},status:'blocked',owner:'Sam',reason:'Waiting for approval'},
      {keys:['quote'],coveredSources:{quote:['c']},status:'open',owner:'Morgan',due:'2026-02-11'},
    ]};
  const brief = calendarBrief({items,sources,approved},(_,en)=>en,new Date(2026,1,10));
  assert.deepEqual(brief.rows.map(r=>r.sources.map(s=>s.sessionId)),[['d'],['c'],['b','a']]);
  assert.equal(brief.rows[0].text,'Send pilot quote');
  const draft = createAgendaDraft(brief);
  assert.equal(draft.length,3);
  assert.match(draft[0].text,/Unblock \[M2\].*Sam.*Waiting for approval/);
  assert.match(draft[1].text,/\[M3\].*Morgan.*2026-02-11/);
  assert.doesNotMatch(draft[2].text,/Sam|Morgan/);
  const left = removeAgendaDraftItem(draft,draft[1].id);
  assert.deepEqual(remainingAgenda(brief,updateAgendaDraftItem(left,draft[2].id,'')),
    {version:'v',keys:['quote@b','quote@a']});
  assert.deepEqual(remainingAgenda(brief,[draft[1]]),{version:'v',keys:['quote@c']});
  assert.deepEqual(remainingAgenda(brief,[draft[2]]),{version:'v',keys:['quote@d']});
});

test('an invited owner breaks deadline ties in the local agenda without changing task or scope data', () => {
  const en = (_, text) => text;
  const now = new Date(2027,0,8);
  const keys = ['pilot','name','schedule','Rae','earlier'];
  const sources = keys.map((key,i) => ({sessionId:'m'+i, startedAt:'2027-01-0'+(i+1)+'T12:00:00', status:'ready'}));
  const items = keys.map((key,i) => ({key, text:'Check '+key, sources:['m'+i]}));
  const approved = {
    version:'approved', sourceIds:sources.map(s=>s.sessionId),
    labels:Object.fromEntries(keys.map(key=>[key,'open'])),
    openSources:Object.fromEntries(items.map(item=>[item.key,item.sources])),
    calendarActions:keys.map((key,i)=>({keys:[key], status:'open', owner:['Sam Lee','Sam','Jo',null,'Kai'][i],
      due:key === 'earlier' ? '2027-01-09' : '2027-01-10'})),
  };
  const data = {revision:'r', sources, items, approved};
  const before = structuredClone(data);
  const order = brief => brief.agenda.map(entry=>entry.key);
  assert.deepEqual(order(calendarBrief(data,en,now)),['earlier','Rae','schedule']);
  const attendees = ['  sam  LEE ', 'Rae'];
  const brief = calendarBrief(data,en,now,attendees);
  assert.deepEqual(order(brief),['earlier','pilot','Rae']);
  assert.match(brief.agenda[1].text,/Sam Lee.*Owner name on invite/);
  assert.match(calendarBrief(data,zh=>zh,now,attendees).agenda[1].text,/邀请名单有同名者/);
  assert.equal(brief.rows.filter(r=>r.text.includes('Owner name on invite')).length,1);
  const draft = createAgendaDraft(brief);
  const kept = removeAgendaDraftItem(draft, draft[2].id);
  assert.deepEqual(remainingAgenda(brief,kept),{version:'approved',keys:['earlier','pilot']});
  assert.deepEqual(data,before);
});
