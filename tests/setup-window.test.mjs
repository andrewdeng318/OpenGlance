import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

const mainSrc = fs.readFileSync(path.join(repoRoot, 'src/main.ts'), 'utf8');
const i18nSrc = fs.readFileSync(path.join(repoRoot, 'src/lib/i18n.ts'), 'utf8');
const appCss = fs.readFileSync(path.join(repoRoot, 'src/styles/app.css'), 'utf8');
const tauriConf = JSON.parse(fs.readFileSync(path.join(repoRoot, 'src-tauri/tauri.conf.json'), 'utf8'));
const libRs = fs.readFileSync(path.join(repoRoot, 'src-tauri/src/lib.rs'), 'utf8');

test('window defaults match the approved compact setup and settings sizes', () => {
  const mainWin = tauriConf.app.windows.find((w) => w.label === 'main');
  assert.ok(mainWin);
  assert.equal(mainWin.width, 880);
  assert.equal(mainWin.height, 590);
  assert.equal(mainWin.minWidth, 700);
  assert.equal(mainWin.minHeight, 500);
  assert.match(libRs, /SETTINGS_WINDOW_SIZE:\s*\(f64,\s*f64\)\s*=\s*\(880\.0,\s*590\.0\)/);
  assert.match(libRs, /ONBOARDING_WINDOW_SIZE:\s*\(f64,\s*f64\)\s*=\s*\(740\.0,\s*540\.0\)/);
  assert.match(libRs, /MIN_MAIN_WINDOW_SIZE:\s*\(f64,\s*f64\)\s*=\s*\(700\.0,\s*500\.0\)/);
});

test('models tabs expose full tablist semantics and keyboard navigation', () => {
  assert.match(mainSrc, /id="models-tab-\$\{id\}"/);
  assert.match(mainSrc, /aria-controls="models-panel"/);
  assert.match(mainSrc, /aria-selected="\$\{active\}"/);
  assert.match(mainSrc, /tabindex="\$\{active \? 0 : -1\}"/);
  assert.match(mainSrc, /id="models-panel" role="tabpanel" aria-labelledby="models-tab-\$\{state\.modelsTab\}" tabindex="0"/);
  assert.match(mainSrc, /event\.key === 'ArrowRight'/);
  assert.match(mainSrc, /event\.key === 'ArrowLeft'/);
  assert.match(mainSrc, /event\.key === 'Home'/);
  assert.match(mainSrc, /event\.key === 'End'/);
});

test('onboarding substeps keep call reminders out and guard cloud consent on finish and save', () => {
  assert.match(mainSrc, /renderAudioDevicesCard\(d,\s*s,\s*dis,\s*false\)/);
  assert.match(mainSrc, /renderAudioDevicesCard\(d,\s*s,\s*dis,\s*true\)/);
  assert.match(mainSrc, /aria-label="\$\{esc\(d\.substepsAria\)\}"/);
  assert.match(mainSrc, /aria-current="step"/);
  assert.match(mainSrc, /state\.step = 2;\s*state\.onboardingSubstep = 3;/);
  assert.match(mainSrc, /state\.tab = 'models';\s*state\.modelsTab = 'mode';/);
  assert.match(i18nSrc, /substepsAria:/);
  assert.match(i18nSrc, /cloudAckSavedHint:/);
});

test('async credential refreshes use a sequence guard and skip clobbering active inputs', () => {
  assert.match(mainSrc, /let credentialCheck = 0;/);
  assert.match(mainSrc, /if \(seq !== credentialCheck\) return false;/);
  assert.match(mainSrc, /function hasActiveFormEdit\(\)/);
  assert.match(mainSrc, /function renderPreservingScroll\(\)/);
});

test('css keeps sticky footer, 2x2 dataflow wrapping, and narrow segmented tabs safe', () => {
  assert.match(appCss, /\.pref-footer\s*\{[^}]*flex-shrink:\s*0;/s);
  assert.match(appCss, /\.dataflow-grid\s*\{[^}]*grid-template-columns:\s*repeat\(2,\s*minmax\(0,\s*1fr\)\);/s);
  assert.match(appCss, /\.df-dest\s*\{[^}]*overflow-wrap:\s*anywhere;/s);
  assert.match(appCss, /\.models-seg \.seg-btn\s*\{[^}]*overflow-wrap:\s*anywhere;/s);
});
