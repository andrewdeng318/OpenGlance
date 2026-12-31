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

export function scopedSearch(data: Evidence, filter: string, question: string, now = new Date()) {
  const search = parse(filter, now);
  const ask = parse(question, now);
  if (!search && !ask) return { matches: searchNotes(data, filter), filter, question };

  // The source list is chronological. A pending last meeting must not select an older one.
  const last = data.sources.length - 1;
  const meetings = data.sources.flatMap((s, i) => {
    if (s.status !== 'ready' || !s.startedAt) return [];
    const d = new Date(s.startedAt);
    if (!Number.isFinite(d.getTime())) return [];
    if (search && !search.matches(d, i === last)) return [];
    if (ask && !ask.matches(d, i === last)) return [];
    return [i + 1];
  });
  const ids = new Set(meetings.map(n => data.sources[n - 1].sessionId));
  filter = search?.rest ?? filter;
  const matches = searchNotes(data, filter).flatMap(row => {
    const sources = row.sources.filter(id => ids.has(id));
    return sources.length ? [{ ...row, sources }] : [];
  });
  const topic = (ask?.rest ?? question).replace(/\bdecide(?:d)?\b/gi, 'decision');
  const summary = !!ask && /^(?:summari[sz]e(?: the)?|what (?:happened|did we discuss) (?:in|at)(?: the)?|(?:请)?(?:总结|回顾)(?:一下)?|(?:都)?(?:讨论|说|讲)了什么)?$/iu
    .test(topic.replace(/[?？。!！]/gu, '').trim());
  return { matches, filter, question: topic, meetings, summary };
}
