import { briefChanges, carryItems, type Agenda, type Evidence } from './series-api.ts';

type Translate = (zh: string, en: string) => string;

export type CalendarBriefData = NonNullable<ReturnType<typeof calendarBrief>>;

export interface AgendaDraftItem {
  id: string;
  key: string | null;
  text: string;
}

export const MAX_AGENDA_ITEMS = 12;
export const MAX_AGENDA_TEXT = 200;

export function matchReason(exact: boolean, tr: Translate) {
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

export function calendarBrief(data: Evidence, tr: Translate) {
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
  const agenda = (['conflicting', 'open', 'current'] as const).flatMap(label =>
    rows.filter(row => row.label === label).map(row => {
      const prompt = label === 'conflicting' ? tr('澄清分歧', 'Resolve disagreement')
        : label === 'open' ? tr('核对进度和负责人', 'Check progress and ownership')
        : tr('复核决定', 'Review decision');
      return { key: row.key, text: `${prompt}: ${row.text}` };
    })
  ).slice(0, 3);
  return { version: approved.version, rows, agenda };
}
