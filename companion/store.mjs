// Run as a separate process. The service has no path to the desktop archive.
import { createHash } from 'node:crypto';
import { DatabaseSync } from 'node:sqlite';

export class Fault extends Error {
  constructor(status, code) {
    super(code);
    this.status = status;
  }
}

function requireValue(ok, status = 400, code = 'invalid') {
  if (!ok) throw new Fault(status, code);
}

export const isSelection = kind => ['meeting', 'project', 'note'].includes(kind);

export function checkedText(text) {
  requireValue(typeof text === 'string' && text.trim() && Buffer.byteLength(text) <= 65536);
  requireValue(!/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\u202a-\u202e\u2066-\u2069]/u.test(text));
  // Reject likely secrets rather than silently changing approved text.
  requireValue(!/(?:bearer\s+\S+|-----BEGIN .*PRIVATE KEY|\b(?:token|api[_ -]?key|pass(?:word|phrase)|secret)\s*[:=]\s*\S+|\b(?:sk-|gh[pousr]_|github_pat_)[\w-]{12,}|\b[\da-f]{64}\b)/i.test(text), 400, 'check-sensitive-text');
  return text;
}

export function checkedTitle(value) {
  const title = checkedText(value).trim();
  requireValue([...title].length <= 80 && !/[\p{Cc}\p{Zl}\p{Zp}]/u.test(title));
  return title;
}

function label(value) {
  requireValue(typeof value === 'string' && /^[a-z][a-z0-9_-]{0,47}$/.test(value));
  return value;
}

function digest(token) {
  requireValue(typeof token === 'string' && /^[a-f0-9]{64}$/.test(token), 401, 'unauthorized');
  return createHash('sha256').update(token).digest('hex');
}

export function openStore(path) {
  const db = new DatabaseSync(path);
  db.exec(`
    PRAGMA busy_timeout=3000;
    PRAGMA secure_delete=ON;
    CREATE TABLE IF NOT EXISTS devices(
      account TEXT NOT NULL, device TEXT NOT NULL, hash TEXT UNIQUE NOT NULL,
      synced TEXT, revoked INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(account,device));
    CREATE TABLE IF NOT EXISTS notes(
      id TEXT PRIMARY KEY, kind TEXT NOT NULL, owner TEXT NOT NULL,
      revision INTEGER NOT NULL, text TEXT, modified TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS titles(
      note TEXT PRIMARY KEY REFERENCES notes(id), title TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS members(
      note TEXT NOT NULL REFERENCES notes(id), account TEXT NOT NULL,
      role TEXT NOT NULL, PRIMARY KEY(note,account));
  `);
  const run = (sql, ...args) => db.prepare(sql).run(...args);
  const get = (sql, ...args) => db.prepare(sql).get(...args);
  const all = (sql, ...args) => db.prepare(sql).all(...args);

  function dispatch(token, request) {
    const user = get('SELECT account,device FROM devices WHERE hash=? AND revoked=0', digest(token));
    requireValue(user, 401, 'unauthorized');
    const { account, device } = user;
    const now = new Date().toISOString();
    const unavailable = () => { throw new Fault(404, 'unavailable'); };
    const synced = result => {
      run('UPDATE devices SET synced=? WHERE account=? AND device=?', now, account, device);
      return result;
    };
    requireValue(request && typeof request === 'object' && !Array.isArray(request));
    const { op, id, revision, kind, text, member, role } = request;
    if (op === 'devices') {
      return { account, device, devices: all(
        'SELECT device,synced,revoked FROM devices WHERE account=? ORDER BY device', account) };
    }
    if (op === 'revoke') {
      requireValue(label(request.device) !== device);
      const result = run('UPDATE devices SET revoked=1 WHERE account=? AND device=? AND revoked=0',
        account, request.device);
      if (!result.changes) unavailable();
      return { revoked: request.device };
    }
    if (op === 'list') {
      return { account, notes: all(`
        SELECT n.id,n.kind,n.owner,n.revision,n.modified,t.title,n.text IS NULL AS deleted,
          CASE WHEN n.owner=? THEN 'owner' ELSE m.role END AS role
        FROM notes n LEFT JOIN members m ON n.id=m.note AND m.account=?
        LEFT JOIN titles t ON n.id=t.note
        WHERE n.owner=? OR m.role IS NOT NULL ORDER BY n.modified DESC`, account, account, account) };
    }
    requireValue(typeof id === 'string' && /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(id));
    const note = get('SELECT n.*,t.title FROM notes n LEFT JOIN titles t ON n.id=t.note WHERE n.id=?', id);
    if (!note && op === 'push' && revision === 0) {
      requireValue(isSelection(kind));
      run('INSERT INTO notes VALUES(?,?,?,1,?,?)', id, kind, account, checkedText(text), now);
      return synced({ id, revision: 1 });
    }
    const owner = note?.owner === account;
    const access = owner ? 'owner' : get('SELECT role FROM members WHERE note=? AND account=?', id, account)?.role;
    if (!note || !access) unavailable();
    if (note.text === null) throw new Fault(410, 'deleted');
    if (op === 'received') {
      requireValue(revision === note.revision, 409, 'conflict');
      return synced({ id, revision });
    }
    if (op === 'status') {
      return { id, owner: note.owner, kind: note.kind, role: access, revision: note.revision,
        digest: createHash('sha256').update(note.text).digest('hex') };
    }
    if (op === 'pull' || op === 'inspect') {
      const result = { account, ...note, role: access };
      if (owner) result.members = all('SELECT account,role FROM members WHERE note=? ORDER BY account', id);
      return result;
    }
    requireValue(owner || (op === 'push' && access === 'editor'), 403, 'forbidden');
    requireValue(revision === note.revision, 409, 'conflict');
    let next = note.text;
    if (op === 'push') {
      requireValue(kind === note.kind);
      next = checkedText(text);
    } else if (op === 'delete') {
      run('DELETE FROM members WHERE note=?', id);
      run('DELETE FROM titles WHERE note=?', id);
      next = null;
    } else if (op === 'name') {
      if (request.nextTitle === null) run('DELETE FROM titles WHERE note=?', id);
      else run('INSERT OR REPLACE INTO titles VALUES(?,?)', id, checkedTitle(request.nextTitle));
    } else if (op === 'share') {
      requireValue(note.kind === 'project' && label(member) !== account);
      if (role === 'remove') {
        if (!run('DELETE FROM members WHERE note=? AND account=?', id, member).changes) unavailable();
      } else {
        requireValue(role === 'viewer' || role === 'editor');
        // Older clients cannot preview a name before disclosing it to a new member.
        requireValue(note.title === null || request.title === note.title, 409, 'conflict');
        if (!get('SELECT 1 FROM devices WHERE account=? AND revoked=0', member)) unavailable();
        run('INSERT OR REPLACE INTO members VALUES(?,?,?)', id, member, role);
      }
    } else throw new Fault(400, 'invalid');
    // Name and membership changes invalidate earlier previews.
    run('UPDATE notes SET text=?,revision=revision+1,modified=? WHERE id=?', next, now, id);
    const result = { id, revision: revision + 1 };
    return op === 'share' || op === 'name' ? result : synced(result);
  }

  return {
    enroll(account, device, token) {
      run('INSERT INTO devices(account,device,hash) VALUES(?,?,?)', label(account), label(device), digest(token));
    },
    execute(token, request) {
      db.exec('BEGIN IMMEDIATE');
      try {
        const response = dispatch(token, request);
        db.exec('COMMIT');
        return response;
      } catch (error) {
        db.exec('ROLLBACK');
        throw error;
      }
    },
    close() { db.close(); },
  };
}
