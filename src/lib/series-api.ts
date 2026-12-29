import { invoke } from '@tauri-apps/api/core';

export type Label = 'current' | 'open' | 'conflicting' | 'retired' | 'check';
export interface Book {
  revision: string | null;
  series: Record<string, string>;
  members: Record<string, string>;
  titles: Record<string, string>;
}
export interface Edition {
  version: string; text: string; labels: Record<string, Label>;
  estimatedTokens: number; sourceIds: string[];
}
export interface Evidence {
  revision: string;
  sources: {sessionId: string; startedAt: string | null; status: 'ready' | 'pending' | 'stale' | 'unavailable'}[];
  items: {key: string; heading: string; text: string; sources: string[]}[];
  approved: Edition | null; previous: Edition | null;
}
type Change = {kind: 'create'; name: string} | {kind: 'rename'; id: string; name: string}
  | {kind: 'delete'; id: string} | {kind: 'assign'; from: string | null; to: string | null; sessions: string[]};

export const seriesApi = {
  book: (revision: string | null = null, change: Change | null = null) =>
    invoke<Book>('meeting_series', {revision, change}),
  evidence: (seriesId: string, focusId?: string) =>
    invoke<Evidence>('series_evidence', {seriesId, focusId: focusId ?? null}),
  suggest: (seriesId: string, revision: string, requestId: string, destinationKey: string) =>
    invoke<{labels: Label[]; batchCount: number}>('draft_series_brief', {request: {seriesId, revision, requestId, destinationKey}}),
  approve: (seriesId: string, data: Evidence, labels: Record<string, Label>) =>
    invoke<string>('approve_series_brief', {request: {seriesId, revision: data.revision, expected: data.approved?.version ?? null, labels}}),
};

export function followUpIds(data?: Evidence | null): string[] {
  const approved = data?.approved;
  if (!approved || !data) return [];
  const open = new Set(data.items.flatMap(item => {
    const label = approved.labels[item.key];
    return label === 'open' || label === 'conflicting' ? item.sources : [];
  }));
  return approved.sourceIds.filter(id => open.has(id)).reverse();
}
