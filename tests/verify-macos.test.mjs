import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { checkMetadata, verify } from '../scripts/verify-macos.mjs';

test('the download must match the expected identity, version and CPU slices', () => {
  const info = { CFBundleIdentifier:'org.openglance.desktop', CFBundleExecutable:'openglance',
    CFBundleShortVersionString:'1.2.3', LSMinimumSystemVersion:'13.0' };
  checkMetadata(info, '1.2.3', 'x86_64 arm64\n', 'universal');
  assert.throws(() => checkMetadata(info, '1.2.4', 'arm64', 'arm64'), /version/);
  assert.throws(() => checkMetadata(info, '1.2.3', 'arm64', 'universal'), /architectures/);
  assert.throws(() => checkMetadata({ ...info, CFBundleIdentifier:'sample' }, '1.2.3', 'arm64', 'arm64'), /identity/);
});

test('macOS rejects mismatched and unsigned downloads before mounting', { skip: process.platform !== 'darwin' }, async t => {
  const dir = mkdtempSync(join(tmpdir(), 'verify-download-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, 'example.dmg');
  const sample = 'unsigned fixture';
  writeFileSync(file, sample);
  const check = sha => verify([file, sha, 'SAMPLE1234', '1.2.3', 'arm64']);
  await assert.rejects(check('0'.repeat(64)), /Checksum mismatch/);
  await assert.rejects(check(createHash('sha256').update(sample).digest('hex')), /codesign failed/);
  assert.equal(readFileSync(file, 'utf8'), sample);
});
