// Match the active title locally. Avoid guessing between customers or expanding acronyms.
const normalize = (s: string) => s.normalize('NFKC').trim().replace(/\s+/g, ' ').toLowerCase();

export function projectCandidates(title: string, projects: Record<string, string>) {
  const text = normalize(title);
  if (!text) return [];
  return Object.entries(projects).filter(([, name]) => {
    const part = normalize(name);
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
  }).map(([id, name]) => ({ id, name, exact: text === normalize(name) }));
}

export function projectMatch(title: string, projects: Record<string, string>) {
  const hits = projectCandidates(title, projects);
  if (hits.length === 1) return { id: hits[0].id, name: hits[0].name };
}
