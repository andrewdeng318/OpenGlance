import assert from 'node:assert/strict';
import test from 'node:test';
import {actionEvidence} from '../src/lib/series-actions.ts';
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

test('deadlines select the right approved meeting mentions across a week and year boundary', () => {
  const project = {revision:'e', sources,
    items:[{key:'pilot',heading:'Actions',text:'Send pilot budget',sources:['m1','m2','m3','m4']}],
    approved:{sourceIds:['m1','m2','m3','m4'],labels:{pilot:'open'},openSources:{pilot:['m1','m2','m3','m4']}}};
  const task = (id,due,status='open',owner='Lee') => ({owner,status,due,keys:['pilot'],coveredSources:{pilot:[id]}});
  const board = {revision:'tasks',evidenceRevision:'e',actions:{
    a:task('m1','2026-12-31'), b:task('m2','2027-01-01','blocked'),
    c:task('m3','2027-01-03','open','Lin'), d:task('m4','2027-01-04'),
    closed:task('m4','2026-12-31','closed'), undated:task('m4',null),
  }};
  const today = new Date(2026,11,31,23,15);
  const lookup = (filter,q='') => scopedSearch(project,filter,q,today,board);
  const ids = (filter,q) => lookup(filter,q).matches.flatMap(row => row.sources);
  assert.deepEqual(ids('due:today'),['m1']);
  assert.deepEqual(ids('截止：明天 状态:受阻 budget'),['m2']);
  assert.deepEqual(ids('owner:Lee due:this-week pilot'),['m1','m2']);
  assert.deepEqual(ids('due:2027-01-03'),['m3']);
  assert.deepEqual(ids('due:next-week last meeting'),['m4']);
  assert.deepEqual(ids('meeting:2026-12-07 截止:本周'),['m2']);
  assert.deepEqual(ids('due:today','What is due next week?'),[]);
  for (const q of ["What's due this week?",'Which tasks are due this week?','本周有哪些任务到期？','这周有哪些到期的待办？']) {
    const hit = lookup('',q);
    assert.equal(hit.actionRevision,'tasks');
    assert.equal(hit.summary,true);
    assert.deepEqual(hit.matches.map(row=>[row.number,row.sources]),[[1,['m1','m2','m3']]]);
  }
  assert.deepEqual(ids('owner:Lee','下周哪些任务截止？'),['m4']);
  assert.equal(lookup('','Why is the pilot due tomorrow?').actionRevision,undefined);
  board.evidenceRevision = 'stale';
  assert.deepEqual(ids('due:today'),[]);
});

test('completed work follows its own date and exact approved action links', () => {
  const ids = sources.map(s=>s.sessionId);
  const project = {revision:'notes', sources, closedSources:{send:['m1','m2','m4']},
    items:[{key:'send',heading:'Tasks',text:'Send pilot estimate',sources:ids}],
    approved:{sourceIds:ids, labels:{send:'open'},openSources:{send:['m3']},deferred:{send:['m4']}}};
  const task = (owner, status, completedOn, ...refs) => ({
    owner, status, completedOn, keys:['send'],coveredSources:{send:refs},due:'2026-12-08'});
  const board = {revision:'board', evidenceRevision:'notes', actions:{
    old:task('Sam Lee','closed',undefined,'m1'),
    recent:task('Rae','closed','2026-12-15','m2','m4'),
    repeat:task('Rae','open',undefined,'m3'),
  }};
  const lookup = (filter='', q='') => scopedSearch(project,filter,q,now,board);
  const hits = (...args) => lookup(...args).matches.flatMap(row=>row.sources);
  assert.deepEqual(hits('status:done pilot'),['m1','m2']);
  assert.deepEqual(hits('owner:"sam lee" status:done'),['m1']);
  assert.deepEqual(hits('负责人:Rae 状态:已完成 上周会议'),['m2']);
  assert.deepEqual(hits('meeting:2026-12-07 completed:2026-12-15'),['m2']);
  assert.deepEqual(hits('completed:yesterday'),['m2']);
  assert.deepEqual(hits('完成:本周'),['m2']);
  assert.deepEqual(hits('completed:last-week'),[]);
  assert.deepEqual(hits('status:done due:this-week'),[]);
  assert.deepEqual(hits('status:done','What is still open?'),[]);
  assert.deepEqual(hits('owner:Rae'),['m3']);
  for (const q of ['What did we complete this week?', '昨天完成了哪些任务？', '本周有哪些已完成的待办？']) {
    const result = lookup('owner:Rae',q);
    assert.ok(result.summary && result.completed);
    assert.equal(result.actionRevision,'board');
    assert.deepEqual(result.matches.map(row=>[row.number,row.sources]),[[1,['m2']]]);
  }
  assert.deepEqual(hits('', 'What have we completed?'),['m1','m2']);
  assert.deepEqual(hits('', '上周会议有哪些已完成的任务？'),['m2']);
  board.actions.recent.needsRelink = true;
  assert.deepEqual(hits('completed:yesterday'),[]);
  board.evidenceRevision = 'old';
  assert.deepEqual(hits('status:done'),[]);
});

test('untracked mentions stay separate from actions waiting for a confirmed owner', () => {
  const project = {revision:'notes', sources, items:[
    {key:'pilot',heading:'Next',text:'Send pilot budget',sources:['m1','m2','m3','m4']},
    {key:'vendor',heading:'Next',text:'Review vendor',sources:['m3']},
    {key:'old',heading:'Next',text:'Previous action',sources:['m1']},
    {key:'file',heading:'Next',text:'Pilot file',sources:[],file:{id:'f'}},
  ],approved:{sourceIds:sources.map(s=>s.sessionId),labels:{pilot:'open',vendor:'open',old:'open'},
    openSources:{pilot:['m2','m3'],vendor:['m3'],old:['m1']},deferred:{pilot:['m4']}}};
  const board = {revision:'board',evidenceRevision:'notes',actions:{
    earlier:{status:'closed',owner:'Kai',keys:['pilot'],coveredSources:{pilot:['m1']}},
    current:{status:'blocked',owner:null,due:'2026-12-14',keys:['pilot'],coveredSources:{pilot:['m2']}},
    broken:{status:'open',owner:null,keys:['old'],coveredSources:{old:['m1']},needsRelink:true},
    other:{status:'open',owner:'Unassigned',keys:['vendor'],coveredSources:{vendor:['m3']}},
  }};
  const find = (filter,question='') => scopedSearch(project,filter,question,now,board);
  const refs = hit => hit.matches.map(r=>[r.number, r.sources]);
  const picker = row => actionEvidence(project,board,row).map(r=>[r.number,r.sources]);
  assert.deepEqual(picker(),[[1,['m3','m4']]]);
  assert.deepEqual(picker(board.actions.earlier),[[1,['m1']]]);
  assert.deepEqual(picker(board.actions.other),[[1,['m3','m4']],[2,['m3']]]);
  for (const hit of [find('status:untracked pilot'),find('状态：未跟踪 上周会议'),
      find('', 'Which commitments are untracked?'),find('','哪些待办还没建任务？')]) {
    assert.deepEqual(refs(hit),[[1,['m3']]]);
    assert.equal(hit.actionRevision,'board');
    assert.equal(hit.status,'open');
  }
  for (const query of ['Which tasks have no owner?', '哪些任务没人负责？', 'What is blocked?', '有哪些逾期任务？']) {
    const hit = find('',query);
    assert.deepEqual(refs(hit),[[1,['m2']]]);
    assert.equal(hit.summary,true);
  }
  assert.deepEqual(refs(find('状态:未分配 截止:本周')),[[1,['m2']]]);
  assert.deepEqual(refs(find('status:unassigned status:blocked')),[[1,['m2']]]);
  assert.deepEqual(refs(find('owner:Unassigned')),[[2,['m3']]]);
  assert.deepEqual(refs(find('status:untracked owner:Kai')),[]);
  board.actions.later = {status:'open',owner:null,keys:['pilot'],coveredSources:{pilot:['m3']}};
  assert.deepEqual(refs(find('status:untracked')),[]);
  assert.deepEqual(refs(find('status:unassigned')),[[1,['m2','m3']]]);
  board.actions.later.owner = 'Sam';
  assert.deepEqual(refs(find('status:unassigned')),[[1,['m2']]]);
  assert.deepEqual(refs(find('owner:Sam')),[[1,['m3']]]);
  delete board.actions.later;
  board.evidenceRevision = 'old';
  assert.deepEqual(refs(find('status:untracked')),[]);
});
