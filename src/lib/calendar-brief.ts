import { briefChanges, carryItems, type Agenda, type CalendarAction, type Evidence } from './series-api.ts';

type Translate = (zh: string, en: string) => string;

export type CalendarBriefData = NonNullable<ReturnType<typeof calendarBrief>>;

export interface AgendaDraftItem {
  id: string;
  key: string | null;
  text: string;
}

export const MAX_AGENDA_ITEMS = 12;
export const MAX_AGENDA_TEXT = 200;

export function matchReason({exact, previous}: {exact: boolean; previous: boolean}, tr: Translate) {
  if (previous) return tr('与已关联的会议同名', 'Matches a linked meeting title');
  return exact
    ? tr('标题与项目名完全一致', 'Exact title match')
    : tr('标题包含项目名', 'Title contains project name');
}

export function createAgendaDraft(brief: CalendarBriefData | null): AgendaDraftItem[] {
  if (!brief) return [];
  return brief.agenda.map((entry, index) => ({
    id: `suggested-${index + 1}`,
    key: entry.key,
    text: entry.text.slice(0, MAX_AGENDA_TEXT),
  }));
}

export function addAgendaDraftItem(items: AgendaDraftItem[], rawText: string, id: string): AgendaDraftItem[] {
  const text = rawText.trim().slice(0, MAX_AGENDA_TEXT);
  if (!text || items.length >= MAX_AGENDA_ITEMS) return items;
  return [...items, { id, key: null, text }];
}

export function updateAgendaDraftItem(items: AgendaDraftItem[], id: string, rawText: string): AgendaDraftItem[] {
  const text = rawText.slice(0, MAX_AGENDA_TEXT);
  return items.map(item => (item.id === id ? { ...item, text } : item));
}

export function removeAgendaDraftItem(items: AgendaDraftItem[], id: string): AgendaDraftItem[] {
  return items.filter(item => item.id !== id);
}

export function remainingAgenda(brief: CalendarBriefData | null, items: AgendaDraftItem[]): Agenda | undefined {
  if (!brief?.agenda.length) return undefined;
  const allowed = new Set(brief.rows.flatMap(row => row.keys ?? [row.key]));
  const kept = new Set(items.filter(item => item.text.trim()).map(item => item.key));
  const keys = brief.agenda.flatMap(entry => kept.has(entry.key) ? entry.keys ?? [entry.key] : [])
    .filter(key => allowed.has(key));
  // An empty selection is explicit. Undefined would restore the entire project.
  return { version: brief.version, keys };
}

export function calendarBrief(data: Evidence, tr: Translate, now = new Date(), attendees: readonly string[] = []) {
  const { approved, previous, items } = data;
  if (!approved) return null;
  const numbers = new Map(approved.sourceIds.map((id, i) => [id, i + 1]));
  const occurrence = (key: string, id: string) => key + '@' + id;
  const dates = new Map(data.sources.flatMap(source => {
    if (!numbers.has(source.sessionId) || source.status !== 'ready' || !source.startedAt ||
        !Number.isFinite(Date.parse(source.startedAt))) return [];
    return [[source.sessionId, source.startedAt] as const];
  }));
  const changes = previous ? briefChanges(items, approved, previous, tr) : null;
  const linked = new Map<string, CalendarAction>();
  for (const task of approved.calendarActions ?? []) {
    for (const key of task.keys) {
      for (const id of task.coveredSources?.[key] ?? approved.openSources[key] ?? []) {
        linked.set(occurrence(key, id), task);
      }
    }
  }
  const rows = carryItems(items, approved).flatMap(item => {
    const label = approved.labels[item.key];
    const prior = previous?.labels[item.key];
    if (label === 'retired') {
      if (prior !== 'open' && prior !== 'conflicting' && prior !== 'current') return [];
    } else if (label !== 'open' && label !== 'conflicting' && label !== 'current') return [];
    const sources = item.sources.flatMap(sessionId => {
      const startedAt = dates.get(sessionId);
      return startedAt ? [{ sessionId, startedAt }] : [];
    }).sort((left, right) => Date.parse(right.startedAt) - Date.parse(left.startedAt));
    // Keep one row per task and a separate row for any untracked repeats.
    // A split row carries only its own approved occurrences into preparation.
    const groups = new Map<CalendarAction | undefined, typeof sources>();
    for (const source of sources) {
      const task = label === 'open' ? linked.get(occurrence(item.key, source.sessionId)) : undefined;
      const group = groups.get(task) ?? [];
      group.push(source);
      groups.set(task, group);
    }
    return Array.from(groups, ([task, group]) => {
      const keys = groups.size > 1 ? group.map(s => occurrence(item.key, s.sessionId)) : undefined;
      return {key: keys?.[0] ?? item.key, keys, task, text:item.text, label, sources:group, change:changes?.get(item.key)};
    });
  }).sort((left, right) => Date.parse(right.sources[0].startedAt) - Date.parse(left.sources[0].startedAt));
  if (!rows.length) return null;
  const today = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10);

  // Several notes can describe one task. Suggest its most recent note only.
  const suggested = new Set<CalendarAction>();
  const suggestedNotes = new Set<string>();
  const separate = new Set(Object.entries(approved.comparisons ?? {}).flatMap(([key, choice]) =>
    choice.mode === 'merged' ? [] : [key, choice.primary]));

  // Combine only visible alternatives explicitly linked to a visible primary.
  const disputes = new Map<string, typeof rows>();
  for (const row of rows) {
    if (row.label !== 'conflicting') continue;
    const choice = approved.comparisons?.[row.key];
    const id = choice?.mode === 'disputed' ? choice.primary : row.key;
    const group = disputes.get(id) ?? [];
    group.push(row);
    disputes.set(id, group);
  }
  const combined = new Map<string, { keys: string[]; text: string }>();
  const resolve = tr('澄清分歧', 'Resolve disagreement');
  for (const [id, group] of disputes) {
    if (group.length < 2 || !group.some(item => item.key === id)) continue;
    const text = `${resolve}: ${group.map(item => item.text).join(' / ')}`;
    if (text.length > MAX_AGENDA_TEXT) continue;
    const topic = { keys: group.map(item => item.key), text };
    for (const key of topic.keys) combined.set(key, topic);
  }

  // A matching display name can break a tie in the preview, never establish identity.
  const name = (value: string) => value.trim().replace(/\s+/g, ' ').toLowerCase();
  const invited = new Set(attendees.map(name).filter(Boolean));
  const agenda = rows.flatMap(row => {
    if (row.label === 'retired') return [];
    const { task } = row;
    const matchesName = !!task?.owner && invited.has(name(task.owner));
    const blocked = task?.status === 'blocked';
    const overdue = task?.due && task.due < today;
    if (task) {
      // Only the preview uses these details. remainingAgenda carries original keys.
      row.text = [row.text, blocked ? tr('受阻', 'Blocked') : tr('待跟进', 'Open'),
        task.owner || tr('负责人待确认', 'Owner unconfirmed'), task.due,
        overdue && tr('已逾期', 'Overdue'), blocked && task.reason,
        matchesName && tr('邀请名单有同名者', 'Owner name on invite')].filter(Boolean).join(' · ');
      if (suggested.has(task)) return [];
      suggested.add(task);
    } else if (row.label !== 'conflicting' && !separate.has(row.key)) {
      // Only deduplicate suggestions. Keep every dated original in the evidence list.
      const words = row.text.replace(/\[T[1-9]\d*\]/g, ' ').trim().replace(/[.。]$/, '')
        .trim().replace(/\s+/g, ' ').toLowerCase();
      const topic = row.label + ':' + words;
      if (words && suggestedNotes.has(topic)) return [];
      suggestedNotes.add(topic);
    }
    const priority = row.label === 'conflicting' ? 0 : blocked ? 1 : overdue ? 2 :
      row.label === 'open' ? 3 : 4;
    const topic = combined.get(row.key);
    if (topic && topic.keys[0] !== row.key) return [];
    const prompt = row.label === 'conflicting' ? resolve
      : blocked ? tr('解决阻塞', 'Unblock')
      : overdue ? tr('跟进逾期事项', 'Follow up on overdue work')
      : task?.owner ? tr('核对进度', 'Check progress')
      : row.label === 'open' ? tr('核对进度和负责人', 'Check progress and ownership')
      : tr('复核决定', 'Review decision');
    const ref = row.keys ? ` [M${numbers.get(row.sources[0].sessionId)}]` : '';
    return [{priority, matchesName, due: task?.due ?? '9999-12-31', key: row.key,
      keys: topic?.keys ?? row.keys, text: topic?.text ?? `${prompt}${ref}: ${row.text}`}];
  }).sort((a,b) => a.priority - b.priority || a.due.localeCompare(b.due) || Number(b.matchesName) - Number(a.matchesName))
    .slice(0, 3).map(({key, keys, text}) => ({key, keys, text}));
  return { version: approved.version, rows, agenda };
}
