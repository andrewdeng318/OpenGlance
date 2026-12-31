import type { Comparisons, Evidence, Label } from './series-api';

type Item = Evidence['items'][number];

function initialLabel(heading: string): Label {
  if (/决策|决定|结论|decisions?/i.test(heading)) return 'current';
  if (/下一步|待办|行动|actions?|next steps?/i.test(heading)) return 'open';
  return 'check';
}

function isHeadcount(left: string, right: string) {
  if (/^(?:个团队|人(?!民币|日|月|年|次)|[名位个]\s*用户|[名位个]?\s*(?:成员|员工|参与者|参会者))/.test(right)) return true;
  // Ignore the qualifier only for unit detection. The claim still includes it.
  const unit = right.replace(/^(?:desktop|mobile|pilot)\s+/i, '');
  if (/^(?:-person|people|participants?|attendees?|members?|employees?|teams?)\b/i.test(unit)) return true;
  if (!/^(?:用户|users?\b)/i.test(unit)) return false;

  // "Invite 20 users" is a count. In "Survey Windows 10 users" the number could be a version.
  return !/[\w.-]$/.test(left) || /\b(?:invite|recruit|onboard|include|target|survey|interview|add|for|to|of|with|from)$/i.test(left);
}

const countWords = new Map([
  ['one',1], ['two',2], ['three',3], ['four',4], ['five',5], ['six',6], ['seven',7],
  ['eight',8], ['nine',9], ['ten',10], ['eleven',11], ['twelve',12], ['thirteen',13],
  ['fourteen',14], ['fifteen',15], ['sixteen',16], ['seventeen',17], ['eighteen',18],
  ['nineteen',19], ['twenty',20], ['thirty',30], ['forty',40],
  ['fifty',50], ['sixty',60], ['seventy',70], ['eighty',80], ['ninety',90],
]);

// Canonicalize only the comparison key. The reviewer still sees each original quote and turn.
function claimText(text: string) {
  return text.normalize('NFKC').replace(/\[T[1-9]\d*\]/g, ' ').trim().replace(/[.。]$/, '').trim()
    .replace(/\s+/g, ' ')
    .replace(/\b([a-z]+|\d+)[ -](team|day)s?\b/gi, (raw, count, unit) => {
      const value = countWords.get(count.toLowerCase()) ?? (/^\d+$/.test(count) ? count : null);
      return value ? value + ' ' + unit.toLowerCase() + 's' : raw;
    })
    .replace(/([一二两三四五六七八九十百千万零]+|\d+)\s*(?:个\s*团队|团队|天)/gu, (raw, count) => {
      const digits = '零一二三四五六七八九';
      const word = count.replace('两', '二');
      if (!/^(?:\d+|[一二三四五六七八九]|[一二三四五六七八九]?十[一二三四五六七八九]?)$/u.test(word)) return raw;
      const [tens, ones] = word.split('十');
      const value = /^\d+$/.test(word) ? word : ones === undefined ? digits.indexOf(tens)
        : (tens ? digits.indexOf(tens) : 1) * 10 + (ones ? digits.indexOf(ones) : 0);
      return value + (raw.endsWith('天') ? '天' : '个团队');
    });
}

// Shift decimal digits directly so the comparison does not round currency values.
function quantity(value: string, places: number) {
  const [whole, fraction = ''] = value.replaceAll(',', '').split('.');
  const integer = whole + fraction.slice(0, places).padEnd(places, '0');
  return (integer || '0').replace(/^0+(?=\d)/, '') + '.' + fraction.slice(places).replace(/0+$/, '');
}

// Keep yearless dates and weekdays separate from calendar dates. Never infer the meeting year.
const monthNames = ['jan','feb','mar','apr','may','jun','jul','aug','sep','oct','nov','dec'];
const month = /(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:t(?:ember)?)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\.?/;
const day = /(?:0?[1-9]|[12]\d|3[01])(?:st|nd|rd|th)?/;
const weekdays = ['monday','tuesday','wednesday','thursday','friday','saturday','sunday'];
const tokens = new RegExp([
  /(?<year>\d{4})[-/.年](?<month>\d{1,2})[-/.月](?<day>\d{1,2})[日号]?/.source,
  /(?<cnMonth>\d{1,2})月\s*(?<cnDay>\d{1,2})[日号]/.source,
  String.raw`\b(?:(?<monthFirst>${month.source})\s+(?<dayLast>${day.source})|(?<dayFirst>${day.source})\s+(?<monthLast>${month.source}))(?:,?\s+(?<enYear>\d{4}))?\b`,
  String.raw`\b(?<weekday>${weekdays.join('|')})\b`,
  /(?:星期|周)(?<cnWeekday>[一二三四五六日天])/.source,
  /(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?|\.\d+/.source,
].join('|'), 'gi');

function calendarValue(g: Record<string, string>) {
  if (g.weekday) return ['weekday', String(weekdays.indexOf(g.weekday.toLowerCase()))];
  if (g.cnWeekday) return ['weekday', String('一二三四五六日'.indexOf(g.cnWeekday.replace('天','日')))];
  const name = g.monthFirst ?? g.monthLast;
  if (!name && !g.month && !g.cnMonth) return;
  const monthNumber = name ? monthNames.indexOf(name.slice(0, 3).toLowerCase()) + 1 : Number(g.month ?? g.cnMonth);
  const dayNumber = parseInt(g.day ?? g.cnDay ?? g.dayFirst ?? g.dayLast, 10);
  const year = g.year ?? g.enYear;
  return [year ? 'date' : 'month-day', [year, monthNumber, dayNumber].join('-')];
}

// Compare only explicit quantities and dates. Keep product codes and all other words literal.
function comparable(item: Item) {
  const text = claimText(item.text);
  const parts: string[] = [];
  const values: string[] = [];
  let start = 0;
  for (const m of text.matchAll(tokens)) {
    const offset = m.index;
    let end = offset + m[0].length;
    const date = calendarValue(m.groups!);
    if (date) {
      if (/[a-z0-9_-]/i.test(text.charAt(offset - 1) + text.charAt(end))) continue;
      parts.push(text.slice(start, offset).trim(), date[0]);
      values.push(date[1]);
      start = end;
      continue;
    }
    const left = text.slice(Math.max(0, offset - 12), offset).trimEnd();
    const suffix = text.slice(end, end + 40);
    const right = suffix.trimStart();
    const money = /(?:[$€£¥]|\b(?:USD|EUR|CNY|RMB))$/i.test(left);
    const unit = /^(?:[%元万亿年月日天周秒]|小时|分钟|个月|(?:days?|weeks?|months?|years?|hours?|minutes?|seconds?|USD|EUR|CNY|RMB)\b)/i.test(right);
    const headcount = !/[\w.-]/.test(text.charAt(offset - 1)) && isHeadcount(left, right);
    if (!money && !unit && !headcount) continue;
    parts.push(text.slice(start, offset).trim(), 'quantity');
    const scale = money ? /^\s*([kK]\b|万)/.exec(suffix) : /^\s*(万)(?=元)/.exec(suffix);
    if (scale) end += scale[0].length;
    values.push(quantity(m[0], scale ? (scale[1] === '万' ? 4 : 3) : 0));
    start = end;
  }
  if (!values.length) return;
  parts.push(text.slice(start).trim());
  return { pattern: JSON.stringify([item.heading, ...parts]), value: values.join('|') };
}

export function reviewDraft(data: Evidence, suggested?: Label[], choices: Comparisons = data.approved?.comparisons ?? {}) {
  const comparisons = {...choices};
  const reserved = new Set(Object.entries(choices).flatMap(([key, choice]) => [key, choice.primary]));
  const labels: Record<string, Label> = {};
  const groups = new Map<string, { items: Item[]; values: Set<string> }>();
  data.items.forEach((item, index) => {
    const approved = data.approved?.labels[item.key];
    const initial = approved ?? initialLabel(item.heading);
    labels[item.key] = suggested?.[index] ?? initial;
    if (initial === 'retired' || initial === 'check' || labels[item.key] === 'check') return;
    const claim = comparable(item);
    if (!claim) return;
    let group = groups.get(claim.pattern);
    if (!group) {
      group = { items: [], values: new Set() };
      groups.set(claim.pattern, group);
    }
    group.items.push(item);
    group.values.add(claim.value);
  });

  // Keep the native item order intact. Model labels and search citations use those positions.
  const disputed = new Set<Item>();
  for (const {items, values} of groups.values()) {
    if (values.size < 2 || items.every(item => data.approved?.labels[item.key])) continue;
    const first = items[0].sources[0];
    if (items.every(item => item.sources.every(id => id === first))) continue;
    // Propose one unchecked change. Respect earlier choices and the flat, cross-meeting
    // relationships required by the native brief, report and agenda.
    const primary = items[0];
    for (const item of items) {
      if (item !== primary && !reserved.has(item.key) && !reserved.has(primary.key) &&
          (primary.sources.length > 1 || item.sources.some(id => id !== first))) {
        comparisons[item.key] = {primary:primary.key, mode:'disputed'};
      }
      labels[item.key] = 'conflicting';
      disputed.add(item);
    }
  }
  return { labels, comparisons, items: [...disputed, ...data.items.filter(item => !disputed.has(item))] };
}

// Surface pairs for a human decision. Only an explicit choice changes the draft.
export function decisionPairs(data: Evidence, labels: Record<string, Label>, choices: Comparisons,
  suggested: number[][] = []) {
  const pairs = new Map<string, [Item, Item]>();
  const items = new Map(data.items.map(item => [item.key, item]));
  const anchors = new Set<string>();
  function add(a?: Item, b?: Item) {
    if (!a || !b || a === b || a.heading !== b.heading || pairs.has(a.key) ||
        pairs.has(b.key) || anchors.has(b.key)) return;
    if (a.sources.length === 1 && b.sources.length === 1 && a.sources[0] === b.sources[0]) return;
    anchors.add(a.key);
    pairs.set(b.key, [a, b]);
  }
  for (const [key, choice] of Object.entries(choices)) add(items.get(choice.primary), items.get(key));
  const eligible = (item?: Item) => item && ['current', 'conflicting'].includes(labels[item.key]);
  for (const [i, j] of suggested) {
    const a = data.items[Math.min(i, j) - 1], b = data.items[Math.max(i, j) - 1];
    if (eligible(a) && eligible(b)) add(a, b);
  }
  // Compare explicit quantities or distinctive shared words without an all-pairs scan.
  const quantities = new Map<string, Item>();
  const words = new Map<string, Item>();
  const sizes = new Map<Item, number>();
  for (const item of data.items) {
    if (!eligible(item) || pairs.has(item.key)) continue;
    const claim = comparable(item);
    if (claim) {
      add(quantities.get(claim.pattern), item);
      if (pairs.has(item.key)) continue;
      quantities.set(claim.pattern, item);
    }
    const text = item.text.normalize('NFKC').toLowerCase().replace(/\[t\d+\]/g, '');
    const terms = new Set(text.match(/[a-z0-9]{3,}/g) ?? []);
    for (const pair of text.matchAll(/(?=(\p{Script=Han}{2}))/gu)) terms.add(pair[1]);
    const hits = new Map<Item, number>();
    for (const term of terms) {
      const other = words.get(item.heading + '\n' + term);
      if (other) hits.set(other, (hits.get(other) ?? 0) + 1);
    }
    let best: Item | undefined;
    let score = 0.72;
    for (const [other, count] of hits) {
      const overlap = 2 * count / (terms.size + sizes.get(other)!);
      if (count >= 3 && overlap >= score) { best = other; score = overlap; }
    }
    add(best, item);
    if (pairs.has(item.key)) continue;
    sizes.set(item, terms.size);
    for (const term of terms) words.set(item.heading + '\n' + term, item);
  }
  return [...pairs.values()];
}
