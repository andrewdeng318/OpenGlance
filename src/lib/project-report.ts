import { approvedItems, type Evidence } from './series-api.ts';
import type { ActionBoard, TrackedAction } from './series-actions';

export function localDay(date: Date) {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
}

export function weekStart(date: Date) {
  const monday = new Date(date);
  monday.setDate(date.getDate() - (date.getDay() + 6) % 7);
  return localDay(monday);
}

export function projectReport(title: string, data: Evidence, board: ActionBoard,
  start: string, end: string, tr: (zh: string, en: string) => string, today = localDay(new Date())) {
  const edition = board.approved;
  if (!edition || data.revision !== board.evidenceRevision || !start || !end || start > end) return null;
  const dates = new Map<string, string>();
  const inRange = new Set<string>();
  const includesDay = (day: string) => day >= start && day <= end;
  data.sources.forEach((source, index) => {
    if (source.status !== 'ready' || !source.startedAt || !edition.sourceIds.includes(source.sessionId)) return;
    const date = localDay(new Date(source.startedAt));
    if (date <= end) dates.set(source.sessionId, 'M' + (index + 1) + ' · ' + date);
    if (includesDay(date)) inRange.add(source.sessionId);
  });
  const sections = {
    decisions: tr('决策','Decisions'), progress: tr('进展（已完成）','Progress (completed)'),
    blockers: tr('阻塞','Blockers'), next: tr('下一步','Next steps'), conflicts: tr('待核实的冲突','Conflicting updates'),
  };
  type Section = keyof typeof sections;
  const lines = new Map<string, {section: Section; text: string; refs: Set<string>}>();
  const used = new Set<string>();
  const normalize = (text: string) => text.trim().replace(/\s+/g,' ').toLowerCase();
  function add(section: Section, text: string, refs: string[]) {
    if (!refs.length) return;
    const key = section + ':' + normalize(text);
    const line = lines.get(key) ?? {section, text, refs:new Set<string>()};
    for (const id of refs) { line.refs.add(id); used.add(id); }
    lines.set(key, line);
  }

  const items = approvedItems(data.items, edition);
  const open = new Map(items.filter(item => edition.labels[item.key] === 'open')
    .map(item => [item.key, new Set(item.sources.filter(id => dates.has(id)))]));
  const groups = new Map<string, {action: TrackedAction; refs: string[]; overdue: boolean}[]>();
  for (const action of Object.values(board.actions)) {
    if (action.needsRelink || !action.keys.every(key => open.has(key))) continue;
    // A later blocker must not backdate its reason. Keep the approved note available.
    const blocked = action.status === 'blocked' && action.blockedOn;
    if (blocked && blocked > end) continue;
    const completed = action.status === 'closed' && action.completedOn;
    const due = action.status !== 'closed' && action.due && includesDay(action.due);
    // Carry dated blockers until resolved. Legacy entries still rely on meetings and deadlines.
    const current = end === today;
    const overdue = current && action.status !== 'closed' && !!action.due && action.due < today;
    const carry = overdue || due || (blocked && (current || includesDay(blocked)));
    const refs = action.keys.flatMap(key => (action.coveredSources[key] ?? [])
      .filter(id => open.get(key)!.delete(id) && (completed ? includesDay(completed) : carry || inRange.has(id))));
    if (!refs.length) continue;
    const title = normalize(action.title);
    const group = groups.get(title) ?? [];
    group.push({action, refs, overdue});
    groups.set(title, group);
  }

  // Compare explicit values only for actions in this report. A missing value is not a disagreement.
  const status = {closed: tr('已完成','Done'), blocked: tr('受阻','Blocked'), open: tr('待跟进','Open')};
  const disputedTitles = new Set<string>();
  for (const [title, group] of groups) {
    const differs = (field: 'owner' | 'due' | 'status') =>
      new Set(group.map(({action}) => normalize(action[field] ?? '')).filter(Boolean)).size > 1;
    const disputed = differs('status') || differs('owner') || differs('due');
    if (disputed) disputedTitles.add(title);
    for (const {action, refs, overdue} of group) {
      const details = [action.title, disputed && status[action.status],
        action.owner || tr('负责人待确认','Owner unconfirmed'), action.due, overdue && tr('已逾期','Overdue'),
        action.status === 'closed' && action.completedOn && tr('标记完成于 ', 'Marked done ') + action.completedOn,
        action.status === 'blocked' && action.blockedOn && tr('标记受阻于 ', 'Marked blocked ') + action.blockedOn,
        action.status === 'blocked' && action.reason].filter(Boolean).join(' · ');
      const section = action.status === 'closed' ? 'progress' : action.status === 'blocked' ? 'blockers' : 'next';
      add(disputed ? 'conflicts' : section, details, refs);
    }
  }
  for (const item of items) {
    const label = edition.labels[item.key];
    const refs = item.sources.filter(id => inRange.has(id));
    if (label === 'current') add('decisions', item.text, refs);
    if (label === 'conflicting') add('conflicts', item.text, refs);
    if (label === 'open') {
      const remaining = [...open.get(item.key)!].filter(id => inRange.has(id) && edition.openSources[item.key]?.includes(id));
      add(disputedTitles.has(normalize(item.text)) ? 'conflicts' : 'next', item.text, remaining);
    }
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
