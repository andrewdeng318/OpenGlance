// Only parse labeled fields. A speaker, meeting date or relative date is not an assignment.
function calendarDate(raw: string) {
  const normalized = raw.replace(/^(\d{4})年(\d{1,2})月(\d{1,2})日?$/, '$1-$2-$3');
  const match = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(normalized)
    ?? /^(\d{4})\/(\d{1,2})\/(\d{1,2})$/.exec(normalized);
  if (!match || match[1]==='0000') return '';
  const iso = [match[1],match[2].padStart(2,'0'),match[3].padStart(2,'0')].join('-');
  const date = new Date(iso+'T00:00:00Z');
  return Number.isFinite(date.getTime()) && date.toISOString().startsWith(iso) ? iso : '';
}

function namedOwner(raw: string) {
  if (!/^@?[\p{L}\p{M}][\p{L}\p{M}\d ._'’\-·]{0,99}$/u.test(raw)) return '';
  if (/^(?:none|unknown|unassigned|not (?:specified|assigned|stated)|pending|tbd|tba|tbc|owner|name|speaker\s*\d+|姓名|未指定|未明确|未分配|待定|未知|无|待确认|不详|发言人\s*\d+)$/i.test(raw)) return '';
  return /\b(?:and|or)\b|或|和|以及/i.test(raw) ? '' : raw;
}

export function suggestAction(notes: readonly string[]) {
  const owners = new Set<string>();
  const dates = new Set<string>();
  let title = '';
  for (const note of notes) {
    const text = note.replace(/\[T\d+\]/g,'').replaceAll('**','').trim();
    const fields = [...text.matchAll(/(?:^|[\s,，;；|·(（—])(?:(owner|assignee|assigned to|负责人|责任人)|due(?: date)?|deadline|截止(?:日期|时间|日)?)\s*[:：]/gi)];
    const task = text.slice(0,fields[0]?.index).replace(/[\s,，;；|·(（—-]+$/u,'');
    if (!title) title = (task || text).slice(0,240);
    fields.forEach((field, i) => {
      const value = text.slice(field.index! + field[0].length,fields[i+1]?.index)
        .replace(/[\s,，;；|·)）。.—-]+$/u,'').trim();
      if (field[1]) owners.add(namedOwner(value));
      else dates.add(calendarDate(value));
    });
  }
  // A conflicting or explicitly unknown value blocks just that field.
  return { title, owner: owners.size === 1 ? [...owners][0] : '', due: dates.size === 1 ? [...dates][0] : '' };
}
