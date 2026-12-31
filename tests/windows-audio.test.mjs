import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';

test('Windows settings separate input and render endpoints and omit Mac capture options', () => {
  const source = readFileSync(new URL('../src/main.ts', import.meta.url), 'utf8');
  const card = source.slice(source.indexOf('function renderAudioDevicesCard('), source.indexOf('function renderModelsServiceCards('));
  const state = {
    snapshot: { wasapi: true },
    devices: [{ name: 'Mic', output: false }, { name: 'Headset', output: true }],
  };
  const html = runInNewContext(ts.transpile(card, {target: ts.ScriptTarget.ES2022})
    + 'renderAudioDevicesCard({}, {systemAudioMode:"loopback"}, "", true)', {
      state, esc: String, ICON: { mic: () => '', refresh: () => '' },
    });
  const options = name => html.split('data-bind="' + name + '"')[1].split('</select>')[0];
  assert.match(options('micDevice'), /value="Mic"/);
  assert.doesNotMatch(options('micDevice'), /Headset/);
  assert.match(options('loopbackDevice'), /value="Headset"/);
  assert.doesNotMatch(options('loopbackDevice'), /value="Mic"/);
  assert.match(html, /WASAPI/);
  assert.doesNotMatch(html, /screen_capture_kit|call-enabled/);
});

test('focused overlay uses Windows and Mac note shortcuts without interrupting input or prompts', () => {
  const source = readFileSync(new URL('../src/overlay.ts', import.meta.url), 'utf8');
  const start = source.indexOf("document.addEventListener('keydown'");
  const handler = source.slice(start, source.indexOf("root.addEventListener('mousedown'", start));
  const state = {snapshot: {wasapi: true}};
  const actions = [];
  let keydown, dialog = false;
  const document = {
    addEventListener: (_, listener) => { keydown = listener; },
    getElementById: id => id === 'ov-write-note',
    querySelector: () => dialog,
  };
  runInNewContext(ts.transpile(handler, {target: ts.ScriptTarget.ES2022}), {
    state, document, writingNote: false,
    toggleNotes: open => actions.push(open && 'note'),
    recordNote: star => actions.push(star && 'star'),
  });
  const win = {ctrlKey: true, shiftKey: true};
  const mac = {metaKey: true, altKey: true};
  const press = (code, keys) => keydown({code, ...keys, preventDefault() {}});
  press('KeyN', win);
  press('KeyB', win);
  for (const flag of ['isComposing', 'repeat', 'altKey']) press('KeyB', {...win, [flag]: true});
  for (const flag of ['pendingSnapshot', 'endPrompt']) {
    state[flag] = {};
    press('KeyN', win);
    state[flag] = null;
  }
  dialog = true;
  press('KeyB', win);
  dialog = false;
  press('KeyB', mac);
  assert.deepEqual(actions, ['note', 'star']);
  state.snapshot.wasapi = false;
  press('KeyB', win);
  press('KeyN', mac);
  press('KeyB', mac);
  assert.deepEqual(actions, ['note', 'star', 'note', 'star']);
});
