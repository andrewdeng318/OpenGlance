// This companion never enumerates the archive. Only the operator's selection crosses the boundary.
import { createHash, randomUUID } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { request } from 'node:https';
import { checkout, readNote, status, sync, transfer } from './markdown.mjs';
import { checkedText, checkedTitle, Fault, isSelection } from './store.mjs';

function check(ok, code = 'invalid') {
  if (!ok) throw new Fault(400, code);
}

function selection(kind, source) {
  check(typeof source?.revision === 'string' && source.revision);
  const meeting = kind === 'meeting' && source.sessionId && Array.isArray(source.followups);
  const project = kind === 'project' && source.project && source.apiVersion === 1;
  check(meeting || project, 'expected-review-or-approved-brief');
  const text = checkedText(meeting ? source.summary : source.text);
  const key = meeting ? source.sessionId : source.project;
  check(typeof key === 'string' && key.trim(), 'expected-source-id');
  const sourceDigest = createHash('sha256').update(JSON.stringify([kind, key])).digest('hex');
  return { kind, text, sourceDigest };
}

export function stage(kind, source) {
  const data = kind === 'note' ? { kind, text: readNote(source) } : selection(kind, source);
  return { id: randomUUID(), revision: 0, ...data };
}

function writeNew(file, data) {
  check(file);
  writeFileSync(file, JSON.stringify(data, null, 2) + '\n', { mode: 0o600, flag: 'wx', flush: true });
}

export function connect(endpoint, token, ca) {
  const url = new URL(endpoint);
  check(url.protocol === 'https:' && url.pathname === '/' && !url.username && !url.password
    && !url.search && !url.hash && /^[a-f0-9]{64}$/.test(token ?? ''), 'check-endpoint-and-credential');
  const call = payload => new Promise((resolve, reject) => {
    const req = request(new URL('/v1', url), {
      ca, rejectUnauthorized: true, method: 'POST', minVersion: 'TLSv1.2',
      signal: AbortSignal.timeout(15000),
      headers: { authorization: 'Bearer ' + token, 'content-type': 'application/json' },
    }, async res => {
      try {
        const chunks = [];
        let size = 0;
        for await (const chunk of res) {
          size += chunk.length;
          check(size <= 1024 * 1024, 'response-too-large');
          chunks.push(chunk);
        }
        if (res.statusCode !== 200) {
          const reason = {401:'unauthorized',403:'forbidden',404:'unavailable',409:'conflict',410:'deleted'};
          throw new Fault(res.statusCode, reason[res.statusCode] ?? 'request-failed');
        }
        resolve(JSON.parse(Buffer.concat(chunks).toString()));
      } catch (error) { reject(error); }
    });
    req.once('error', reject);
    req.end(JSON.stringify(payload));
  });
  return { origin: url.origin, call };
}

// A second invocation must match the exact text, recipient, role, device, revision and destination.
export async function run(client, args, confirmation, source) {
  const [op, target, member, role] = args;
  const { origin, call } = client;
  const approve = preview => {
    const code = createHash('sha256').update(JSON.stringify(preview)).digest('hex').slice(0, 20);
    return confirmation === code ? null : { preview, confirm: code };
  };
  if (op === 'refresh') {
    // The original selection binds a desktop source to one copy without sending its identifier.
    const { id, kind, sourceDigest } = JSON.parse(readFileSync(target, 'utf8'));
    check(kind !== 'note', 'use-markdown-sync');
    const next = selection(kind, source);
    check(sourceDigest === next.sourceDigest, 'wrong-source');
    const { text } = next;
    const { account, device } = await call({ op: 'devices' });
    const remote = await call({ op: 'inspect', id });
    check(remote.role === 'owner' && remote.kind === kind && remote.owner === account, 'wrong-copy');
    const { revision, members } = remote;
    const current = checkedText(remote.text);
    if (current === text) return { id, revision, direction: 'current' };
    const pending = approve({ op, origin, account, device, id, kind, title: remote.title, members, revision, current, text });
    if (pending) return pending;
    const backup = target + '.previous-' + randomUUID() + '.json';
    writeNew(backup, { origin, account, id, kind, revision, text: current });
    const result = await call({ op: 'push', id, kind, revision, text });
    return { ...result, backup };
  }
  if (op === 'status') return status(client, args.slice(1));
  if (op === 'update' || op === 'upload') return transfer(client, op, args.slice(1), approve);
  if (op === 'checkout') return checkout(client, target, member);
  if (op === 'sync') return sync(client, target, member, approve);
  if (op === 'list' || op === 'devices') return call({ op });
  if (op === 'pull') {
    check(member, 'choose-new-local-file');
    const { id, kind, revision, text, account } = await call({ op: 'inspect', id: target });
    writeNew(member, { origin, account, id, kind, revision, text: checkedText(text) });
    return call({ op: 'received', id, revision });
  }
  check(['push', 'name', 'share', 'delete', 'revoke'].includes(op) && target, 'unknown-command');
  const { account, device } = await call({ op: 'devices' });
  const preview = { origin, account, device, op };
  let body;
  if (op === 'revoke') {
    body = { op, device: target };
    preview.revokeDevice = target;
  } else if (op === 'push') {
    const local = JSON.parse(readFileSync(target, 'utf8'));
    const { id, kind, revision, text } = local;
    check(isSelection(kind));
    check(Number.isSafeInteger(revision) && revision >= 0);
    if (revision > 0) {
      check(local.origin === origin && local.account === account, 'wrong-destination');
      const remote = await call({ op: 'inspect', id });
      check(remote.role !== 'viewer', 'forbidden');
      check(remote.revision === revision && remote.kind === kind, 'conflict');
      preview.owner = remote.owner;
      preview.title = remote.title;
      preview.visibility = remote.members ?? 'Owner and existing project members';
    } else {
      preview.visibility = 'Private to this account';
    }
    body = { op, id, kind, revision, text: checkedText(text) };
    Object.assign(preview, body);
  } else {
    const current = await call({ op: 'inspect', id: target });
    check(current.role === 'owner', 'forbidden');
    const { revision, kind, text, title, members } = current;
    body = { op, id: target, revision };
    if (op === 'share') {
      check(kind === 'project' && member && ['viewer','editor','remove'].includes(role), 'project-role-required');
      Object.assign(body, { member, role, title });
    } else if (op === 'name') {
      check(args.length === 2 || (args.length === 3 && member === '--clear'));
      body.nextTitle = member === '--clear' ? null : checkedTitle(source);
      check(body.nextTitle !== title, 'unchanged');
    }
    Object.assign(preview, body, { kind, text, title, members });
  }
  return approve(preview) ?? call(body);
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  try {
    if (args[0] === 'stage') {
      const [, kind, target, note] = args;
      check(args.length === (kind === 'note' ? 4 : 3), 'choose-one-source');
      const source = kind === 'note' ? note : JSON.parse(readFileSync(0, 'utf8'));
      writeNew(target, stage(kind, source));
    } else {
      const confirm = args.at(-1)?.startsWith('--confirm=') ? args.pop().slice(10) : null;
      const client = connect(process.env.OPENGLANCE_SYNC_URL, process.env.OPENGLANCE_SYNC_TOKEN);
      let source;
      if (args[0] === 'refresh') source = JSON.parse(readFileSync(0, 'utf8'));
      if (args[0] === 'name' && args.length === 2) {
        check(!process.stdin.isTTY, 'pipe-one-name-or-use-clear');
        source = readFileSync(0, 'utf8');
      }
      const result = await run(client, args, confirm, source);
      console.log(JSON.stringify(result, null, 2));
      if (result.incomplete) process.exitCode = 1;
    }
  } catch (error) {
    console.error(error instanceof Fault ? error.message : 'Check input, destination and local file. Inspect remote state before retrying.');
    process.exitCode = 1;
  }
}
