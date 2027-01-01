// Tauri stamps the bundle type before packaging and restores the original file afterwards.
// Model the expected stamp in memory only. Neither executable is modified.
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const [build, installed] = process.argv.slice(2);
const expected = readFileSync(build);
const offset = expected.indexOf('__TAURI_BUNDLE_TYPE_VAR_UNK');
assert.ok(offset >= 0, 'Missing Tauri bundle marker in the development build');
expected.write('__TAURI_BUNDLE_TYPE_VAR_NSS', offset, 'ascii');
assert.ok(expected.equals(readFileSync(installed)), 'Installed executable differs from the NSIS build');
