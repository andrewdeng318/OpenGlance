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
const i18nSrc = fs.readFileSync(path.join(repoRoot, 'src/lib/i18n.ts'), 'utf8');
const domSrc = fs.readFileSync(path.join(repoRoot, 'src/lib/dom.ts'), 'utf8');
const appCss = fs.readFileSync(path.join(repoRoot, 'src/styles/app.css'), 'utf8');
const tokensCss = fs.readFileSync(path.join(repoRoot, 'src/styles/tokens.css'), 'utf8');

function transpile(code) {
  return ts.transpileModule(code, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.CommonJS,
      strict: true,
    },
  }).outputText;
}

function loadDomHelpers(mockWindow = undefined, mockDocument = undefined) {
  const exportsObj = {};
  const sandbox = {
    exports: exportsObj,
    module: { exports: exportsObj },
    window: mockWindow,
    document: mockDocument,
  };
  vm.runInNewContext(transpile(domSrc), sandbox, { filename: 'dom.ts' });
  return exportsObj;
}

function loadI18n() {
  const exportsObj = {};
  const sandbox = {
    exports: exportsObj,
    module: { exports: exportsObj },
  };
  vm.runInNewContext(transpile(i18nSrc), sandbox, { filename: 'i18n.ts' });
  return exportsObj;
}

function extractBetween(source, startMarker, endMarker) {
  const start = source.indexOf(startMarker);
  assert.notEqual(start, -1, `Missing start marker: ${startMarker}`);
  const end = source.indexOf(endMarker, start);
  assert.notEqual(end, -1, `Missing end marker: ${endMarker}`);
  return source.slice(start, end);
}

test('manual transcript sharing requires a fresh choice for each meeting and destination', () => {
  const block = extractBetween(overlaySrc, 'function transcriptChoice(', 'function syncFromSnapshot(');
  const choose = vm.runInNewContext(transpile(block + '\ntranscriptChoice;'));
  const cloud = {sessionId: 'a', template: {cloud: true}, llmDestination: {isCloud: false, key: 'local'}};
  assert.equal(choose(null, cloud, true), false);
  assert.equal(choose(cloud, cloud, true), true);
  assert.equal(choose(cloud, {...cloud, sessionId: 'b'}, true), false);
  const plain = {sessionId: 'a', llmDestination: {isCloud: true, key: 'first'}};
  assert.equal(choose(plain, {...plain, llmDestination: {isCloud: true, key: 'other'}}, true), false);
  assert.equal(choose(null, {...plain, template: {cloud: false}}, true), false);
});

class MockClassList {
  constructor() {
    this.set = new Set();
  }
  add(...names) {
    for (const name of names) this.set.add(name);
  }
  remove(...names) {
    for (const name of names) this.set.delete(name);
  }
  contains(name) {
    return this.set.has(name);
  }
  toggle(name, force) {
    if (force === undefined) {
      if (this.set.has(name)) {
        this.set.delete(name);
        return false;
      }
      this.set.add(name);
      return true;
    }
    if (force) {
      this.set.add(name);
      return true;
    }
    this.set.delete(name);
    return false;
  }
}

class MockElement {
  constructor(tagName = 'div', id = '') {
    this.tagName = tagName.toUpperCase();
    this.id = id;
    this.className = '';
    this.classList = new MockClassList();
    this.attributes = new Map();
    this.styleProps = new Map();
    this.style = {
      setProperty: (key, value) => this.styleProps.set(key, String(value)),
      getPropertyValue: (key) => this.styleProps.get(key) ?? '',
    };
    this.listeners = new Map();
    this.listenerStats = { added: [], removed: [] };
    this.children = [];
    this.parentNode = null;
    this.isConnected = true;
    this.hidden = false;
    this.clientHeight = 0;
    this.scrollHeight = 0;
    this._scrollTop = 0;
    this.rectHeight = 0;
    this.capturedPointers = new Set();
    this.throwOnCapture = false;
    this._textContent = '';
    this.dataset = {};
  }

  get scrollTop() {
    return this._scrollTop;
  }
  set scrollTop(value) {
    this._scrollTop = value;
  }

  get textContent() {
    return this._textContent;
  }
  set textContent(value) {
    this._textContent = String(value ?? '');
    if (this._textContent === '') {
      this.children = [];
    }
  }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  append(...nodes) {
    for (const node of nodes) this.appendChild(node);
  }

  getBoundingClientRect() {
    return { height: this.rectHeight, width: 520, top: 0, left: 0, right: 520, bottom: this.rectHeight };
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }
  getAttribute(name) {
    return this.attributes.has(name) ? this.attributes.get(name) : null;
  }
  removeAttribute(name) {
    this.attributes.delete(name);
  }

  setPointerCapture(pointerId) {
    if (this.throwOnCapture) {
      throw new Error('Pointer capture unavailable');
    }
    this.capturedPointers.add(pointerId);
  }
  hasPointerCapture(pointerId) {
    return this.capturedPointers.has(pointerId);
  }
  releasePointerCapture(pointerId) {
    this.capturedPointers.delete(pointerId);
  }

  addEventListener(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type).add(fn);
    this.listenerStats.added.push(type);
  }
  removeEventListener(type, fn) {
    this.listeners.get(type)?.delete(fn);
    this.listenerStats.removed.push(type);
  }
  dispatchEvent(type, init = {}) {
    let prevented = false;
    const event = {
      type,
      target: this,
      isPrimary: true,
      button: 0,
      pointerId: 1,
      clientY: 0,
      shiftKey: false,
      isComposing: false,
      key: '',
      preventDefault: () => {
        prevented = true;
      },
      ...init,
    };
    for (const fn of [...(this.listeners.get(type) ?? [])]) {
      fn(event);
    }
    return { event, prevented };
  }

  activeListenerCount() {
    let total = 0;
    for (const set of this.listeners.values()) total += set.size;
    return total;
  }
}

function createSplitHarness(initialTrackHeight = 310, barHeight = 10, lang = 'en') {
  const { I18N, getDict, formatAnswerError } = loadI18n();
  /* moved below mockDocument */

  const elementsById = new Map();
  const splitEl = new MockElement('div');
  splitEl.className = 'overlay-split';
  splitEl.clientHeight = initialTrackHeight;

  const txPane = new MockElement('section', 'ov-transcript');
  txPane.clientHeight = 108;
  txPane.scrollHeight = 400;

  const txRows = new MockElement('div', 'ov-transcript-rows');
  const jumpBtn = new MockElement('button', 'ov-jump-latest');
  jumpBtn.hidden = true;
  txPane.append(txRows, jumpBtn);

  const splitterEl = new MockElement('div', 'ov-split');
  splitterEl.rectHeight = barHeight;

  const ansPane = new MockElement('section', 'ov-answer-body');
  ansPane.clientHeight = Math.max(0, initialTrackHeight - barHeight - 108);
  ansPane.scrollHeight = 500;

  for (const el of [txPane, txRows, jumpBtn, splitterEl, ansPane]) {
    elementsById.set(el.id, el);
  }

  let nextRafId = 1;
  const rafQueue = new Map();
  const canceledRafs = [];
  const windowListeners = new Map();
  const windowListenerStats = { added: [], removed: [] };

  const mockWindow = {
    requestAnimationFrame(cb) {
      const id = nextRafId++;
      rafQueue.set(id, cb);
      return id;
    },
    cancelAnimationFrame(id) {
      if (rafQueue.delete(id)) canceledRafs.push(id);
    },
    addEventListener(type, fn) {
      if (!windowListeners.has(type)) windowListeners.set(type, new Set());
      windowListeners.get(type).add(fn);
      windowListenerStats.added.push(type);
    },
    removeEventListener(type, fn) {
      windowListeners.get(type)?.delete(fn);
      windowListenerStats.removed.push(type);
    },
    dispatchEvent(type, init = {}) {
      for (const fn of [...(windowListeners.get(type) ?? [])]) {
        fn({ type, ...init });
      }
    },
    matchMedia() {
      return { matches: false };
    },
    activeListenerCount() {
      let total = 0;
      for (const set of windowListeners.values()) total += set.size;
      return total;
    },
  };

  const docAttrs = new Map();
  const mockDocument = {
    documentElement: {
      setAttribute: (k, v) => docAttrs.set(k, String(v)),
      getAttribute: (k) => docAttrs.get(k) ?? null,
    },
    getElementById: (id) => elementsById.get(id) ?? null,
    createElement: (tag) => new MockElement(tag),
  };

  const { renderSafeMarkdown, applyAppearance } = loadDomHelpers(mockWindow, mockDocument);
  const observers = [];
  class MockResizeObserver {
    constructor(cb) {
      this.cb = cb;
      this.observed = [];
      this.disconnected = false;
      observers.push(this);
    }
    observe(target) {
      this.observed.push(target);
    }
    disconnect() {
      this.disconnected = true;
    }
    trigger() {
      if (!this.disconnected) this.cb([]);
    }
  }

  const splitBlock = extractBetween(overlaySrc, 'const SPLIT_DEFAULT_TX =', 'function dotClass(');
  const sourceFn = extractBetween(overlaySrc, 'function visibleCaptureSource(', 'function applyVisualPrefs(');
  const answerBlock = extractBetween(overlaySrc, 'function currentAnswer(', 'function renderTranscriptRows(');
  const txBlock = extractBetween(overlaySrc, 'function renderTranscriptRows(', 'function render(): void');

  const state = {
    snapshot: { settings: { language: lang, appearance: 'dark' } },
    segments: [],
    answers: [],
    activeAnswerIdx: -1,
    activeRequestId: null,
    aiStatus: 'idle',
    streamingText: '',
    streamingError: null,
    autoScrollTx: true,
    txHiddenBelow: false,
  };

  const sandbox = {
    window: mockWindow,
    document: mockDocument,
    ResizeObserver: MockResizeObserver,
    state,
    getDict,
    formatAnswerError,
    renderSafeMarkdown,
    applyAppearance,
    I18N,
    Number,
    Math,
    String,
    Boolean,
  };

  const combinedTs = `
${sourceFn}
${splitBlock}
${answerBlock}
${txBlock}
globalThis.__api = {
  SPLIT_DEFAULT_TX,
  SPLIT_MIN_TX,
  SPLIT_MIN_ANSWER,
  SPLIT_BAR_FALLBACK,
  SPLIT_KEY_STEP,
  SPLIT_KEY_SHIFT_STEP,
  SCROLL_PIN_THRESHOLD,
  resolveSplit,
  bindSplit,
  clearActiveSplit,
  updateJumpLatestButton,
  answerViewKey,
  renderAnswerBody,
  renderTranscriptRows,
  setScrollTopSafe,
  getState: () => ({
    transcriptRatio,
    lastTxScrollTop,
    txExpectedScrollTop,
    lastAnswerViewKey,
    lastAnswerScrollTop,
    answerPinnedBottom,
    answerExpectedScrollTop,
  }),
  setRatio: (val) => { transcriptRatio = val; },
  setDispose: (fn) => { disposeSplit = fn; },
};
`;

  vm.runInNewContext(transpile(combinedTs), sandbox, { filename: 'overlay-split-extract.ts' });

  const flushRaf = () => {
    const entries = [...rafQueue.entries()];
    rafQueue.clear();
    for (const [, cb] of entries) cb();
    return entries.length;
  };

  return {
    api: sandbox.__api,
    state,
    elementsById,
    splitEl,
    txPane,
    txRows,
    jumpBtn,
    splitterEl,
    ansPane,
    mockWindow,
    mockDocument,
    docAttrs,
    observers,
    rafQueue,
    canceledRafs,
    windowListenerStats,
    flushRaf,
    mountNewNodes(trackHeight, nextBarHeight = barHeight) {
      const nextSplit = new MockElement('div');
      nextSplit.className = 'overlay-split';
      nextSplit.clientHeight = trackHeight;
      const nextTx = new MockElement('section', 'ov-transcript');
      nextTx.clientHeight = 108;
      nextTx.scrollHeight = 400;
      const nextRows = new MockElement('div', 'ov-transcript-rows');
      const nextJump = new MockElement('button', 'ov-jump-latest');
      nextJump.hidden = true;
      nextTx.append(nextRows, nextJump);
      const nextSplitter = new MockElement('div', 'ov-split');
      nextSplitter.rectHeight = nextBarHeight;
      const nextAns = new MockElement('section', 'ov-answer-body');
      nextAns.clientHeight = Math.max(0, trackHeight - nextBarHeight - 108);
      nextAns.scrollHeight = 500;
      for (const el of [nextTx, nextRows, nextJump, nextSplitter, nextAns]) {
        elementsById.set(el.id, el);
      }
      return {
        splitEl: nextSplit,
        splitterEl: nextSplitter,
        txPane: nextTx,
        txRows: nextRows,
        jumpBtn: nextJump,
        ansPane: nextAns,
      };
    },
    getDict,
    applyAppearance,
  };
}

function parseHex(hex) {
  const clean = hex.trim().replace('#', '');
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return [r, g, b];
}

function parseRgba(str) {
  const m = str.match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/);
  assert.ok(m, `Cannot parse color: ${str}`);
  return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? 1 : Number(m[4])];
}

function parseRgbTriplet(str) {
  const parts = str.split(',').map((s) => Number(s.trim()));
  assert.equal(parts.length, 3, `Invalid RGB triplet: ${str}`);
  return parts;
}

function composite(fgRgba, bgRgb) {
  const a = fgRgba[3];
  return [
    fgRgba[0] * a + bgRgb[0] * (1 - a),
    fgRgba[1] * a + bgRgb[1] * (1 - a),
    fgRgba[2] * a + bgRgb[2] * (1 - a),
  ];
}

function luminance(rgb) {
  const chan = rgb.map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * chan[0] + 0.7152 * chan[1] + 0.0722 * chan[2];
}

function contrastRatio(c1, c2) {
  const l1 = luminance(c1);
  const l2 = luminance(c2);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function extractVars(cssBlock) {
  const map = new Map();
  for (const m of cssBlock.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
    map.set(m[1], m[2].trim());
  }
  return map;
}

test('resolveSplit handles boundary heights, default target, invalid ratios, and scaling sequence', () => {
  const { api } = createSplitHarness();
  const cases = [
    { A: -10, ratio: null, tx: 0, answer: 0, disabled: true },
    { A: Number.NaN, ratio: 0.5, tx: 0, answer: 0, disabled: true },
    { A: Number.POSITIVE_INFINITY, ratio: 0.5, tx: 0, answer: 0, disabled: true },
    { A: 0, ratio: null, tx: 0, answer: 0, disabled: true },
    { A: 63, ratio: 0.6, tx: 31.5, answer: 31.5, disabled: true },
    { A: 64, ratio: 0.6, tx: 32, answer: 32, disabled: true },
    { A: 167, ratio: 0.6, tx: 83.5, answer: 83.5, disabled: true },
    { A: 168, ratio: null, tx: 72, answer: 96, disabled: true },
    { A: 168.5, ratio: null, tx: 72.5, answer: 96, disabled: true },
    { A: 169, ratio: null, tx: 73, answer: 96, disabled: false },
    { A: 204, ratio: null, tx: 108, answer: 96, disabled: false },
    { A: 300, ratio: null, tx: 108, answer: 192, disabled: false },
    { A: 300, ratio: 0, tx: 72, answer: 228, disabled: false },
    { A: 300, ratio: 1, tx: 204, answer: 96, disabled: false },
    { A: 300, ratio: -0.5, tx: 72, answer: 228, disabled: false },
    { A: 300, ratio: 1.5, tx: 204, answer: 96, disabled: false },
    { A: 300, ratio: Number.NaN, tx: 108, answer: 192, disabled: false },
    { A: 300, ratio: Number.NEGATIVE_INFINITY, tx: 108, answer: 192, disabled: false },
  ];

  for (const c of cases) {
    const out = api.resolveSplit(c.A, c.ratio);
    assert.equal(out.tx, c.tx, `tx mismatch for A=${c.A}, ratio=${c.ratio}`);
    assert.equal(out.answer, c.answer, `answer mismatch for A=${c.A}, ratio=${c.ratio}`);
    assert.equal(out.disabled, c.disabled, `disabled mismatch for A=${c.A}, ratio=${c.ratio}`);
  }

  // Design/architecture 60% scaling sequence with 10px bar: track 310 -> 190 -> 130 -> 10 -> 310
  const seq = [
    [310, 180, 120, false],
    [190, 84, 96, false],
    [130, 60, 60, true],
    [10, 0, 0, true],
    [310, 180, 120, false],
  ];
  for (const [track, expectedTx, expectedAns, expectedDisabled] of seq) {
    const res = api.resolveSplit(Math.max(0, track - 10), 0.6);
    assert.equal(res.tx, expectedTx);
    assert.equal(res.answer, expectedAns);
    assert.equal(res.disabled, expectedDisabled);
  }
});

test('resolveSplit exhaustive sweep preserves invariants across 49,164 combinations', () => {
  const { api } = createSplitHarness();
  const ratios = [null, 0, 0.25, 0.4, 0.6, 0.85, 1, -0.5, 1.5, Number.NaN, Infinity, -Infinity];
  let checked = 0;

  for (let available = 0; available <= 1024; available += 0.25) {
    for (const ratio of ratios) {
      const m = api.resolveSplit(available, ratio);
      assert.ok(Number.isFinite(m.tx) && Number.isFinite(m.answer));
      assert.ok(m.tx >= 0 && m.answer >= 0);
      assert.ok(Math.abs(m.tx + m.answer - available) < 1e-9);
      assert.ok(m.tx >= m.min - 1e-9 && m.tx <= m.max + 1e-9);
      if (available >= 168) {
        assert.equal(m.min, 72);
        assert.equal(m.max, available - 96);
        assert.ok(m.tx >= 72 && m.answer >= 96);
        assert.equal(m.disabled, m.max - m.min < 1);
      } else {
        assert.equal(m.tx, available / 2);
        assert.equal(m.answer, available / 2);
        assert.equal(m.disabled, true);
      }
      checked += 1;
    }
  }
  assert.equal(checked, 4097 * ratios.length);
});

test('bindSplit initial mount, click without drag does not freeze ratio, and drag coalesces in rAF', () => {
  const h = createSplitHarness(310, 10, 'en');
  const dispose = h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('en'));

  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');
  assert.equal(h.splitterEl.getAttribute('aria-valuenow'), '36');
  assert.equal(h.splitterEl.getAttribute('aria-valuetext'), 'Transcript 36%');
  assert.equal(h.splitterEl.getAttribute('aria-disabled'), null);
  assert.equal(h.api.getState().transcriptRatio, null);

  // Plain click (no movement) must not freeze default ratio
  const clickDown = h.splitterEl.dispatchEvent('pointerdown', { clientY: 120 });
  assert.equal(clickDown.prevented, true);
  assert.equal(h.splitterEl.classList.contains('is-dragging'), true);
  h.splitterEl.dispatchEvent('pointerup', { clientY: 120 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  assert.equal(h.api.getState().transcriptRatio, null);
  assert.equal(h.splitterEl.hasPointerCapture(1), false);

  // Coalesced drag: multiple pointermove events share a single rAF frame
  h.splitterEl.dispatchEvent('pointerdown', { clientY: 100 });
  h.splitterEl.dispatchEvent('pointermove', { clientY: 130 });
  h.splitterEl.dispatchEvent('pointermove', { clientY: 160 });
  h.splitterEl.dispatchEvent('pointermove', { clientY: 180 });
  assert.equal(h.rafQueue.size, 1);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');
  assert.equal(h.flushRaf(), 1);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '188px');
  assert.equal(h.splitterEl.getAttribute('aria-valuenow'), '63');
  assert.equal(h.splitterEl.getAttribute('aria-valuetext'), 'Transcript 63%');

  // Final pointerup commits last coordinate synchronously and cancels pending frame
  h.splitterEl.dispatchEvent('pointermove', { clientY: 196 });
  assert.equal(h.rafQueue.size, 1);
  h.splitterEl.dispatchEvent('pointerup', { clientY: 204 });
  assert.equal(h.rafQueue.size, 0);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '204px');
  assert.equal(h.api.getState().transcriptRatio, 204 / 300);

  // Pushing past max clamps without moving beyond 204px
  h.splitterEl.dispatchEvent('pointerdown', { clientY: 200 });
  h.splitterEl.dispatchEvent('pointerup', { clientY: 500 });
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '204px');
  assert.equal(h.api.getState().transcriptRatio, 204 / 300);

  dispose();
});

test('bindSplit ignores invalid pointer inputs, handles capture failure, and blocks concurrent drags', () => {
  const h = createSplitHarness(310, 10, 'en');
  const dispose = h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('en'));

  // Non-primary pointer & right-click ignored
  h.splitterEl.dispatchEvent('pointerdown', { isPrimary: false, button: 0, pointerId: 2, clientY: 100 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  h.splitterEl.dispatchEvent('pointerdown', { isPrimary: true, button: 2, pointerId: 3, clientY: 100 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);

  // setPointerCapture throwing fails safely without entering drag state
  h.splitterEl.throwOnCapture = true;
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 4, clientY: 100 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  h.splitterEl.throwOnCapture = false;

  // Overlapping second pointer while dragging is ignored
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 10, clientY: 100 });
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 11, clientY: 100 });
  assert.equal(h.splitterEl.hasPointerCapture(10), true);
  assert.equal(h.splitterEl.hasPointerCapture(11), false);
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 11, clientY: 200 });
  h.flushRaf();
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');

  // Interrupts preserve last valid ratio and release capture
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 10, clientY: 150 });
  h.flushRaf();
  assert.ok(Math.abs(Number.parseFloat(h.splitEl.style.getPropertyValue('--ov-tx-height')) - 158) < 1e-9);
  h.splitterEl.dispatchEvent('pointercancel', { pointerId: 10 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  assert.equal(h.splitterEl.hasPointerCapture(10), false);
  assert.equal(h.api.getState().transcriptRatio, 158 / 300);

  // lostpointercapture clears drag
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 12, clientY: 150 });
  h.splitterEl.dispatchEvent('lostpointercapture', { pointerId: 12 });
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);

  // window.blur clears drag and cancels pending rAF
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 13, clientY: 150 });
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 13, clientY: 180 });
  assert.equal(h.rafQueue.size, 1);
  h.mockWindow.dispatchEvent('blur');
  assert.equal(h.rafQueue.size, 0);
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  assert.equal(h.splitterEl.hasPointerCapture(13), false);

  dispose();
});

test('bindSplit keyboard controls, IME filtering, dblclick reset, and Chinese ARIA value text', () => {
  const h = createSplitHarness(310, 10, 'zh');
  const dispose = h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('zh'));
  assert.equal(h.splitterEl.getAttribute('aria-valuetext'), '转写 36%');

  // ArrowUp increases transcript by 8px, ArrowDown decreases by 8px
  for (const modifier of ['ctrlKey', 'altKey', 'metaKey']) {
    const result = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowUp', [modifier]: true });
    assert.equal(result.prevented, false);
    assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');
  }
  let r = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowUp' });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '116px');

  r = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowDown' });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');

  // Shift step = 32px
  r = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowUp', shiftKey: true });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '140px');

  r = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowDown', shiftKey: true });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');

  // Home / End go to min / max without wrapping
  r = h.splitterEl.dispatchEvent('keydown', { key: 'Home' });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '72px');
  h.splitterEl.dispatchEvent('keydown', { key: 'ArrowDown' });
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '72px');

  r = h.splitterEl.dispatchEvent('keydown', { key: 'End' });
  assert.equal(r.prevented, true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '204px');
  h.splitterEl.dispatchEvent('keydown', { key: 'ArrowUp' });
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '204px');

  // IME composing and unrelated keys are ignored without preventDefault
  r = h.splitterEl.dispatchEvent('keydown', { key: 'ArrowDown', isComposing: true });
  assert.equal(r.prevented, false);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '204px');
  for (const key of ['Enter', 'Tab', 'ArrowLeft', 'ArrowRight', 'a']) {
    r = h.splitterEl.dispatchEvent('keydown', { key });
    assert.equal(r.prevented, false);
  }

  // Double click resets to null (108px target)
  h.splitterEl.dispatchEvent('dblclick');
  assert.equal(h.api.getState().transcriptRatio, null);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '108px');
  assert.equal(h.splitterEl.getAttribute('aria-valuetext'), '转写 36%');

  dispose();
});

test('ResizeObserver handles shrink/compact/disabled mid-drag, rebase when still enabled, and ratio restore', () => {
  const h = createSplitHarness(310, 10, 'en');
  const dispose = h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('en'));

  // Set user ratio to 0.68 (204 / 300)
  h.splitterEl.dispatchEvent('pointerdown', { clientY: 100 });
  h.splitterEl.dispatchEvent('pointerup', { clientY: 196 });
  assert.equal(h.api.getState().transcriptRatio, 204 / 300);

  // Mid-drag resize while still enabled rebases origin without jump
  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 2, clientY: 200 });
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 2, clientY: 190 }); // pending queued
  h.splitEl.clientHeight = 250; // available = 240, max = 144, tx = 144
  h.observers[0].trigger();
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '144px');
  assert.equal(h.rafQueue.size, 0);
  // Move up 14px from lastY (190 -> 176) adjusts relative to rebased startTx 144 -> 130
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 2, clientY: 176 });
  h.flushRaf();
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '130px');
  const savedRatio = h.api.getState().transcriptRatio;
  assert.ok(Math.abs(savedRatio - 130 / 240) < 1e-9);

  // Shrink below 168 mid-drag ends capture, disables splitter, enables .is-compact below 48px, preserves ratio
  h.splitEl.clientHeight = 90; // available = 80 -> 40/40 (< 48)
  h.observers[0].trigger();
  assert.equal(h.splitterEl.classList.contains('is-dragging'), false);
  assert.equal(h.splitterEl.hasPointerCapture(2), false);
  assert.equal(h.splitterEl.getAttribute('aria-disabled'), 'true');
  assert.equal(h.splitEl.classList.contains('is-compact'), true);
  assert.equal(h.splitEl.style.getPropertyValue('--ov-tx-height'), '40px');
  assert.equal(h.api.getState().transcriptRatio, savedRatio);

  // Disabled state ignores keyboard and dblclick without mutating ratio
  h.splitterEl.dispatchEvent('keydown', { key: 'ArrowUp' });
  h.splitterEl.dispatchEvent('dblclick');
  assert.equal(h.api.getState().transcriptRatio, savedRatio);

  // Restoring height removes disabled/compact and replays preserved ratio
  h.splitEl.clientHeight = 410; // available = 400
  h.observers[0].trigger();
  assert.equal(h.splitterEl.getAttribute('aria-disabled'), null);
  assert.equal(h.splitEl.classList.contains('is-compact'), false);
  const expectedTx = (130 / 240) * 400;
  assert.ok(Math.abs(Number.parseFloat(h.splitEl.style.getPropertyValue('--ov-tx-height')) - expectedTx) < 0.01);

  dispose();
});

test('dispose is idempotent and symmetrically removes all listeners and disconnects observer', () => {
  const h = createSplitHarness(310, 10, 'en');
  const dispose = h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('en'));

  assert.equal(h.splitterEl.listenerStats.added.length, 7);
  assert.equal(h.txPane.listenerStats.added.length, 1);
  assert.equal(h.ansPane.listenerStats.added.length, 1);
  assert.equal(h.windowListenerStats.added.length, 1);
  assert.equal(h.observers.length, 1);
  assert.equal(h.observers[0].disconnected, false);

  h.splitterEl.dispatchEvent('pointerdown', { pointerId: 5, clientY: 100 });
  h.splitterEl.dispatchEvent('pointermove', { pointerId: 5, clientY: 140 });
  assert.equal(h.rafQueue.size, 1);

  dispose();
  dispose(); // second call must be a no-op

  assert.equal(h.rafQueue.size, 0);
  assert.equal(h.splitterEl.hasPointerCapture(5), false);
  assert.equal(h.splitterEl.activeListenerCount(), 0);
  assert.equal(h.txPane.activeListenerCount(), 0);
  assert.equal(h.ansPane.activeListenerCount(), 0);
  assert.equal(h.mockWindow.activeListenerCount(), 0);
  assert.equal(h.observers[0].disconnected, true);
  assert.deepEqual([...h.splitterEl.listenerStats.removed].sort(), [...h.splitterEl.listenerStats.added].sort());
});

test('scroll intent, programmatic echo suppression, streaming updates, XSS safety, and pill/theme persistence', () => {
  const h = createSplitHarness(310, 10, 'en');
  h.api.setDispose(h.api.bindSplit(h.splitEl, h.splitterEl, h.txPane, h.ansPane, h.getDict('en')));

  // Transcript starts pinned to bottom
  h.state.segments = [{ channel: 'mic', text: '<img src=x onerror=alert(1)>' }];
  h.api.renderTranscriptRows();
  assert.equal(h.txRows.children.length, 1);
  assert.equal(h.txRows.children[0].children[1].textContent, '<img src=x onerror=alert(1)>');
  assert.equal(h.jumpBtn.hidden, true);
  assert.equal(h.txPane.scrollTop, 292); // 400 - 108

  // Programmatic scroll echo must NOT flip autoScrollTx
  h.txPane.dispatchEvent('scroll');
  assert.equal(h.state.autoScrollTx, true);
  assert.equal(h.api.getState().txExpectedScrollTop, null);

  // Real user scroll away from bottom flips autoScrollTx=false
  h.txPane.scrollTop = 40;
  h.txPane.dispatchEvent('scroll');
  assert.equal(h.state.autoScrollTx, false);

  // New streaming segment while scrolled up shows sticky jump button without clearing scrollTop
  h.state.segments.push({ channel: 'system_audio', text: 'Next synthetic line' });
  h.state.txHiddenBelow = true;
  h.api.renderTranscriptRows();
  assert.equal(h.jumpBtn.hidden, false);
  assert.equal(h.txPane.scrollTop, 40);
  assert.equal(h.txRows.children.length, 2);

  // User manually scrolls back to bottom clears unread flag and hides jump button
  h.txPane.scrollTop = 280; // 400 - 280 - 108 = 12 < 24
  h.txPane.dispatchEvent('scroll');
  assert.equal(h.state.autoScrollTx, true);
  assert.equal(h.state.txHiddenBelow, false);
  assert.equal(h.jumpBtn.hidden, true);

  // Streaming answer pane: follow when pinned, stay put when scrolled up, reset on view switch
  h.state.aiStatus = 'queued';
  h.state.activeRequestId = 'req-1';
  h.api.renderAnswerBody();
  assert.equal(h.api.getState().lastAnswerViewKey, 'queued:req-1');
  assert.equal(h.ansPane.scrollTop, 0);

  h.state.aiStatus = 'streaming';
  h.state.streamingText = 'First token';
  h.api.renderAnswerBody();
  assert.equal(h.api.getState().lastAnswerViewKey, 'stream:req-1');
  assert.equal(h.ansPane.scrollTop, 0);

  // Simulate real browser layout: scrollHeight grows while renderAnswerContent appends nodes.
  let nextStreamScrollHeight = 500;
  const origAppend = h.ansPane.append.bind(h.ansPane);
  h.ansPane.append = (...nodes) => {
    origAppend(...nodes);
    h.ansPane.scrollHeight = nextStreamScrollHeight;
  };

  // Pin to bottom during stream
  h.ansPane.scrollTop = h.ansPane.scrollHeight - h.ansPane.clientHeight;
  h.ansPane.dispatchEvent('scroll');
  nextStreamScrollHeight = 700;
  h.state.streamingText += ' more tokens';
  h.api.renderAnswerBody();
  assert.equal(h.ansPane.scrollTop, 700 - h.ansPane.clientHeight);

  // Scroll up during stream -> stays put on next token even as scrollHeight grows
  h.ansPane.scrollTop = 80;
  h.ansPane.dispatchEvent('scroll');
  nextStreamScrollHeight = 900;
  h.state.streamingText += ' even more';
  h.api.renderAnswerBody();
  assert.equal(h.ansPane.scrollTop, 80);

  // Complete answer switches view key -> resets scrollTop to 0
  h.state.aiStatus = 'completed';
  h.state.activeRequestId = null;
  h.state.answers = [
    {
      answerId: 'ans-1',
      question: 'Q',
      content: 'Done',
      status: 'completed',
      providerLabel: 'Synth',
      model: 'mock',
      pinned: false,
    },
  ];
  h.state.activeAnswerIdx = 0;
  h.api.renderAnswerBody();
  assert.equal(h.api.getState().lastAnswerViewKey, 'ans:ans-1');
  assert.equal(h.ansPane.scrollTop, 0);

  // Empty transcript clears unread and hides button
  h.state.segments = [];
  h.state.txHiddenBelow = true;
  h.api.renderTranscriptRows();
  assert.equal(h.state.txHiddenBelow, false);
  assert.equal(h.jumpBtn.hidden, true);

  // Adjust ratio, collapse to pill (clearActiveSplit), switch theme, re-expand -> ratio preserved
  h.splitterEl.dispatchEvent('pointerdown', { clientY: 100 });
  h.splitterEl.dispatchEvent('pointerup', { clientY: 150 });
  assert.equal(h.api.getState().transcriptRatio, 158 / 300);

  h.api.clearActiveSplit();
  assert.equal(h.observers[0].disconnected, true);
  h.applyAppearance('light');
  assert.equal(h.docAttrs.get('data-theme'), 'light');

  const reExpanded = h.mountNewNodes(310, 10);
  const dispose2 = h.api.bindSplit(
    reExpanded.splitEl,
    reExpanded.splitterEl,
    reExpanded.txPane,
    reExpanded.ansPane,
    h.getDict('en')
  );
  assert.ok(Math.abs(Number.parseFloat(reExpanded.splitEl.style.getPropertyValue('--ov-tx-height')) - 158) < 1e-9);
  reExpanded.splitterEl.dispatchEvent('keydown', { key: 'ArrowDown' });
  assert.ok(Math.abs(Number.parseFloat(reExpanded.splitEl.style.getPropertyValue('--ov-tx-height')) - 150) < 1e-9);
  dispose2();
});

test('i18n dictionaries, dom XSS guards, CSS layout contract, and WCAG contrast >= 3:1', () => {
  const { I18N } = loadI18n();
  for (const lang of ['en', 'zh']) {
    for (const key of ['ovTranscriptLabel', 'ovAnswerLabel', 'ovSplitLabel', 'ovSplitValue']) {
      assert.ok(key in I18N[lang], `Missing I18N.${lang}.${key}`);
    }
  }
  assert.equal(I18N.en.ovSplitValue(42), 'Transcript 42%');
  assert.equal(I18N.zh.ovSplitValue(42), '转写 42%');

  const { esc, renderSafeMarkdown } = loadDomHelpers(undefined, { createElement: (tag) => new MockElement(tag) });
  assert.equal(esc(`<img src=x onerror="alert('1')">&`), '&lt;img src=x onerror=&quot;alert(&#39;1&#39;)&quot;&gt;&amp;');
  const container = new MockElement('div');
  renderSafeMarkdown(container, 'hello <script>alert(1)</script>\n```js\nconst x = "<svg>";\n```');
  assert.equal(container.children.length, 2);
  assert.equal(container.children[0].textContent, 'hello <script>alert(1)</script>\n');
  assert.equal(container.children[1].tagName, 'PRE');
  assert.equal(container.children[1].children[0].textContent, 'const x = "<svg>";');

  // Static contract on src/overlay.ts
  const splitterTagMatch = overlaySrc.match(/<div\s+id="ov-split"[\s\S]*?>/);
  assert.ok(splitterTagMatch, 'Expected #ov-split element in src/overlay.ts');
  const splitterTag = splitterTagMatch[0];
  for (const attr of [
    'role="separator"',
    'tabindex="0"',
    'aria-orientation="horizontal"',
    'aria-controls="ov-transcript ov-answer-body"',
    'aria-label="${esc(d.ovSplitLabel)}"',
    'aria-valuemin="0"',
    'aria-valuemax="100"',
  ]) {
    assert.ok(splitterTag.includes(attr), `Missing ${attr} on #ov-split`);
  }
  assert.equal(splitterTag.includes('data-drag-surface'), false);
  assert.equal(splitterTag.includes('data-action'), false);

  assert.ok(overlaySrc.includes('id="ov-transcript" class="transcript-pane" aria-label="${esc(d.ovTranscriptLabel)}"'));
  assert.ok(overlaySrc.includes('id="ov-answer-body" class="answer-pane" aria-label="${esc(d.ovAnswerLabel)}"'));

  const splitCode = extractBetween(overlaySrc, 'const SPLIT_DEFAULT_TX =', 'function dotClass(');
  for (const forbidden of ['localStorage', 'sessionStorage', 'fetch(', 'XMLHttpRequest', 'eval(', 'new Function']) {
    assert.equal(splitCode.includes(forbidden), false, `Forbidden API ${forbidden} in split code`);
  }
  // onTranscriptSegment and jump-latest must not call full render()
  const onTxBlock = extractBetween(overlaySrc, 'await api.onTranscriptSegment', 'await api.onAiState');
  assert.equal(onTxBlock.includes('render()'), false);
  const jumpBlock = extractBetween(overlaySrc, "case 'jump-latest':", "case 'prev-answer':");
  assert.equal(jumpBlock.includes('render()'), false);
  // clearActiveSplit called on pill, expanded, and boot catch
  assert.ok((overlaySrc.match(/clearActiveSplit\(\);/g) ?? []).length >= 3);

  // CSS contract checks
  const txPaneRule = appCss.match(/\.transcript-pane\s*\{[^}]*\}/);
  assert.ok(txPaneRule && !txPaneRule[0].includes('max-height: 108px'));
  assert.ok(appCss.includes('grid-template-rows: minmax(0, var(--ov-tx-height)) 10px minmax(0, 1fr);'));
  assert.ok(appCss.includes('.ov-answer-group > .answer-pane'));
  assert.ok(appCss.includes('.overlay-split.is-compact'));
  assert.ok(appCss.includes('.overlay-splitter[aria-disabled="true"]'));
  assert.ok(appCss.includes('.tx-jump-latest[hidden]'));
  assert.ok(appCss.includes('touch-action: none;'));
  assert.ok(appCss.includes('user-select: none;'));
  assert.ok(appCss.includes('cursor: ns-resize;'));
  assert.equal(/\.overlay-split(?:ter)?\s*\{[^}]*transition\s*:/.test(appCss), false);

  // Contrast checks using actual tokens.css values
  const darkBlock = tokensCss.match(/:root\s*\{([\s\S]*?)\n\}/)[1];
  const lightBlock = tokensCss.match(/html\[data-theme="light"\]\s*\{([\s\S]*?)\n\}/)[1];
  const hcSection = tokensCss.match(/@media\s*\(prefers-contrast:\s*more\)\s*\{([\s\S]*?)\n\}/)[1];
  const hcDarkBlock = hcSection.match(/:root\s*\{([\s\S]*?)\}/)[1];
  const hcLightBlock = hcSection.match(/html\[data-theme="light"\]\s*\{([\s\S]*?)\}/)[1];

  const dark = extractVars(darkBlock);
  const light = extractVars(lightBlock);
  const hcDark = extractVars(hcDarkBlock);
  const hcLight = extractVars(hcLightBlock);

  const checkTheme = (name, vars, hcVars) => {
    const base = parseRgbTriplet(vars.get('--overlay-rgb'));
    const restBg = composite(parseRgba(vars.get('--surface-2')), base);
    const activeBg = composite(parseRgba(vars.get('--accent-soft')), base);
    const restGrip = parseHex(vars.get('--text-3'));
    const activeGrip = parseHex(vars.get('--accent-text'));
    const hcGrip = parseHex(hcVars.get('--text-1') ?? vars.get('--text-1'));
    assert.ok(contrastRatio(restGrip, restBg) >= 3, `${name} resting contrast < 3:1`);
    assert.ok(contrastRatio(activeGrip, activeBg) >= 3, `${name} active contrast < 3:1`);
    assert.ok(contrastRatio(hcGrip, restBg) >= 3, `${name} high-contrast grip < 3:1`);
  };

  checkTheme('dark', dark, hcDark);
  checkTheme('light', light, hcLight);
});

test('partial saves explain missing speech without leaking adapter errors', () => {
  const { formatArchiveOutcome, I18N } = loadI18n();
  const partial = { status: 'partial_failure', message: 'server diagnostic' };
  for (const lang of ['zh', 'en']) {
    const timeout = formatArchiveOutcome({ ...partial, transcriptionIssue: 'timeout' }, lang);
    const failure = formatArchiveOutcome({ ...partial, transcriptionIssue: 'failed' }, lang);
    assert.match(timeout, lang === 'zh' ? /转写超时/ : /timed out/);
    assert.match(failure, lang === 'zh' ? /转写失败/ : /could not be transcribed/);
    const interrupted = formatArchiveOutcome({ ...partial, transcriptionIssue: 'interrupted' }, lang);
    assert.match(interrupted, lang === 'zh' ? /音频输入曾中断/ : /input was interrupted/);
    assert.doesNotMatch(timeout + failure + interrupted, /server diagnostic/);
    assert.match(I18N[lang].ovFinalizing, /8/);
  }
});

test('answer diagnostics explain incomplete text and hide service details in both languages', () => {
  const { formatAnswerError } = loadI18n();
  for (const lang of ['zh', 'en']) {
    const detail = 'provider detail';
    const text = formatAnswerError(detail, lang, true);
    assert.match(text, lang === 'zh' ? /回答未完成/ : /incomplete/);
    assert.doesNotMatch(text + formatAnswerError(detail, lang), /provider detail/);
    assert.match(formatAnswerError('Rate limited (HTTP 429).', lang), lang === 'zh' ? /稍后/ : /later/);
    assert.match(formatAnswerError('No API key stored', lang), /API/);
  }
});

test('system audio off does not present a system speaker source', () => {
  const block = extractBetween(overlaySrc, 'function visibleCaptureSource(', 'function applyVisualPrefs(');
  const visible = vm.runInNewContext(`${transpile(block)}\nvisibleCaptureSource;`);
  assert.equal(visible(false, 'all', 'disabled'), 'microphone');
  assert.equal(visible(false, 'system_audio', 'disabled'), 'none');
  assert.equal(visible(true, 'all', 'screen_capture_kit'), 'none');
  assert.equal(visible(false, 'all', 'loopback'), 'all');
  assert.equal(visible(false, undefined, 'screen_capture_kit'), 'all');
});
