import type { Evidence, Label } from './series-api';

type Item = Evidence['items'][number];

function initialLabel(heading: string): Label {
  if (/决策|决定|结论|decisions?/i.test(heading)) return 'current';
  if (/下一步|待办|行动|actions?|next steps?/i.test(heading)) return 'open';
  return 'check';
}

function isHeadcount(left: string, right: string) {
  if (/^(?:人(?!民币|日|月|年|次)|[名位个]\s*用户|[名位个]?\s*(?:成员|员工|参与者|参会者))/.test(right)) return true;
  // Ignore the qualifier only for unit detection. The claim still includes it.
  const unit = right.replace(/^(?:desktop|mobile|pilot)\s+/i, '');
  if (/^(?:-person|people|participants?|attendees?|members?|employees?)\b/i.test(unit)) return true;
  if (!/^(?:用户|users?\b)/i.test(unit)) return false;

  // "Invite 20 users" is a count. In "Survey Windows 10 users" the number could be a version.
  return !/[\w.-]$/.test(left) || /\b(?:invite|recruit|onboard|include|target|survey|interview|add|for|to|of|with|from)$/i.test(left);
}

// Compare only explicit quantities and dates. Keep product codes and all other words literal.
function comparable(item: Item) {
  const text = item.text.normalize('NFKC').trim().replace(/[.。]$/, '');
  const parts: string[] = [];
  const values: string[] = [];
  let start = 0;
  const tokens = /(\d{4})[-/.年](\d{1,2})[-/.月](\d{1,2})日?|(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?|\.\d+/g;
  for (const m of text.matchAll(tokens)) {
    const offset = m.index;
    const end = offset + m[0].length;
    const left = text.slice(Math.max(0, offset - 12), offset).trimEnd();
    const right = text.slice(end, end + 40).trimStart();
    const money = /(?:[$€£¥]|\b(?:USD|EUR|CNY|RMB))$/i.test(left);
    const unit = /^(?:[%元万亿年月日天周秒]|小时|分钟|个月|(?:days?|weeks?|months?|years?|hours?|minutes?|seconds?|USD|EUR|CNY|RMB)\b)/i.test(right);
    const headcount = !/[\w.-]/.test(text.charAt(offset - 1)) && isHeadcount(left, right);
    const date = m[1] !== undefined;
    if (!money && !unit && !headcount && !date) continue;
    if (date && /[a-z0-9_-]/i.test(text.charAt(offset - 1) + text.charAt(end))) continue;
    parts.push(text.slice(start, offset).trim(), date ? 'date' : 'quantity');
    if (date) {
      values.push(m.slice(1).map(Number).join('-'));
    } else {
      const [whole, fraction = ''] = m[0].replaceAll(',', '').split('.');
      values.push((whole || '0').replace(/^0+(?=\d)/, '') + '.' + fraction.replace(/0+$/, ''));
    }
    start = end;
  }
  if (!values.length) return;
  parts.push(text.slice(start).trim());
  return { pattern: JSON.stringify([item.heading, ...parts]), value: values.join('|') };
}

export function reviewDraft(data: Evidence, suggested?: Label[]) {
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
    for (const item of items) {
      labels[item.key] = 'conflicting';
      disputed.add(item);
    }
  }
  return { labels, items: [...disputed, ...data.items.filter(item => !disputed.has(item))] };
}
