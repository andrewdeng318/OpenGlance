import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';

const root = path.resolve(import.meta.dirname, '..');

test('draft gap labels stay aligned across Rust enum, TS types, and EN/ZH dictionaries', () => {
  const rust = fs.readFileSync(path.join(root, 'src-tauri/src/drafts.rs'), 'utf8');
  const types = fs.readFileSync(path.join(root, 'src/lib/types.ts'), 'utf8');
  const i18n = fs.readFileSync(path.join(root, 'src/lib/i18n.ts'), 'utf8');

  const expectedGaps = [
    'interrupted',
    'audio_not_retained',
    'transcripts_omitted',
    'answers_omitted',
    'snapshots_omitted',
    'snapshot_images_omitted',
    'transcription_timeout',
  ];

  for (const gap of expectedGaps) {
    assert.match(types, new RegExp(`'${gap}'`), `missing TS DraftGap '${gap}'`);
    const matches = i18n.match(new RegExp(`\\b${gap}:`, 'g')) ?? [];
    assert.equal(matches.length, 2, `expected EN and ZH labels for '${gap}', got ${matches.length}`);
  }
  assert.match(rust, /atomic_write_private/);
  assert.match(rust, /effective\.mirror_folder = None/);
  assert.match(rust, /should_checkpoint/);
});
