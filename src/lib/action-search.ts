import { localDay, weekStart } from './project-report.ts';
import type { SeriesAction } from './series-actions';

function deadline(value: string, now: Date) {
  if (value === 'none' || value === '未设置') return (due: string | null) => !due;
  const date = new Date(now);
  if (/week$|^(?:本周|这周|下周)$/.test(value)) {
    if (/^(?:next|下周)/.test(value)) date.setDate(date.getDate() + 7);
    const start = weekStart(date);
    date.setDate(date.getDate() + 7);
    const end = weekStart(date);
    return (due: string | null) => !!due && due >= start && due < end;
  }
  if (value === 'tomorrow' || value === '明天') date.setDate(date.getDate() + 1);
  const day = /^\d/.test(value) ? value : localDay(date);
  return (due: string | null) => due === day;
}

export function searchActions(rows: SeriesAction[], query: string, now = new Date()) {
  let term = query.trim().toLowerCase();
  const due = /(?:^|\s)(?:due|截止|到期)\s*[:：]\s*(today|tomorrow|this[- ]week|next[- ]week|今天|明天|本周|这周|下周|\d{4}-\d{2}-\d{2}|none|未设置)(?=\s|$)/.exec(term);
  if (due) {
    const matches = deadline(due[1], now);
    rows = rows.filter(row => row.status !== 'closed' && matches(row.due));
    term = term.replace(due[0], '').trim();
  }
  if (!term) return rows;
  const owner = /^(?:owner|负责人)\s*[:：]\s*(.*)$/.exec(term);
  if (owner) return rows.filter(row => !!row.owner && row.owner.trim().toLowerCase() === owner[1]);
  if (/^m[1-9]\d*$/.test(term)) {
    return rows.filter(row => row.refs.some(ref => 'm'+ref.number === term));
  }
  return rows.filter(row => [row.title, row.owner].some(value => value?.toLowerCase().includes(term))
    || row.refs.some(ref => ('m'+ref.number).includes(term)));
}
