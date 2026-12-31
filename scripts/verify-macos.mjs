// Check a final download with tools from the verifier's Mac. Never launch the candidate.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, copyFileSync, lstatSync, mkdirSync, mkdtempSync, realpathSync, rmdirSync, unlinkSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';

const identifier = 'org.openglance.desktop';
const slices = new Map([['arm64', ['arm64']], ['x86_64', ['x86_64']], ['universal', ['arm64', 'x86_64']]]);

function check(ok, message) {
  if (!ok) throw new Error(message);
}

function tool(name, args, input) {
  const path = name === 'spctl' ? '/usr/sbin/spctl' : '/usr/bin/' + name;
  const result = spawnSync(path, args, { input, encoding: 'utf8', timeout: 120000 });
  check(result.status === 0, name + ' failed during ' + args[0] + '. Check the candidate and local tools.');
  return result;
}

function plist(path, input) {
  return JSON.parse(tool('plutil', ['-convert', 'json', '-o', '-', '--', path], input).stdout);
}

export function checkMetadata(info, version, architectures, target) {
  check(info.CFBundleIdentifier === identifier && info.CFBundleExecutable === 'openglance', 'Unexpected app identity');
  check(info.CFBundleShortVersionString === version, 'Unexpected app version');
  check(info.LSMinimumSystemVersion === '13.0', 'Review the minimum macOS version');
  check(isDeepStrictEqual(architectures.trim().split(/\s+/).sort(), slices.get(target)), 'Unexpected architectures');
}

function verifyApp(app, team, version, target, requirement) {
  const root = realpathSync(app);
  check(root === join(realpathSync(join(app, '..')), 'OpenGlance.app'), 'Unexpected bundle link');
  const executable = join(app, 'Contents/MacOS/openglance');
  check(realpathSync(executable) === join(root, 'Contents/MacOS/openglance'), 'Unexpected executable link');
  tool('codesign', ['--verify', '--strict', '--deep', '--all-architectures', app]);
  tool('codesign', ['--verify', '--strict', '-R=' + requirement + ' and identifier "' + identifier + '"', app]);
  const info = plist(join(app, 'Contents/Info.plist'));
  checkMetadata(info, version, tool('lipo', ['-archs', executable]).stdout, target);
  const expected = plist(fileURLToPath(new URL('../src-tauri/entitlements.plist', import.meta.url)));
  for (const arch of slices.get(target)) {
    const display = ['--display', '--architecture', arch];
    const details = tool('codesign', [...display, '--verbose=4', app]).stderr;
    check(/^CodeDirectory .*flags=.*\bruntime\b/m.test(details), 'Hardened runtime missing');
    const signed = plist('-', tool('codesign', [...display, '--entitlements', '-', app]).stdout);
    for (const [key, value] of Object.entries({
      'com.apple.developer.team-identifier': team,
      'com.apple.application-identifier': team + '.' + identifier,
    })) {
      if (key in signed) check(signed[key] === value, 'Unexpected application team');
      delete signed[key];
    }
    check(isDeepStrictEqual(signed, expected), 'Signed entitlements differ from the reviewed source');
  }
  tool('spctl', ['--assess', '--type', 'execute', '--verbose=4', app]);
}

export async function sha256(path) {
  check(lstatSync(path).isFile(), 'Expected a regular disk image');
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(path)) hash.update(bytes);
  return hash.digest('hex');
}

export async function verify([path, sha, team, version, target]) {
  check(process.platform === 'darwin', 'Use a macOS verification host');
  check(path?.endsWith('.dmg') && /^[a-f0-9]{64}$/.test(sha) && /^[A-Z0-9]{10}$/.test(team)
    && /^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(version) && slices.has(target),
    'Usage: node scripts/verify-macos.mjs FILE.dmg SHA256 TEAM_ID VERSION arm64|x86_64|universal');
  check(lstatSync(path).isFile(), 'Expected a regular disk image');
  const dir = mkdtempSync(join(tmpdir(), 'og-verify-'));
  const image = join(dir, 'candidate.dmg');
  const mount = join(dir, 'volume');
  const requirement = 'anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists'
    + ' and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "' + team + '"';
  try {
    copyFileSync(path, image);
    check(await sha256(image) === sha, 'Checksum mismatch');
    tool('codesign', ['--verify', '--strict', '-R=' + requirement, image]);
    tool('xcrun', ['stapler', 'validate', image]);
    tool('spctl', ['--assess', '--type', 'open', '--context', 'context:primary-signature', image]);
    mkdirSync(mount, { mode: 0o700 });
    tool('hdiutil', ['attach', '-readonly', '-nobrowse', '-noautoopen', '-mountpoint', mount, image]);
    try {
      verifyApp(join(mount, 'OpenGlance.app'), team, version, target, requirement);
    } finally {
      tool('hdiutil', ['detach', mount]);
    }
  } finally {
    // Never recurse into a mount point even if detachment failed.
    try { unlinkSync(image); } catch (error) { if (error.code !== 'ENOENT') throw error; }
    try { rmdirSync(mount); } catch (error) { if (error.code !== 'ENOENT') throw error; }
    rmdirSync(dir);
  }
  return { identifier, team, version, target, sha256: sha, minimumMacOS: '13.0' };
}

if (import.meta.main) {
  try {
    console.log(JSON.stringify(await verify(process.argv.slice(2)), null, 2));
  } catch (error) {
    console.error('Verification stopped.', error.message);
    process.exitCode = 1;
  }
}
