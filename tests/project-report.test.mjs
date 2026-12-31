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
