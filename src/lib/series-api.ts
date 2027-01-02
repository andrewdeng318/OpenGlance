import { invoke } from '@tauri-apps/api/core';
import type { ContextPack } from './types';

export interface Reference { current: ContextPack; approved: ContextPack | null; unavailable?: boolean }
export interface NotePreview { token: string; note: ContextPack }
export interface MaterialAnswer {
  model: string | null;
  points: {text: string; source: {document: number; quote: string}}[];
  missing: boolean;
}
export function upToDate(ref: Reference) {
  return !ref.unavailable && ref.approved?.updatedAt === ref.current.updatedAt && !ref.current.overBudget;
}

export type Label = 'current' | 'open' | 'conflicting' | 'retired' | 'check';
export type Comparisons = Record<string, {primary: string; mode: 'merged' | 'separate' | 'disputed'}>;
export interface SeriesTerm { name: string; aliases: string[] }
export interface Agenda { version: string; keys: string[] }
export interface Book {
  revision: string | null;
  series: Record<string, string>;
  members: Record<string, string>;
  titles: Record<string, string>;
}
export interface CalendarAction {
  keys: string[];
  coveredSources?: Record<string, string[]>;
  status: 'open' | 'blocked';
  owner: string | null;
  due: string | null;
  reason: string | null;
}
export interface Edition {
  calendarActions?: CalendarAction[];
  deferred?: Record<string, string[]>;
  version: string; text: string; labels: Record<string, Label>;
  openSources: Record<string, string[]>;
  comparisons?: Comparisons;
  estimatedTokens: number; sourceIds: string[];
}
interface FileExcerpt { id: string; updatedAt: string; number: number; quote: string }
export interface Evidence {
  revision: string;
  closedSources: Record<string, string[]>;
  sources: {sessionId: string; startedAt: string | null; digest?: string | null; status: 'ready' | 'pending' | 'stale' | 'unavailable'}[];
  items: {key: string; heading: string; text: string; sources: string[]; file?: FileExcerpt}[];
  approved: Edition | null; previous: Edition | null;
}
export interface SeriesAnswer {
  model: string;
  text: string;
  citations: number[];
}

// Keep file rows out of the saved brief and preserve every meeting citation number.
export function projectEvidence(notes: Evidence, refs: Reference[]): Evidence {
  const items = [...notes.items];
  for (const ref of refs.filter(upToDate)) {
    const { id, updatedAt, title, content } = ref.current;
    for (const chunk of content.match(/.{1,500}/gsu) ?? []) {
      const quote = chunk.trim();
      if (!quote) continue;
      const number = items.length + 1;
      items.push({ key: 'file:' + number, heading: title, text: quote, sources: [],
        file: { id, updatedAt, number, quote } });
    }
  }
  return { ...notes, items };
}

// Number before filtering so a citation always refers to the same excerpt in this revision.
export function searchNotes(data: Evidence, query: string) {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return data.items.flatMap((item, index) => {
    const searchable = (item.heading + ' ' + item.text).toLowerCase();
    if (!terms.every(term => searchable.includes(term))) return [];
    return [{...item, number: index + 1, label: data.approved?.labels[item.key]}];
  });
}

type Change = {kind: 'create'; name: string} | {kind: 'rename'; id: string; name: string}
  | {kind: 'delete'; id: string} | {kind: 'assign'; from: string | null; to: string | null; sessions: string[]};

export const seriesApi = {
  access: (seriesId:string,action:string,label?:string,expected?:string,port?:number) =>
    invoke<{label:string|null,version:string|null,text:string|null,token:string|null,port:number|null,signingKey:string|null}>('agent_access',
      {seriesId,action,label:label??null,expected:expected??null,port:port??null}),
  previewNote: (seriesId: string, id?: string, provider?:string) =>
    invoke<NotePreview | null>('preview_note', {seriesId, id:id ?? null, provider:provider??null}),
  previewPage: (seriesId: string, page: string, secret: string, id?: string) =>
    invoke<NotePreview>('preview_page', {seriesId, page, secret, id:id ?? null}),
  updateNote: (seriesId: string, token: string | null, remove: string | null = null) =>
    invoke<Reference[]>('update_note', {seriesId, token, remove}),
  askMaterials: (seriesId: string, packs: ContextPack[], requestId: string, destinationKey: string, question: string) =>
    invoke<MaterialAnswer>('ask_materials', {request: {
      target: {seriesId, revision: JSON.stringify(packs.map(p => [p.id,p.updatedAt])), requestId, destinationKey}, question,
    }}),
  materials: (seriesId: string, ref?: Reference, remove = false) =>
    invoke<Reference[]>('series_materials', {seriesId, edit:ref ? {
      id:ref.current.id, updatedAt:ref.current.updatedAt, expected:ref.approved?.updatedAt ?? null, remove,
    } : null}),
  vocabulary: (seriesId: string, expected: string | null = null, terms: SeriesTerm[] | null = null, headings: string[] | null = null) =>
    invoke<{revision: string; version: string; terms: SeriesTerm[]; headings: string[]}>('series_vocabulary', {seriesId, expected, terms, headings}),
  book: (revision: string | null = null, change: Change | null = null) =>
    invoke<Book>('meeting_series', {revision, change}),
  evidence: (seriesId: string, focusId?: string, agendaKeys?: string[]) =>
    invoke<Evidence>('series_evidence', {seriesId, focusId: focusId ?? null, agendaKeys: agendaKeys ?? null}),
  calendar: (seriesId: string) =>
    invoke<Evidence>('series_evidence', {seriesId, preparation: true, calendar: true}),
  preparation: (seriesId:string, focusId?:string, agendaKeys?:string[], inspect?:string) =>
    invoke<Evidence>('series_evidence', {seriesId, focusId:focusId ?? null, agendaKeys:agendaKeys ?? null,
      preparation:true, inspect:inspect ?? null}),
  ask: (seriesId: string, data: Evidence, requestId: string, destinationKey: string, keys: string[], question: string, files: FileExcerpt[] = []) =>
    invoke<SeriesAnswer>('ask_series', {request: {
      target: {seriesId, revision: data.revision, requestId, destinationKey},
      version: data.approved?.version ?? null, keys, files, question,
    }}),
  suggest: (seriesId: string, revision: string, requestId: string, destinationKey: string) =>
    invoke<{labels: Label[]; batchCount: number; similar: number[][]}>('draft_series_brief', {request: {seriesId, revision, requestId, destinationKey}}),
  approve: (seriesId: string, data: Evidence, labels: Record<string, Label>, comparisons: Comparisons, deferred: Record<string, string[]>) =>
    invoke<string>('approve_series_brief', {request: {seriesId, revision: data.revision, expected: data.approved?.version ?? null, labels, comparisons, deferred}}),
};

// Combine citations in the brief only. Search and source drawers keep both original excerpts.
export function briefItems(items: Evidence['items'], comparisons: Comparisons = {}) {
  const extra = new Map<string, Set<string>>();
  for (const item of items) {
    const choice = comparisons[item.key];
    if (choice?.mode !== 'merged') continue;
    const ids = extra.get(choice.primary) ?? new Set<string>();
    for (const id of item.sources) ids.add(id);
    extra.set(choice.primary, ids);
  }
  return items.filter(item => comparisons[item.key]?.mode !== 'merged').map(item => {
    const ids = extra.get(item.key);
    return ids ? {...item, sources: [...new Set([...item.sources, ...ids])]} : item;
  });
}

export function approvedItems(items: Evidence['items'], edition: Pick<Edition,'deferred'|'sourceIds'|'comparisons'>) {
  const ids = new Set(edition.sourceIds);
  return briefItems(items.map(item => ({...item, sources:item.sources.filter(id =>
    ids.has(id) && !edition.deferred?.[item.key]?.includes(id))})), edition.comparisons);
}

// A draft may include newly linked mentions outside the last approved edition.
export function approvalItems(items: Evidence['items'], labels: Edition['labels'],
  comparisons: Comparisons, closed: Evidence['closedSources']) {
  return briefItems(items, comparisons).flatMap(item => {
    if (labels[item.key] !== 'open' || !closed[item.key]) return [item];
    const sources = item.sources.filter(id => !closed[item.key].includes(id));
    return sources.length ? [{...item, sources}] : [];
  });
}

// Keep the preview, agenda and follow-up picker on the same approved mentions.
export function carryItems(items: Evidence['items'], edition: Edition) {
  return approvedItems(items, edition).flatMap(item => {
    if (edition.labels[item.key] !== 'open') return [item];
    const sources = edition.openSources?.[item.key];
    return sources?.length ? [{...item, sources}] : [];
  });
}

export function followUpIds(data?: Evidence | null): string[] {
  const approved = data?.approved;
  if (!approved || !data) return [];
  const open = new Set(carryItems(data.items, approved).flatMap(item => {
    const label = approved.labels[item.key];
    return label === 'open' || label === 'conflicting' ? item.sources : [];
  }));
  return approved.sourceIds.filter(id => open.has(id)).reverse();
}

// A note can recur in a newly linked meeting before its inclusion is approved.
// Compare citations by stable ID, never by their position in the current series.
export function briefChanges(
  items: Evidence['items'], edition: Pick<Edition, 'sourceIds' | 'labels' | 'comparisons' | 'deferred'>, previous: Edition | null,
  tr: (zh: string, en: string) => string
) {
  const included = new Set(edition.sourceIds);
  const prior = new Set(previous?.sourceIds);
  const lastKnown = previous?.sourceIds.at(-1);
  const cutoff = lastKnown ? edition.sourceIds.indexOf(lastKnown) : 0;
  const historical = new Set(edition.sourceIds.slice(0, Math.max(0, cutoff)));
  const changes = new Map<string, string>();
  for (const [key, choice] of Object.entries(edition.comparisons ?? {})) {
    const old = previous?.comparisons?.[key];
    if (old?.mode === choice.mode && old.primary === choice.primary) continue;
    if (choice.mode === 'merged') changes.set(choice.primary, tr('已合并来源', 'Sources merged'));
    else if (choice.mode === 'separate') changes.set(key, tr('保持独立', 'Kept separate'));
  }
  for (const item of approvedItems(items, edition)) {
    const label = edition.labels[item.key];
    if (!label || changes.has(item.key)) continue;
    const before = previous?.labels[item.key];
    if (before && before !== label) {
      const reopened = before === 'retired' && (label === 'open' || label === 'conflicting');
      changes.set(item.key, reopened ? tr('重新跟进', 'Reopened') : tr('分类已更新', 'Reclassified'));
      continue;
    }
    const added = item.sources.filter(id => included.has(id) && (!prior.has(id) || previous?.deferred?.[item.key]?.includes(id)));
    if (!added.length) continue;
    if (added.every(id => historical.has(id))) {
      changes.set(item.key, tr('补入历史来源', 'Earlier evidence added'));
    } else {
      changes.set(item.key, before ? tr('再次提及', 'Mentioned again') : tr('新增', 'Added'));
    }
  }
  return changes;
}
