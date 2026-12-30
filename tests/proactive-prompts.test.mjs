import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import vm from 'node:vm';
import ts from 'typescript';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');
const overlaySrc = fs.readFileSync(path.join(repoRoot, 'src/overlay.ts'), 'utf8');
const apiSrc = fs.readFileSync(path.join(repoRoot, 'src/lib/api.ts'), 'utf8');
const appCss = fs.readFileSync(path.join(repoRoot, 'src/styles/app.css'), 'utf8');

function extractBetween(source, startMarker, endMarker) {
  const start = source.indexOf(startMarker);
  assert.notEqual(start, -1, `Missing start marker: ${startMarker}`);
  const end = source.indexOf(endMarker, start);
  assert.notEqual(end, -1, `Missing end marker: ${endMarker}`);
  return source.slice(start, end);
}

function transpile(code) {
  return ts.transpileModule(code, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.CommonJS,
      strict: true,
    },
  }).outputText;
}

function loadHintController(mockApi, initialState) {
  const block = extractBetween(overlaySrc, 'const HINT_SNOOZE_MS =', 'function liveTools(');
  const rendered = [];
  const timers = [];
  let timerId = 1;
  const sandbox = {
    api: mockApi,
    state: initialState,
    renderAnswerBody: () => rendered.push('render'),
    document: {
      createElement: (tag) => ({
        tag,
        className: '',
        textContent: '',
        type: '',
        children: [],
        onclick: null,
        append(...nodes) {
          this.children.push(...nodes);
        },
      }),
      querySelector: () => null,
    },
    setTimeout: (fn, ms) => {
      const id = timerId++;
      timers.push({ id, fn, ms, cleared: false });
      return id;
    },
    clearTimeout: (id) => {
      const entry = timers.find((t) => t.id === id);
      if (entry) entry.cleared = true;
    },
  };
  vm.runInNewContext(
    transpile(
      block +
        '\nexports.__api = { getState: () => ({ hintEnabled, hintViewOpen, hintEpoch, hintRows, hintMessage, dismissed: [...hintDismissed], snoozed: [...hintSnoozed.entries()] }), setEnabled: (v) => { hintEnabled = v; hintViewOpen = v; }, dismiss: (id) => hintDismissed.add(id), snooze: (id, until) => { hintSnoozed.set(id, until); scheduleSnoozeWake(); }, visibleHints, activeSnoozedCount, refreshHints, onHintScopeChanged, disableHints, resetHints, renderHintCards };'
    ),
    { ...sandbox, exports: (sandbox.exports = {}), module: { exports: {} } },
    { filename: 'hints.ts' }
  );
  return { ctrl: sandbox.exports.__api, rendered, timers };
}

const baseSnap = (pack = ['p1', 'r1']) => ({
  sessionId: 's1',
  sessionPhase: 'active',
  settings: { language: 'en' },
  questionScope: { sessionId: 's1', destinationKey: 'local', pack },
});

test('proactive hints default off, expose api binding, and avoid innerHTML', () => {
  assert.ok(apiSrc.includes("invoke<Suggestion[]>('live_suggestions'"));
  const block = extractBetween(overlaySrc, 'const HINT_SNOOZE_MS =', 'function liveTools(');
  assert.ok(block.includes('let hintEnabled = false;'));
  assert.equal(block.includes('innerHTML'), false);
  assert.ok(appCss.includes('.hint-card.is-contradiction'));
  assert.ok(appCss.includes('.hint-card.is-objection'));
  assert.ok(appCss.includes('.hint-card.is-open_question'));
});

test('scope change clears stale cards immediately and drops outdated responses', async () => {
  const resolvers = [];
  const mockApi = {
    liveSuggestions: () =>
      new Promise((resolve) => {
        resolvers.push(resolve);
      }),
  };
  const state = {
    snapshot: baseSnap(['p1', 'r1']),
    includeTranscript: true,
    pendingSnapshot: null,
    aiStatus: 'idle',
  };
  const { ctrl } = loadHintController(mockApi, state);
  ctrl.setEnabled(true);

  const first = ctrl.refreshHints(false);
  state.snapshot = baseSnap(['p2', 'r1']);
  ctrl.onHintScopeChanged();
  assert.equal(ctrl.getState().hintRows.length, 0);

  resolvers[0]([
    {
      id: 'stale-1',
      kind: 'contradiction',
      callRef: '01:00',
      callQuote: 'Old brief quote',
      sourceRef: 'Old Brief',
      sourceQuote: 'Old decision',
      uncertain: true,
    },
  ]);
  await first;
  assert.equal(ctrl.getState().hintRows.length, 0, 'stale response must be ignored');

  resolvers[1]([
    {
      id: 'fresh-1',
      kind: 'open_question',
      callRef: null,
      callQuote: null,
      sourceRef: 'New Brief',
      sourceQuote: '- Confirm SLA',
      uncertain: false,
    },
  ]);
  await Promise.resolve();
  await Promise.resolve();
  assert.deepEqual(
    ctrl.getState().hintRows.map((x) => x.id),
    ['fresh-1']
  );
});

test('busy state and transcript opt-out reject in-flight results without a second request', async () => {
  const state = { snapshot: baseSnap(), includeTranscript: true, aiStatus: 'idle' };
  const { ctrl } = loadHintController({ liveSuggestions: async () => [{ id: 'old' }] }, state);
  ctrl.setEnabled(true);
  const first = ctrl.refreshHints();
  state.aiStatus = 'queued';
  await first;
  assert.equal(ctrl.getState().hintRows.length, 0);
  state.aiStatus = 'idle';
  const second = ctrl.refreshHints();
  state.includeTranscript = false;
  await second;
  assert.equal(ctrl.getState().hintRows.length, 0);
});

test('dismiss persists across refreshes and snooze expiry re-validates via backend', async () => {
  let calls = 0;
  const mockApi = {
    liveSuggestions: async () => {
      calls += 1;
      if (calls <= 2) {
        return [
          {
            id: 'h1',
            kind: 'contradiction',
            callRef: '02:00',
            callQuote: 'Move launch to Monday',
            sourceRef: 'Brief',
            sourceQuote: 'Launch Friday',
            uncertain: true,
          },
          {
            id: 'h2',
            kind: 'objection',
            callRef: '02:10',
            callQuote: 'Budget risk',
            sourceRef: null,
            sourceQuote: null,
            uncertain: true,
          },
        ];
      }
      // After snooze expires, h1 is no longer valid in the window.
      return [];
    },
  };
  const state = {
    snapshot: baseSnap(),
    includeTranscript: true,
    pendingSnapshot: null,
    aiStatus: 'idle',
  };
  const { ctrl, timers } = loadHintController(mockApi, state);
  ctrl.setEnabled(true);
  await ctrl.refreshHints(false);
  ctrl.dismiss('h2');
  await ctrl.refreshHints(false);
  assert.deepEqual(ctrl.visibleHints().map((x) => x.id), ['h1']);

  ctrl.snooze('h1', Date.now() + 1000);
  assert.equal(ctrl.visibleHints().length, 0);
  assert.equal(ctrl.activeSnoozedCount(), 1);
  assert.equal(timers.length, 1);

  // Simulate expiry and backend re-check.
  ctrl.snooze('h1', Date.now() - 1);
  timers[0].fn();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls, 3, 'snooze expiry must re-query backend');
  assert.equal(ctrl.visibleHints().length, 0);

  ctrl.resetHints();
  assert.equal(ctrl.getState().hintEnabled, false);
  assert.equal(ctrl.getState().dismissed.length, 0);
  assert.equal(ctrl.getState().snoozed.length, 0);
});
