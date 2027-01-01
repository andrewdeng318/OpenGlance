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

test('a single private Markdown note travels only between the owner’s devices', async t => {
  const { file, desktop, laptop, partner } = await setup(t);
  const source = file('private-project.md'), staged = file('selected.json'), copy = file('work.md');
  const text = '# Project plan\r\n\r\n- 确认里程碑\r\n';
  writeFileSync(source, text);
  execFileSync(process.execPath, ['companion/client.mjs', 'stage', 'note', staged, source]);
  const { preview, confirm: code } = await run(desktop, ['push', staged]);
  assert.equal(preview.text, text);
  assert.equal(preview.kind, 'note');
  assert.doesNotMatch(readFileSync(staged, 'utf8'), /private-project/);
  assert.equal((await run(laptop, ['list'])).notes.length, 0);
  const { id } = await run(desktop, ['push', staged], code);
  await run(laptop, ['checkout', id, copy]);
  assert.equal(readFileSync(copy, 'utf8'), text);
  writeFileSync(copy, text + '- Confirm scope');
  assert.equal((await run(laptop, ['status', copy])).notes[0].status, 'upload');
  await confirm(laptop, 'sync', copy);
  assert.equal((await desktop.call({ op: 'inspect', id })).text, text + '- Confirm scope');
  assert.equal(readFileSync(source, 'utf8'), text);
  await assert.rejects(run(desktop, ['share', id, 'river', 'viewer']), /project-role-required/);
  await assert.rejects(desktop.call({ op: 'share', id, revision: 2, member: 'river', role: 'viewer' }),
    { status: 400 });
  await assert.rejects(partner.call({ op: 'inspect', id }), /unavailable/);
});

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
  await assert.rejects(run(laptop, ['pull', id, file('meeting')]), { code: 'EEXIST' });
  assert.equal((await run(laptop, ['devices'])).devices.find(d => d.device === 'laptop').synced, null);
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
  const newer = { sessionId: 'sample', revision: 'v2', summary: 'Updated summary', followups: ['private'] };
  const refresh = ['refresh', file('meeting')];
  const proposal = await run(desktop, refresh, null, newer);
  assert.doesNotMatch(JSON.stringify(proposal), /private|sample|sourceDigest/);
  await run(desktop, refresh, proposal.confirm, newer);
  assert.equal((await laptop.call({ op:'pull', id })).text, newer.summary);
  await confirm(desktop, 'delete', id);
  await assert.rejects(run(desktop, refresh, null, newer), /deleted/);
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

test('two devices edit linked Markdown offline, review both versions and preserve displaced text', async t => {
  const { file, desktop, laptop } = await setup(t);
  const note = brief('# April plan');
  writeFileSync(file('original.json'), JSON.stringify(note));
  const { id } = await confirm(desktop, 'push', file('original.json'));
  const a = file('Home.md'), b = file('Away.md');
  await run(desktop, ['checkout', id, a]);
  await run(laptop, ['checkout', id, b]);
  assert.equal(readFileSync(b, 'utf8'), note.text);
  assert.equal((await run(laptop, ['sync', b])).direction, 'current');

  writeFileSync(b, '# May plan');
  const { confirm: stale } = await run(laptop, ['sync', b]);
  writeFileSync(b, '# June plan');
  assert.equal((await run(laptop, ['sync', b], stale)).preview.local, '# June plan');
  assert.equal((await confirm(laptop, 'sync', b)).revision, 2);
  const download = await confirm(desktop, 'sync', a);
  assert.equal(readFileSync(download.backup, 'utf8'), note.text);
  assert.equal(readFileSync(a, 'utf8'), '# June plan');

  writeFileSync(a, '# July plan');
  writeFileSync(b, '# August plan');
  await confirm(desktop, 'sync', a);
  const { conflict } = await run(laptop, ['sync', b]);
  assert.equal(conflict.local, '# August plan');
  assert.equal(conflict.incoming, '# July plan');
  const upload = await confirm(laptop, 'sync', b, '--keep-local');
  assert.equal(readFileSync(upload.backup, 'utf8'), '# July plan');
  assert.equal((await desktop.call({ op:'inspect', id })).text, '# August plan');

  writeFileSync(a, '# September plan');
  const saved = await confirm(desktop, 'sync', a, '--take-remote');
  assert.equal(readFileSync(saved.backup, 'utf8'), '# September plan');
  assert.equal(readFileSync(a, 'utf8'), '# August plan');
  await confirm(desktop, 'delete', id);
  await assert.rejects(run(laptop, ['sync', b]), /deleted/);
  assert.equal(readFileSync(b, 'utf8'), '# August plan');
});

test('role changes invalidate a Markdown upload before any local edits leave the device', async t => {
  const { file, desktop, partner } = await setup(t);
  const note = brief('Review');
  writeFileSync(file('original.json'), JSON.stringify(note));
  const { id } = await confirm(desktop, 'push', file('original.json'));
  await confirm(desktop, 'share', id, 'river', 'editor');
  const copy = file('Schedule.md');
  await run(partner, ['checkout', id, copy]);
  writeFileSync(copy, 'Local edits');
  const { confirm: code } = await run(partner, ['sync', copy]);
  await confirm(desktop, 'share', id, 'river', 'viewer');
  await assert.rejects(run(partner, ['sync', copy], code), /forbidden/);
  assert.equal((await run(partner, ['status', copy])).notes[0].status, 'read-only');
  const restored = await confirm(partner, 'sync', copy, '--take-remote');
  assert.equal(readFileSync(restored.backup, 'utf8'), 'Local edits');
  assert.equal(readFileSync(copy, 'utf8'), note.text);
  writeFileSync(copy, 'Local edits');
  await confirm(desktop, 'share', id, 'river', 'remove');
  await assert.rejects(run(partner, ['sync', copy], code), /unavailable/);
  assert.equal((await run(partner, ['status', copy])).notes[0].status, 'unavailable');
  assert.equal(readFileSync(copy, 'utf8'), 'Local edits');
  assert.equal((await desktop.call({ op:'inspect', id })).text, note.text);
});

test('new desktop approvals refresh the same shared copy and preserve a teammate edit', async t => {
  const { file, desktop, partner } = await setup(t);
  const original = brief('First approved plan');
  const path = file('selected.json');
  writeFileSync(path, JSON.stringify(original));
  const { id } = await confirm(desktop, 'push', path);
  await confirm(desktop, 'share', id, 'river', 'editor');
  const source = { apiVersion: 1, project: 'north', revision: 'v2', text: 'Approved May plan' };
  const args = ['refresh', path];
  await assert.rejects(run(desktop, args, null, { ...source, project: 'south' }), /wrong-source/);
  await assert.rejects(run(partner, args, null, source), /wrong-copy/);
  const { preview, confirm: stale } = await run(desktop, args, null, source);
  assert.deepEqual(preview.members, [{ account: 'river', role: 'editor' }]);
  assert.equal(preview.current, original.text);
  assert.equal(preview.text, source.text);
  await partner.call({ op: 'push', id, kind: 'project', revision: 2, text: 'Teammate proposal' });
  const next = await run(desktop, args, stale, source);
  assert.equal(next.preview.current, 'Teammate proposal');
  const requests = [];
  const capture = { ...desktop, call: req => { requests.push(req); return desktop.call(req); } };
  const result = await run(capture, args, next.confirm, source);
  assert.equal(JSON.parse(readFileSync(result.backup)).text, 'Teammate proposal');
  assert.equal(result.id, id);
  assert.doesNotMatch(JSON.stringify(requests), /north|sourceDigest|followups/);
  assert.equal((await partner.call({ op: 'pull', id })).text, source.text);
  assert.equal((await run(desktop, args, next.confirm, source)).direction, 'current');
  assert.equal((await run(desktop, ['list'])).notes.length, 1);
});

test('status compares selected checkouts without transferring text or acknowledging receipts', async t => {
  const { file, desktop, laptop } = await setup(t);
  const files = [];
  for (const next of ['current', 'upload', 'download', 'conflict', 'deleted']) {
    const copy = file(next + '.md');
    const note = brief('Original text');
    await desktop.call({ op: 'push', ...note });
    await run(laptop, ['checkout', note.id, copy]);
    if (['upload', 'conflict'].includes(next)) writeFileSync(copy, 'Private edit');
    if (['download', 'conflict'].includes(next)) {
      await desktop.call({ op: 'push', id: note.id, revision: 1, kind: 'project', text: 'Remote edit' });
    }
    if (next === 'deleted') await confirm(desktop, 'delete', note.id);
    files.push(copy);
  }
  const before = await run(laptop, ['devices']);
  const observer = { ...laptop, async call(body) {
    assert.deepEqual(Object.keys(body).sort(), body.op === 'devices' ? ['op'] : ['id', 'op']);
    assert.ok(['devices', 'status'].includes(body.op));
    const reply = await laptop.call(body);
    assert.equal(reply.text, undefined);
    return reply;
  } };
  const result = await run(observer, ['status', file('missing.md'), ...files]);
  assert.deepEqual(result.notes.map(n => n.status),
    ['check-local-file', 'current', 'upload', 'download', 'conflict', 'deleted']);
  assert.equal(result.synced, before.devices.find(d => d.device === 'laptop').synced);
  assert.deepEqual(await run(laptop, ['devices']), before);
  assert.doesNotMatch(JSON.stringify(result), /Original text|Private edit|Remote edit|digest/);
  assert.equal(readFileSync(files[3], 'utf8'), 'Private edit');
  assert.ok((await run(laptop, ['sync', files[3]])).conflict);
});

test('review independent Markdown edits locally before sharing a combined draft', async t => {
  const { file, desktop, laptop, partner } = await setup(t);
  const base = '# North\r\n## Decisions\r\nTwo teams\r\n## Follow-up\r\nSend plan\r\n';
  const original = file('project.json');
  writeFileSync(original, JSON.stringify(brief(base)));
  const { id } = await confirm(desktop, 'push', original);
  await confirm(desktop, 'share', id, 'river', 'editor');
  const first = file('Desk.md'), second = file('Train.md'), editor = file('Plan.md');
  await run(desktop, ['checkout', id, first]);
  await run(laptop, ['checkout', id, second]);
  await run(partner, ['checkout', id, editor]);
  const local = base.replace('Send plan', '周五发方案');
  const incoming = base.replace('Two teams', 'Three teams');
  writeFileSync(second, local);
  writeFileSync(editor, local);
  writeFileSync(first, incoming);
  await confirm(desktop, 'sync', first);
  const selected = ['sync', second, '--merge'];
  const requests = [];
  const observed = { ...laptop, call(body) { requests.push(body); return laptop.call(body); } };
  assert.ok((await run(observed, ['sync', second])).choices.includes('--merge'));
  const draft = await run(observed, selected);
  assert.equal(draft.preview.merged, incoming.replace('Send plan', '周五发方案'));
  assert.equal(readFileSync(second, 'utf8'), local);
  const update = incoming.replace('Three teams', 'Four teams');
  writeFileSync(first, update);
  await confirm(desktop, 'sync', first);
  const revised = await run(observed, selected, draft.confirm);
  assert.notEqual(revised.confirm, draft.confirm);
  assert.equal(readFileSync(second, 'utf8'), local);
  const saved = await run(observed, selected, revised.confirm);
  assert.equal(saved.direction, 'merge');
  assert.equal(readFileSync(saved.backup, 'utf8'), local);
  assert.equal(readFileSync(second, 'utf8'), revised.preview.merged);
  assert.equal(revised.preview.merged, update.replace('Send plan', '周五发方案'));
  assert.equal((await desktop.call({ op: 'inspect', id })).text, update);
  assert.ok(requests.every(body => ['devices', 'inspect', 'received'].includes(body.op)));
  assert.doesNotMatch(JSON.stringify(requests), /Train|周五|sections|outline/);
  assert.equal((await run(laptop, ['sync', second])).preview.direction, 'upload');
  const editorArgs = ['sync', editor, '--merge'];
  const pending = await run(partner, editorArgs);
  await confirm(desktop, 'share', id, 'river', 'viewer');
  await assert.rejects(run(partner, editorArgs, pending.confirm), /review-current-versions/);
  assert.equal(readFileSync(editor, 'utf8'), local);
  await confirm(laptop, 'sync', second);
  assert.equal((await desktop.call({ op: 'inspect', id })).text, revised.preview.merged);
});

test('different edits to the same section stay on the manual conflict path', async t => {
  const { file, desktop, laptop } = await setup(t);
  const original = file('project.json'), first = file('Desk.md'), second = file('Train.md');
  const base = '# Project\n## Schedule\nMonday\n## Owner\nRae';
  writeFileSync(original, JSON.stringify(brief(base)));
  const { id } = await confirm(desktop, 'push', original);
  await run(desktop, ['checkout', id, first]);
  await run(laptop, ['checkout', id, second]);
  writeFileSync(first, base.replace('Monday', 'Tuesday'));
  writeFileSync(second, base.replace('Monday', 'Friday'));
  await confirm(desktop, 'sync', first);
  assert.deepEqual((await run(laptop, ['sync', second])).choices, ['--keep-local', '--take-remote']);
  await assert.rejects(run(laptop, ['sync', second, '--merge']), /review-current-versions/);
  assert.equal(readFileSync(second, 'utf8'), base.replace('Monday', 'Friday'));
});

test('the owner names a copy before sharing it and can remove its name', async t => {
  const { file, desktop, laptop, partner } = await setup(t);
  const note = brief('Text for the approved group only');
  const { id } = note;
  writeFileSync(file('private.json'), JSON.stringify(note));
  await confirm(desktop, 'push', file('private.json'));
  const name = ['name', id];
  const title = '北区试点 · January';
  const proposed = await run(desktop, name, null, title);
  assert.equal(proposed.preview.nextTitle, title);
  assert.equal((await run(laptop, ['list'])).notes[0].title, null);
  assert.ok((await run(desktop, name, proposed.confirm, 'Other')).preview);
  await run(desktop, name, proposed.confirm, title);
  const [listed] = (await run(laptop, ['list'])).notes;
  assert.equal(listed.title, title);
  assert.ok(!('text' in listed));
  assert.deepEqual((await run(partner, ['list'])).notes, []);

  const share = ['share', id, 'river', 'editor'];
  const stale = await run(laptop, name, null, 'North');
  const grant = await run(desktop, share);
  assert.equal(grant.preview.title, title);
  await assert.rejects(desktop.call({
    op: 'share', id, revision: listed.revision, member: 'river', role: 'editor',
  }), /conflict/);
  await run(desktop, share, grant.confirm);
  assert.equal((await run(partner, ['list'])).notes[0].title, title);
  await assert.rejects(partner.call({ op: 'name', id, revision: 3, nextTitle: 'Other' }), /forbidden/);
  const revised = await run(laptop, name, stale.confirm, 'North');
  assert.deepEqual(revised.preview.members, [{ account: 'river', role: 'editor' }]);
  await run(laptop, name, revised.confirm, 'North');
  assert.equal((await run(partner, ['list'])).notes[0].title, 'North');
  await confirm(desktop, 'share', id, 'river', 'remove');
  assert.deepEqual((await run(partner, ['list'])).notes, []);

  await assert.rejects(run(laptop, name, null, 'Line one\nLine two'), /invalid/);
  await confirm(laptop, ...name, '--clear');
  const reviewed = await desktop.call({ op: 'inspect', id });
  assert.equal(reviewed.title, null);
  assert.equal(reviewed.text, note.text);
  await run(desktop, name, (await run(desktop, name, null, title)).confirm, title);
  await confirm(desktop, 'delete', id);
  assert.equal((await run(laptop, ['list'])).notes[0].title, null);
});

test('update downloads selected notes together and keeps offline and inaccessible copies', async t => {
  const { desktop, partner, laptop, file } = await setup(t);
  const files = [];
  const meeting = stage('meeting', { sessionId: 'review', revision: 'v1', summary: 'Before', followups: [] });
  const shared = brief('Before');
  for (const [name, note] of [['recap', meeting], ['plan', shared], ['draft', brief('Before')],
    ['disputed', brief('Before')], ['removed', brief('Before')], ['old', brief('Before')]]) {
    const path = file(name + '.md');
    const owner = ['plan', 'removed'].includes(name) ? partner : desktop;
    await owner.call({ op: 'push', ...note });
    if (owner === partner) await confirm(partner, 'share', note.id, 'casey', 'viewer');
    await run(laptop, ['checkout', note.id, path]);
    if (name === 'draft' || name === 'disputed') writeFileSync(path, 'Offline edit');
    if (name === 'removed') await confirm(partner, 'share', note.id, 'casey', 'remove');
    else if (name === 'old') await confirm(desktop, 'delete', note.id);
    else if (name !== 'draft') await owner.call({ op: 'push', id: note.id, kind: note.kind,
      revision: owner === partner ? 2 : 1, text: 'Updated ' + name });
    files.push(path);
  }
  const requests = [];
  const reader = { ...laptop, call(body) {
    requests.push(body);
    return laptop.call(body);
  } };
  const args = ['update', ...files];
  const before = await run(laptop, ['devices']);
  const first = await run(reader, args);
  assert.ok(first.confirm);
  assert.deepEqual(first.preview.notes.map(n => n.status),
    ['download', 'download', 'upload', 'conflict', 'unavailable', 'deleted']);
  assert.equal(first.preview.notes[1].role, 'viewer');
  assert.equal(first.preview.notes[1].incoming, 'Updated plan');
  assert.doesNotMatch(JSON.stringify(first.preview), /Offline edit/);
  assert.deepEqual(await run(laptop, ['devices']), before);
  await partner.call({ op: 'push', id: shared.id, kind: 'project', revision: 3, text: 'Final plan' });
  const revised = await run(reader, args, first.confirm);
  assert.notEqual(revised.confirm, first.confirm);
  assert.equal(readFileSync(files[0], 'utf8'), 'Before');
  writeFileSync(files[1], 'Train edit');
  assert.ok((await run(reader, args, revised.confirm)).confirm);
  assert.equal(readFileSync(files[0], 'utf8'), 'Before');
  writeFileSync(files[1], 'Before');
  const result = await run(reader, args, revised.confirm);
  assert.deepEqual(result.notes.map(n => n.status),
    ['updated', 'updated', 'upload', 'conflict', 'unavailable', 'deleted']);
  for (const row of result.notes.slice(0, 2)) assert.equal(readFileSync(row.backup, 'utf8'), 'Before');
  assert.deepEqual(files.map(path => readFileSync(path, 'utf8')),
    ['Updated recap', 'Final plan', 'Offline edit', 'Offline edit', 'Before', 'Before']);
  assert.equal((await run(reader, args)).confirm, undefined);
  assert.equal(requests.filter(r => r.op === 'received').length, 2);
  for (const req of requests) {
    assert.ok(['devices', 'status', 'inspect', 'received'].includes(req.op));
    assert.ok(Object.keys(req).every(key => ['op', 'id', 'revision'].includes(key)));
    if (req.op === 'inspect') assert.ok([meeting.id, shared.id].includes(req.id));
  }
});

test('an interrupted update reports saved files, backups and the remaining downloads', async t => {
  const { desktop, laptop, file } = await setup(t);
  const paths = ['first.md', 'second.md', 'third.md'].map(file);
  for (const path of paths) {
    const note = brief('Original');
    await desktop.call({ op: 'push', ...note });
    await run(laptop, ['checkout', note.id, path]);
    await desktop.call({ op: 'push', id: note.id, revision: 1, kind: 'project', text: 'Changed' });
  }
  let receipts = 0;
  const unreliable = { ...laptop, call(body) {
    if (body.op === 'received' && ++receipts === 2) throw new Error('disconnected');
    return laptop.call(body);
  } };
  const result = await confirm(unreliable, 'update', ...paths);
  assert.equal(result.incomplete, true);
  assert.deepEqual(result.notes.map(n => n.status), ['updated', 'check-receipt', 'pending']);
  assert.equal(readFileSync(result.notes[1].backup, 'utf8'), 'Original');
  assert.deepEqual(paths.map(path => readFileSync(path, 'utf8')), ['Changed', 'Changed', 'Original']);
});

test('upload reviews selected owner and editor edits together and skips all other changes', async t => {
  const { desktop, partner, laptop, file } = await setup(t);
  const meeting = stage('meeting', { sessionId: 'recap', revision: 'v1', summary: 'Start', followups: [] });
  const plan = brief('Start');
  const paths = [];
  for (const [name, note] of [['recap', meeting], ['plan', plan], ['view', brief('Start')],
    ['disputed', brief('Start')], ['incoming', brief('Start')], ['removed', brief('Start')]]) {
    const path = file(name + '.md');
    paths.push(path);
    const owner = ['plan', 'view', 'removed'].includes(name) ? partner : desktop;
    await owner.call({ op: 'push', ...note });
    if (owner === partner) await confirm(partner, 'share', note.id, 'casey', name === 'view' ? 'viewer' : 'editor');
    await run(laptop, ['checkout', note.id, path]);
    if (name !== 'incoming') writeFileSync(path, 'Edited ' + name);
    if (name === 'removed') await confirm(partner, 'share', note.id, 'casey', 'remove');
    if (['incoming', 'disputed'].includes(name)) {
      await desktop.call({ op: 'push', id: note.id, revision: 1, kind: note.kind, text: 'Changed' });
    }
  }
  const requests = [];
  const sender = { ...laptop, call(body) { requests.push(body); return laptop.call(body); } };
  const args = ['upload', ...paths];
  const first = await run(sender, args);
  const rows = first.preview.notes;
  assert.deepEqual(rows.map(n => n.status), ['upload', 'upload', 'read-only', 'conflict', 'download', 'unavailable']);
  assert.deepEqual(rows[0].visibility, []);
  assert.equal(rows[1].owner, 'river');
  assert.equal(rows[1].role, 'editor');
  assert.equal(rows[1].visibility, 'Owner and existing project members');
  assert.equal(rows[1].local, 'Edited plan');
  assert.equal(rows[1].incoming, 'Start');
  assert.doesNotMatch(JSON.stringify(rows.slice(2)), /Edited/);
  writeFileSync(paths[1], 'Revised plan');
  const next = await run(sender, args, first.confirm);
  assert.notEqual(next.confirm, first.confirm);
  await confirm(partner, 'share', plan.id, 'casey', 'viewer');
  const restricted = await run(sender, args, next.confirm);
  assert.equal(restricted.preview.notes[1].status, 'read-only');
  assert.ok(requests.every(r => ['devices', 'status', 'inspect'].includes(r.op) && !('text' in r)));
  await confirm(partner, 'share', plan.id, 'casey', 'editor');
  const result = await confirm(sender, ...args);
  assert.deepEqual(result.notes.map(n => n.status), ['uploaded', 'uploaded', 'read-only', 'conflict', 'download', 'unavailable']);
  assert.equal(result.notes[0].revision, 2);
  assert.equal((await desktop.call({ op: 'inspect', id: meeting.id })).text, 'Edited recap');
  assert.equal((await partner.call({ op: 'inspect', id: plan.id })).text, 'Revised plan');
  assert.equal((await run(sender, args)).confirm, undefined);
  assert.deepEqual(requests.filter(r => r.op === 'push').map(r => r.text), ['Edited recap', 'Revised plan']);
  assert.doesNotMatch(JSON.stringify(requests), /[.]md/);
  assert.equal(readFileSync(paths[4], 'utf8'), 'Start');
});

test('upload rejects duplicate targets and stops on a concurrent change without retrying', async t => {
  const { desktop, laptop, file } = await setup(t);
  const paths = ['one.md', 'two.md', 'three.md'].map(file);
  const notes = paths.map(() => brief('Before'));
  for (const [index, path] of paths.entries()) {
    await desktop.call({ op: 'push', ...notes[index] });
    await run(laptop, ['checkout', notes[index].id, path]);
    writeFileSync(path, 'After');
  }
  const other = file('other.md');
  await run(laptop, ['checkout', notes[0].id, other]);
  writeFileSync(other, 'Different');
  await assert.rejects(run(laptop, ['upload', paths[0], other]), /duplicate-upload/);
  const racing = { ...laptop, async call(body) {
    if (body.op === 'push' && body.id === notes[1].id) await desktop.call({ ...body, text: 'Concurrent' });
    return laptop.call(body);
  } };
  const result = await confirm(racing, 'upload', ...paths);
  assert.equal(result.incomplete, true);
  assert.deepEqual(result.notes.map(n => n.status), ['uploaded', 'check-upload', 'pending']);
  assert.equal(result.notes[1].error, 'conflict');
  assert.deepEqual(paths.map(path => readFileSync(path, 'utf8')), ['After', 'After', 'After']);
  assert.deepEqual((await run(laptop, ['status', ...paths])).notes.map(n => n.status), ['current', 'conflict', 'upload']);
});
