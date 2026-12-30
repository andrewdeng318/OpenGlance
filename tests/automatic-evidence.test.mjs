import assert from 'node:assert/strict';
import test from 'node:test';
import {rankPassages, multipleDates} from '../src/lib/evidence-ranking.ts';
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
