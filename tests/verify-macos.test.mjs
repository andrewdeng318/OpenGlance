import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { prepare, releaseFiles } from '../scripts/prepare-macos.mjs';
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
  const output = join(dir, 'candidate');
  await assert.rejects(prepare([output, 'SAMPLE1234', '1.2.3', 'arm64', file]), /codesign failed/);
  assert.equal(existsSync(output), false);
  assert.equal(readFileSync(file, 'utf8'), sample);
});

test('release files list only the reviewed images and their matching checksums', () => {
  const mac = {team: 'SAMPLE1234', version: '1.2.3', minimumMacOS: '13.0'};
  const arm = {...mac, target: 'arm64', name: 'Mac-arm.dmg', sha256: 'a'.repeat(64)};
  const intel = {...mac, target: 'x86_64', name: 'Mac-intel.dmg', sha256: 'b'.repeat(64)};
  const {sums, notes} = releaseFiles([arm, intel]);
  assert.equal(sums, arm.sha256 + '  Mac-arm.dmg\n' + intel.sha256 + '  Mac-intel.dmg\n');
  assert.match(notes, /1\.2\.3 for macOS/);
  assert.match(notes, /Apple silicon .*Mac-arm\.dmg/);
  assert.match(notes, /Intel .*Mac-intel\.dmg/);
  assert.doesNotMatch(releaseFiles([arm]).notes, /Intel|universal/);
});
