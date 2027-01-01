import { approvedItems, briefItems, type Evidence } from './series-api.ts';
import type { ActionBoard, TrackedAction } from './series-actions';

export function localDay(date: Date) {
  return new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
}

export function weekStart(date: Date) {
  const monday = new Date(date);
  monday.setDate(date.getDate() - (date.getDay() + 6) % 7);
  return localDay(monday);
}

const turn = /\[T[1-9]\d*\]/g;

function wording(text: string) {
  if (!text.includes('[T')) return text;
  return text.replace(turn, '').replace(/[ \t]+([.,。，])/g, '$1').trim() || text;
}

export function projectReport(title: string, data: Evidence, board: ActionBoard,
  start: string, end: string, tr: (zh: string, en: string) => string, today = localDay(new Date()),
  includeUpcoming = false) {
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
  // Advance a local calendar date, including weeks with a clock change.
  const horizon = new Date(today + 'T12:00:00');
  horizon.setDate(horizon.getDate() + 7);
  const through = includeUpcoming && end === today ? localDay(horizon) : '';
  const upcoming = (action: TrackedAction) => action.status !== 'closed' && !!action.due &&
    action.due > today && action.due <= through;
  const sections = {
    decisions: tr('决策','Decisions'), progress: tr('进展（已完成）','Progress (completed)'),
    blockers: tr('阻塞','Blockers'), next: tr('下一步','Next steps'),
    upcoming: tr('未来 7 天到期','Due in the next 7 days'), conflicts: tr('待核实的冲突','Conflicting updates'),
  };
  type Section = keyof typeof sections;
  const lines = new Map<string, {section: Section; text: string; refs: Set<string>; due: string}>();
  const used = new Set<string>();
  const normalize = (text: string) => text.trim().replace(/\s+/g,' ').toLowerCase();
  // Collect turn numbers before merging approved items. Each number belongs to one meeting.
  const turns = new Map<string, Set<string>>();
  const original = approvedItems(data.items, {sourceIds:edition.sourceIds, deferred:edition.deferred});
  const citedTitles = new Map<string, string>();
  for (const item of original) {
    const tags = item.text.match(turn);
    if (!tags || !item.sources.length) continue;
    citedTitles.set(item.key, item.text);
    const choice = edition.comparisons?.[item.key];
    const key = choice?.mode === 'merged' ? choice.primary : item.key;
    for (const id of item.sources) {
      const ref = JSON.stringify([key, id]);
      const labels = turns.get(ref) ?? new Set<string>();
      for (const tag of tags) labels.add(tag.slice(1, -1));
      turns.set(ref, labels);
    }
  }
  function citation(key: string, id: string) {
    const tags = turns.get(JSON.stringify([key, id]));
    return { id, label: dates.get(id)! + (tags ? ' · ' + [...tags].join('/') : '') };
  }
  type Ref = ReturnType<typeof citation>;
  function add(section: Section, text: string, refs: Ref[], due = '') {
    if (!refs.length) return;
    const key = section + ':' + normalize(text);
    const existing = lines.get(key);
    const line = existing ?? {section, text, refs:new Set<string>(), due};
    for (const ref of refs) { line.refs.add(ref.label); used.add(ref.id); }
    lines.set(key, line);
    return !existing;
  }

  const items = briefItems(original, edition.comparisons);
  const open = new Map(items.filter(item => edition.labels[item.key] === 'open')
    .map(item => [item.key, new Set(item.sources.filter(id => dates.has(id)))]));
  const groups = new Map<string, {action: TrackedAction; title: string; refs: Ref[]; overdue: boolean}[]>();
  for (const saved of Object.values(board.actions)) {
    // Do not backdate a later assignment or deadline. The earlier value is unknown.
    const action = {...saved};
    if (action.ownerChangedOn && action.ownerChangedOn > end) action.owner = null;
    if (action.dueChangedOn && action.dueChangedOn > end) action.due = null;
    if (action.needsRelink || !action.keys.every(key => open.has(key))) continue;
    // A later status change must not backdate the update. Keep the approved note available.
    const blocked = action.status === 'blocked' && action.blockedOn;
    const opened = action.status === 'open' && action.openedOn;
    if ((blocked && blocked > end) || (opened && opened > end)) continue;
    const completed = action.status === 'closed' && action.completedOn;
    const due = action.status !== 'closed' && action.due && includesDay(action.due);
    // Carry dated blockers until resolved. Legacy entries still rely on meetings and deadlines.
    const current = end === today;
    const overdue = current && action.status !== 'closed' && !!action.due && action.due < today;
    const changed = action.status !== 'closed' &&
      [action.ownerChangedOn, action.dueChangedOn].some(day => day && includesDay(day));
    const carry = overdue || due || upcoming(action) || changed || (opened && includesDay(opened))
      || (blocked && (current || includesDay(blocked)));
    const refs = action.keys.flatMap(key => (action.coveredSources[key] ?? [])
      .filter(id => open.get(key)!.delete(id) && (completed ? includesDay(completed) : carry || inRange.has(id)))
      .map(id => citation(key, id)));
    if (!refs.length) continue;
    // A manually edited title may have a bracketed product code of its own.
    const title = action.keys.some(key => citedTitles.get(key) === action.title) ? wording(action.title) : action.title;
    const key = normalize(title);
    const group = groups.get(key) ?? [];
    group.push({action, title, refs, overdue});
    groups.set(key, group);
  }

  // Compare explicit values only for actions in this report. A missing value is not a disagreement.
  const status = {closed: tr('已完成','Done'), blocked: tr('受阻','Blocked'), open: tr('待跟进','Open')};
  const byOwner = new Map<string, {name: string; open: number; blocked: number; closed: number; overdue: number}>();
  let tracked = 0;
  const disputedTitles = new Set<string>();
  for (const [title, group] of groups) {
    const differs = (field: 'owner' | 'due' | 'status') =>
      new Set(group.map(({action}) => normalize(action[field] ?? '')).filter(Boolean)).size > 1;
    const disputed = differs('status') || differs('owner') || differs('due');
    if (disputed) disputedTitles.add(title);
    for (const {action, title, refs, overdue} of group) {
      const soon = upcoming(action);
      const details = [title, disputed && status[action.status],
        action.owner || tr('负责人待确认','Owner unconfirmed'), action.due, overdue && tr('已逾期','Overdue'),
        soon && (disputed || action.status === 'blocked') && sections.upcoming,
        action.ownerChangedOn && includesDay(action.ownerChangedOn) &&
          (action.owner ? tr('负责人变更于 ', 'Owner changed ') : tr('负责人清除于 ', 'Owner cleared ')) + action.ownerChangedOn,
        action.dueChangedOn && includesDay(action.dueChangedOn) &&
          (action.due ? tr('截止日期变更于 ', 'Deadline changed ') : tr('截止日期清除于 ', 'Deadline cleared ')) + action.dueChangedOn,
        action.status === 'open' && action.openedOn && includesDay(action.openedOn)
          && tr('标记待跟进于 ', 'Marked open ') + action.openedOn,
        action.status === 'closed' && action.completedOn && tr('标记完成于 ', 'Marked done ') + action.completedOn,
        action.status === 'blocked' && action.blockedOn && tr('标记受阻于 ', 'Marked blocked ') + action.blockedOn,
        action.status === 'blocked' && action.reason].filter(Boolean).join(' · ');
      const section = disputed ? 'conflicts' : action.status === 'closed' ? 'progress'
        : action.status === 'blocked' ? 'blockers' : soon ? 'upcoming' : 'next';
      // Count the same rows the reader sees. Repeated citations and disputes add no work.
      if (!add(section, details, refs, action.due ?? undefined) || disputed) continue;
      const key = normalize(action.owner ?? '');
      const totals = byOwner.get(key) ?? {
        name:action.owner || tr('负责人待确认','Owner unconfirmed'), open:0, blocked:0, closed:0, overdue:0,
      };
      totals[action.status]++;
      if (overdue) totals.overdue++;
      byOwner.set(key, totals);
      tracked++;
    }
  }
  // Only an approved comparison can bring an older alternative into this report.
  const disagreements = new Map(items.filter(item => edition.labels[item.key] === 'conflicting')
    .map(item => [item.key, item]));
  const pairs = new Map<string, Set<string>>();
  for (const [key, choice] of Object.entries(edition.comparisons ?? {})) {
    if (choice.mode !== 'disputed') continue;
    const left = disagreements.get(choice.primary), right = disagreements.get(key);
    if (!left || !right || !left.sources.some(id => dates.has(id)) || !right.sources.some(id => dates.has(id))) continue;
    if (![...left.sources, ...right.sources].some(id => inRange.has(id))) continue;
    const group = pairs.get(choice.primary) ?? new Set([choice.primary]);
    group.add(key);
    pairs.set(choice.primary, group);
  }
  // The series orders meetings by start time. Item source IDs may arrive in any order.
  const latestFirst = [...dates.keys()].reverse();
  let number = 0;
  for (const group of pairs.values()) {
    const prefix = tr('分歧 ', 'Dispute ') + (++number) + ' · ';
    for (const key of group) {
      const item = disagreements.get(key)!;
      const ids = item.sources.filter(id => inRange.has(id));
      const context = ids.length ? '' : tr('此前记录 · ', 'Earlier context · ');
      if (!ids.length) ids.push(latestFirst.find(id => item.sources.includes(id))!);
      add('conflicts', prefix + context + wording(item.text), ids.map(id => citation(key, id)));
      disagreements.delete(key);
    }
  }
  for (const item of items) {
    const label = edition.labels[item.key];
    const text = wording(item.text);
    const refs = item.sources.filter(id => inRange.has(id)).map(id => citation(item.key, id));
    if (label === 'current') add('decisions', text, refs);
    if (disagreements.has(item.key)) add('conflicts', text, refs);
    if (label === 'open') {
      const remaining = [...open.get(item.key)!].filter(id => inRange.has(id) && edition.openSources[item.key]?.includes(id));
      add(disputedTitles.has(normalize(text)) ? 'conflicts' : 'next', text, remaining.map(id => citation(item.key, id)));
    }
  }
  if (!used.size) return null;
  const blocks = [tr('项目报告','Project report') + ' · ' + title + '\n' + start + ' – ' + end];
  if (tracked > 1) {
    const rows = [...byOwner.values()].sort((a,b) => b.blocked - a.blocked || b.overdue - a.overdue);
    const breakdown = rows.map(({name, open, blocked, closed, overdue}) => [
      '- ' + name,
      blocked && tr(`受阻 ${blocked}`, `${blocked} blocked`),
      open && tr(`待跟进 ${open}`, `${open} open`),
      closed && tr(`已完成 ${closed}`, `${closed} done`),
      overdue && tr(`其中逾期 ${overdue}`, `including ${overdue} overdue`),
    ].filter(Boolean).join(' · '));
    blocks.push([tr('按负责人汇总已跟踪待办','Tracked actions by owner'), ...breakdown].join('\n'));
  }
  for (const section of Object.keys(sections) as Section[]) {
    const entries = [...lines.values()].filter(line => line.section === section);
    if (section === 'upcoming') {
      if (!entries.length) continue;
      entries.sort((a,b) => a.due.localeCompare(b.due));
    }
    const rows = entries.map(line => '- ' + line.text + ' [' + [...line.refs].join(', ') + ']');
    blocks.push(sections[section] + '\n' + (rows.join('\n') || tr('暂无','None')));
  }
  return {text: blocks.join('\n\n'), count: used.size};
}
