// Each explicit checkout links one editable note to one remote copy.
import { createHash, randomUUID } from 'node:crypto';
import { linkSync, lstatSync, mkdirSync, readFileSync, renameSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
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

function checkMarkdownPath(file) {
  check(typeof file === 'string' && /\.md$/i.test(file), 'choose-markdown-file');
}

export function readNote(file) {
  checkMarkdownPath(file);
  return checkedText(read(file));
}

function folder(file) {
  checkMarkdownPath(file);
  return join(dirname(file), '.' + basename(file) + '.sync');
}

// Compare named sections with the last synced version without retaining a second text copy.
function splitSections(text) {
  if (/^ {0,3}(?:`{3,}|~{3,})/m.test(text)) return;
  const headers = [...text.matchAll(/^#{1,6}[ \t]+\S.*$/gm)];
  if (!headers.length || headers.length > 200) return;
  const names = headers.map(match => match[0].trimEnd());
  if (new Set(names).size !== names.length) return;
  const starts = [0, ...headers.map(match => match.index)];
  const parts = starts.map((start, i) => text.slice(start, starts[i + 1]));
  return { outline: digest(JSON.stringify(names)), parts };
}

function mergeSections(base, local, incoming) {
  if (!Array.isArray(base?.hashes)) return;
  const here = splitSections(local), there = splitSections(incoming);
  if (!here || !there || here.outline !== base.outline || there.outline !== base.outline
      || here.parts.length !== base.hashes.length) return;
  const draft = [];
  for (const [i, part] of here.parts.entries()) {
    const other = there.parts[i];
    if (part === other || digest(other) === base.hashes[i]) draft.push(part);
    else if (digest(part) === base.hashes[i]) draft.push(other);
    else return;
  }
  const merged = draft.join('');
  // A combined draft can exceed the individual note limit. Keep manual choices available.
  if (Buffer.byteLength(merged) <= 65536) return checkedText(merged);
}

function save(dir, { origin, account, owner, id, kind }, revision, text) {
  const temp = join(dir, randomUUID());
  const split = splitSections(text);
  const sections = split && { outline: split.outline, hashes: split.parts.map(digest) };
  create(temp, JSON.stringify({ origin, account, owner, id, kind, revision, base: digest(text), sections }));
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

async function compare({ origin, call }, account, file, op) {
  const dir = folder(file);
  let state, local;
  try {
    check(lstatSync(dir).isDirectory(), 'expected-checkout');
    state = JSON.parse(read(join(dir, 'base.json')));
    check(/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(state?.id)
      && typeof state.id === 'string' && /^[a-f0-9]{64}$/.test(state.base)
      && Number.isSafeInteger(state.revision) && state.revision > 0, 'expected-checkout');
    local = checkedText(read(file));
  } catch (error) {
    if (error instanceof Fault) throw error;
    throw new Fault(400, 'check-local-file');
  }
  const { owner, id, kind, base, revision } = state;
  check(origin === state.origin && account === state.account, 'wrong-destination');
  const remote = await call({ op, id });
  check(remote.id === id && remote.owner === owner && remote.kind === kind
    && remote.revision >= revision, 'wrong-copy');
  const here = digest(local);
  const there = op === 'status' ? remote.digest : digest(checkedText(remote.text));
  const change = here === there ? 'current' : here === base ? 'download'
    : there === base ? 'upload' : 'conflict';
  return { dir, state, remote, local, change };
}

// Only copy IDs leave this device. A missing file or a removed grant is local to its row.
export async function status(client, files) {
  check(files.length > 0, 'choose-markdown-file');
  const { account, device, devices } = await client.call({ op: 'devices' });
  const notes = [];
  for (const file of files) {
    const name = basename(file);
    try {
      const { state, remote, change } = await compare(client, account, file, 'status');
      const { id, role, revision } = remote;
      notes.push({ name, id, role, baseRevision: state.revision, revision,
        status: change === 'upload' && role === 'viewer' ? 'read-only' : change });
    } catch (error) {
      if (!(error instanceof Fault) || error.status === 401 || error.status >= 500) throw error;
      notes.push({ name, status: error.message });
    }
  }
  return { account, device, synced: devices.find(d => d.device === device)?.synced, notes };
}

// Review one direction at a time. Only eligible rows need a full text comparison.
export async function transfer(client, op, files, approve) {
  const upload = op === 'upload';
  const direction = upload ? 'upload' : 'download';
  const paths = files.map(file => resolve(file));
  check(new Set(paths).size === paths.length, 'duplicate-file');
  const { account, device, notes } = await status(client, files);
  const selected = new Map();
  const targets = new Set();
  for (const [index, row] of notes.entries()) {
    row.path = paths[index];
    if (row.status !== direction) continue;
    if (upload) {
      check(['owner', 'editor'].includes(row.role), 'forbidden');
      check(!targets.has(row.id), 'duplicate-upload');
      targets.add(row.id);
    }
    const copy = await compare(client, account, files[index], 'inspect');
    const { remote, local, state } = copy;
    check(copy.change === direction && remote.id === row.id && remote.revision === row.revision
      && remote.role === row.role && state.revision === row.baseRevision, 'review-current-versions');
    selected.set(index, copy);
    Object.assign(row, { owner: remote.owner, kind: remote.kind, title: remote.title, local, incoming: remote.text });
    if (upload) row.visibility = remote.members ?? 'Owner and existing project members';
  }
  const result = { op, origin: client.origin, account, device, notes };
  if (!selected.size) return result;
  const pending = approve(result);
  if (pending) return pending;

  for (const index of selected.keys()) {
    const row = notes[index];
    delete row.local;
    delete row.incoming;
    row.status = 'pending';
  }
  for (const [index, copy] of selected) {
    const row = notes[index];
    try {
      const saved = await applySync(client, files[index], copy, direction, { receipt: row });
      row.revision = saved.revision;
      row.status = upload ? 'uploaded' : 'updated';
    } catch (error) {
      row.status = upload ? 'check-upload' : row.backup ? 'check-receipt' : 'check-file';
      row.error = error instanceof Fault ? error.message : 'check-connection-and-file';
      result.incomplete = true;
      break;
    }
  }
  return result;
}

export async function sync(client, file, resolution, approve) {
  const { origin, call } = client;
  const { account, device } = await call({ op: 'devices' });
  const copy = await compare(client, account, file, 'inspect');
  const { state, remote, local, change } = copy;
  const { owner, id, kind, revision } = state;
  const incoming = remote.text;
  const conflict = change === 'conflict';
  const preview = {
    op: 'sync', origin, account, device, owner, id, kind, title: remote.title, role: remote.role,
    visibility: remote.members ?? 'Owner and existing project members',
    baseRevision: revision, revision: remote.revision, local, incoming,
  };
  const choices = remote.role === 'viewer' ? ['--take-remote'] : ['--keep-local', '--take-remote'];
  if (conflict && remote.role !== 'viewer') {
    const merged = mergeSections(state.sections, local, incoming);
    if (merged) choices.push('--merge');
    if (resolution === '--merge') preview.merged = merged;
  }
  if (conflict && !resolution) return { conflict: preview, choices };
  // A viewer may restore the shared text without losing a private edit.
  const restore = change === 'upload' && remote.role === 'viewer' && resolution === '--take-remote';
  check(!resolution || restore || (conflict && choices.includes(resolution)),
    'review-current-versions');
  const direction = resolution === '--merge' ? 'merge' : resolution === '--keep-local' ? 'upload'
    : resolution === '--take-remote' ? 'download' : change;
  const upload = direction === 'upload';
  if (direction !== 'current') {
    check(!upload || remote.role !== 'viewer', 'forbidden');
    const pending = approve({ ...preview, direction });
    if (pending) return pending;
  }

  return applySync(client, file, copy, direction, { merged: preview.merged });
}

async function applySync({ call }, file, { dir, state, remote, local, change }, direction, { merged, receipt }) {
  const { id, kind } = state;
  const incoming = remote.text;
  // Serialize local commits. The server separately checks the revision on every write.
  const lock = join(dir, 'busy');
  mkdirSync(lock);
  try {
    check(read(file) === local && read(join(dir, 'base.json')) === JSON.stringify(state), 'local-change');
    const body = { id, revision: remote.revision };
    let backup, result;
    if (direction === 'upload') {
      if (change === 'conflict') {
        backup = join(dir, 'remote-' + randomUUID() + '.md');
        create(backup, incoming);
      }
      result = await call({ op: 'push', ...body, kind, text: local });
      save(dir, state, result.revision, local);
    } else {
      if (direction === 'download' || direction === 'merge') {
        const latest = await call({ op: 'inspect', id });
        check(latest.revision === remote.revision && latest.text === incoming, 'conflict');
        const temp = join(dir, randomUUID());
        create(temp, merged ?? incoming);
        try {
          check(read(file) === local, 'local-change');
          backup = join(dir, 'local-' + randomUUID() + '.md');
          renameSync(file, backup);
          // Never replace a concurrent editor save. Restore the backup on other failures.
          try {
            check(read(backup) === local, 'local-change');
            linkSync(temp, file);
            if (receipt) receipt.backup = backup;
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
      // A merged draft is a local edit against the fetched revision. Upload needs separate approval.
      save(dir, state, remote.revision, incoming);
      result = await call({ op: 'received', ...body });
    }
    return { ...result, direction, backup };
  } finally {
    rmdirSync(lock);
  }
}
