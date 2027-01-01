import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';

const source = fs.readFileSync(new URL('../src/lib/chapters.ts', import.meta.url), 'utf8');
const rustSource = fs.readFileSync(new URL('../src-tauri/src/chapters.rs', import.meta.url), 'utf8');

test('chapters helper reuses jump-speech and stays separate from model calls', () => {
  assert.match(source, /data-action="jump-speech"/);
  assert.match(source, /invoke<Chapter\[\]>\('meeting_chapters'/);
  assert.doesNotMatch(source, /fetch\(|openai|anthropic|deepseek|qwen/i);
  assert.match(source, /resolveChapterRange/);
  assert.match(source, /validateChapterDraft/);
});

test('chapters backend validates bounds, persists privately, and supports rollback', () => {
  assert.match(rustSource, /atomic_write_private/);
  assert.match(rustSource, /pub fn remove_with/);
  assert.match(rustSource, /if start_idx > end_idx/);
  assert.match(rustSource, /require_main_window/);
  assert.match(rustSource, /MAX_CHAPTERS/);
});

test('Markdown jumps point to the original escaped lines and leave quoted speech alone', async () => {
  const { markdownWithAnchors } = await import('../src/lib/markdown-turns.ts');
  const raw = '## Transcript\n\n- **[microphone]** (10:01:02): A < B\n- **[system_audio]** (10:04:00): Budget\n\n## Answers\n- **[microphone]** (10:05:00): <img>';
  const html = markdownWithAnchors(raw, [{segmentId:'md:2:first'}, {segmentId:'md:3:second'}]);
  assert.match(html, /id="speech-1" tabindex="-1">- .*A &lt; B<\/span>/);
  assert.match(html, /id="speech-2" tabindex="-1">- .*Budget<\/span>/);
  assert.equal(html.replace(/<\/?span[^>]*>/g, ''), markdownWithAnchors(raw));
  assert.doesNotMatch(html, /speech-3|<img>/);
});
