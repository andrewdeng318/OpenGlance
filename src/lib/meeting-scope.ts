import { actionEvidence, type ActionBoard } from './series-actions.ts';
import { searchNotes, type Evidence } from './series-api.ts';

// Require a meeting reference so deadlines and other dates remain searchable as text.
const latest = /\b(?:last|latest|most recent) meeting\b|(?:上次|上一次|最近一次)(?:的)?会议/iu;
const lastWeek = /\b(?:last week(?:['’]s)? meetings?|meetings? (?:from )?last week)\b|上周(?:的)?会议/iu;
const dated = /\bmeetings?(?:\s+on\s+|\s*[:：]\s*|\s+)(\d{4}-\d{1,2}-\d{1,2})(?!\d)|(\d{4}(?:-\d{1,2}-\d{1,2}|年\d{1,2}月\d{1,2}日))\s*的?会议/iu;

function localDay(date: Date) {
  return date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate();
}

function localWeek(now: Date, offset: number) {
  const date = new Date(now);
  date.setDate(date.getDate() - (date.getDay() + 6) % 7 + 7 * offset);
  const monday = localDay(date);
  date.setDate(date.getDate() + 6);
  const sunday = localDay(date);
  return (day: number) => day >= monday && day <= sunday;
}

function parse(text: string, now: Date) {
  const date = dated.exec(text);
  if (date) {
    const [year, month, day] = (date[1] || date[2]).split(/\D/u).map(Number);
    return { rest: text.replace(date[0], ' '), matches: (d: Date) => localDay(d) === year * 10000 + month * 100 + day };
  }
  if (lastWeek.test(text)) {
    const previous = localWeek(now, -1);
    return { rest: text.replace(lastWeek, ' '), matches: (d: Date) => previous(localDay(d)) };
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
  if (/^(?:status|状态)\s*[:：]\s*(?:done|completed|已完成)$/iu.test(value)) {
    return {status:'open' as const, rest:'', completed:true};
  }
  // Only treat a whole request as a status filter. Keep words like "open source" literal.
  const subject = value.replace(/[?？。!！.]+$/u, '').trim()
    .replace(/\s+(?:in|from|at)(?: the)?$/iu, '').replace(/^的/u, '')
    .replace(/^(?:what (?:are|is)|what['’]s|list|show(?: me)?) (?:the |our )?|^(?:现在)?(?:还)?(?:有哪些|有什么|列出|查看)/iu, '');
  const work = subject
    .replace(/^(?:which|what) (?:tasks|actions|commitments|action items) (?:are )?|^哪些/iu, '')
    .replace(/ (?:tasks|actions|commitments|action items)$|^(?:任务|待办|行动项|承诺)/iu, '')
    .replace(/^(未跟踪|未分配|受阻|逾期)的?(?:任务|待办|行动项|承诺)$/u, '$1');
  if (/^(?:untracked|还没建任务|未跟踪|还没跟踪)$/iu.test(work)) {
    return {status:'open' as const, rest:'', condition:'untracked'};
  }
  if (/^(?:have no owner|need an owner|unassigned|没人负责|没有负责人|未分配)$/iu.test(work)) {
    return {status:'open' as const, rest:'', condition:'unassigned'};
  }
  if (/^(?:blocked|受阻了?)$/iu.test(work)) {
    return {status:'open' as const, rest:'', condition:'blocked'};
  }
  if (/^(?:overdue|逾期了?)$/iu.test(work)) {
    return {status:'open' as const, rest:'', condition:'overdue'};
  }
  const due = /^(?:(?:which|what) (?:tasks|actions|commitments|action items) are )?due (today|tomorrow|this week|next week)$/iu.exec(subject)
    ?? /^(今天|明天|本周|这周|下周)(?:有哪些|有什么|哪些)?(?:任务|待办|行动项)?(?:到期|截止)(?:的(?:任务|待办|行动项))?$/u.exec(subject);
  const finished = /^(?:what (?:did we (?:finish|complete)|have we (?:finished|completed))|(?:which (?:tasks|actions|commitments) (?:were|are) )?(?:done|completed|finished)(?: tasks| actions| commitments)?)(?: (today|yesterday|this week|last week))?$/iu.exec(subject)
    ?? /^(今天|昨天|本周|这周|上周)?(?:(?:有哪些|哪些|有什么)?已完成的(?:任务|待办|行动项)|(?:我们)?完成了(?:什么|哪些(?:任务|待办|行动项)))$/u.exec(subject);
  if (finished) return {status:'open' as const, rest:'', completed:true, finishedOn:finished[1]};
  if (due) return {status:'open' as const, rest:'', due:due[1]};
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

// Compare saved calendar dates without converting a deadline into a UTC timestamp.
function calendarDate(value: string, now: Date) {
  if (/^(?:last[- ]week|上周)$/iu.test(value)) return localWeek(now, -1);
  if (/^(?:this[- ]week|本周|这周)$/iu.test(value)) return localWeek(now, 0);
  if (/^(?:next[- ]week|下周)$/iu.test(value)) return localWeek(now, 1);
  const date = new Date(now);
  if (/^(?:tomorrow|明天)$/iu.test(value)) date.setDate(date.getDate() + 1);
  if (/^(?:yesterday|昨天)$/iu.test(value)) date.setDate(date.getDate() - 1);
  const day = /^\d/u.test(value) ? Number(value.replaceAll('-', '')) : localDay(date);
  return (due: number) => due === day;
}

// Both date filters use local calendar days. Neither changes the meeting date.
function actionFilter(text: string, data: Evidence, board: ActionBoard | undefined, now: Date, intent: ReturnType<typeof byStatus>) {
  let rest = text.trim();
  const owner = /^(?:owner|负责人)\s*[:：]\s*(?:"([^"]+)"|([^\s"]+))(?=\s|$)/iu;
  const state = /^(?:status|状态)\s*[:：]\s*(blocked|overdue|done|completed|untracked|unassigned|受阻|逾期|已完成|未跟踪|未分配)(?=\s|$)/iu;
  const due = /^(?:due|截止|到期)\s*[:：]\s*(today|tomorrow|this[- ]week|next[- ]week|今天|明天|本周|这周|下周|\d{4}-\d{2}-\d{2})(?=\s|$)/iu;
  const finished = /^(?:completed|完成)\s*[:：]\s*(today|yesterday|this[- ]week|last[- ]week|今天|昨天|本周|这周|上周|\d{4}-\d{2}-\d{2})(?=\s|$)/iu;
  const deadlines = intent?.due ? [calendarDate(intent.due, now)] : [];
  const completions = intent?.finishedOn ? [calendarDate(intent.finishedOn, now)] : [];
  let completed = !!intent?.completed;
  const linked = new Map<string, Set<string>>();
  let name: string | undefined;
  let blocked = intent?.condition === 'blocked', overdue = intent?.condition === 'overdue';
  let untracked = intent?.condition === 'untracked', unassigned = intent?.condition === 'unassigned';
  while (rest) {
    const person = owner.exec(rest);
    const match = state.exec(rest);
    const date = due.exec(rest);
    const end = finished.exec(rest);
    if (person && name === undefined) name = (person[1] ?? person[2]).trim().toLowerCase();
    else if (match && /^(blocked|受阻)$/iu.test(match[1])) blocked = true;
    else if (match && /^(overdue|逾期)$/iu.test(match[1])) overdue = true;
    else if (match && /^(untracked|未跟踪)$/iu.test(match[1])) untracked = true;
    else if (match && /^(unassigned|未分配)$/iu.test(match[1])) unassigned = true;
    else if (match) completed = true;
    else if (date) deadlines.push(calendarDate(date[1], now));
    else if (end) completions.push(calendarDate(end[1], now));
    else break;
    rest = rest.slice((person ?? match ?? date ?? end)![0].length).trimStart();
  }
  if (completions.length) completed = true;
  if (untracked) {
    if (board?.revision && !completed && name === undefined && !blocked && !overdue && !unassigned && !deadlines.length) {
      for (const row of actionEvidence(data, board)) linked.set(row.key, new Set(row.sources));
    }
    return {linked, rest, completed};
  }
  if (!completed && name === undefined && !blocked && !overdue && !unassigned && !deadlines.length) return;
  if (completed && (blocked || overdue || unassigned || deadlines.length || (intent && !intent.completed))) {
    return {linked, rest, completed};
  }
  const today = localDay(now);
  for (const action of Object.values(board?.actions ?? {})) {
    if (action.needsRelink || (action.status === 'closed') !== completed || (blocked && action.status !== 'blocked')) continue;
    if (unassigned && action.owner?.trim()) continue;
    if (name !== undefined && (!name || action.owner?.trim().toLowerCase() !== name)) continue;
    if (completions.length) {
      // Older local boards have no completion date. Never substitute a deadline.
      if (!('completedOn' in action) || typeof action.completedOn !== 'string') continue;
      const day = Number(action.completedOn.replaceAll('-', ''));
      if (!completions.every(matches => matches(day))) continue;
    }
    if (overdue || deadlines.length) {
      if (!action.due) continue;
      const day = Number(action.due.replaceAll('-', ''));
      if ((overdue && day >= today) || !deadlines.every(matches => matches(day))) continue;
    }
    for (const key of action.keys) {
      const ids = linked.get(key) ?? new Set<string>();
      for (const id of action.coveredSources[key] ?? []) ids.add(id);
      linked.set(key, ids);
    }
  }
  return {linked, rest, completed};
}

export function scopedSearch(data: Evidence, filter: string, question: string, now = new Date(), board?: ActionBoard) {
  const search = parse(filter, now);
  const ask = parse(question, now);
  const searchText = search?.rest ?? filter;
  const askText = ask?.rest ?? question;
  const intent = byStatus(askText, true);
  const action = actionFilter(searchText, data, board?.evidenceRevision === data.revision ? board : undefined, now, intent);
  const requested = byStatus(action?.rest ?? searchText, false);
  const completed = !!action?.completed;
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
      if (action && (!board?.revision || (requested && (completed || requested.status !== 'open')) || !action.linked.get(row.key)?.has(id))) return false;
      if (!status) return true;
      if (!edition || !approved?.has(id) || edition.deferred?.[row.key]?.includes(id)) return false;
      if (completed) return data.closedSources[row.key]?.includes(id);
      return status !== 'open' || edition.openSources[row.key]?.includes(id);
    });
    return sources.length ? [{ ...row, sources }] : [];
  });
  const topic = intent?.rest ?? (ask ? askText.replace(/\bdecide(?:d)?\b/gi, 'decision') : askText);
  const summary = intent ? !topic : !!ask && /^(?:summari[sz]e(?: the)?|what (?:happened|did we discuss) (?:in|at)(?: the)?|(?:请)?(?:总结|回顾)(?:一下)?|(?:都)?(?:讨论|说|讲)了什么)?$/iu
    .test(topic.replace(/[?？。!！]/gu, '').trim());
  return { matches, filter, question: topic, meetings, status, completed, summary, actionRevision:action && board?.revision };
}
