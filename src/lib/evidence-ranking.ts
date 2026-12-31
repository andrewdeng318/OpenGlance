import concepts from './evidence-concepts.json' with { type: 'json' };
import type { SeriesTerm } from './series-api';

type Passage = { text: string; heading: string; number: number };

const stop = new Set('the a an is are with to on of and in be does how has about will what for from our this that did was were have can we it please 请问 我们 是什么 怎么 什么 哪个 一下'.split(' '));
const norm = (s: string) => s.normalize('NFKC').toLowerCase().replace(/\s+/g,' ').trim();
function tokens(s: string) {
  const result = new Set<string>();
  for (const word of s.match(/\p{Script=Han}+|[\p{Script=Latin}\p{N}]+/gu) ?? []) {
    if (/^\p{Script=Han}/u.test(word)) {
      for (let i=1;i<word.length;i++) {
        const pair = word.slice(i-1,i+1);
        if (!stop.has(pair)) result.add(pair);
      }
    } else if (!stop.has(word)) result.add(word);
  }
  return result;
}

export function rankPassages<T extends Passage>(rows: T[], question: string, glossary: SeriesTerm[]) {
  const q = norm(question);
  const query = tokens(q);
  const contains = (text: string, words: Set<string>, term: string) =>
    /^[\p{L}\p{N}]+$/u.test(term) && !/\p{Script=Han}/u.test(term) ? words.has(term) : !!term && text.includes(term);
  const groups = [...concepts, ...glossary.map(t => [t.name,...t.aliases].map(norm))]
    .filter(group => group.some(term => contains(q,query,term)));
  return rows.map(row => {
    if (!q) return {row,score:0};
    const text = norm(row.heading+' '+row.text);
    const words = tokens(text);
    const phrase = /\p{Script=Han}/u.test(q) ? text.includes(q) :
      (' '+text.replace(/[^\p{L}\p{N}]+/gu,' ')+' ').includes(' '+q+' ');
    let score = q.length > 1 && query.size && phrase ? 8 : 0;
    for (const term of query) if (words.has(term)) score += 2;
    for (const group of groups) if (group.some(t => contains(text,words,t))) score += 4;
    return {row, score};
  }).sort((a,b) => b.score-a.score || a.row.number-b.row.number);
}

export function multipleDates(passages: string[]) {
  const dates = new Set<string>();
  for (const text of passages) {
    for (const m of text.matchAll(/(?:^|[^\d])(?:(20\d{2})[-/.年])?(1[0-2]|0?[1-9])[-/.月](3[01]|[12]\d|0?[1-9])(?:日|号)?(?!\d)/gu)) {
      dates.add([m[1],Number(m[2]),Number(m[3])].join('-'));
    }
  }
  return dates.size>1;
}
