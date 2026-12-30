import { briefChanges, carryItems, type Evidence } from './series-api.ts';

type Translate = (zh: string, en: string) => string;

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
