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
