import assert from 'node:assert/strict';
import test from 'node:test';
import { searchActions } from '../src/lib/action-search.ts';
import { actionDraft } from '../src/lib/series-actions.ts';

const actions = [
  {owner:'Sam Lee', title:'Quote', status:'blocked', reason:'Approval', refs:[{number:1},{number:3}]},
  {owner:'Sam Lee Jr', title:'Call Sam Lee', status:'open', refs:[{number:10}]},
  {owner:'Sam Lee', title:'Old job', status:'closed', refs:[{number:2}]},
  {owner:'李明', title:'Schedule', status:'open', refs:[{number:4}]},
  {owner:'李明远', title:'Contract', status:'open', refs:[{number:5}]},
];
const draft = query => actionDraft('Pilot', searchActions(actions, query),
  {open:true, blocked:true, flagMissingOwners:true, overdueOnly:false}, false);

test('an owner draft includes only that full name and keeps all references to the commitment', () => {
  assert.equal(draft('Owner: sam lee '), 'Pilot\n\nBlocked\n- Quote · Sam Lee [M1, M3]\n  Approval');
  assert.equal(draft('负责人：李明'), 'Pilot\n\nOpen\n- Schedule · 李明 [M4]');
  assert.equal(draft('owner:Sam'), '');
  assert.match(draft('Sam'), /Call Sam Lee/);
});

test('an exact meeting number avoids longer numbers and clearing the search restores the draft', () => {
  assert.equal(draft('m1'), draft('M3'));
  assert.match(draft('M1'), /Quote/);
  assert.doesNotMatch(draft('M1'), /M10/);
  assert.equal(draft('M8'), '');
  assert.match(draft(''), /M10/);
});

test('drafts combine local calendar deadlines with the exact owner, title or meeting', () => {
  const now = new Date(2026, 11, 31, 23, 30);
  const due = ['2027-01-04', '2027-01-10', '2027-01-06', '2027-01-01', '2026-12-31'];
  const rows = actions.map((action, i) => ({ ...action, due:due[i] }));
  rows.push({...actions[0], title:'Unscheduled', due:null},
    {...actions[0], title:'Unverified', due:'2027-01-05', needsRelink:true},
    {...actions[0], title:'Later', due:'2027-01-11'});
  const list = query => searchActions(rows, query, now);
  const titles = query => list(query).map(row => row.title);
  const draft = query => actionDraft('Pilot', list(query),
    {open:true, blocked:true, flagMissingOwners:true, overdueOnly:false}, false);
  assert.deepEqual(titles('due:next-week'), ['Quote','Call Sam Lee','Unverified']);
  assert.equal(draft('owner:Sam Lee due:next week'), 'Pilot\n\nBlocked\n- Quote · Sam Lee · 2027-01-04 [M1, M3]\n  Approval');
  assert.equal(draft('due:next-week M3'), draft('due:2027-01-04 quote'));
  assert.deepEqual(titles('到期：本周'), ['Schedule','Contract']);
  assert.deepEqual(titles('负责人：李明 到期：明天'), ['Schedule']);
  assert.deepEqual(titles('due:today'), ['Contract']);
  assert.deepEqual(titles('到期：未设置'), ['Unscheduled']);
  assert.equal(draft('due:none'), draft('到期：未设置'));
  assert.equal(draft('due:2027-01-06'), '');
});
