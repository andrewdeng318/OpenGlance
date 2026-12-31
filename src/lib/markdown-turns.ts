import { esc } from './dom.ts';
import type { TranscriptSegment } from './types';

// Keep the original archive visible as plain text. Only backend-identified turns get a jump target.
export function markdownWithAnchors(raw: string, turns: TranscriptSegment[] = []): string {
  if (!turns.length) return esc(raw);
  const numbers = new Map(turns.map((turn, i) => [Number(turn.segmentId.split(':')[1]), i + 1]));
  return raw.split('\n').map((line, i) => {
    const number = numbers.get(i);
    return number ? `<span id="speech-${number}" tabindex="-1">${esc(line)}</span>` : esc(line);
  }).join('\n');
}
