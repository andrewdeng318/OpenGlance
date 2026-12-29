import type { ContextPack } from './types';

// Match the native estimate, including separators. Assembly enforces the limit again.
export function materialSize(parts: Pick<ContextPack, 'content'>[], brief?: string) {
  const bodies = parts.map(p => p.content);
  if (brief) bodies.push(brief);
  const text = bodies.join('\n\n---\n\n').replace(/\s/gu, '');
  const other = text.replace(/[\u2e80-\u9fff\uf900-\ufaff\uff00-\uffef\uac00-\ud7af]/gu, '');
  const tokens = text.length - other.length + Math.ceil(Array.from(other).length / 4);
  return { count:bodies.length, tokens, over:tokens > 4000 || bodies.length > 12 };
}
