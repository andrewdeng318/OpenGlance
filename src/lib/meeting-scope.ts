import type { ActionBoard } from './series-actions';
import { searchNotes, type Evidence } from './series-api.ts';

// Require a meeting reference so deadlines and other dates remain searchable as text.
const latest = /\b(?:last|latest|most recent) meeting\b|(?:上次|上一次|最近一次)(?:的)?会议/iu;
const lastWeek = /\b(?:last week(?:['’]s)? meetings?|meetings? (?:from )?last week)\b|上周(?:的)?会议/iu;
const dated = /\bmeetings?(?:\s+on\s+|\s*[:：]\s*|\s+)(\d{4}-\d{1,2}-\d{1,2})(?!\d)|(\d{4}(?:-\d{1,2}-\d{1,2}|年\d{1,2}月\d{1,2}日))\s*的?会议/iu;

function localDay(date: Date) {
  return date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate();
}

function parse(text: string, now: Date) {
  const date = dated.exec(text);
  if (date) {
    const [year, month, day] = (date[1] || date[2]).split(/\D/u).map(Number);
    return { rest: text.replace(date[0], ' '), matches: (d: Date) => localDay(d) === year * 10000 + month * 100 + day };
  }
  if (lastWeek.test(text)) {
    const monday = new Date(now);
    monday.setDate(now.getDate() - (now.getDay() + 6) % 7);
    const end = localDay(monday);
    monday.setDate(monday.getDate() - 7);
    const start = localDay(monday);
    return { rest: text.replace(lastWeek, ' '), matches: (d: Date) => localDay(d) >= start && localDay(d) < end };
  }
  if (latest.test(text)) {
    return { rest: text.replace(latest, ' '), matches: (_: Date, last: boolean) => last };
  }
}

const statusFilter = /^(?:status|状态)\s*[:：]\s*(open|current|conflicting|待办|决定|分歧)(?=\s|$)\s*/iu;
const categories = {
  open:'open', current:'current', conflicting:'conflicting',
  待办:'open', 决定:'current', 分歧:'conflicting',
} as const;

function byStatus(text: string, ask: boolean) {
  const value = text.trim();
  const explicit = statusFilter.exec(value);
  if (explicit) {
    const name = explicit[1].toLowerCase() as keyof typeof categories;
    return { status:categories[name], rest:value.slice(explicit[0].length) };
  }
  if (!ask) return;
  // Only treat a whole request as a status filter. Keep words like "open source" literal.
  const subject = value.replace(/[?？。!！.]+$/u, '').trim()
    .replace(/\s+(?:in|from|at)(?: the)?$/iu, '').replace(/^的/u, '')
    .replace(/^(?:what (?:are|is)|what['’]s|list|show(?: me)?) (?:the |our )?|^(?:现在)?(?:还)?(?:有哪些|有什么|列出|查看)/iu, '');
  if (/^(?:still open|(?:open|outstanding) (?:tasks|actions|commitments|action items)|待办(?:事项)?|未完成的任务)$/iu.test(subject)) {
    return {status:'open' as const, rest:''};
  }
  if (/^(?:(?:current|confirmed) decisions|当前(?:的)?决定|已确认的决定)$/iu.test(subject)) {
    return {status:'current' as const, rest:''};
  }
  if (/^(?:(?:unresolved )?(?:conflicts|disagreements)|(?:未解决的)?分歧)$/iu.test(subject)) {
    return {status:'conflicting' as const, rest:''};
  }
}

// Search actions locally. The question is never interpreted as a request for private fields.
function actionFilter(text: string, board: ActionBoard | undefined, now: Date) {
  let rest = text.trim();
  const owner = /^(?:owner|负责人)\s*[:：]\s*(?:"([^"]+)"|([^\s"]+))(?=\s|$)/iu;
  const state = /^(?:status|状态)\s*[:：]\s*(blocked|overdue|受阻|逾期)(?=\s|$)/iu;
  const linked = new Map<string, Set<string>>();
  let name: string | undefined, blocked = false, overdue = false;
  while (rest) {
    const person = owner.exec(rest);
    const match = state.exec(rest);
    if (person && name === undefined) name = (person[1] ?? person[2]).trim().toLowerCase();
    else if (match && /^(blocked|受阻)$/iu.test(match[1])) blocked = true;
    else if (match) overdue = true;
    else break;
    rest = rest.slice((person ?? match)![0].length).trimStart();
  }
  if (name === undefined && !blocked && !overdue) return;
  const today = localDay(now);
  for (const action of Object.values(board?.actions ?? {})) {
    if (action.needsRelink || action.status === 'closed' || (blocked && action.status !== 'blocked')) continue;
    if (name !== undefined && (!name || action.owner?.trim().toLowerCase() !== name)) continue;
    if (overdue && (!action.due || Number(action.due.replaceAll('-', '')) >= today)) continue;
    for (const key of action.keys) {
      const ids = linked.get(key) ?? new Set<string>();
      for (const id of action.coveredSources[key] ?? []) ids.add(id);
      linked.set(key, ids);
    }
  }
  return {linked, rest};
}

export function scopedSearch(data: Evidence, filter: string, question: string, now = new Date(), board?: ActionBoard) {
  const search = parse(filter, now);
  const ask = parse(question, now);
  const searchText = search?.rest ?? filter;
  const askText = ask?.rest ?? question;
  const action = actionFilter(searchText, board?.evidenceRevision === data.revision ? board : undefined, now);
  const requested = byStatus(action?.rest ?? searchText, false);
  const intent = byStatus(askText, true);
  const status = action ? 'open' : requested?.status ?? intent?.status;
  const last = data.sources.length - 1;
  const meetings = search || ask ? data.sources.flatMap((s, i) => {
    if (s.status !== 'ready' || !s.startedAt) return [];
    const d = new Date(s.startedAt);
    if (!Number.isFinite(d.getTime())) return [];
    // A pending last meeting must not select an older one.
    if (search && !search.matches(d, i === last)) return [];
    if (ask && !ask.matches(d, i === last)) return [];
    return [i + 1];
  }) : undefined;
  const ids = meetings && new Set(meetings.map(n => data.sources[n - 1].sessionId));
  filter = requested?.rest ?? action?.rest ?? searchText;
  const edition = data.approved;
  const approved = status && new Set(data.sources.filter(s =>
    s.status === 'ready' && edition?.sourceIds.includes(s.sessionId)).map(s => s.sessionId));
  const matches = searchNotes(data, filter).flatMap(row => {
    if (!status && !ids) return [row];
    if (status && (row.file || row.label !== status || (intent && intent.status !== status) ||
      edition?.comparisons?.[row.key]?.mode === 'merged')) return [];
    const sources = row.sources.filter(id => {
      if (ids && !ids.has(id)) return false;
      if (action && (!board?.revision || (requested && requested.status !== 'open') || !action.linked.get(row.key)?.has(id))) return false;
      if (!status) return true;
      if (!edition || !approved?.has(id) || edition.deferred?.[row.key]?.includes(id)) return false;
      return status !== 'open' || edition.openSources[row.key]?.includes(id);
    });
    return sources.length ? [{ ...row, sources }] : [];
  });
  const topic = intent?.rest ?? (ask ? askText.replace(/\bdecide(?:d)?\b/gi, 'decision') : askText);
  const summary = intent ? !topic : !!ask && /^(?:summari[sz]e(?: the)?|what (?:happened|did we discuss) (?:in|at)(?: the)?|(?:请)?(?:总结|回顾)(?:一下)?|(?:都)?(?:讨论|说|讲)了什么)?$/iu
    .test(topic.replace(/[?？。!！]/gu, '').trim());
  return { matches, filter, question: topic, meetings, status, summary, actionRevision:action && board?.revision };
}
