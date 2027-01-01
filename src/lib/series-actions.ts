// Action ownership and dates are explicit user decisions, never inferred from a speaker.
import type { Evidence } from './series-api';
import { invoke } from '@tauri-apps/api/core';

export interface ActionFields {
  title: string;
  status: 'open' | 'blocked' | 'closed';
  owner: string | null;
  due: string | null;
  reason: string | null;
}

export interface TrackedAction extends ActionFields {
  keys: string[];
  sessions: string[];
  coveredSources: Record<string, string[]>;
  needsRelink: boolean;
  github?: {
    repo: string;
    reference: string;
    number: number | null;
    closed: boolean | null;
    closeReason?: 'completed' | 'not_planned' | 'duplicate';
  } | null;
}

// A pasted URL can only link an existing issue. Never fall back to creation.
export function githubDestination(value: string) {
  const destination = value.trim();
  const issue = /^https:\/\/github\.com\/([^/]+\/[^/]+)\/issues\/([1-9][0-9]*)\/?$/i.exec(destination);
  const repo = issue?.[1] ?? destination;
  const number = issue ? Number(issue[2]) : null;
  if (!/^[a-z0-9-]{1,39}\/[a-z0-9_.-]{1,100}$/i.test(repo) || /\/\.{1,2}$/.test(repo)
      || (number !== null && !Number.isSafeInteger(number))) return null;
  return { repo, number };
}

export function githubActionStatus(link: TrackedAction['github'], verified: boolean) {
  if (!verified) return null;
  if (link?.closed === false) return 'open';
  if (link?.closed && link.closeReason === 'completed') return 'closed';
  return null;
}

export interface ActionBoard {
  revision: string | null;
  evidenceRevision: string;
  closedSources: Evidence['closedSources'];
  approved: Evidence['approved'];
  actions: Record<string, TrackedAction>;
}

type Edit = {kind: 'put'; id: string | null; fields: ActionFields; keys: string[]; repairSources?: boolean}
  | {kind: 'remove'; id: string};

export function seriesActions(seriesId: string, evidenceRevision: string,
  revision: string | null = null, change: Edit | null = null) {
  return invoke<ActionBoard>('series_actions', {request: {seriesId, evidenceRevision, revision, change}});
}

export interface SeriesAction extends TrackedAction {
  id: string;
  refs: { sessionId: string; number: number; startedAt: string | null }[];
  overdue: boolean;
}

// One action may cite differently worded notes as well as exact repetitions.
// Rebuild citations from the current series, not from old meeting numbers.
export function actionRows(data: Evidence, board: ActionBoard, today: string): SeriesAction[] {
  const result: SeriesAction[] = [];
  for (const [id, action] of Object.entries(board.actions)) {
    const mentions = new Set(action.sessions);
    const refs = data.sources.flatMap((s, i) =>
      s.status === 'ready' && mentions.has(s.sessionId)
        ? [{sessionId: s.sessionId, number: i + 1, startedAt: s.startedAt}] : []);
    if (refs.length === 0) continue;
    const overdue = action.status !== 'closed' && !!action.due && action.due < today;
    result.push({...action, id, refs, overdue});
  }
  return result.sort((a,b) => Number(b.overdue) - Number(a.overdue)
    || (a.due ?? '9999-12-31').localeCompare(b.due ?? '9999-12-31')
    || a.refs[0].number - b.refs[0].number);
}

export interface DraftScope {
  blocked: boolean;
  open: boolean;
  flagMissingOwners: boolean;
  overdueOnly: boolean;
}

// Plain text for local inspection. No transport or model is involved.
export function actionDraft(series: string, rows: SeriesAction[], scope: DraftScope, zh: boolean): string {
  const sections: string[] = [];
  for (const status of ['blocked','open'] as const) {
    if (!scope[status]) continue;
    const tasks = rows.filter(row => !row.needsRelink && row.status === status && (!scope.overdueOnly || row.overdue));
    if (!tasks.length) continue;
    const label = status === 'blocked' ? (zh ? '受阻' : 'Blocked') : (zh ? '待跟进' : 'Open');
    const lines = tasks.map(task => {
      const info = [task.owner ?? (scope.flagMissingOwners ? (zh ? '负责人待确认' : 'Owner unconfirmed') : null),
        task.due, task.overdue ? (zh ? '已逾期' : 'Overdue') : null].filter(Boolean);
      const sources = task.refs.map(ref => 'M' + ref.number).join(', ');
      const reason = status === 'blocked' && task.reason ? '\n  ' + task.reason : '';
      return '- ' + task.title + (info.length ? ' · ' + info.join(' · ') : '') + ' [' + sources + ']' + reason;
    });
    sections.push([label, ...lines].join('\n'));
  }
  return sections.length ? [series, ...sections].join('\n\n') : '';
}
