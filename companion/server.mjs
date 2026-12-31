import { readFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { Fault, openStore } from './store.mjs';

export function server(store, tls) {
  return createServer({ ...tls, minVersion: 'TLSv1.2', requestTimeout: 15000 }, async (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Content-Type', 'application/json');
    try {
      if (req.method !== 'POST' || req.url !== '/v1' || req.headers['content-type'] !== 'application/json') {
        throw new Fault(400, 'invalid');
      }
      const token = /^Bearer ([a-f0-9]{64})$/.exec(req.headers.authorization ?? '')?.[1];
      if (!token) throw new Fault(401, 'unauthorized');
      const chunks = [];
      let size = 0;
      for await (const chunk of req) {
        size += chunk.length;
        if (size > 150000) throw new Fault(413, 'too-large');
        chunks.push(chunk);
      }
      let payload;
      try { payload = JSON.parse(Buffer.concat(chunks).toString()); }
      catch { throw new Fault(400, 'invalid'); }
      res.end(JSON.stringify(store.execute(token, payload)));
    } catch (error) {
      res.statusCode = error instanceof Fault ? error.status : 500;
      res.end(JSON.stringify({ error: error instanceof Fault ? error.message : 'unavailable' }));
    }
  });
}

if (import.meta.main) {
  process.umask(0o077);
  const [mode, file, first, second] = process.argv.slice(2);
  try {
    if (!file || !first || !second) throw new Error();
    const store = openStore(file);
    if (mode === 'enroll' && !process.stdin.isTTY) {
      store.enroll(first, second, readFileSync(0, 'utf8').trim());
      store.close();
    } else if (mode === 'serve') {
      const listener = server(store, { cert: readFileSync(first), key: readFileSync(second) });
      listener.listen(8743, '127.0.0.1');
    } else throw new Error();
  } catch {
    console.error('Check provisioning, private storage and TLS configuration.');
    process.exitCode = 1;
  }
}
