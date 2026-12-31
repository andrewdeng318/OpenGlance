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

test('approved state filters hide closed mentions and keep original references across meeting scopes', () => {
  const project = {
    sources,
    items: [
      {key:'done',heading:'Work',text:'Finish training',sources:['m2']},
      {key:'send',heading:'Work',text:'Send budget',sources:['m1','m2','m3','m4']},
      {key:'plan',heading:'Decisions',text:'Start pilot',sources:['m1','m2']},
      {key:'cost',heading:'Decision',text:'Review costs',sources:['m3']},
      {key:'file',heading:'Work',text:'Open source review',sources:[],file:{id:'f'}},
    ],
    approved: {labels:{done:'open',send:'open',plan:'current',cost:'conflicting'},
      sourceIds:['m1','m2','m3'],openSources:{send:['m2']},deferred:{send:['m3'],plan:['m1']}},
  };
  const lookup = (q, filter='') => scopedSearch(project,filter,q,now);
  for (const q of ['What is still open?', '还有哪些待办？', 'What are our open tasks?', '上周会议有哪些待办？']) {
    const result = lookup(q);
    assert.equal(result.status,'open');
    assert.ok(result.summary);
    assert.deepEqual(result.matches.map(row=>[row.number,row.sources]),[[2,['m2']]]);
  }
  assert.deepEqual(lookup('','status:open budget').matches.map(r=>r.number),[2]);
  assert.deepEqual(lookup('','状态：决定 上周会议').matches.map(r=>r.sources),[['m2']]);
  assert.deepEqual(lookup('What are our current decisions?').matches.map(r=>r.number),[3]);
  assert.deepEqual(lookup('有哪些分歧？').matches.map(r=>r.number),[4]);
  assert.deepEqual(lookup('What is still open in the last meeting?').matches,[]);
  assert.deepEqual(lookup('有哪些待办？','status:current').matches,[]);
  assert.equal(lookup('What about open source?').matches.length,5);
  assert.deepEqual(scopedSearch({...project,approved:null},'status:open','',now).matches,[]);
});

test('action filters keep only the linked, approved mentions and use the saved owner and local day', () => {
  const project = {revision:'notes', sources,
    items:[{key:'pilot',heading:'Actions',text:'Send pilot budget',sources:['m1','m2','m3','m4']}],
    approved:{sourceIds:['m1','m2','m3','m4'], labels:{pilot:'open'},
      openSources:{pilot:['m1','m2','m3']}, deferred:{pilot:['m4']}}};
  const task = (owner,status,due,...ids) => ({owner,status,due,keys:['pilot'],coveredSources:{pilot:ids}});
  const board = {revision:'board', evidenceRevision:'notes', actions:{
    a:task('Alex Lee','blocked','2026-12-15','m2','m4'),
    b:task('Alex','open','2026-12-16','m3'),
    c:task('Alex Lee','closed','2026-12-10','m1'),
    d:{...task('Alex Lee','blocked','2026-12-10','m1'),needsRelink:true},
  }};
  const lookup = (filter, q='') => scopedSearch(project,filter,q,now,board);
  for (const filter of ['owner:"alex lee" budget', '状态：受阻 负责人："Alex Lee" 上周会议',
    'status:overdue status:blocked', '状态:逾期']) {
    const hit = lookup(filter);
    assert.equal(hit.actionRevision,'board');
    assert.equal(hit.status,'open');
    assert.deepEqual(hit.matches.map(row=>row.sources),[['m2']]);
  }
  assert.deepEqual(lookup('owner:Alex').matches[0].sources,['m3']);
  assert.deepEqual(lookup('owner:Alex status:overdue').matches,[]);
  assert.deepEqual(lookup('status:blocked','What are our current decisions?').matches,[]);
  assert.deepEqual(lookup('owner:"Alex Lee" last meeting').matches,[]);
  assert.deepEqual(lookup('status:open').matches[0].sources,['m1','m2','m3']);
  board.evidenceRevision = 'old';
  assert.deepEqual(lookup('status:blocked').matches,[]);
});
