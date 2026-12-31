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
  if (!brief) return undefined;
  const allowed = new Set(brief.rows.map(row => row.key));
  const keys = [...new Set(items.flatMap(item => (item.key && allowed.has(item.key) && item.text.trim() ? [item.key] : [])))];
  return keys.length ? { version: brief.version, keys } : undefined;
}

export function calendarBrief(data: Evidence, tr: Translate, now = new Date()) {
  const { approved, previous, items } = data;
  if (!approved) return null;
  const included = new Set(approved.sourceIds);
  const dates = new Map(data.sources.flatMap(source => {
    if (!included.has(source.sessionId) || source.status !== 'ready' || !source.startedAt ||
        !Number.isFinite(Date.parse(source.startedAt))) return [];
    return [[source.sessionId, source.startedAt] as const];
  }));
  const changes = previous ? briefChanges(items, approved, previous, tr) : null;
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
    if (!sources.length) return [];
    return [{ key: item.key, text: item.text, label, sources, change: changes?.get(item.key) }];
  }).sort((left, right) => Date.parse(right.sources[0].startedAt) - Date.parse(left.sources[0].startedAt));
  if (!rows.length) return null;
  const today = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  const linked = new Map<string, CalendarAction>();
  for (const task of approved.calendarActions ?? []) {
    for (const key of task.keys) linked.set(key, task);
  }

  // Several notes can describe one task. Suggest its most recent note only.
  const suggested = new Set<CalendarAction>();
  const suggestedNotes = new Set<string>();
  const separate = new Set(Object.entries(approved.comparisons ?? {}).flatMap(([key, choice]) =>
    choice.mode === 'merged' ? [] : [key, choice.primary]));
  const agenda = rows.flatMap(row => {
    if (row.label === 'retired') return [];
    const task = row.label === 'open' ? linked.get(row.key) : undefined;
    const blocked = task?.status === 'blocked';
    const overdue = task?.due && task.due < today;
    if (task) {
      // Only the preview uses these details. remainingAgenda carries original keys.
      row.text = [row.text, blocked ? tr('受阻', 'Blocked') : tr('待跟进', 'Open'),
        task.owner || tr('负责人待确认', 'Owner unconfirmed'), task.due,
        overdue && tr('已逾期', 'Overdue'), blocked && task.reason].filter(Boolean).join(' · ');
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
    const prompt = row.label === 'conflicting' ? tr('澄清分歧', 'Resolve disagreement')
      : blocked ? tr('解决阻塞', 'Unblock')
      : overdue ? tr('跟进逾期事项', 'Follow up on overdue work')
      : task?.owner ? tr('核对进度', 'Check progress')
      : row.label === 'open' ? tr('核对进度和负责人', 'Check progress and ownership')
      : tr('复核决定', 'Review decision');
    return [{priority, due: task?.due ?? '9999-12-31', key: row.key, text: `${prompt}: ${row.text}`}];
  }).sort((a,b) => a.priority - b.priority || a.due.localeCompare(b.due))
    .slice(0, 3).map(({key, text}) => ({key, text}));
  return { version: approved.version, rows, agenda };
}
