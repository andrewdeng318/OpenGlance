import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';

// Exercise the actual panel and text rendering without a webview, disk archive or provider.
function load(name, imports = {}) {
  const source = readFileSync(new URL('../src/lib/' + name + '.ts', import.meta.url), 'utf8');
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  });
  const exports = {};
  runInNewContext(outputText, {
    exports, require: id => imports[id], crypto: { randomUUID }, document: { getElementById: () => null },
  });
  return exports;
}

const dom = load('dom');
const i18n = load('i18n');

test('contact references stay in the supplied project and respect literal name boundaries', () => {
  const { mentions } = load('series-contacts', {'./project-match':load('project-match')});
  const link = {name:'Alex Wu',alias:'AW',organization:false};
  const north = [{text:'Ask AW.'}, {text:'Raw data'}, {text:'Alex Wu confirmed.'}];
  const south = [{text:'AW requested a call.'}];
  assert.deepEqual(mentions(north, link), [north[0], north[2]]);
  assert.deepEqual(mentions(south, link), south);
  assert.equal(mentions([{text:'周工复核'}], {name:'周明',alias:'周工'}).length, 1);
});

test('only the saved notes revision can be exported as Markdown without a model', async () => {
  const exports = [];
  const { ReviewPanel } = load('review', {
    './dom': dom, './i18n': i18n, './chapters': load('chapters'),
    './api': { api: {
      exportMinutes: async (...args) => { exports.push(args); return exports.length === 1 ? null : 1; },
      updateReview: () => assert.fail('No follow-up expected'),
    } },
  });
  const settings = { language:'en', saveTranscripts:true, saveAnswers:true };
  const detail = { format:'markdown', markdownTurns:[], fingerprint:'meeting',
    review:{ summary:'Reviewed', revision:'edited', followups:[] } };
  const panel = ReviewPanel.open('sample',detail,() => ({settings,llmDestination:{isCloud:true}}),() => {});
  panel.question = '/minutes';
  panel.changeScope('transcript');
  await panel.click('review-ask');
  assert.match(panel.html('en'), /select Notes only/);
  panel.changeScope('summary');
  await panel.click('review-ask');
  assert.equal(panel.question, '/minutes');
  panel.question = '／导出纪要';
  await panel.click('review-ask');
  assert.equal(panel.question, '');
  assert.match(panel.html('en'), /Saved the recap as Markdown/);
  panel.question = '/minutes extra';
  await panel.click('review-ask');
  assert.deepEqual(exports, [['sample','meeting','edited'], ['sample','meeting','edited']]);
  assert.doesNotMatch(panel.html('en'), /review-confirm/);
});

test('saved subtitles stay local, honor scope and keep the command after cancel', async () => {
  const exports = [];
  const { ReviewPanel } = load('review', {
    './dom': dom, './i18n': i18n, './chapters': load('chapters'),
    './api': { api: {
      exportSubtitles: async (...args) => { exports.push(args); return exports.length === 1 ? null : 2; },
      updateReview: () => assert.fail('No follow-up expected'),
    } },
  });
  const settings = { language:'en', saveTranscripts:true, saveAnswers:true };
  const detail = { format:'markdown', markdownTurns:[{text:'Private'}], subtitleKey:'speech',
    fingerprint:'all', review:{ summary:'Summary', followups:[] } };
  const panel = ReviewPanel.open('sample',detail,() => ({settings,llmDestination:{isCloud:true}}),() => {});
  panel.question = '/srt';
  await panel.click('review-ask');
  assert.match(panel.html('en'), /Select Transcript only/);
  panel.changeScope('transcript');
  await panel.click('review-ask');
  assert.equal(panel.question, '/srt');
  assert.match(panel.html('en'), /Export canceled/);
  await panel.click('review-ask');
  assert.equal(panel.question, '');
  assert.match(panel.html('en'), /Exported 2 SRT/);
  panel.question = '／导出字幕 VTT';
  await panel.click('review-ask');
  assert.match(panel.html('en'), /Exported 2 VTT/);
  for (const command of ['/txt', '／导出转写稿']) {
    panel.question = command;
    await panel.click('review-ask');
    assert.match(panel.html('en'), /Exported 2 TXT turns/);
  }
  panel.question = '/vtt extra';
  await panel.click('review-ask');
  assert.match(panel.html('en'), /Use .* to export local subtitles/);
  settings.saveTranscripts = false;
  panel.question = '/srt';
  await panel.click('review-ask');
  assert.deepEqual(exports, [['sample','speech','srt'],['sample','speech','srt'],['sample','speech','vtt'],
    ['sample','speech','txt'],['sample','speech','txt']]);
  assert.equal(detail.review.followups.length,0);
  assert.doesNotMatch(panel.html('en'), /review-confirm/);
});

test('chapter lookups use only saved ranges and never request or store an answer', async () => {
  let requests = 0;
  const { ReviewPanel } = load('review', {
    './dom': dom, './i18n': i18n, './chapters': load('chapters'),
    './api': { api: { updateReview: async () => { requests++; } } },
  });
  const turns = ['Test devices outside', 'Opening', 'Use TEST devices <b>[T1]</b>', 'Test devices again', '安排测试设备']
    .map((text,i) => ({ text, segmentId: 's' + i, timestamp: '2026-11-30T09:00:0' + i + 'Z' }));
  const chapters = [
    { title: 'Budget <hr>', summary: 'Launch costs', startSegmentId: 's1', endSegmentId: 's3' },
    { title: 'Next', summary: 'Test devices', startSegmentId: 's4', endSegmentId: 's4' },
    { title: 'Broken', summary: 'Test devices', startSegmentId: 's0', endSegmentId: 'gone' },
  ];
  const settings = { saveAnswers: true, saveTranscripts: true };
  for (const format of ['json', 'markdown']) {
    const detail = { format, fingerprint: 'original', review: {summary:'Summary', followups:[]},
      ...(format === 'json' ? {data:{segments:turns}} : {markdownTurns:turns}) };
    const panel = ReviewPanel.open(format, detail, () => ({settings,llmDestination:{isCloud:true}}), () => {});
    panel.setChapters(chapters);
    panel.question = '/chapters devices test';
    await panel.click('review-ask');
    assert.match(panel.html('en'), /Select Transcript only/);
    panel.changeScope('transcript');
    const result = panel.html('en');
    assert.deepEqual([...result.matchAll(/data-line="(\d+)"/g)].map(m => m[1]), ['3','5']);
    assert.match(result, /Budget &lt;hr&gt;/);
    assert.doesNotMatch(result, /Broken|Test devices outside|<b>|review-confirm/);
    panel.question = '／查章节 测试设备';
    await panel.click('review-ask');
    const clock = format === 'markdown' ? '09:00:04' : new Date(turns[4].timestamp).toLocaleTimeString('en-GB');
    assert.match(panel.html('zh'), new RegExp('data-line="5".*' + clock + '.*安排测试设备'));
    settings.saveTranscripts = false;
    assert.doesNotMatch(panel.html('zh'), /安排测试设备/);
    settings.saveTranscripts = true;
    panel.setChapters(chapters.slice(0, 1));
    assert.match(panel.html('zh'), /没有匹配/);
    panel.question = '/chapters';
    await panel.click('review-ask');
    assert.match(panel.html('en'), /data-line="2"/);
    assert.equal(detail.review.followups.length, 0);
  }
  assert.equal(requests, 0);
});

test('provider changes keep custom IDs separate and project lookup never selects a hosted fallback', () => {
  const { switchProvider, searchReason } = load('model-selection');
  const s = { cloudProvider: 'custom', cloudModel: 'team/version-9', cloudDisclosureAccepted: true };
  const drafts = new Map();
  switchProvider(s, 'openai', drafts);
  assert.equal(s.cloudModel, '');
  assert.equal(s.cloudDisclosureAccepted, false);
  s.cloudModel = 'explicit-choice';
  switchProvider(s, 'custom', drafts);
  assert.equal(s.cloudModel, 'team/version-9');
  const en = (_, value) => value;
  assert.match(searchReason(undefined, en), /Save answers is off/);
  assert.match(searchReason({ configured: true, isCloud: true }, en), /No cloud fallback/);
  assert.match(searchReason({ configured: false }, zh => zh), /请配置本机模型/);
  assert.equal(searchReason({ configured: true, isCloud: false }, en), '');
});

test('meeting titles suggest one literal project without guessing between customers', () => {
  const { projectMatch, projectCandidates } = load('project-match');
  const projects = {a:'North', b:'北辰', c:'AC+'};
  assert.equal(projectMatch('ＮＯＲＴＨ review',projects)?.id, 'a');
  assert.equal(projectMatch('北辰第二次项目跟进',projects)?.id, 'b');
  assert.equal(projectMatch('AC+ follow-up',projects)?.id, 'c');
  assert.equal(projectMatch('Northeast',projects), undefined);
  assert.equal(projectMatch('North 和北辰',projects), undefined);
  assert.equal(projectMatch('North', {...projects,d:'north'}), undefined);
  assert.equal(projectMatch('',projects), undefined);
  const matches = projectCandidates('North 和北辰', projects);
  assert.equal(matches.length, 2);
  assert.equal(matches[0].exact, false);
  assert.equal(projectCandidates(' ＮＯＲＴＨ ', projects)[0].exact, true);
  assert.equal(projectCandidates('Northeast', projects).length, 0);
});

test('brief review keeps the last decision when a conflict is declined and excludes unchanged claims', () => {
  const { briefUpdates, reviewedUpdate } = load('brief-updates');
  const data = { items:['original','conflict','task','unchanged','uncertain'].map(key=>({key,sources:[]})),
    approved:{sourceIds:[], labels:{original:'current',unchanged:'current'}} };
  const labels = {original:'conflicting',conflict:'conflicting',task:'open',unchanged:'current',uncertain:'check'};
  const comparisons = {conflict:{primary:'original',mode:'disputed'}};
  const original = structuredClone({data, labels, comparisons});
  const proposals = briefUpdates(data, labels, comparisons);
  assert.deepEqual(Array.from(proposals, group=>Array.from(group, i=>i.key)), [['original','conflict'],['task']]);
  const decision = reviewedUpdate(data, labels, comparisons, new Set(['original','conflict']));
  assert.equal(decision.labels.original, 'current');
  assert.equal(decision.labels.conflict, 'check');
  assert.equal(decision.labels.task, 'open');
  assert.deepEqual(Object.keys(decision.comparisons), []);
  assert.deepEqual({data, labels, comparisons}, original);
  assert.equal(briefUpdates({...data, approved:decision},decision.labels,decision.comparisons).length, 0);
});

test('review a repeated source separately from another action in the same meeting', () => {
  const { briefUpdates, reviewedUpdate } = load('brief-updates');
  const { approvedItems } = load('series-api');
  const items = [{key:'a',sources:['first','second']},{key:'b',sources:['second']}];
  const labels = {a:'current',b:'open'};
  const data = {items,approved:{sourceIds:['first'],labels:{a:'current'}}};
  assert.equal(briefUpdates(data, labels, {}).length, 2);
  const approved = {...reviewedUpdate(data,labels,{},new Set(['a'])),sourceIds:['first','second']};
  assert.deepEqual(Array.from(approvedItems(items,approved), i=>i.sources.join()), ['first','second']);
  assert.equal(briefUpdates({items,approved},labels,{}).length,1);
  assert.equal(briefUpdates({items,approved:{...approved,deferred:{}}},labels,{}).length,0);
  assert.equal(briefUpdates({...data, closedSources:{b:['second']}},labels,{}).length,1);
  const open = {a:'open',b:'open'};
  const closed = {items,approved:{...approved,labels:open},closedSources:{a:['first','second']}};
  assert.equal(briefUpdates(closed,open,{}).length,0);
  const after = reviewedUpdate(closed,open,{},new Set());
  assert.deepEqual([...after.deferred.a], ['second']);
  assert.equal(briefUpdates({items,approved:{...approved,...after}},open,{}).length,1);
});

test('the series draft groups changed values without changing source order or approval', () => {
  const { reviewDraft } = load('series-comparison');
  const items = [
    ['日志保留 30 天。', 'm1'], ['预算 ¥2,500.00', 'm1'], ['Ship by 2027-01-02.', 'm2'],
    ['日志保留90天', 'm4'], ['Ship by 2027-01-12.', 'm5'], ['预算 ¥3500', 'm8'],
  ].map(([text, source], key) => ({ key: String(key), text, sources: [source], heading: 'Decisions' }));
  const data = { items, approved: { labels: { 0: 'current' } } };
  const original = structuredClone(data);
  for (const model of [undefined, ['retired', 'current', 'open', 'current', 'open', 'current']]) {
    const draft = reviewDraft(data, model);
    assert.deepEqual(Array.from(draft.items, i => i.key), ['0', '3', '1', '5', '2', '4']);
    assert.deepEqual(Object.values(draft.labels), Array(6).fill('conflicting'));
    assert.deepEqual(data, original);
  }
  data.approved.labels = { 0: 'retired', 3: 'current' };
  const after = reviewDraft(data);
  assert.equal(after.labels['0'], 'retired');
  assert.equal(after.labels['3'], 'current');
});

test('a revised pilot headcount flags both source meetings without changing the approved brief', () => {
  const { reviewDraft } = load('series-comparison');
  const items = [
    ['桌面版试点 20 人。', 'first'], ['Invite 20 desktop users.', 'first'],
    ['桌面版试点30人', 'later'], ['Invite 30 desktop users.', 'later'],
    ['20-person pilot', 'first'], ['30-person pilot', 'later'],
    ['Invite 20 pilot participants', 'first'], ['Invite 30 pilot participants', 'later'],
    ['Invite 20 mobile users.', 'later'], ['Model A20 users', 'first'], ['Model A30 users', 'later'],
  ].map(([text, source], key) => ({ key: String(key), text, sources: [source], heading: 'Decisions' }));
  const approved = { labels: { 0: 'current', 1: 'current' } };
  const draft = reviewDraft({ items, approved });
  assert.deepEqual(Array.from(draft.items, i => i.key), ['0', '2', '1', '3', '4', '5', '6', '7', '8', '9', '10']);
  assert.deepEqual(Object.values(draft.labels), [
    ...Array(8).fill('conflicting'), 'current', 'current', 'current',
  ]);
  assert.deepEqual(approved.labels, { 0: 'current', 1: 'current' });
});

test('formatting, different subjects, a single source and already reviewed terms stay separate', () => {
  const { reviewDraft } = load('series-comparison');
  const items = [
    ['成本 ¥1,500.00', 'a'], ['成本 ¥1500', 'b'], ['本地成本 ¥1200', 'b'],
    ['Ship 2027/1/2', 'a'], ['Ship 2027-01-02', 'b'],
    ['Model A15', 'a'], ['Model A20', 'b'], ['Rate 5%', 'a'], ['Rate 7%', 'a'],
    ['Tax .5%', 'a'], ['Tax .50%', 'b'], ['Tax 0.5%', 'b'],
    ['SKU2027-01-02-A', 'a'], ['SKU2027-01-03-A', 'b'],
    ['Survey Windows 10 users', 'a'], ['Survey Windows 11 users', 'b'],
    ['回访 Orion 10 用户', 'a'], ['回访 Orion 11 用户', 'b'],
  ].map(([text, source], key) => ({ key: String(key), text, sources: [source], heading: 'Actions' }));
  assert.deepEqual(Object.values(reviewDraft({ items }).labels), Array(items.length).fill('open'));
  items[8].sources = ['b'];
  const reviewed = reviewDraft({items, approved: { labels: { 7: 'current', 8: 'open' } } });
  assert.equal(reviewed.labels['7'], 'current');
  assert.equal(reviewed.labels['8'], 'open');
});

test('only an explicit merge combines decisions and retains each original source', () => {
  const { decisionPairs } = load('series-comparison');
  const { briefItems, briefChanges } = load('series-api');
  const items = [
    ['Release the desktop pilot first', 'a'],
    ['Launch the desktop pilot first', 'b'],
    ['先试用桌面端', 'c'],
    ['Different subject', 'a'],
  ].map(([text, source], key) => ({ key: String(key), text, sources: [source], heading: 'Decisions' }));
  const labels = {0:'current',1:'current',2:'current',3:'retired'};
  const data = { items };
  assert.equal(decisionPairs(data, labels, {}).length, 1);
  assert.equal(decisionPairs(data, labels, {}, [[1,3],[1,4],[2,90]]).length, 2);
  const choices = {1:{primary:'0',mode:'merged'},2:{primary:'0',mode:'separate'}};
  const result = briefItems(items, choices);
  assert.deepEqual(Array.from(result, item=>item.key), ['0','2','3']);
  assert.deepEqual(Array.from(result[0].sources), ['a','b']);
  assert.deepEqual(items[0].sources, ['a']);
  const edition = {labels,sourceIds:['a','b','c']};
  const changes = briefChanges(items, {...edition, comparisons:choices}, edition, (_, en)=>en);
  assert.equal(changes.get('0'), 'Sources merged');
  const merged = {...edition, comparisons:choices};
  items[1].sources.push('d','pending');
  const update = briefChanges(items, {...merged, sourceIds:[...edition.sourceIds,'d']}, merged, (_, en)=>en);
  assert.deepEqual(Object.fromEntries(update), {0:'Mentioned again'});
  assert.equal(briefChanges(items, merged, merged, (_, en)=>en).size, 0);
  assert.equal(briefItems(items, {1:{primary:'0',mode:'disputed'}}).length, items.length);
});

test('brief changes compare approved citations across batches without pulling in pending notes', () => {
  const { briefChanges } = load('series-api');
  const previous = {
    sourceIds: ['m1', 'm2'],
    labels: { done: 'retired', repeat: 'open', steady: 'open', conflict: 'open' },
  };
  const edition = {
    sourceIds: ['older', 'm1', 'm2', 'm3', 'm4'],
    labels: { ...previous.labels, done: 'open', conflict: 'conflicting', old: 'current', new: 'current' },
  };
  const items = Object.entries({
    steady: ['m2', 'pending'], old: ['older'], repeat: ['m1', 'm3', 'm4'],
    done: ['m1', 'm3'], new: ['m3'], conflict: ['m2'], extra: ['pending'],
  }).map(([key, sources]) => ({ key, sources }));
  const changes = briefChanges(items, edition, previous, (_, en) => en);
  assert.deepEqual(Object.fromEntries(changes), {
    old: 'Earlier evidence added', repeat: 'Mentioned again', done: 'Reopened',
    new: 'Added', conflict: 'Reclassified',
  });
  assert.equal(briefChanges(items, edition, edition, zh => zh).size, 0);
});

function fixture() {
  const sent = [];
  const api = { async updateReview(request) {
    sent.push(request);
    return { ...detail.review, revision: 'saved' };
  }};
  const { ReviewPanel } = load('review', { './api': { api }, './dom': dom, './i18n': i18n });
  const settings = { saveTranscripts: true, saveAnswers: true, autoLocalSummary: true };
  const dest = { key: 'first', isCloud: true, configured: true, model: 'test', endpoint: 'example.invalid' };
  const detail = {
    fingerprint: 'current', format: 'json',
    data: { endedAt: '2026-01-01T08:01:24Z', segments: [
      { timestamp: '2026-01-01T08:01:23Z', text: 'Example' },
      { timestamp: '2026-01-01T08:01:24Z', text: ' ' },
    ], answers: [], snapshots: [] },
    review: { sessionId: 'a', revision: '', summary: '', followups: [], sourceFingerprint: 'current' },
  };
  const open = (id = 'a') => ReviewPanel.open(id, detail, () => ({ settings, llmDestination: dest }), () => {});
  return { open, sent, dest, settings, detail };
}

test('leaving a review preserves the draft only for that revision and drops cloud confirmation', async () => {
  const { open, sent, dest, detail } = fixture();
  const a = open();
  a.auto();
  a.question = 'What changed?';
  a.scope = 'transcript';
  await a.click('review-ask');
  assert.match(a.html('zh'), /id="review-confirm"/);
  a.leave();
  assert.equal(open('b').question, '');
  const again = open();
  assert.equal(again.question, 'What changed?');
  await again.click('review-confirm');
  await again.click('review-ask');
  dest.key = 'second';
  await again.click('review-confirm');
  assert.equal(sent.length, 0);
  await again.click('review-ask');
  await again.click('review-confirm');
  assert.equal(sent.length, 1);
  assert.equal(sent[0].destinationKey, 'second');
  assert.equal(sent[0].sessionId, 'a');
  assert.equal(sent[0].action.scope, 'transcript');
  assert.equal(sent[0].cloudConfirmed, true);
  again.question = 'Second draft';
  again.leave();
  detail.review.revision = 'changed';
  assert.equal(open().question, '');
});

test('only nonempty rows from the matching transcript can become evidence links', () => {
  const { open, detail, settings } = fixture();
  detail.review.summary = '<img src=x> [T1] [T2] [T0] [T999]';
  detail.review.followups.push({ question: 'Why?', answer: '[T1]', scope: 'all', sourceFingerprint: 'old' });
  const panel = open();
  for (const language of ['zh', 'en']) {
    const html = panel.html(language);
    assert.equal(html.match(/data-action="jump-speech"/g)?.length, 1);
    assert.match(html, /data-line="1"/);
    assert.doesNotMatch(html, /<img/);
    assert.match(html, /\[T999\]/);
  }
  settings.saveTranscripts = false;
  assert.doesNotMatch(panel.html('en'), /jump-speech/);
  settings.saveTranscripts = true;
  detail.fingerprint = 'different';
  assert.doesNotMatch(panel.html('en'), /jump-speech/);
  detail.fingerprint = 'current';
  detail.format = 'markdown';
  assert.doesNotMatch(panel.html('en'), /jump-speech/);
});

test('Markdown citations use the printed clock and only link the current source', () => {
  const { open, detail, settings } = fixture();
  detail.format = 'markdown';
  detail.data = 'Synthetic archive';
  detail.markdownTurns = [
    { timestamp: '2026-01-01T23:59:59Z', text: 'Opening' },
    { timestamp: '2026-01-02T00:00:03Z', text: 'Pilot budget' },
  ];
  detail.review.summary = 'Budget [T2]';
  detail.review.followups.push(
    { question: '/recall opening', answer: '[T1] · 23:59:59 · microphone', scope: 'transcript', sourceFingerprint: 'current' },
    { question: 'Old review', answer: '[T2]', scope: 'transcript' },
  );
  const panel = open();
  for (const lang of ['en', 'zh']) {
    const html = panel.html(lang);
    assert.equal(html.match(/data-action="jump-speech"/g)?.length, 2);
    assert.match(html, /data-line="2"[^>]*>\[T2\] 00:00:03<\/button>/);
    assert.match(html, /data-line="1"[^>]*>\[T1\]<\/button> · 23:59:59/);
  }
  settings.saveTranscripts = false;
  assert.doesNotMatch(panel.html('en'), /jump-speech/);
  settings.saveTranscripts = true;
  detail.fingerprint = 'changed';
  assert.doesNotMatch(panel.html('zh'), /jump-speech/);
});

test('automatic summaries require an opted-in local model and a completed meeting', () => {
  const { open, detail, sent, settings, dest } = fixture();
  open().auto();
  dest.isCloud = false;
  settings.saveAnswers = false;
  open().auto();
  settings.saveAnswers = true;
  settings.autoLocalSummary = false;
  open().auto();
  settings.autoLocalSummary = true;
  detail.data.endedAt = null;
  open().auto();
  assert.equal(sent.length, 0);
  detail.data.endedAt = '2026-01-01T08:01:24Z';
  open().auto();
  open().auto();
  assert.equal(sent.length, 1);
  assert.equal(sent[0].action.automatic, true);
  assert.equal(sent[0].cloudConfirmed, false);
});

test('filtering saved notes stays local and sends only selected keys on ask', async () => {
  const calls = [];
  const { searchNotes, seriesApi } = load('series-api', {
    '@tauri-apps/api/core': {invoke: (command, payload) => calls.push({ command, ...payload })},
  });
  const data = { revision: 'r1', approved: null, items: [
    { key: 'a', heading: 'Budget', text: 'Private amount', sources: ['m1'] },
    { key: 'b', heading: 'Pilot', text: '试点规模有变化', sources: ['m1', 'm2'] },
  ] };
  const matches = searchNotes(data, 'pilot 规模');
  assert.equal(matches.length, 1);
  assert.equal(matches[0].number, 2);
  assert.equal(calls.length, 0);
  await seriesApi.ask('series', data, 'request', 'local', [matches[0].key], 'How did it change?');
  assert.equal(calls[0].command, 'ask_series');
  assert.equal(calls[0].request.target.revision, 'r1');
  assert.deepEqual(calls[0].request.keys, ['b']);
  assert.doesNotMatch(JSON.stringify(calls), /Private amount|规模|m1/);
});

test('joint search numbers approved excerpts after notes and preserves exact file revisions', async () => {
  const { projectEvidence, searchNotes, seriesApi } = load('series-api', {
    '@tauri-apps/api/core': { invoke: (_, payload) => payload.request },
  });
  const notes = { items: ['first', 'second'].map(key => ({key, heading:'Review', text:key, sources:[key]})) };
  const current = {id:'plan', title:'Plan', updatedAt:'r3', content:'😀'.repeat(500) + 'Ship on Friday.'};
  const data = projectEvidence(notes, [
    { current, approved: current },
    { current: {...current,id:'other'}, approved: null },
    { current, approved: {...current,updatedAt:'r2'} },
    { current: {...current,overBudget:true}, approved: current },
  ]);
  assert.equal(notes.items.length, 2);
  assert.equal(data.items.length, 4);
  const [item] = searchNotes(data, 'Friday');
  assert.equal(item.number, 4);
  const req = await seriesApi.ask('a', data, 'q', 'local', ['first','second'], 'When?', [item.file]);
  assert.equal(req.files[0].updatedAt, 'r3');
  assert.equal(req.files[0].quote, 'Ship on Friday.');
  assert.doesNotMatch(JSON.stringify(req), /😀|other|r2/);
});

test('hosted text presets do not inherit model IDs, speech settings or consent', () => {
  const { PROVIDER_CATALOG: catalog } = load('types');
  const { switchProvider } = load('model-selection');
  const settings = { cloudProvider: 'openai', cloudModel: 'first', cloudSttProvider: 'custom' };
  const drafts = new Map();
  for (const [id, model, url] of [
    ['deepseek', 'deepseek-flash', 'https://api.deepseek.com'],
    ['qwen', 'qwen-plus', 'https://dashscope.aliyuncs.com/compatible-mode/v1'],
  ]) {
    settings.cloudDisclosureAccepted = true;
    switchProvider(settings, id, drafts);
    assert.equal(settings.cloudDisclosureAccepted, false);
    assert.equal(settings.cloudSttProvider, 'custom');
    assert.equal(settings.cloudModel, '');
    assert.equal(catalog[id].defaultUrl, url);
    assert.ok(catalog[id].models.includes(model));
    settings.cloudModel = model;
  }
  switchProvider(settings, 'deepseek', drafts);
  assert.equal(settings.cloudModel, 'deepseek-flash');
});

test('calendar brief UI keeps attendees local and requires explicit choice on ambiguity', () => {
  const read = rel => readFileSync(new URL('../' + rel, import.meta.url), 'utf8');
  const meetingSrc = read('src/lib/meeting.ts');
  const calendarRs = read('src-tauri/src/platform/calendar.rs');
  const calendarM = read('src-tauri/src/platform/calendar.m');
  assert.doesNotMatch(meetingSrc, /projectMatch\(/);
  assert.match(meetingSrc, /projectCandidates\(/);
  assert.match(meetingSrc, /let briefProjectId: string \| null = null/);
  assert.match(meetingSrc, /dismissedEvents\.add\(briefEvent\.id\)/);
  assert.match(meetingSrc, /resetBriefState\(\)/);
  assert.doesNotMatch(meetingSrc, /attendees[^;\n]*seriesApi|startSession\([^)]*attendees/);
  assert.match(calendarRs, /sanitize_attendees/);
  assert.match(calendarM, /EKParticipantTypeRoom/);
  assert.doesNotMatch(calendarM, /participant\.URL/);
});

test('citations resolve only confirmed names for the current transcript and leave review text intact', () => {
  for (const format of ['json','markdown']) {
    const { open, detail, settings, sent } = fixture();
    const turns = ['a','b','c'].map(segmentId => ({
      segmentId, text:'Pilot', timestamp:'2026-01-01T08:00:00Z', channel:'microphone',
    }));
    const names = {a:'Jess & Kai', b:'<Rae>'};
    detail.format = format;
    if (format === 'markdown') {
      detail.data = 'Synthetic archive';
      detail.markdownTurns = turns;
      detail.markdownSpeakers = names;
    } else {
      detail.data.segments = turns;
      detail.data.speakerNames = names;
    }
    detail.review.summary = 'Budget [T1] [T2] [T3]';
    const prefix = format === 'markdown' ? ' · 08:00:00' : '';
    detail.review.followups.push({
      question:'/recall pilot', answer:'[T1]' + prefix + ' · Jess & Kai', scope:'transcript', sourceFingerprint:'current',
    });
    const panel = open();
    const html = panel.html('en');
    assert.match(html, /aria-label="View transcript 1 · [^"]+ · Jess &amp; Kai"/);
    assert.match(html, /\[T2\] [\d:]+ · &lt;Rae&gt;<\/button>/);
    assert.match(html, /\[T3\] [\d:]+<\/button>/);
    assert.equal(html.match(/Jess &amp; Kai<\/button>/g)?.length, 1);
    assert.equal(detail.review.summary, 'Budget [T1] [T2] [T3]');
    assert.equal(sent.length, 0);
    settings.saveTranscripts = false;
    assert.doesNotMatch(panel.html('en'), /Rae|jump-speech/);
    settings.saveTranscripts = true;
    detail.fingerprint = 'revised';
    assert.doesNotMatch(panel.html('zh'), /Rae|jump-speech/);
  }
});
