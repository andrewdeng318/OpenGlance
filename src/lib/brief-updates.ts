import type { Comparisons, Evidence, Label } from './series-api';

type Labels = Record<string, Label>;

export function addedCitations(data: Evidence, item: Evidence['items'][number]) {
  const old = data.approved;
  if (!old || !['current','open','conflicting'].includes(old.labels[item.key])) return [];
  return item.sources.filter(id => !old.sourceIds.includes(id) || old.deferred?.[item.key]?.includes(id));
}

// A merge or dispute is one decision, even when it affects several source rows.
export function briefUpdates(data: Evidence, labels: Labels, comparisons: Comparisons) {
  const before = data.approved?.labels ?? {};
  const old = data.approved?.comparisons ?? {};
  const related = new Map<string, Set<string>>();
  for (const [key, { primary }] of [...Object.entries(old), ...Object.entries(comparisons)]) {
    const group = new Set([key, primary, ...related.get(key) ?? [], ...related.get(primary) ?? []]);
    for (const member of group) related.set(member, group);
  }
  const groups = new Map<string, Evidence['items']>();
  for (const source of data.items) {
    const closed = labels[source.key] === 'open' && data.closedSources?.[source.key];
    const item = closed ? {...source, sources:source.sources.filter(id => !closed.includes(id))} : source;
    if (closed && !item.sources.length) continue;
    const id = related.get(item.key)?.values().next().value ?? item.key;
    if (!groups.has(id)) groups.set(id, []);
    groups.get(id)!.push(item);
  }
  return [...groups.values()].filter(items => items.some(item => {
    const { key } = item;
    return (before[key] ?? 'check') !== labels[key] || addedCitations(data, item).length ||
      old[key]?.mode !== comparisons[key]?.mode || old[key]?.primary !== comparisons[key]?.primary;
  }));
}

// Rejected changes restore the prior decision. Never mutate the draft on a failed save.
export function reviewedUpdate(data: Evidence, labels: Labels, comparisons: Comparisons, rejected: Set<string>) {
  const next = { ...labels };
  const choices = { ...comparisons };
  for (const key of rejected) {
    next[key] = data.approved?.labels[key] ?? 'check';
    const previous = data.approved?.comparisons?.[key];
    if (previous) choices[key] = previous;
    else delete choices[key];
  }
  const deferred: Record<string, string[]> = {};
  for (const item of data.items) {
    // Closed mentions were absent from the proposal, so this review cannot accept them.
    const closed = labels[item.key] === 'open' ? data.closedSources?.[item.key] : undefined;
    const ids = addedCitations(data, item).filter(id => rejected.has(item.key) || closed?.includes(id));
    if (ids.length) deferred[item.key] = ids;
  }
  return { labels: next, comparisons: choices, deferred };
}
