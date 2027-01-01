import assert from 'node:assert/strict';
import test from 'node:test';
import {projectReport, localDay, weekStart} from '../src/lib/project-report.ts';

const en = (_,text) => text;
function project(name) {
  const days = ['2026-12-27','2026-12-28','2026-12-31','2027-01-01'];
  const sources = days.map((day,i) => ({sessionId:name+i, startedAt:day+'T12:00:00', status:'ready'}));
  const ids = sources.map(s=>s.sessionId);
  const labels = {plan:'current', job:'open', done:'open', cost:'conflicting', secret:'check', later:'open'};
  const items = Object.keys(labels).map(key => ({key,text:name+' '+key,sources:ids}));
  const approved = {labels,sourceIds:ids,openSources:{job:ids,later:ids},deferred:{plan:[ids[2]]}};
  const task = (key,status) => ({keys:[key],coveredSources:{[key]:ids},title:name+' '+key,owner:'Kai',
    due:'2027-01-03',status,reason:'Waiting for samples'});
  const data = {items,sources,revision:name};
  const board = {approved,actions:{job:task('job','blocked'), done:task('done','closed')},evidenceRevision:name};
  return {data,board};
}

test('one project, approved sources only, inclusive local week and deduplicated commitments',()=>{
  const {data,board} = project('North');
  const other = project('South');
  const now = new Date(2026,11,31,23,59);
  const report = (name,d,b)=> projectReport(name,d,b,weekStart(now),localDay(now),en);
  const {text,count} = report('North',data,board);
  assert.equal(count,2);
  assert.match(text,/North plan \[M2 · 2026-12-28\]/);
  assert.match(text,/Progress \(completed\)\n- North done/);
  assert.match(text,/Blockers\n- North job · Kai · 2027-01-03 · Waiting for samples/);
  assert.equal(text.match(/North job/g).length,1);
  assert.match(text,/Next steps\n- North later/);
  assert.match(text,/Conflicting updates\n- North cost/);
  assert.doesNotMatch(text,/M1|M4|South|secret/);
  assert.doesNotMatch(report('South',other.data,other.board).text,/North/);
  assert.equal(report('North',data,other.board),null);
  assert.equal(report('North',data,{...board,approved:null}),null);
  assert.equal(projectReport('North',data,board,'2026-12-31','2026-12-31',en).count,1);
  assert.equal(weekStart(new Date(2027,0,3)), '2026-12-28');
});

test('same-title disagreements cite both versions without treating either as settled', () => {
  const {data,board} = project('North');
  const first = board.actions.job;
  first.coveredSources.job = ['North1'];
  const second = board.actions.done;
  second.coveredSources.done = ['North2'];
  second.title = 'North   JOB';
  second.owner = 'Rae';
  second.due = '2027-01-04';
  const report = start => projectReport('North',data,board,start,'2026-12-31',en).text;
  const [settled,conflicts] = report('2026-12-28').split('Conflicting updates');
  assert.doesNotMatch(settled, /North\s+job/i);
  assert.match(conflicts,/North job \[M3 · 2026-12-31\]/);
  assert.match(conflicts,/North job · Blocked · Kai · 2027-01-03 · Waiting for samples \[M2 · 2026-12-28\]/);
  assert.match(conflicts,/North   JOB · Done · Rae · 2027-01-04 \[M3 · 2026-12-31\]/);
  assert.match(report('2026-12-31'), /Progress \(completed\)\n- North   JOB · Rae/);
  second.status = first.status;
  second.owner = first.owner;
  assert.match(report('2026-12-28').split('Conflicting updates')[1],/2027-01-04/);
  second.due = first.due;
  assert.match(report('2026-12-28'),/Waiting for samples \[M2 · 2026-12-28, M3 · 2026-12-31\]/);
});

test('a completion on a day without meetings cites only prior approved mentions', () => {
  const {data, board} = project('North');
  board.actions.done.completedOn = '2026-12-30';
  board.approved.deferred.done = ['North0'];
  const day = date => projectReport('North', data, board, date, date, en);
  const {text, count} = day('2026-12-30');
  assert.equal(count, 1);
  assert.match(text, /North done · Kai · 2027-01-03 · Marked done 2026-12-30 \[M2 · 2026-12-28\]/);
  assert.doesNotMatch(text, /M1|M3|M4|North plan|North job|North later/);
  assert.doesNotMatch(day('2026-12-28').text, /North done/);
  assert.doesNotMatch(day('2026-12-31').text, /North done/);
  board.actions.done.status = 'open';
  delete board.actions.done.completedOn;
  assert.equal(day('2026-12-30'), null);
});

test('deadlines bring unresolved actions into a quiet day with their earlier citations', () => {
  const {data, board} = project('North');
  const due = '2026-12-30';
  const {job, done} = board.actions;
  job.due = done.due = due;
  board.approved.deferred.job = ['North0'];
  board.actions.later = {...job, title:'Send agenda', status:'open', keys:['later'],
    coveredSources:{later:['North1']}};
  const day = date => projectReport('North', data, board, date, date, en);
  const report = day(due);
  assert.ok(report);
  assert.equal(report.count, 1);
  assert.match(report.text, /Blockers\n- North job · Kai · 2026-12-30 · Waiting for samples \[M2 · 2026-12-28\]/);
  assert.match(report.text, /Next steps\n- Send agenda · Kai · 2026-12-30 \[M2 · 2026-12-28\]/);
  assert.doesNotMatch(report.text, /North done|North plan|M1|M3|M4/);
  assert.equal(day('2026-12-29'), null);
  const week = projectReport('North', data, board, '2026-12-28', due, en);
  assert.equal(week.text.match(/North job/g).length, 1);
});

test('work opened or resumed between meetings appears once with the earlier source', () => {
  const {data,board} = project('North');
  const job = board.actions.job;
  job.status = 'open';
  job.due = null;
  job.openedOn = '2026-12-30';
  board.approved.deferred.job = ['North0'];
  data.items.find(item => item.key === 'job').text = 'North job [T5]';
  const day = date => projectReport('North', data, board, date, date, en, date);
  const report = day(job.openedOn);
  assert.ok(report);
  assert.equal(report.count, 1);
  assert.match(report.text, /Next steps\n- North job · Kai · Marked open 2026-12-30 \[M2 · 2026-12-28 · T5\]/);
  assert.doesNotMatch(report.text, /Waiting for samples|M1|M3|M4/);
  assert.equal(day('2026-12-29'), null);
  assert.doesNotMatch(day('2026-12-28').text, /Marked open/);
  job.due = job.openedOn;
  assert.equal(day(job.openedOn).text.match(/North job/g).length, 1);
  assert.doesNotMatch(day('2026-12-31').text, /Marked open/);
});

test('a new blocker appears on its own day with prior evidence, even before its deadline', () => {
  const {data, board} = project('North');
  const job = board.actions.job;
  job.blockedOn = '2026-12-30';
  board.approved.deferred.job = ['North0'];
  const day = date => projectReport('North', data, board, date, date, en);
  const report = day(job.blockedOn);
  assert.ok(report);
  assert.equal(report.count, 1);
  assert.match(report.text, /Blockers\n- North job · Kai · 2027-01-03 · Marked blocked 2026-12-30 · Waiting for samples \[M2 · 2026-12-28\]/);
  assert.doesNotMatch(report.text, /M1|M3|M4/);
  assert.doesNotMatch(day('2026-12-28').text, /Marked blocked|Waiting for samples/);
  assert.match(day(job.due).text, /North job/);
  const week = projectReport('North', data, board, '2026-12-28', job.due, en);
  assert.equal(week.text.match(/North job/g).length, 1);
  job.status = 'open';
  delete job.blockedOn;
  assert.equal(day('2026-12-30'), null);
});

test('current reports carry overdue commitments until resolved and preserve earlier citations', () => {
  const {data, board} = project('North');
  const today = '2026-12-30';
  const {job, done} = board.actions;
  job.due = done.due = '2026-12-28';
  board.approved.deferred.job = ['North0'];
  board.actions.later = {...job, title:'Send agenda', status:'open', keys:['later'],
    coveredSources:{later:['North1']}};
  const generate = (start, end, tr = en) => projectReport('North', data, board, start, end, tr, today);
  const report = generate(today, today);
  assert.ok(report);
  assert.equal(report.count, 1);
  assert.match(report.text, /Blockers\n- North job · Kai · 2026-12-28 · Overdue · Waiting for samples \[M2 · 2026-12-28\]/);
  assert.match(report.text, /Next steps\n- Send agenda · Kai · 2026-12-28 · Overdue \[M2 · 2026-12-28\]/);
  assert.doesNotMatch(report.text, /North done|North plan|M1|M3|M4/);
  assert.equal(generate('2026-12-29', '2026-12-29'), null);
  const week = generate('2026-12-28', today, zh => zh);
  assert.equal(week.text.match(/North job/g).length, 1);
  assert.match(week.text, /已逾期/);
  job.due = today;
  board.actions.later.needsRelink = true;
  assert.doesNotMatch(generate(today, today).text, /Overdue|Send agenda/);
});

test('active blockers stay in current reports until cleared, even without a deadline or a new meeting', () => {
  const {data, board} = project('North');
  const job = board.actions.job;
  job.due = null;
  job.blockedOn = '2026-12-30';
  board.approved.deferred.job = ['North0', 'North2', 'North3'];
  const current = '2027-01-06';
  const report = (start, end = current) => projectReport('North',data,board,start,end,en,current);
  const daily = report(current);
  assert.ok(daily);
  assert.match(daily.text, /Blockers\n- North job · Kai · Marked blocked 2026-12-30 · Waiting for samples \[M2 · 2026-12-28\]/);
  assert.doesNotMatch(daily.text, /Overdue|North done|North later/);
  assert.equal(report('2027-01-05','2027-01-05'), null);
  job.due = '2027-01-10';
  assert.equal(report('2027-01-04').text.match(/North job/g).length, 1);
  job.status = 'open';
  delete job.blockedOn;
  assert.equal(report(current), null);
});

test('repeated commitments keep their own transcript turns and expose a change of owner', () => {
  const ids = ['a', 'b', 'c'];
  const sources = ids.map((sessionId, i) => ({sessionId, startedAt:'2026-12-'+(28+i)+'T12:00:00', status:'ready'}));
  const items = ids.map((key, i) => ({key, text:'Send the pilot plan [T'+(3+i)+'].', sources:[key]}));
  const approved = {labels:{a:'open',b:'open',c:'open'}, sourceIds:ids, openSources:{a:['a'],b:['b'],c:['c']}};
  const board = {approved, actions:{}, evidenceRevision:'e'};
  const report = () => projectReport('Orbit',{items,sources,revision:'e'},board,'2026-12-28','2026-12-31',en);
  assert.equal(report().count,3);
  assert.equal(report().text.match(/Send the pilot plan/g).length,1);
  assert.match(report().text,/Send the pilot plan\. \[M1 · 2026-12-28 · T3, M2 · 2026-12-29 · T4, M3 · 2026-12-30 · T5\]/);
  for (const {key,text,sources} of items) {
    board.actions[key] = {title:text,status:'open',owner:key==='c'?'Kai':'Sam',keys:[key],coveredSources:{[key]:sources}};
  }
  const before = structuredClone(board);
  const [settled, disputed] = report().text.split('Conflicting updates');
  assert.doesNotMatch(settled,/Send the pilot plan/);
  assert.match(disputed,/Sam \[M1 · 2026-12-28 · T3, M2 · 2026-12-29 · T4\]/);
  assert.match(disputed,/Kai \[M3 · 2026-12-30 · T5\]/);
  assert.deepEqual(board,before);
  approved.deferred = {c:['c']};
  assert.doesNotMatch(report().text,/Kai|T5|M3/);
});

test('a merged decision cites the turn from each approved source, never the deferred one', () => {
  const {data,board} = project('North');
  const plan = data.items.find(i => i.key==='plan');
  plan.text = 'Start the pilot [T6]';
  data.items.push({key:'other',text:'Begin pilot [T17]',sources:['North2']});
  board.approved.comparisons = {other:{primary:'plan',mode:'merged'}};
  const report = () => projectReport('North',data,board,'2026-12-28','2026-12-31',en).text;
  assert.match(report(),/Start the pilot \[M2 · 2026-12-28 · T6, M3 · 2026-12-31 · T17\]/);
  board.approved.deferred.other = ['North2'];
  assert.doesNotMatch(report(),/T17|M3 · 2026-12-31 · T6/);
});

test('a reviewed dispute brings its earlier alternative into the report with dated sources', () => {
  const {data,board} = project('North');
  const items = [
    ['first', 'Invite eight people [T4]', ['North0','North1']],
    ['other', 'Use the west entrance [T2]', ['North0']],
    ['latest', 'Invite twelve people [T7]', ['North2']],
    ['future', 'Invite twenty people [T8]', ['North3']],
  ];
  data.items = items.map(([key,text,sources]) => ({key,text,sources,heading:'Pilot'}));
  board.actions = {};
  const approved = board.approved;
  approved.labels = Object.fromEntries(data.items.map(i=>[i.key,'conflicting']));
  approved.comparisons = {
    latest:{primary:'first',mode:'disputed'}, future:{primary:'first',mode:'disputed'},
    other:{primary:'first',mode:'separate'},
  };
  const report = (day, start=day) => projectReport('North',data,board,start,day,en);
  const daily = report('2026-12-31');
  const [rest, conflicts] = daily.text.split('Conflicting updates');
  assert.doesNotMatch(rest, /Invite/);
  assert.match(conflicts, /Invite twelve people \[M3 · 2026-12-31 · T7\]/);
  assert.match(conflicts, /Earlier context · Invite eight people \[M2 · 2026-12-28 · T4\]/);
  assert.doesNotMatch(conflicts, /entrance|twenty|M1|M4/);
  assert.equal(daily.count, 2);
  assert.equal(report('2026-12-30'), null);
  const week = report('2026-12-31','2026-12-28').text;
  assert.equal(week.match(/Invite eight/g).length,1);
  assert.doesNotMatch(week, /Earlier context|M1|M4/);
  assert.doesNotMatch(report('2026-12-28').text,/twelve|twenty/);
  approved.deferred.first = ['North1'];
  assert.match(report('2026-12-31').text,/M1 · 2026-12-27 · T4/);
  data.sources[0].status = 'stale';
  assert.doesNotMatch(report('2026-12-31').text,/eight|M1|M2/);
});

test('owner and deadline changes bring a commitment into a quiet day with its original citation', () => {
  const {data,board} = project('North');
  const job = board.actions.job;
  const day = date => projectReport('North',data,board,date,date,en,'2026-12-30');
  board.approved.deferred.job = ['North0'];
  data.items.find(item=>item.key==='job').text = 'North job [T5]';
  Object.assign(job,{status:'open',owner:'Sam',ownerChangedOn:'2026-12-30',
    due:'2027-01-05',dueChangedOn:'2026-12-30'});
  const report = day('2026-12-30');
  assert.ok(report);
  assert.equal(report.count,1);
  assert.match(report.text,/North job · Sam · 2027-01-05 · Owner changed 2026-12-30 · Deadline changed 2026-12-30 \[M2 · 2026-12-28 · T5\]/);
  assert.doesNotMatch(report.text,/M1|M3|M4/);
  assert.equal(day('2026-12-29'),null);
  assert.doesNotMatch(day('2026-12-28').text,/Sam|2027-01-05|Owner changed|Deadline changed/);
  const week = projectReport('North',data,board,'2026-12-28','2026-12-31',en);
  assert.equal(week.text.match(/North job/g).length,1);
  Object.assign(job,{status:'blocked',owner:null,due:null});
  assert.match(day('2026-12-30').text,/Blockers\n- North job .*Owner cleared 2026-12-30 · Deadline cleared 2026-12-30.*Waiting for samples/);
  Object.assign(job,{status:'closed',completedOn:'2026-12-28'});
  assert.equal(day('2026-12-30'),null);
});

test('current presets show the next seven local days once in deadline order with approved sources', () => {
  const {data,board} = project('North');
  const today = '2026-12-30';
  const {job,done} = board.actions;
  board.approved.deferred.job = ['North0'];
  data.items.find(item => item.key === 'job').text = 'North job [T5]';
  Object.assign(job, {status:'open',due:'2027-01-06'});
  done.due = '2027-01-01';
  const later = board.actions.later = {...job, title:'Send agenda', due:'2026-12-31', keys:['later'],
    coveredSources:{later:['North1']}};
  const preset = (from = today, tr = en) => projectReport('North',data,board,from,today,tr,today,true);
  const daily = preset();
  assert.ok(daily);
  assert.equal(daily.count,1);
  assert.match(daily.text,/Due in the next 7 days\n- Send agenda · Kai · 2026-12-31 \[M2 · 2026-12-28\]\n- North job · Kai · 2027-01-06 \[M2 · 2026-12-28 · T5\]/);
  assert.doesNotMatch(daily.text,/North done|South|M1|M3|M4/);
  assert.equal(projectReport('North',data,board,today,today,en,today),null);
  const weekly = preset('2026-12-28', zh => zh);
  assert.match(weekly.text,/未来 7 天到期/);
  assert.equal(weekly.text.match(/North job/g).length,1);
  assert.equal(weekly.text.match(/Send agenda/g).length,1);
  Object.assign(later, {status:'blocked'});
  assert.match(preset().text,/Blockers\n- Send agenda · Kai · 2026-12-31 .*Waiting for samples/);
  Object.assign(later, {title:job.title,owner:'Sam'});
  const [regular,conflicts] = preset().text.split('Conflicting updates');
  assert.doesNotMatch(regular,/North job/);
  assert.match(conflicts,/North job · Blocked · Sam/);
  job.due = '2027-01-07';
  later.needsRelink = true;
  assert.equal(preset(),null);
  assert.equal(projectReport('North',data,project('South').board,today,today,en,today,true),null);
});

test('owner totals count cited work once across meetings and keep overdue work within its status', () => {
  const {data, board} = project('North');
  const today = '2026-12-31';
  const {job, done} = board.actions;
  Object.assign(job, {owner:'Sam Lee', due:'2026-12-29', blockedOn:'2026-12-28'});
  Object.assign(done, {owner:'SAM LEE', completedOn:today});
  board.actions.later = {...job, title:'Send agenda', status:'open', owner:null, due:'2027-01-02',
    keys:['later'], coveredSources:{later:['North1','North2']}};
  const report = (tr=en) => projectReport('North',data,board,'2026-12-28',today,tr,today,true).text;
  const [summary,details] = report().split('\n\nDecisions\n');
  assert.match(summary,/Tracked actions by owner\n- Sam Lee · 1 blocked · 1 done · including 1 overdue\n- Owner unconfirmed · 1 open/);
  assert.doesNotMatch(summary,/SAM LEE|South|North job|M4|North cost/);
  assert.match(details,/North job · Sam Lee .*M2 · 2026-12-28, M3 · 2026-12-31/);
  assert.match(details,/Send agenda · Owner unconfirmed/);
  assert.match(report(zh=>zh),/按负责人汇总已跟踪待办\n- Sam Lee · 受阻 1 · 已完成 1 · 其中逾期 1\n- 负责人待确认 · 待跟进 1/);
  assert.equal(projectReport('North',data,project('South').board,'2026-12-28',today,en,today,true),null);
});

test('owner totals use the report period and exclude conflicts and unverified work', () => {
  const {data,board} = project('North');
  const {job,done}=board.actions;
  Object.assign(job,{title:'Pilot',owner:'Sam',due:'2026-12-28'});
  Object.assign(done,{title:'Pilot',owner:'Rae',completedOn:'2026-12-31'});
  const report = end => projectReport('North',data,board,'2026-12-28',end,en,'2027-01-05').text;
  assert.doesNotMatch(report('2026-12-31'),/Tracked actions by owner/);
  assert.match(report('2026-12-31'),/Conflicting updates\n- Pilot/);
  done.title='Review';
  assert.doesNotMatch(report('2026-12-29'),/Tracked actions by owner|Rae/);
  assert.match(report('2026-12-31'),/Sam · 1 blocked\n- Rae · 1 done/);
  job.needsRelink=true;
  assert.doesNotMatch(report('2026-12-31'),/Tracked actions by owner/);
});
