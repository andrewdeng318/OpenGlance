import { approvedItems, type Evidence } from './series-api.ts';
import type { ActionBoard } from './series-actions';

export function localDay(date: Date) {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
}

export function weekStart(date: Date) {
  const monday = new Date(date);
  monday.setDate(date.getDate() - (date.getDay() + 6) % 7);
  return localDay(monday);
}

export function projectReport(title: string, data: Evidence, board: ActionBoard,
  start: string, end: string, tr: (zh: string, en: string) => string) {
  const edition = board.approved;
  if (!edition || data.revision !== board.evidenceRevision || !start || !end || start > end) return null;
  const dates = new Map<string, string>();
  data.sources.forEach((source, index) => {
    if (source.status !== 'ready' || !source.startedAt || !edition.sourceIds.includes(source.sessionId)) return;
    const date = localDay(new Date(source.startedAt));
    if (date >= start && date <= end) dates.set(source.sessionId, 'M' + (index + 1) + ' · ' + date);
  });
  const sections = {
    decisions: tr('决策','Decisions'), progress: tr('进展（已完成）','Progress (completed)'),
    blockers: tr('阻塞','Blockers'), next: tr('下一步','Next steps'), conflicts: tr('待核实的冲突','Conflicting updates'),
  };
  type Section = keyof typeof sections;
  const lines = new Map<string, {section: Section; text: string; refs: Set<string>}>();
  const used = new Set<string>();
  function add(section: Section, text: string, refs: string[]) {
    if (!refs.length) return;
    const key = section + ':' + text.trim().replace(/\s+/g,' ').toLowerCase();
    const line = lines.get(key) ?? {section, text, refs:new Set<string>()};
    for (const id of refs) { line.refs.add(id); used.add(id); }
    lines.set(key, line);
  }

  const items = approvedItems(data.items, edition);
  const open = new Map(items.filter(item => edition.labels[item.key] === 'open')
    .map(item => [item.key, new Set(item.sources.filter(id => dates.has(id)))]));
  for (const action of Object.values(board.actions)) {
    if (action.needsRelink || !action.keys.every(key => open.has(key))) continue;
    const refs = action.keys.flatMap(key => (action.coveredSources[key] ?? [])
      .filter(id => open.get(key)!.delete(id)));
    const details = [action.title, action.owner || tr('负责人待确认','Owner unconfirmed'), action.due,
      action.status === 'blocked' && action.reason].filter(Boolean).join(' · ');
    add(action.status === 'closed' ? 'progress' : action.status === 'blocked' ? 'blockers' : 'next', details, refs);
  }
  for (const item of items) {
    const label = edition.labels[item.key];
    const refs = item.sources.filter(id => dates.has(id));
    if (label === 'current') add('decisions', item.text, refs);
    if (label === 'conflicting') add('conflicts', item.text, refs);
    if (label === 'open') add('next', item.text, [...open.get(item.key)!]
      .filter(id => edition.openSources[item.key]?.includes(id)));
  }
  if (!used.size) return null;
  const blocks = [tr('项目报告','Project report') + ' · ' + title + '\n' + start + ' – ' + end];
  for (const section of Object.keys(sections) as Section[]) {
    const entries = [...lines.values()].filter(line => line.section === section);
    const rows = entries.map(line => '- ' + line.text + ' [' + [...line.refs].map(id => dates.get(id)).join(', ') + ']');
    blocks.push(sections[section] + '\n' + (rows.join('\n') || tr('暂无','None')));
  }
  return {text: blocks.join('\n\n'), count: used.size};
}
