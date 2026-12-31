import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import test from 'node:test';

const root = path.resolve(import.meta.dirname, '..');
const htmlPath = path.join(root, 'website', 'index.html');
const html = readFileSync(htmlPath, 'utf8');

test('product website keeps balanced meeting-assistant scenarios and bilingual parity', () => {
  const scenarios = [...html.matchAll(/<div class="cases"[\s\S]*?<\/div>/g)][0]?.[0] ?? '';
  const tabIds = [...scenarios.matchAll(/id="([^"]+)"/g)].map(match => match[1]);
  assert.deepEqual(tabIds, ['sync', 'client', 'review', 'interview']);

  assert.match(html, /role="radiogroup" aria-label="Interview role"/);
  assert.match(html, /value="candidate" checked/);
  assert.match(html, /value="interviewer"/);
  assert.match(html, /aria-live="polite"/);
  assert.match(html, /data-open-scenario="sync"/);
  assert.match(html, /data-open-scenario="client"/);
  assert.match(html, /data-open-scenario="review"/);
  assert.match(html, /data-open-scenario="interview"/);

  for (const forbidden of ['openglance.app', '/Users/', 'file://', './assets/']) {
    assert.ok(!html.includes(forbidden), `unexpected reference in website/index.html: ${forbidden}`);
  }
  const urls = [...html.matchAll(/https?:\/\/([^/"'\s]+)/g)].map(match => match[1]);
  assert.ok(urls.length > 0 && urls.every(host => host === 'github.com'), `unexpected external host: ${urls.join(', ')}`);
  assert.match(html, /#98/);
  assert.match(html, /#119/);
});

test('product website references existing brand and screenshot assets', () => {
  assert.ok(existsSync(path.join(root, 'docs', 'brand', 'openglance.svg')));
  const views = ['start', 'live', 'recap', 'search', 'tasks'];
  const langs = ['zh', 'en'];
  for (const view of views) {
    for (const lang of langs) {
      const asset = path.join(root, 'docs', 'screenshots', `${view}-${lang}.png`);
      assert.ok(existsSync(asset), `missing screenshot asset: ${asset}`);
    }
  }
});
