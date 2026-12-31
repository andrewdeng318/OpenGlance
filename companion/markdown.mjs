// Each explicit checkout links one editable note to one remote copy.
import { createHash, randomUUID } from 'node:crypto';
import { linkSync, lstatSync, mkdirSync, readFileSync, renameSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { checkedText, Fault } from './store.mjs';

const digest = text => createHash('sha256').update(text).digest('hex');
const create = (path, text) => writeFileSync(path, text, { mode: 0o600, flag: 'wx', flush: true });

function check(ok, code) {
  if (!ok) throw new Fault(400, code);
}

function read(path) {
  const stat = lstatSync(path);
  check(stat.isFile() && stat.nlink === 1 && stat.size <= 65536, 'expected-single-private-file');
  return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(readFileSync(path));
}

function folder(file) {
  check(typeof file === 'string' && /\.md$/i.test(file), 'choose-markdown-file');
  return join(dirname(file), '.' + basename(file) + '.sync');
}

function save(dir, { origin, account, owner, id, kind }, revision, text) {
  const temp = join(dir, randomUUID());
  create(temp, JSON.stringify({ origin, account, owner, id, kind, revision, base: digest(text) }));
  renameSync(temp, join(dir, 'base.json'));
}

export async function checkout({ origin, call }, id, file) {
  const dir = folder(file);
  const remote = await call({ op: 'inspect', id });
  const text = checkedText(remote.text);
  mkdirSync(dir, { mode: 0o700 });
  try {
    create(file, text);
  } catch (error) {
    rmdirSync(dir);
    throw error;
  }
  save(dir, { ...remote, origin }, remote.revision, text);
  return call({ op: 'received', id, revision: remote.revision });
}

export async function sync({ origin, call }, file, resolution, approve) {
  const dir = folder(file);
  check(lstatSync(dir).isDirectory(), 'expected-checkout');
  const state = JSON.parse(read(join(dir, 'base.json')));
  const { owner, id, kind, base, revision } = state;
  const { account, device } = await call({ op: 'devices' });
  check(origin === state.origin && account === state.account, 'wrong-destination');
  const remote = await call({ op: 'inspect', id });
  check(remote.owner === owner && remote.kind === kind && remote.revision >= revision, 'wrong-copy');
  const local = checkedText(read(file));
  const incoming = checkedText(remote.text);
  const outgoing = digest(local) !== base;
  const conflict = outgoing && digest(incoming) !== base && local !== incoming;
  const preview = {
    op: 'sync', origin, account, device, owner, id, kind, role: remote.role,
    visibility: remote.members ?? 'Owner and existing project members',
    baseRevision: revision, revision: remote.revision, local, incoming,
  };
  if (conflict && !resolution) {
    return { conflict: preview, choices: remote.role === 'viewer'
      ? ['--take-remote'] : ['--keep-local', '--take-remote'] };
  }
  check(!resolution || (conflict && ['--keep-local', '--take-remote'].includes(resolution)),
    'review-current-versions');
  const upload = outgoing && resolution !== '--take-remote' && local !== incoming;
  const direction = local === incoming ? 'current' : upload ? 'upload' : 'download';
  if (direction !== 'current') {
    check(!upload || remote.role !== 'viewer', 'forbidden');
    const pending = approve({ ...preview, direction });
    if (pending) return pending;
  }

  // Serialize local commits. The server separately checks the revision on every write.
  const lock = join(dir, 'busy');
  mkdirSync(lock);
  try {
    check(read(file) === local && read(join(dir, 'base.json')) === JSON.stringify(state), 'local-change');
    const body = { id, revision: remote.revision };
    let backup, result;
    if (upload) {
      if (conflict) {
        backup = join(dir, 'remote-' + randomUUID() + '.md');
        create(backup, incoming);
      }
      result = await call({ op: 'push', ...body, kind, text: local });
      save(dir, state, result.revision, local);
    } else {
      if (direction === 'download') {
        const latest = await call({ op: 'inspect', id });
        check(latest.revision === remote.revision && latest.text === incoming, 'conflict');
        const temp = join(dir, randomUUID());
        create(temp, incoming);
        try {
          check(read(file) === local, 'local-change');
          backup = join(dir, 'local-' + randomUUID() + '.md');
          renameSync(file, backup);
          // Never replace a concurrent editor save. Restore the backup on other failures.
          try {
            check(read(backup) === local, 'local-change');
            linkSync(temp, file);
          } catch (error) {
            if (error.code !== 'EEXIST') {
              linkSync(backup, file);
              unlinkSync(backup);
            }
            throw error;
          }
        } finally {
          unlinkSync(temp);
        }
      }
      save(dir, state, remote.revision, incoming);
      result = await call({ op: 'received', ...body });
    }
    return { ...result, direction, backup };
  } finally {
    rmdirSync(lock);
  }
}
