import type { Book } from './series-api';

// Match the active title locally. Avoid guessing between customers or expanding acronyms.
const normalize = (s: string) => s.normalize('NFKC').trim().replace(/\s+/g, ' ').toLowerCase();

function containsProject(text: string, part: string) {
  if (!part) return false;
  if (text === part) return true;
  if (Array.from(part).length < 2) return false;
  const token = /[\p{Script=Latin}\d_]/u;
  for (let i = text.indexOf(part); i !== -1; i = text.indexOf(part, i + 1)) {
    if (token.test(part[0]) && token.test(text[i - 1] ?? '')) continue;
    if (token.test(part.at(-1)!) && token.test(text[i + part.length] ?? '')) continue;
    return true;
  }
  return false;
}

// Build once per selection dialog. Keep only the lookup keys and current projects.
// A title shared across customers must preserve every candidate.
export function indexProjects({revision, series, members, titles}: Book) {
  const byTitle = new Map<string, Set<string>>();
  for (const [session, saved] of Object.entries(titles)) {
    const id = members[session];
    const key = normalize(saved);
    if (!id || !series[id] || !key) continue;
    const linked = byTitle.get(key) ?? new Set<string>();
    linked.add(id);
    byTitle.set(key, linked);
  }
  return {revision, series, byTitle};
}

export function projectCandidates(title: string, projects: Record<string, string>, byTitle?: Map<string, Set<string>>) {
  const text = normalize(title);
  if (!text) return [];
  const linked = byTitle?.get(text);
  return Object.entries(projects).flatMap(([id, name]) => {
    const part = normalize(name);
    const direct = containsProject(text, part);
    if (!direct && !linked?.has(id)) return [];
    return [{ id, name, exact: text === part, previous: !direct }];
  });
}

export function projectMatch(title: string, projects: Record<string, string>) {
  const hits = projectCandidates(title, projects);
  if (hits.length === 1) return { id: hits[0].id, name: hits[0].name };
}
