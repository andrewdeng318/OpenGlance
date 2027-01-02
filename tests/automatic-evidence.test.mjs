import assert from 'node:assert/strict';
import test from 'node:test';
import {rankPassages, multipleDates, suggestPassages} from '../src/lib/evidence-ranking.ts';
import {projectEvidence, searchNotes} from '../src/lib/series-api.ts';

test('project aliases and timeline paraphrases work without turning every row into a match', () => {
  const rows = [
    {heading:'Finance', number:1, text:'Budget approved'},
    {heading:'Orbit', number:2, text:'Trial moved to 2027-02-11'},
    {heading:'Orion', number:3, text:'Launch delayed until November'},
  ];
  const glossary = [{ name:'Orbit', aliases:['飞轮'] }];
  for (const q of ['When did the pilot date change?', '飞轮的试点何时延期？','飞轮']) {
    const ranked=rankPassages(rows,q,glossary);
    assert.equal(ranked[0].row.number,2);
    assert.equal(ranked.at(-1).score,0);
  }
  assert.ok(rankPassages(rows,'umbrella',glossary).every(r=>!r.score));
  assert.equal(rankPassages([{heading:'',text:'brisk',number:1}], 'risk', [])[0].score, 0);
  assert.ok(multipleDates(['2027年2月11日', '2027-02-13']));
  assert.ok(!multipleDates(['2027年2月11日', '2027-02-11']));
});

test('only current, approved documents receive evidence numbers, even on near-identical projects', () => {
  const current = {title:'Pilot',content:'Approved pilot date',id:'alpha',updatedAt:'r1'};
  const other = {...current,id:'alpha-east',updatedAt:'r2'};
  const data = {items:[],approved:null};
  const search = refs => searchNotes(projectEvidence(data,refs),'');
  assert.equal(search([{current,approved:current}])[0].file.id,'alpha');
  assert.equal(search([{current:other,approved:current}]).length,0);
  assert.equal(search([{current,approved:null}]).length,0);
  assert.equal(search([]).length,0);
});

test('history questions cover both ends of the topic and preserve review labels and manual choices', () => {
  const sources = Array.from({length:9}, (_,i) => ({sessionId:'m'+(i+1), status:'ready'}));
  const items = [
    ...Array.from({length:4}, (_,i) => ({heading:'Pilot', text:'Pilot changed to one team. Revision '+i, sources:['m1']})),
    {heading:'Decision', text:'Trial agreed for two teams', sources:['m3','m5'], key:'agreed'},
    {heading:'Proposal', text:'Pilot could expand to three teams', sources:['m6'], key:'disputed'},
    {heading:'Proposal', text:'Pilot budget still open', sources:['m7']},
    {heading:'Proposal', text:'Orbit may include four teams', sources:['m8']},
    {heading:'Shipping', text:'Launch changed to May', sources:['m9']},
  ];
  const glossary = [{name:'Orbit',aliases:['pilot','试点']}];
  const current = {title:'Pilot',content:'Pilot changed recently',id:'a',updatedAt:'2026-12-30'};
  const approved = {labels:{agreed:'current',disputed:'conflicting'}};
  const data = projectEvidence({items,sources,approved}, [{current,approved:current}]);
  const pick = (question, {project=data, filter='', pins=[], excluded=[]}={}) => {
    const chosen = new Set(pins);
    const ranked = rankPassages(searchNotes(project,filter),question,glossary);
    suggestPassages(ranked,project.sources,new Set(excluded),chosen);
    return [...chosen];
  };
  const history = 'How has the pilot changed?';
  assert.deepEqual(pick(history), [8,1,5,6]);
  assert.deepEqual(pick('试点后来有什么变化？'), [8,1,5,6]);
  assert.deepEqual(pick('试点预算怎么变的？'), [7]);
  assert.deepEqual(pick('When did the pilot budget change?'), [7]);
  assert.deepEqual(pick(history,{pins:[2],excluded:[8]}), [2,7,1,5]);
  assert.deepEqual(pick(history,{filter:'teams'}), [8,5,6]);
  assert.deepEqual(pick(history,{project:{items:[items[8]],sources:[sources[8]]}}), []);
  assert.deepEqual(pick('pilot',{project:{items,sources}}), [1,2,3,4]);
});
