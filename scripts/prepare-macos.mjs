// Maintainer workflow for trusted build outputs. Download verification still needs a trusted digest.
import { mkdirSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { sha256, verify } from './verify-macos.mjs';

const names = new Map([
  ['arm64', 'Apple silicon'],
  ['x86_64', 'Intel'],
  ['universal', 'Apple silicon and Intel'],
]);

export function releaseFiles(images) {
  const { version, minimumMacOS, team } = images[0];
  const checksums = images.map(({ name, sha256 }) => sha256 + '  ' + name);
  const notes = [
    '## OpenGlance ' + version + ' for macOS', '',
    'Requires macOS ' + minimumMacOS + ' or later. Developer ID team ' + team + '.', '',
    ...images.map(({ name, target }) => '- ' + names.get(target) + ' (' + target + ') — `' + name + '`'),
    '', '### Install or update manually', '',
    '1. Choose the disk image for your Mac. Compare its SHA-256 digest with the matching entry in `SHA256SUMS` and verify the publisher before opening it.',
    '2. To cancel, eject the disk image before replacing the app. To update, finish any recording, quit OpenGlance and keep a private backup of your data and prior verified installer.',
    '3. Copy OpenGlance to Applications. Check the version, settings and existing meetings before recording again.',
    '', '### Roll back', '',
    'Quit OpenGlance. Check the release-specific data compatibility notes before restoring the previous verified app. Keep your current data and backup separate. Do not delete the meeting library or reset permissions.',
  ];
  return { sums: checksums.join('\n') + '\n', notes: notes.join('\n') + '\n' };
}

export async function prepare([output, team, version, ...pairs]) {
  if (!output || !pairs.length || pairs.length % 2) {
    throw new Error('Usage: node scripts/prepare-macos.mjs NEW_DIR TEAM_ID VERSION TARGET FILE.dmg [TARGET FILE.dmg ...]');
  }
  const images = [];
  for (let i = 0; i < pairs.length; i += 2) {
    const target = pairs[i];
    const path = pairs[i + 1];
    const name = basename(path);
    if (!names.has(target) || !/^[A-Za-z0-9][A-Za-z0-9._-]*\.dmg$/.test(name)
      || images.some(item => item.name.toLowerCase() === name.toLowerCase() || item.target === target)) {
      throw new Error('Use a distinct architecture and unique, plain DMG filename for each build');
    }
    const result = await verify([path, await sha256(path), team, version, target]);
    images.push({ name, ...result });
  }
  const { sums, notes } = releaseFiles(images);
  mkdirSync(output, { mode: 0o700 });
  const options = { mode: 0o600, flag: 'wx' };
  writeFileSync(join(output, 'SHA256SUMS'), sums, options);
  writeFileSync(join(output, 'downloads.md'), notes, options);
}

if (import.meta.main) {
  try {
    await prepare(process.argv.slice(2));
    console.log('Prepared SHA256SUMS and downloads.md for review.');
  } catch (error) {
    console.error('Preparation stopped.', error.message);
    process.exitCode = 1;
  }
}
