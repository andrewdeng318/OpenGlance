import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { openStore } from '../companion/store.mjs';
import { server } from '../companion/server.mjs';
import { connect, run, stage } from '../companion/client.mjs';

async function setup(t) {
  const dir = mkdtempSync(join(tmpdir(), 'selected-sync-'));
  const file = name => join(dir, name);
  const store = openStore(file('sync.db'));
  t.after(() => { store.close(); rmSync(dir, { recursive: true, force: true }); });
  // An ephemeral certificate for this listener only. No trust store changes.
  writeFileSync(file('test.cnf'), [
    '[req]', 'distinguished_name=dn', 'x509_extensions=san', '[dn]', '[san]', 'subjectAltName=IP:127.0.0.1',
  ].join('\n'));
  execFileSync('openssl', ['req', '-newkey', 'rsa:2048', '-config', file('test.cnf'),
    '-x509', '-nodes', '-days', '1', '-subj', '/CN=127.0.0.1',
    '-keyout', file('key'), '-out', file('cert')], { stdio: 'ignore' });
  const cert = readFileSync(file('cert'));
  const listener = server(store, { cert, key: readFileSync(file('key')) });
  listener.listen(0, '127.0.0.1');
  await once(listener, 'listening');
  t.after(() => listener.close());
  function enroll(account, device) {
    const token = randomBytes(32).toString('hex');
    store.enroll(account, device, token);
    return connect('https://127.0.0.1:' + listener.address().port, token, cert);
  }
  const desktop = enroll('casey', 'desktop');
  const laptop = enroll('casey', 'laptop');
  const partner = enroll('river', 'desktop');
  return { file, desktop, laptop, partner };
}

async function confirm(client, ...args) {
  const { confirm } = await run(client, args);
  assert.ok(confirm);
  return run(client, args, confirm);
}

const brief = text => stage('project', { apiVersion: 1, project: 'north', revision: 'v1', text });

test('a selected review round-trips over TLS, preserving offline edits on conflict and deletion', async t => {
  const { file, desktop, laptop } = await setup(t);
  const selection = stage('meeting', { sessionId: 'sample', revision: 'v1', summary: 'Review the May plan',
    followups: ['private'], audio: 'excluded', credentials: 'excluded', segments: ['excluded'] });
  writeFileSync(file('meeting'), JSON.stringify(selection));
  const push = ['push', file('meeting')];
  const { preview, confirm: first } = await run(desktop, push);
  assert.doesNotMatch(JSON.stringify(preview), /private|excluded|sample/);
  assert.equal((await run(desktop, ['list'])).notes.length, 0);
  writeFileSync(file('meeting'), JSON.stringify({ ...selection, text: 'June plan' }));
  assert.ok((await run(desktop, push, first)).preview);
  const { id } = await confirm(desktop, ...push);
  await run(laptop, ['pull', id, file('offline')]);
  const copy = JSON.parse(readFileSync(file('offline')));
  assert.equal(copy.text, 'June plan');
  assert.equal((await run(laptop, ['devices'])).devices.filter(d => d.synced).length, 2);
  const edit = { op:'push', id, kind:'meeting', text:'Desktop edit', revision:1 };
  await desktop.call(edit);
  writeFileSync(file('offline'), JSON.stringify({ ...copy, text: 'Laptop edit' }));
  await assert.rejects(run(laptop, ['push', file('offline')]), /conflict/);
  await assert.rejects(laptop.call({ ...edit, text: 'Laptop edit' }), /conflict/);
  assert.match(readFileSync(file('offline'), 'utf8'), /Laptop edit/);
  assert.equal((await desktop.call({ op:'pull', id })).text, 'Desktop edit');
  await confirm(desktop, 'delete', id);
  await assert.rejects(laptop.call({ ...edit, revision:0 }), /deleted/);
  await confirm(desktop, 'revoke', 'laptop');
  await assert.rejects(laptop.call({ op:'list' }), /unauthorized/);
  assert.throws(() => brief('Bearer ' + randomBytes(32).toString('hex')), /sensitive/);
});

test('only the reviewed project is visible, with viewer, editor and revocation enforced on every request', async t => {
  const { file, desktop, partner } = await setup(t);
  const north = brief('Publish the updated schedule');
  const south = brief('Private project');
  for (const note of [north, south]) {
    writeFileSync(file(note.id), JSON.stringify(note));
    await confirm(desktop, 'push', file(note.id));
  }
  const id = north.id;
  const edit = { op:'push', id, kind:'project', text:'New schedule', revision:2 };
  const args = ['share', id, 'river', 'viewer'];
  const { preview, confirm: pin } = await run(desktop, args);
  assert.equal(preview.text, north.text);
  assert.equal(preview.role, 'viewer');
  assert.ok((await run(desktop, ['share', id, 'river', 'editor'], pin)).preview);
  assert.equal((await partner.call({ op:'list' })).notes.length, 0);
  await run(desktop, args, pin);
  assert.deepEqual((await partner.call({ op:'list' })).notes.map(n => n.id), [id]);
  await assert.rejects(partner.call({ op:'pull', id:south.id }), /unavailable/);
  await assert.rejects(partner.call(edit), /forbidden/);
  await confirm(desktop, 'share', id, 'river', 'editor');
  await partner.call({ ...edit, revision:3 });
  assert.equal((await desktop.call({ op:'pull', id })).text, edit.text);
  await assert.rejects(partner.call({ op:'delete', id, revision:4 }), /forbidden/);
  await confirm(desktop, 'share', id, 'river', 'remove');
  await assert.rejects(partner.call({ op:'pull', id }), /unavailable/);
  await assert.rejects(partner.call({ ...edit, revision:5 }), /unavailable/);
});
