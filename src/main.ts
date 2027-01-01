import './styles/tokens.css';
import './styles/app.css';
import { api } from './lib/api';
import { switchProvider } from './lib/model-selection';
import { chooseMeeting } from './lib/meeting';
import { openSeries } from './lib/series';
import { openAudioImport } from './lib/audio-workspace';
import { openVoiceNotes } from './lib/voice-notes';
import { savedNotes } from './lib/annotations';
import { playback } from './lib/playback';
import { formatSpeakerLabel, openGroupRenameDialog, openSpeakerDialog } from './lib/speakers';
import { ReviewPanel } from './lib/review';
import { applyAppearance, esc } from './lib/dom';
import { formatArchiveOutcome, getDict } from './lib/i18n';
import { ICON, logoSvg } from './lib/icons';
import {
  PROVIDER_CATALOG,
  type AppSnapshot,
  type Appearance,
  type ArchiveOutcome,
  type AudioDeviceInfo,
  type CloudProvider,
  type ConnectionTestResult,
  type ContextPack,
  type ContextPreview,
  type CredentialStatus,
  type DraftPreview,
  type DraftSummary,
  type Language,
  type ModelMode,
  type PermissionReport,
  type SessionSummary,
  type SavedDetail,
  type ReviewScope,
  type Settings,
  type SnapshotArchiveMode,
  type SystemAudioMode,
} from './lib/types';

type PrefTab = 'general' | 'permissions' | 'models' | 'context' | 'overlay' | 'archive';
type ModelsTab = 'mode' | 'audio' | 'model';
type ContextView = 'library' | 'editor' | 'mount';

const CONTEXT_TOKEN_BUDGET = 4000;
const CONTEXT_MAX_BYTES = 200_000;

interface ContextDraft {
  id: string | null;
  title: string;
  sourceLabel: string;
  content: string;
  updatedAt: string | null;
  dirty: boolean;
}

interface MeetingView { id: string; detail: SavedDetail | null; failed: boolean; panel?: ReviewPanel }

interface MainState {
  meeting: MeetingView | null;
  deleteConfirm: string | null;
  sessionsFailed: boolean;
  snapshot: AppSnapshot | null;
  draft: Settings | null;
  rerunOnboarding: boolean;
  step: number;
  onboardingSubstep: number;
  tab: PrefTab;
  modelsTab: ModelsTab;
  permissions: PermissionReport | null;
  devices: AudioDeviceInfo[];
  sessions: SessionSummary[];
  drafts: DraftSummary[];
  draftPreview: DraftPreview | null;
  draftDiscardConfirm: string | null;
  draftBusy: boolean;
  packs: ContextPack[];
  packsLoading: boolean;
  packsError: string | null;
  ctxView: ContextView;
  ctxDraft: ContextDraft;
  confirmDiscardDraft: boolean;
  ctxPreview: ContextPreview | null;
  ctxPreviewSeq: number;
  ctxPreviewTimer: number | null;
  ctxPreviewLoading: boolean;
  ctxPreviewError: string | null;
  ctxSaving: boolean;
  ctxDeleteConfirmId: string | null;
  ctxMountTargetId: string | null;
  ctxMountAllowAuto: boolean;
  ctxMountCloudConfirmedKey: string | null;
  cloudLlmKey: CredentialStatus | null;
  cloudSttKey: CredentialStatus | null;
  sttTest: ConnectionTestResult | null;
  llmTest: ConnectionTestResult | null;
  testing: { stt: boolean; llm: boolean };
  modelPickerOpen: boolean;
  modelPickerSearch: string;
  modelPickerActiveIndex: number;
  modelManualMode: boolean;
  saving: boolean;
  toast: string | null;
  toastTimer: number | null;
  highlightedSessionId: string | null;
  lastArchiveOutcomeKey: string | null;
  lastArchiveBanner: ArchiveOutcome | null;
}

function emptyContextDraft(): ContextDraft {
  return {
    id: null,
    title: '',
    sourceLabel: 'Markdown brief',
    content: '',
    updatedAt: null,
    dirty: false,
  };
}

const state: MainState = {
  snapshot: null,
  draft: null,
  rerunOnboarding: false,
  step: 0,
  onboardingSubstep: 0,
  tab: 'general',
  modelsTab: 'mode',
  permissions: null,
  devices: [],
  sessions: [],
  drafts: [],
  draftPreview: null,
  draftDiscardConfirm: null,
  draftBusy: false,
  meeting: null,
  deleteConfirm: null,
  sessionsFailed: false,
  packs: [],
  packsLoading: false,
  packsError: null,
  ctxView: 'library',
  ctxDraft: emptyContextDraft(),
  confirmDiscardDraft: false,
  ctxPreview: null,
  ctxPreviewSeq: 0,
  ctxPreviewTimer: null,
  ctxPreviewLoading: false,
  ctxPreviewError: null,
  ctxSaving: false,
  ctxDeleteConfirmId: null,
  ctxMountTargetId: null,
  ctxMountAllowAuto: false,
  ctxMountCloudConfirmedKey: null,
  cloudLlmKey: null,
  cloudSttKey: null,
  sttTest: null,
  llmTest: null,
  testing: { stt: false, llm: false },
  modelPickerOpen: false,
  modelPickerSearch: '',
  modelPickerActiveIndex: 0,
  modelManualMode: false,
  saving: false,
  toast: null,
  toastTimer: null,
  highlightedSessionId: null,
  lastArchiveOutcomeKey: null,
  lastArchiveBanner: null,
};

const root = document.getElementById('app') as HTMLElement;

function cloneSettings(s: Settings): Settings {
  return {
    ...s,
    shortcuts: { ...s.shortcuts },
  };
}

function isSessionOpen(): boolean {
  const p = state.snapshot?.sessionPhase;
  return p === 'starting' || p === 'active' || p === 'paused' || p === 'stopping';
}

function isOnboarding(): boolean {
  return !state.snapshot?.settings.onboardingCompleted || state.rerunOnboarding;
}

function showToast(message: string): void {
  state.toast = message;
  if (state.toastTimer !== null) {
    window.clearTimeout(state.toastTimer);
  }
  state.toastTimer = window.setTimeout(() => {
    state.toast = null;
    state.toastTimer = null;
    renderToast();
  }, 3600);
  renderToast();
}

function renderToast(): void {
  let existing = document.getElementById('og-toast');
  if (!state.toast) {
    existing?.remove();
    return;
  }
  if (!existing) {
    existing = document.createElement('div');
    existing.id = 'og-toast';
    existing.className = 'toast';
    existing.setAttribute('role', 'status');
    document.body.appendChild(existing);
  }
  existing.textContent = state.toast;
}

function providerLabel(provider: CloudProvider, zh: boolean): string {
  return zh && provider === 'qwen' ? '通义千问（北京）' : PROVIDER_CATALOG[provider].label;
}

function canRememberMount(s: Settings): boolean {
  return !state.saving && !!(isSessionOpen() ? state.snapshot?.settings.rememberManualMount
    : s.cloudDisclosureAccepted && state.snapshot?.llmDestination.isCloud);
}

function disclosure(s: Settings): string {
  const zh = s.language === 'zh';
  return providerLabel(s.cloudProvider, zh) + ' · ' + (activeCloudLlmUrl(s) || (zh ? '未配置云端 LLM' : 'Cloud LLM unset'));
}

function activeCloudLlmUrl(s: Settings): string {
  if (s.cloudProvider === 'custom') {
    return s.cloudCustomUrl.trim();
  }
  return PROVIDER_CATALOG[s.cloudProvider].defaultUrl;
}

function activeCloudSttUrl(s: Settings): string {
  if (s.cloudSttProvider === 'custom') {
    return s.cloudSttUrl.trim();
  }
  return s.cloudSttUrl.trim() || PROVIDER_CATALOG[s.cloudSttProvider].defaultUrl;
}

let credentialCheck = 0;

async function refreshCredentialStatuses(): Promise<boolean> {
  const s = state.draft;
  if (!s) return false;
  const seq = ++credentialCheck;
  const llmUrl = activeCloudLlmUrl(s);
  const sttUrl = activeCloudSttUrl(s);
  const [llm, stt] = await Promise.all([
    llmUrl
      ? api.getCredentialStatus(s.cloudProvider, llmUrl).catch(() => null)
      : Promise.resolve(null),
    sttUrl
      ? api.getCredentialStatus(s.cloudSttProvider, sttUrl).catch(() => null)
      : Promise.resolve(null),
  ]);
  if (seq !== credentialCheck) return false;
  state.cloudLlmKey = llm;
  state.cloudSttKey = stt;
  return true;
}

function hasActiveFormEdit(): boolean {
  const active = document.activeElement;
  if (active && root.contains(active) && /^(INPUT|TEXTAREA|SELECT)$/.test(active.tagName)) {
    return true;
  }
  const sttKey = document.getElementById('key-input-stt') as HTMLInputElement | null;
  const llmKey = document.getElementById('key-input-llm') as HTMLInputElement | null;
  return Boolean(sttKey?.value || llmKey?.value);
}

function renderPreservingScroll(): void {
  const scroller = root.querySelector<HTMLElement>('.pref-content, .onb-body');
  const scrollTop = scroller?.scrollTop ?? 0;
  render();
  const nextScroller = root.querySelector<HTMLElement>('.pref-content, .onb-body');
  if (nextScroller) nextScroller.scrollTop = scrollTop;
}

function isCloudLlmVisible(): boolean {
  const s = state.draft;
  if (!s || s.modelMode === 'local') return false;
  if (isOnboarding()) return state.step === 2 && state.onboardingSubstep === 2;
  return state.tab === 'models' && state.modelsTab === 'model';
}

function selectModelsTab(nextTab: ModelsTab, focusTab = false): void {
  state.modelsTab = nextTab;
  render();
  if (focusTab) {
    document.getElementById(`models-tab-${nextTab}`)?.focus({ preventScroll: true });
  }
  if (nextTab === 'model') void maybeAutoLoadCloudModels();
}

let permissionCheck = 0;
let permissionBusy = false;
let permissionFailed = false;
let checkedAt = '';

function updatePermissionControls(): void {
  if (!state.draft || !root.querySelector('[data-action="recheck-perms"]')) return;
  const d = getDict(state.draft.language);
  for (const [name, status] of [['screen', state.permissions?.screenRecording], ['mic', state.permissions?.microphone]] as const) {
    const badge = document.getElementById('perm-' + name);
    if (badge) badge.innerHTML = permBadge(status, d);
    const request = root.querySelector<HTMLButtonElement>(`[data-action="req-${name}"]`);
    if (request) {
      request.hidden = status === 'granted' || status === 'restricted' || status === 'denied';
      request.disabled = permissionBusy;
    }
  }
  const check = root.querySelector<HTMLButtonElement>('[data-action="recheck-perms"]')!;
  check.disabled = permissionBusy;
  check.innerHTML = ICON.refresh(13) + ' ' + esc(permissionBusy ? d.checking : d.recheck);
  const hint = document.getElementById('permission-status');
  if (hint) hint.textContent = permissionFailed ? d.checkFailed : checkedAt ? d.lastCheck(checkedAt) : '';
}

async function refreshPermissions(operation = api.checkPermissions): Promise<void> {
  const seq = ++permissionCheck;
  permissionBusy = true;
  permissionFailed = false;
  updatePermissionControls();
  try {
    const report = await operation();
    if (seq !== permissionCheck) return;
    state.permissions = report;
    checkedAt = new Date().toLocaleTimeString('en-GB');
  } catch {
    if (seq === permissionCheck) permissionFailed = true;
  } finally {
    if (seq === permissionCheck) {
      permissionBusy = false;
      updatePermissionControls();
    }
  }
}

async function refreshPermissionsAndDevices(): Promise<void> {
  const [, devs] = await Promise.all([refreshPermissions(), api.listAudioDevices().catch(() => [])]);
  state.devices = devs;
}

window.addEventListener('focus', () => {
  if (!permissionBusy && root.querySelector('[data-action="recheck-perms"]')) {
    void refreshPermissions();
  }
});

let sessionsRequest = 0;
async function refreshSessions(): Promise<void> {
  const seq = ++sessionsRequest;
  const sessions = await api.listSavedSessions().catch(() => null);
  if (seq !== sessionsRequest) return;
  state.sessionsFailed = sessions === null;
  state.sessions = sessions ?? [];
}

async function refreshDrafts(): Promise<void> {
  const drafts = await api.listDrafts().catch(() => null);
  if (drafts !== null) {
    state.drafts = drafts;
    if (state.draftPreview && !drafts.some((x) => x.sessionId === state.draftPreview!.summary.sessionId)) {
      state.draftPreview = null;
    }
  }
}

function renderDraftGapBadges(d: ReturnType<typeof getDict>, gaps: DraftSummary['gaps']): string {
  return gaps
    .map((gap) => `<span class="badge badge-amber">${esc(d.draftGapLabels[gap] ?? gap)}</span>`)
    .join('');
}

function renderDraftItems(d: ReturnType<typeof getDict>): string {
  return state.drafts
    .map((draft) => {
      const meta = [
        draft.templateName || d.localMeeting,
        draft.seriesTitle ? draft.seriesTitle : null,
        draft.mountedContextTitle ? draft.mountedContextTitle : null,
      ].filter(Boolean).join(' · ');
      const confirming = state.draftDiscardConfirm === draft.sessionId;
      return `<div class="session-item" data-draft-id="${esc(draft.sessionId)}">
        <div class="field-meta">
          <div class="row-wrap">
            <span class="field-title">${esc(meta)} · ${esc(meetingTime(draft.startedAt))}</span>
          </div>
          <div class="muted-small">${esc(d.draftLastSaved(meetingTime(draft.checkpointedAt)))} · ${esc(d.sessionCounts(draft.segmentCount, draft.answerCount, draft.snapshotCount))}</div>
          <div class="row-wrap">${renderDraftGapBadges(d, draft.gaps)}</div>
        </div>
        <div class="row-wrap">
          ${confirming
            ? `<span class="muted-small">${esc(d.draftDiscardConfirm)}</span>
               <button class="btn btn-xs" data-action="cancel-discard-draft" ${state.draftBusy ? 'disabled' : ''}>${esc(d.ovCancel)}</button>
               <button class="btn btn-xs btn-danger" data-action="confirm-discard-draft" data-id="${esc(draft.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>`
            : `<button class="btn btn-xs" data-action="preview-draft" data-id="${esc(draft.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftPreviewBtn)}</button>
               <button class="btn btn-xs btn-primary" data-action="recover-draft" data-id="${esc(draft.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftRecoverBtn)}</button>
               <button class="btn btn-xs btn-ghost" data-action="discard-draft" data-id="${esc(draft.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>`}
        </div>
      </div>`;
    })
    .join('');
}

function renderDraftBanner(d: ReturnType<typeof getDict>): string {
  if (state.drafts.length === 0 || isSessionOpen() || state.draftPreview) return '';
  const first = state.drafts[0];
  const confirming = state.draftDiscardConfirm === first.sessionId;
  return `<div class="notice notice-amber" role="status">
    <span style="flex:1;">${esc(confirming ? d.draftDiscardConfirm : d.draftsBanner(state.drafts.length))}</span>
    ${confirming
      ? `<button class="btn btn-xs" data-action="cancel-discard-draft" ${state.draftBusy ? 'disabled' : ''}>${esc(d.ovCancel)}</button>
         <button class="btn btn-xs btn-danger" data-action="confirm-discard-draft" data-id="${esc(first.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>`
      : `<button class="btn btn-xs" data-action="preview-draft" data-id="${esc(first.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftPreviewBtn)}</button>
         <button class="btn btn-xs btn-primary" data-action="recover-draft" data-id="${esc(first.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftRecoverBtn)}</button>
         <button class="btn btn-xs btn-ghost" data-action="discard-draft" data-id="${esc(first.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>`}
  </div>`;
}

function renderDraftPreviewCard(d: ReturnType<typeof getDict>): string {
  const p = state.draftPreview;
  if (!p) return '';
  const s = p.summary;
  const confirming = state.draftDiscardConfirm === s.sessionId;
  return `<section class="card review-card" role="region" aria-label="${esc(d.draftsTitle)}">
    <div class="card-header">
      <h3 class="card-title">${esc(d.draftsTitle)} · ${esc(s.templateName || d.localMeeting)} · ${esc(meetingTime(s.startedAt))}</h3>
      <button class="btn btn-xs btn-ghost" data-action="close-draft-preview">×</button>
    </div>
    <div class="muted-small">${esc(d.draftLastSaved(meetingTime(s.checkpointedAt)))} · ${esc(d.sessionCounts(s.segmentCount, s.answerCount, s.snapshotCount))}${s.seriesTitle ? ` · ${esc(s.seriesTitle)}` : ''}${s.mountedContextTitle ? ` · ${esc(s.mountedContextTitle)}` : ''}</div>
    <div class="row-wrap">${renderDraftGapBadges(d, s.gaps)}</div>
    ${p.segments.length ? `<div class="meeting-lines">${p.segments.slice(0, 12).map((seg) => `<div><span class="meeting-source">${esc(seg.channel === 'system_audio' ? d.chSys : d.chMic)}<time>${esc(new Date(seg.timestamp).toLocaleTimeString('en-GB'))}</time></span><span class="meeting-text">${esc(seg.text)}</span></div>`).join('')}</div>` : ''}
    ${p.answers.length ? `<div>${p.answers.slice(0, 6).map((a) => `<article class="meeting-entry"><strong>${esc(a.question)}</strong><div class="meeting-text">${esc(a.content)}</div></article>`).join('')}</div>` : ''}
    <div class="row-wrap">
      ${confirming
        ? `<span class="muted-small">${esc(d.draftDiscardConfirm)}</span>
           <button class="btn btn-xs" data-action="cancel-discard-draft" ${state.draftBusy ? 'disabled' : ''}>${esc(d.ovCancel)}</button>
           <button class="btn btn-xs btn-danger" data-action="confirm-discard-draft" data-id="${esc(s.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>`
        : `<button class="btn btn-sm btn-primary" data-action="recover-draft" data-id="${esc(s.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftRecoverBtn)}</button>
           <button class="btn btn-sm" data-action="discard-draft" data-id="${esc(s.sessionId)}" ${state.draftBusy ? 'disabled' : ''}>${esc(d.draftDiscardBtn)}</button>
           <button class="btn btn-sm btn-ghost" data-action="close-draft-preview">${esc(d.ovCancel)}</button>`}
    </div>
  </section>`;
}

async function refreshContextPacks(): Promise<void> {
  state.packsLoading = true;
  state.packsError = null;
  try {
    state.packs = await api.listContextPacks();
  } catch (err) {
    state.packsError = String(err);
  } finally {
    state.packsLoading = false;
  }
}

function hasUnsavedRoutingChanges(): boolean {
  const saved = state.snapshot?.settings;
  const draft = state.draft;
  if (!saved || !draft) return false;
  return (
    saved.modelMode !== draft.modelMode ||
    saved.localLlmUrl.trim() !== draft.localLlmUrl.trim() ||
    saved.localLlmModel.trim() !== draft.localLlmModel.trim() ||
    saved.cloudProvider !== draft.cloudProvider ||
    saved.cloudCustomUrl.trim() !== draft.cloudCustomUrl.trim() ||
    saved.cloudModel.trim() !== draft.cloudModel.trim() ||
    saved.cloudDisclosureAccepted !== draft.cloudDisclosureAccepted ||
    saved.rememberManualMount !== draft.rememberManualMount
  );
}

function renderRedactedPreviewDom(container: HTMLElement, preview: ContextPreview | null, loading: boolean, error: string | null, d: ReturnType<typeof getDict>): void {
  container.textContent = '';
  if (error) {
    const err = document.createElement('div');
    err.className = 'notice notice-rose';
    err.textContent = error;
    container.appendChild(err);
    return;
  }
  if (!state.ctxDraft.content.trim()) {
    const empty = document.createElement('span');
    empty.className = 'muted-small';
    empty.textContent = d.ctxPreviewEmpty;
    container.appendChild(empty);
    return;
  }
  if (loading && !preview) {
    const pending = document.createElement('span');
    pending.className = 'muted-small';
    pending.textContent = d.ctxPreviewPending;
    container.appendChild(pending);
    return;
  }
  const text = preview?.redactedContent ?? '';
  if (!text) {
    const empty = document.createElement('span');
    empty.className = 'muted-small';
    empty.textContent = d.ctxPreviewEmpty;
    container.appendChild(empty);
    return;
  }
  const parts = text.split(/(\[REDACTED_[A-Z0-9_]+\])/g);
  for (const part of parts) {
    if (!part) continue;
    if (/^\[REDACTED_[A-Z0-9_]+\]$/.test(part)) {
      const chip = document.createElement('span');
      chip.className = 'redacted-token';
      chip.textContent = part;
      container.appendChild(chip);
    } else {
      container.appendChild(document.createTextNode(part));
    }
  }
}

function updateEditorPreviewInPlace(): void {
  if (!state.draft || state.tab !== 'context' || state.ctxView !== 'editor') return;
  const d = getDict(state.draft.language);
  const preview = state.ctxPreview;
  const previewEl = document.getElementById('ctx-scrub-preview');
  if (previewEl) {
    renderRedactedPreviewDom(previewEl, preview, state.ctxPreviewLoading, state.ctxPreviewError, d);
  }
  const tokens = preview?.estimatedTokens ?? 0;
  const budget = preview?.budget ?? CONTEXT_TOKEN_BUDGET;
  const pct = Math.min(100, Math.round((tokens / budget) * 100));
  const over = Boolean(preview?.overBudget);
  const warn = !over && tokens > Math.round(budget * 0.75);

  const budgetLabel = document.getElementById('ctx-budget-label');
  if (budgetLabel) {
    budgetLabel.textContent = `${tokens.toLocaleString()} / ${budget.toLocaleString()} tokens (${pct}%)`;
  }
  const budgetFill = document.getElementById('ctx-budget-fill');
  if (budgetFill) {
    budgetFill.style.width = `${pct}%`;
    budgetFill.className = `budget-fill${over ? ' is-over' : warn ? ' is-warn' : ''}`;
  }
  const budgetHint = document.getElementById('ctx-budget-hint');
  if (budgetHint) {
    budgetHint.textContent = over ? d.ctxBudgetOverHint : d.ctxBudgetHint;
    budgetHint.className = over ? 'notice notice-rose' : 'muted-small';
  }
  const redactBadge = document.getElementById('ctx-redacted-badge');
  if (redactBadge) {
    const count = preview?.redactedCount ?? 0;
    if (count > 0) {
      redactBadge.textContent = d.ctxRedactedBadge(count);
      redactBadge.className = 'badge badge-emerald';
      redactBadge.style.display = 'inline-flex';
    } else {
      redactBadge.style.display = 'none';
    }
  }
  const saveMountBtn = document.getElementById('ctx-save-mount-btn') as HTMLButtonElement | null;
  if (saveMountBtn) {
    saveMountBtn.disabled = state.ctxSaving || over || Boolean(state.ctxPreviewError) || Boolean(state.packsError);
  }
  const saveBtn = document.getElementById('ctx-save-btn') as HTMLButtonElement | null;
  if (saveBtn) {
    saveBtn.disabled = state.ctxSaving || Boolean(state.ctxPreviewError) || Boolean(state.packsError);
  }
  const previewStatus = document.getElementById('ctx-preview-status');
  if (previewStatus) {
    previewStatus.textContent = state.ctxPreviewLoading ? d.ctxPreviewPending : '';
  }
}

function cancelScheduledPreview(): void {
  if (state.ctxPreviewTimer !== null) {
    window.clearTimeout(state.ctxPreviewTimer);
    state.ctxPreviewTimer = null;
  }
}

function schedulePreviewRefresh(immediate = false): void {
  cancelScheduledPreview();
  const seq = ++state.ctxPreviewSeq;
  const content = state.ctxDraft.content;
  if (!content.trim()) {
    state.ctxPreview = null;
    state.ctxPreviewError = null;
    state.ctxPreviewLoading = false;
    updateEditorPreviewInPlace();
    return;
  }
  state.ctxPreviewLoading = true;
  state.ctxPreviewError = null;
  updateEditorPreviewInPlace();

  const run = async (): Promise<void> => {
    try {
      const preview = await api.previewContextPack(content);
      if (seq !== state.ctxPreviewSeq) return;
      state.ctxPreview = preview;
      state.ctxPreviewError = null;
    } catch (err) {
      if (seq !== state.ctxPreviewSeq) return;
      state.ctxPreview = null;
      state.ctxPreviewError = String(err);
    } finally {
      if (seq === state.ctxPreviewSeq) {
        state.ctxPreviewLoading = false;
        updateEditorPreviewInPlace();
      }
    }
  };

  if (immediate) {
    void run();
  } else {
    state.ctxPreviewTimer = window.setTimeout(() => {
      state.ctxPreviewTimer = null;
      void run();
    }, 150);
  }
}

function formatUpdatedAt(iso: string): string {
  return iso ? iso.slice(0, 19).replace('T', ' ') : '—';
}

function renderContextDestinationBanner(d: ReturnType<typeof getDict>): string {
  const dest = state.snapshot?.llmDestination;
  if (!dest) return '';
  let cls = 'notice-emerald';
  let text = d.ctxDestLocal(dest.label);
  if (!dest.configured) {
    cls = 'notice-amber';
    text = d.ctxDestUnconfigured(dest.label);
  } else if (dest.isCloud) {
    cls = 'notice-amber';
    text = d.ctxDestCloud(dest.label);
  }
  const unsavedWarn = hasUnsavedRoutingChanges()
    ? `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(d.ctxUnsavedRoutingWarn)}</span></div>`
    : '';
  return `
    <div class="notice ${cls}">
      ${dest.isCloud ? ICON.cloud(13) : ICON.cpu(13)}
      <span>${esc(text)}</span>
    </div>
    ${unsavedWarn}
  `;
}

function renderContextLibrary(d: ReturnType<typeof getDict>): string {
  const mounted = state.snapshot?.mountedContext ?? null;
  const errBanner = state.packsError
    ? `<div class="notice notice-rose">
        ${ICON.alert(13)}
        <div class="field-meta" style="flex:1;">
          <div class="field-title">${esc(d.ctxStoreErrorTitle)}</div>
          <div>${esc(state.packsError)}</div>
        </div>
        <button class="btn btn-xs" data-action="ctx-reload">${ICON.refresh(12)}</button>
      </div>`
    : '';

  let bodyHtml = '';
  if (state.packsLoading && state.packs.length === 0) {
    bodyHtml = `<div class="card"><span class="muted-small">Loading…</span></div>`;
  } else if (state.packsError && state.packs.length === 0) {
    bodyHtml = '';
  } else if (state.packs.length === 0) {
    bodyHtml = `
      <div class="ctx-empty">
        <div class="ctx-empty-icon">${ICON.fileText(20)}</div>
        <div class="field-title" style="font-size:14px;">${esc(d.ctxEmptyTitle)}</div>
        <div class="field-desc" style="max-width:440px;">${esc(d.ctxEmptyDesc)}</div>
        <div class="row-wrap" style="justify-content:center;margin-top:4px;">
          <button class="btn btn-sm btn-primary" data-action="ctx-new">${ICON.fileText(13)} ${esc(d.ctxNewBtn)}</button>
          <button class="btn btn-sm" data-action="ctx-import">${ICON.upload(13)} ${esc(d.ctxImportBtn)}</button>
          <button class="btn btn-sm btn-ghost" data-action="ctx-copy-prompt">${ICON.copy(13)} ${esc(d.ctxCopyPromptBtn)}</button>
        </div>
      </div>
    `;
  } else {
    const cards = state.packs
      .map((pack) => {
        const isMounted = mounted?.packId === pack.id;
        const needsConsent = Boolean(isMounted && mounted?.cloudConsentRequired && !mounted?.cloudConsentGranted);
        const snippet = pack.content.trim().replace(/\s+/g, ' ').slice(0, 180);
        const confirmDel = state.ctxDeleteConfirmId === pack.id;
        const pct = Math.min(100, Math.round((pack.estimatedTokens / CONTEXT_TOKEN_BUDGET) * 100));
        const cardCls = isMounted ? (needsConsent ? 'pack-card is-consent-warn' : 'pack-card is-mounted') : 'pack-card';

        return `
          <div class="card ${cardCls}">
            <div class="row-between" style="align-items:flex-start;flex-wrap:wrap;">
              <div class="field-meta" style="flex:1;min-width:180px;">
                <div class="row-wrap">
                  <span class="field-title">${esc(pack.title)}</span>
                  ${
                    isMounted
                      ? needsConsent
                        ? `<span class="badge badge-amber">${ICON.alert(11)} ${esc(d.ctxStatusConsentNeeded)}</span>`
                        : `<span class="badge badge-accent">${ICON.check(11)} ${esc(d.ctxStatusMounted)}</span>`
                      : ''
                  }
                  ${
                    isMounted
                      ? `<span class="badge">${esc(mounted?.allowAutoAnswer ? d.ctxAutoAllowedBadge : d.ctxManualOnlyBadge)}</span>`
                      : ''
                  }
                  ${pack.redactedCount > 0 ? `<span class="badge badge-emerald">${esc(d.ctxRedactedBadge(pack.redactedCount))}</span>` : ''}
                  ${pack.overBudget ? `<span class="badge badge-rose">${esc(d.ctxOverBudgetBadge)}</span>` : ''}
                </div>
                <div class="muted-small">${esc(pack.sourceLabel)} · ${esc(formatUpdatedAt(pack.updatedAt))}</div>
              </div>
              <div class="row-wrap">
                <button class="btn btn-xs" data-action="ctx-edit" data-id="${esc(pack.id)}">${esc(d.ctxEditBtn)}</button>
                ${
                  isMounted
                    ? `${needsConsent ? `<button class="btn btn-xs btn-primary" data-action="ctx-open-mount" data-id="${esc(pack.id)}" ${pack.overBudget ? 'disabled' : ''}>${esc(d.ctxRemountBtn)}</button>` : ''}
                       <button class="btn btn-xs btn-danger" data-action="ctx-detach">${esc(d.ctxDetachBtn)}</button>`
                    : `<button class="btn btn-xs btn-primary" data-action="ctx-open-mount" data-id="${esc(pack.id)}" ${pack.overBudget ? 'disabled' : ''}>${esc(d.ctxMountBtn)}</button>`
                }
              </div>
            </div>
            <div class="pack-snippet">${esc(snippet)}</div>
            <div class="pack-meta-row">
              <span class="mono" style="font-weight:600;">${pack.estimatedTokens.toLocaleString()} / ${CONTEXT_TOKEN_BUDGET.toLocaleString()} tokens (${pct}%)</span>
              <div class="row-wrap">
                ${
                  confirmDel
                    ? `<span class="muted-small">${esc(d.ctxConfirmDelete)}</span>
                       <button class="btn btn-xs btn-danger" data-action="ctx-delete-confirm" data-id="${esc(pack.id)}">${esc(d.deleteBtn)}</button>
                       <button class="btn btn-xs btn-ghost" data-action="ctx-delete-cancel">${esc(d.ovCancel)}</button>`
                    : `<button class="btn btn-xs btn-ghost" data-action="ctx-delete-ask" data-id="${esc(pack.id)}">${ICON.trash(12)} ${esc(d.deleteBtn)}</button>`
                }
              </div>
            </div>
          </div>
        `;
      })
      .join('');
    bodyHtml = `<div class="pack-list">${cards}</div>`;
  }

  return `
    <div class="section-head">
      <h2>${esc(d.ctxTitle)}</h2>
      <p>${esc(d.ctxSub)}</p>
    </div>
    ${renderContextDestinationBanner(d)}
    ${errBanner}
    ${state.ctxDraft.dirty ? `<div class="notice notice-amber">
      <span style="flex:1;overflow-wrap:anywhere">${esc(state.confirmDiscardDraft ? d.ctxDiscardConfirm : state.ctxDraft.title || d.ctxEditorTitleNew)}</span>
      <div class="row-wrap">
        ${state.confirmDiscardDraft
          ? `<button class="btn btn-xs" data-action="ctx-keep">${esc(d.ovCancel)}</button>
             <button class="btn btn-xs btn-danger" data-action="ctx-discard">${esc(d.ctxDiscard)}</button>`
          : `<button class="btn btn-xs" data-action="ctx-resume">${esc(d.ctxResume)}</button>
             <button class="btn btn-xs btn-ghost" data-action="ctx-ask-discard">${esc(d.ctxDiscard)}</button>`}
      </div>
    </div>` : ''}
    <div class="row-between" style="flex-wrap:wrap;">
      <div class="row-wrap">
        <button class="btn btn-sm btn-primary" data-action="ctx-new" ${state.packsError ? 'disabled' : ''}>${ICON.fileText(13)} ${esc(d.ctxNewBtn)}</button>
        <button class="btn btn-sm" data-action="ctx-import" ${state.packsError ? 'disabled' : ''}>${ICON.upload(13)} ${esc(d.ctxImportBtn)}</button>
        <button class="btn btn-sm btn-ghost" data-action="ctx-copy-prompt">${ICON.copy(13)} ${esc(d.ctxCopyPromptBtn)}</button>
      </div>
      <button class="btn btn-xs btn-ghost" data-action="ctx-reload" title="Refresh">${ICON.refresh(12)}</button>
    </div>
    ${bodyHtml}
  `;
}

function renderContextEditor(d: ReturnType<typeof getDict>): string {
  const dr = state.ctxDraft;
  const preview = state.ctxPreview;
  const tokens = preview?.estimatedTokens ?? 0;
  const budget = preview?.budget ?? CONTEXT_TOKEN_BUDGET;
  const pct = Math.min(100, Math.round((tokens / budget) * 100));
  const over = Boolean(preview?.overBudget);
  const warn = !over && tokens > Math.round(budget * 0.75);
  const redactCount = preview?.redactedCount ?? 0;

  return `
    <div class="row-between" style="flex-wrap:wrap;">
      <div class="section-head">
        <h2>${esc(dr.id ? d.ctxEditorTitleEdit : d.ctxEditorTitleNew)}</h2>
        <p>${esc(d.ctxRedactionNote)}</p>
      </div>
      <button class="btn btn-sm btn-ghost" data-action="ctx-back-library">${esc(d.ctxBackLibrary)}</button>
    </div>
    ${renderContextDestinationBanner(d)}
    <div class="card">
      <div class="form-grid-2">
        <label class="field">
          <span class="field-label">${esc(d.ctxFieldTitle)}</span>
          <input id="ctx-title-input" class="input" type="text" maxlength="120" value="${esc(dr.title)}" placeholder="${esc(d.ctxFieldTitlePlaceholder)}" />
        </label>
        <label class="field">
          <span class="field-label">${esc(d.ctxFieldSource)}</span>
          <input id="ctx-source-input" class="input" type="text" maxlength="120" value="${esc(dr.sourceLabel)}" placeholder="${esc(d.ctxFieldSourcePlaceholder)}" />
        </label>
      </div>
      <div class="row-wrap">
        <button class="btn btn-xs" data-action="ctx-import">${ICON.upload(12)} ${esc(d.ctxImportBtn)}</button>
        <button class="btn btn-xs btn-ghost" data-action="ctx-copy-prompt">${ICON.copy(12)} ${esc(d.ctxCopyPromptBtn)}</button>
        <span id="ctx-redacted-badge" class="badge badge-emerald" style="display:${redactCount > 0 ? 'inline-flex' : 'none'};">${esc(d.ctxRedactedBadge(redactCount))}</span>
        <span id="ctx-preview-status" class="muted-small">${state.ctxPreviewLoading ? esc(d.ctxPreviewPending) : ''}</span>
      </div>
      <div class="field">
        <div class="row-between">
          <span class="field-label">Token budget</span>
          <span id="ctx-budget-label" class="mono" style="font-size:11.5px;font-weight:700;">${tokens.toLocaleString()} / ${budget.toLocaleString()} tokens (${pct}%)</span>
        </div>
        <div class="budget-bar"><div id="ctx-budget-fill" class="budget-fill${over ? ' is-over' : warn ? ' is-warn' : ''}" style="width:${pct}%"></div></div>
        <div id="ctx-budget-hint" class="${over ? 'notice notice-rose' : 'muted-small'}">${esc(over ? d.ctxBudgetOverHint : d.ctxBudgetHint)}</div>
      </div>
      <div class="editor-split">
        <div class="editor-pane">
          <span class="field-label">${esc(d.ctxRawLabel)}</span>
          <textarea id="ctx-content-input" class="textarea ctx-editor-textarea" placeholder="${esc(d.ctxRawPlaceholder)}">${esc(dr.content)}</textarea>
        </div>
        <div class="editor-pane">
          <span class="field-label">${esc(d.ctxPreviewLabel)}</span>
          <div id="ctx-scrub-preview" class="scrub-preview" aria-live="polite"></div>
        </div>
      </div>
      <div class="row-between" style="flex-wrap:wrap;padding-top:4px;">
        <span class="muted-small">${dr.dirty ? esc(d.ctxSaveDraftHint) : dr.updatedAt ? esc(formatUpdatedAt(dr.updatedAt)) : ''}</span>
        <div class="row-wrap">
          <button class="btn btn-sm btn-ghost" data-action="ctx-back-library">${esc(d.ovCancel)}</button>
          <button id="ctx-save-btn" class="btn btn-sm" data-action="ctx-save" ${state.ctxSaving || Boolean(state.ctxPreviewError) || Boolean(state.packsError) ? 'disabled' : ''}>${esc(d.ctxSaveBtn)}</button>
          <button id="ctx-save-mount-btn" class="btn btn-sm btn-primary" data-action="ctx-save-mount" ${state.ctxSaving || over || Boolean(state.ctxPreviewError) || Boolean(state.packsError) ? 'disabled' : ''}>${esc(d.ctxSaveMountBtn)}</button>
        </div>
      </div>
    </div>
  `;
}

function reuseManualMount(pack: ContextPack): boolean {
  const saved = state.snapshot?.settings;
  const grant = saved?.manualApproval;
  const dest = state.snapshot?.llmDestination;
  return Boolean(saved?.rememberManualMount && saved.cloudDisclosureAccepted && !state.ctxMountAllowAuto &&
    dest?.isCloud && dest.configured && grant?.packId === pack.id && grant.updatedAt === pack.updatedAt &&
    grant.destinationKey === dest.key && !hasUnsavedRoutingChanges());
}

function renderContextMount(d: ReturnType<typeof getDict>): string {
  const pack = state.packs.find((p) => p.id === state.ctxMountTargetId);
  const dest = state.snapshot?.llmDestination;
  if (!pack || !dest) {
    return renderContextLibrary(d);
  }
  const mounted = state.snapshot?.mountedContext ?? null;
  const unsavedRouting = hasUnsavedRoutingChanges();
  const isStopping = state.snapshot?.sessionPhase === 'stopping';
  const remembered = reuseManualMount(pack);
  const cloudBlocked = dest.isCloud && (!dest.configured || (!remembered && state.ctxMountCloudConfirmedKey !== dest.key));
  const canMount = !pack.overBudget && !unsavedRouting && !isStopping && dest.configured && !cloudBlocked;
  const replacingOther = mounted && mounted.packId !== pack.id;

  return `
    <div class="row-between" style="flex-wrap:wrap;">
      <div class="section-head">
        <h2>${esc(d.ctxMountTitle)}</h2>
        <p>${esc(d.ctxMountSub)}</p>
      </div>
      <button class="btn btn-sm btn-ghost" data-action="ctx-back-library">${esc(d.ctxBackLibrary)}</button>
    </div>
    ${unsavedRouting ? `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(d.ctxUnsavedRoutingWarn)}</span></div>` : ''}
    ${pack.overBudget ? `<div class="notice notice-rose">${ICON.alert(13)}<span>${esc(d.ctxBudgetOverHint)}</span></div>` : ''}
    ${replacingOther ? `<div class="notice">${ICON.info(13)}<span>${esc(d.ctxMountReplaceHint(mounted!.title))}</span></div>` : ''}
    <div class="card">
      <div class="row-between" style="flex-wrap:wrap;">
        <div class="field-meta">
          <div class="field-title">${esc(pack.title)}</div>
          <div class="muted-small">${esc(pack.sourceLabel)} · ${pack.estimatedTokens.toLocaleString()} / ${CONTEXT_TOKEN_BUDGET.toLocaleString()} tokens</div>
        </div>
        <div class="row-wrap">
          ${pack.redactedCount > 0 ? `<span class="badge badge-emerald">${esc(d.ctxRedactedBadge(pack.redactedCount))}</span>` : ''}
          <span class="badge ${dest.isCloud ? 'badge-amber' : 'badge-emerald'}">${dest.isCloud ? ICON.cloud(11) : ICON.cpu(11)} ${esc(dest.isCloud ? 'Cloud' : 'Local')}</span>
        </div>
      </div>
      <div class="ctx-kv-grid">
        <div class="ctx-kv">
          <div class="ctx-kv-label">${esc(d.ctxMountPackVersion)}</div>
          <div class="ctx-kv-value mono">${esc(formatUpdatedAt(pack.updatedAt))}</div>
        </div>
        <div class="ctx-kv">
          <div class="ctx-kv-label">${esc(d.ctxMountDestLabel)}</div>
          <div class="ctx-kv-value mono">${esc(dest.label)}</div>
        </div>
        <div class="ctx-kv">
          <div class="ctx-kv-label">${esc(d.ctxMountEndpointLabel)}</div>
          <div class="ctx-kv-value mono">${esc(dest.endpoint || '—')}</div>
        </div>
        <div class="ctx-kv">
          <div class="ctx-kv-label">${esc(d.ctxMountModelLabel)}</div>
          <div class="ctx-kv-value mono">${esc(dest.model || '—')}</div>
        </div>
      </div>
      ${
        !dest.configured
          ? `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(d.ctxDestUnconfigured(dest.label))}</span></div>`
          : ''
      }
      <details><summary>${esc(d.ctxPreviewLabel)}</summary>
        <pre class="ctx-preview" style="white-space:pre-wrap;overflow-wrap:anywhere;max-height:180px;overflow:auto">${esc(pack.content)}</pre>
      </details>
      <div class="row-between" style="padding-top:4px;">
        <div class="field-meta">
          <div class="field-title">${esc(d.ctxMountAutoLabel)}</div>
          <div class="field-desc">${esc(d.ctxMountAutoDesc)}</div>
        </div>
        <label class="switch">
          <input id="ctx-mount-auto" type="checkbox" ${state.ctxMountAllowAuto ? 'checked' : ''} />
          <span class="switch-track"></span>
        </label>
      </div>
      ${
        remembered ? `<div class="notice">${ICON.check(13)}<span>${esc(d.ctxRemembered)}</span></div>` :
        dest.isCloud && dest.configured
          ? `<div class="notice notice-amber" style="flex-direction:column;gap:8px;">
              <label class="checkbox-label">
                <input id="ctx-mount-cloud-confirm" type="checkbox" ${state.ctxMountCloudConfirmedKey === dest.key ? 'checked' : ''} />
                <span>${esc(d.ctxMountCloudLabel(`${dest.endpoint} (${dest.model})`, !!state.snapshot?.settings.rememberManualMount && !state.ctxMountAllowAuto))}</span>
              </label>
              <span class="muted-small">${esc(state.snapshot?.settings.rememberManualMount && !state.ctxMountAllowAuto ? d.ctxWillRemember : d.ctxMountCloudHint)}</span>
            </div>`
          : ''
      }
      <div class="row-between" style="flex-wrap:wrap;padding-top:4px;">
        <button class="btn btn-sm" data-action="ctx-edit" data-id="${esc(pack.id)}">${esc(d.ctxEditBtn)}</button>
        <div class="row-wrap">
          <button class="btn btn-sm btn-ghost" data-action="ctx-back-library">${esc(d.ovCancel)}</button>
          <button id="ctx-mount-submit" class="btn btn-sm btn-primary" data-action="ctx-confirm-mount" ${canMount ? '' : 'disabled'}>${esc(d.ctxMountSubmit)}</button>
        </div>
      </div>
    </div>
  `;
}

function renderContextSection(d: ReturnType<typeof getDict>): string {
  const inner =
    state.ctxView === 'editor'
      ? renderContextEditor(d)
      : state.ctxView === 'mount'
        ? renderContextMount(d)
        : renderContextLibrary(d);
  return `${inner}<input id="ctx-file-input" class="ctx-file-input" type="file" accept=".md,.markdown,.txt,text/markdown,text/plain" />`;
}

async function handleContextFileImport(file: File): Promise<void> {
  const lang = state.draft?.language ?? 'en';
  const d = getDict(lang);
  const ext = file.name.split('.').pop()?.toLowerCase() ?? '';
  if (!['md', 'markdown', 'txt'].includes(ext)) {
    showToast(d.ctxImportUnsupported);
    return;
  }
  if (file.size > CONTEXT_MAX_BYTES) {
    showToast(d.ctxImportTooLarge);
    return;
  }
  let text: string;
  try {
    const buf = await file.arrayBuffer();
    text = new TextDecoder('utf-8', { fatal: true }).decode(buf);
  } catch {
    showToast(d.ctxImportBadUtf8);
    return;
  }
  const stem = file.name
    .replace(/\.(md|markdown|txt)$/i, '')
    .replace(/[_-]+/g, ' ')
    .trim()
    .slice(0, 120);
  const shouldStartFresh = state.ctxView !== 'editor';
  state.ctxDraft = {
    id: shouldStartFresh ? null : state.ctxDraft.id,
    title: shouldStartFresh || !state.ctxDraft.title.trim() ? stem || 'Imported brief' : state.ctxDraft.title,
    sourceLabel: file.name.slice(0, 120),
    content: text,
    updatedAt: shouldStartFresh ? null : state.ctxDraft.updatedAt,
    dirty: true,
  };
  state.ctxView = 'editor';
  render();
  schedulePreviewRefresh(true);
  showToast(d.ctxImportDone(file.name));
}

async function saveContextDraft(openMountAfter: boolean): Promise<void> {
  if (!state.draft || state.ctxSaving) return;
  const d = getDict(state.draft.language);
  state.ctxSaving = true;
  updateEditorPreviewInPlace();
  try {
    cancelScheduledPreview();
    state.ctxPreviewSeq++;
    const res = await api.saveContextPack({
      id: state.ctxDraft.id,
      title: state.ctxDraft.title,
      sourceLabel: state.ctxDraft.sourceLabel || null,
      content: state.ctxDraft.content,
    });
    state.packs = res.packs;
    state.packsError = null;
    state.ctxDraft = {
      id: res.pack.id,
      title: res.pack.title,
      sourceLabel: res.pack.sourceLabel,
      content: res.pack.content,
      updatedAt: res.pack.updatedAt,
      dirty: false,
    };
    state.ctxPreview = {
      redactedContent: res.pack.content,
      redactedCount: res.pack.redactedCount,
      estimatedTokens: res.pack.estimatedTokens,
      budget: CONTEXT_TOKEN_BUDGET,
      overBudget: res.pack.overBudget,
    };
    state.ctxPreviewError = null;
    state.ctxPreviewLoading = false;
    showToast(d.ctxSavedMsg);
    if (openMountAfter) {
      if (res.pack.overBudget) {
        showToast(d.ctxBudgetOverHint);
      } else {
        state.ctxMountTargetId = res.pack.id;
        state.ctxMountAllowAuto = false;
        state.ctxMountCloudConfirmedKey = null;
        state.ctxView = 'mount';
      }
    }
    render();
    if (state.ctxView === 'editor') {
      updateEditorPreviewInPlace();
    }
  } catch (err) {
    showToast(String(err));
  } finally {
    state.ctxSaving = false;
    if (state.ctxView === 'editor') {
      updateEditorPreviewInPlace();
    }
  }
}

function permBadge(status: string | undefined, d: ReturnType<typeof getDict>): string {
  switch (status) {
    case 'granted':
      return `<span class="badge badge-emerald">${ICON.check(11)} ${esc(d.permGranted)}</span>`;
    case 'not_granted':
      return `<span class="badge badge-amber">${esc(d.permNotGranted)}</span>`;
    case 'denied':
      return `<span class="badge badge-rose">${ICON.alert(11)} ${esc(d.permDenied)}</span>`;
    case 'not_determined':
      return `<span class="badge badge-amber">${esc(d.permNotDetermined)}</span>`;
    case 'restricted':
      return `<span class="badge badge-rose">${esc(d.permRestricted)}</span>`;
    default:
      return `<span class="badge">${esc(d.permUnknown)}</span>`;
  }
}

function dataFlowRows(s: Settings): Array<{ stage: string; dest: string }> {
  const isZh = s.language === 'zh';
  const audioDest =
    s.systemAudioMode === 'screen_capture_kit'
      ? isZh ? '本机（麦克风 + 系统声音）' : 'This Mac (Mic + System Audio)'
      : s.systemAudioMode === 'loopback'
      ? isZh
        ? '本机（麦克风 + 回环）'
        : 'This Mac (Mic + Loopback)'
      : isZh
        ? '本机（仅麦克风）'
        : 'This Mac (Mic only)';
  const sttDest =
    s.modelMode === 'cloud'
      ? activeCloudSttUrl(s) || (isZh ? '未配置云端 STT' : 'Cloud STT unset')
      : s.sttUrl || (isZh ? '本地未配置' : 'Local unset');
  const llmDest =
    s.modelMode === 'local'
      ? s.localLlmUrl || (isZh ? '本地未配置' : 'Local unset')
      : activeCloudLlmUrl(s) || (isZh ? '未配置云端 LLM' : 'Cloud LLM unset');
  const archiveDest = s.mirrorFolder
    ? isZh
      ? '应用数据目录 + 镜像文件夹'
      : 'App data dir + mirror folder'
    : isZh
      ? '仅应用数据目录'
      : 'App data dir only';
  return [
    { stage: isZh ? '音频采集' : 'Audio capture', dest: audioDest },
    { stage: 'STT', dest: sttDest },
    { stage: 'LLM', dest: llmDest },
    { stage: isZh ? '归档存储' : 'Archive', dest: archiveDest },
  ];
}

const connectionRevision = { llm: 0, stt: 0 };
const providerDrafts = new Map<CloudProvider, string>();
let lastAutoLoadedLlmTarget: string | null = null;

function invalidateConnection(service: 'llm' | 'stt'): void {
  connectionRevision[service]++;
  state.testing[service] = false;
  if (service === 'llm') {
    state.llmTest = null;
    state.modelPickerOpen = false;
    state.modelPickerSearch = '';
    state.modelPickerActiveIndex = 0;
    lastAutoLoadedLlmTarget = null;
  } else {
    state.sttTest = null;
  }
}

function filteredCloudModels(): string[] {
  const models = state.llmTest?.ok ? state.llmTest.models : [];
  const term = state.modelPickerSearch.trim().toLowerCase();
  return term ? models.filter((m) => m.toLowerCase().includes(term)) : models;
}

function modelOptionId(index: number): string {
  return `model-combo-opt-${index}`;
}

function renderCloudModelListHtml(s: Settings, d: ReturnType<typeof getDict>): string {
  const items = filteredCloudModels();
  if (!items.length) {
    return `<div class="combo-empty">${esc(d.modelNoMatches)}</div>`;
  }
  const activeIdx = Math.min(Math.max(0, state.modelPickerActiveIndex), items.length - 1);
  return items
    .map((m, idx) => {
      const selected = m === s.cloudModel;
      const cls = ['combo-option', selected ? 'is-selected' : '', idx === activeIdx ? 'is-active' : ''].filter(Boolean).join(' ');
      return `<button type="button" id="${modelOptionId(idx)}" class="${cls}" role="option" aria-selected="${selected}" data-action="model-combo-select" data-model="${esc(m)}"><span class="combo-option-id">${esc(m)}</span>${selected ? '<span aria-hidden="true">✓</span>' : ''}</button>`;
    })
    .join('');
}

function updateCloudModelListInPlace(): void {
  const list = document.getElementById('model-combo-list');
  const s = state.draft;
  if (!list || !s) return;
  const items = filteredCloudModels();
  if (items.length) {
    state.modelPickerActiveIndex = Math.min(Math.max(0, state.modelPickerActiveIndex), items.length - 1);
  } else {
    state.modelPickerActiveIndex = 0;
  }
  list.innerHTML = renderCloudModelListHtml(s, getDict(s.language));
  const search = document.getElementById('model-combo-search');
  if (search) {
    if (items.length) search.setAttribute('aria-activedescendant', modelOptionId(state.modelPickerActiveIndex));
    else search.removeAttribute('aria-activedescendant');
  }
  list.querySelector<HTMLElement>('.combo-option.is-active')?.scrollIntoView({ block: 'nearest' });
}

function setModelPickerOpenInPlace(open: boolean): void {
  state.modelPickerOpen = open;
  const trigger = document.getElementById('model-combo-trigger');
  const popover = document.getElementById('model-combo-popover');
  if (trigger) {
    trigger.classList.toggle('is-open', open);
    trigger.setAttribute('aria-expanded', String(open));
  }
  if (popover) popover.hidden = !open;
}

function closeModelPickerInPlace(): void {
  if (!state.modelPickerOpen) return;
  setModelPickerOpenInPlace(false);
}

function openModelPickerInPlace(): void {
  const s = state.draft;
  if (!s || state.testing.llm || !state.cloudLlmKey?.configured) return;
  state.modelPickerSearch = '';
  const models = state.llmTest?.ok ? state.llmTest.models : [];
  const currentIdx = s.cloudModel ? models.indexOf(s.cloudModel) : -1;
  state.modelPickerActiveIndex = currentIdx >= 0 ? currentIdx : 0;
  const search = document.getElementById('model-combo-search') as HTMLInputElement | null;
  if (search) search.value = '';
  updateCloudModelListInPlace();
  setModelPickerOpenInPlace(true);
  search?.focus({ preventScroll: true });
}

function selectCloudModelInPlace(model: string): void {
  const s = state.draft;
  if (!s) return;
  s.cloudModel = model;
  state.modelPickerSearch = '';
  setModelPickerOpenInPlace(false);
  const trigger = document.getElementById('model-combo-trigger');
  if (trigger) {
    const loadedModels = state.llmTest?.ok ? state.llmTest.models : [];
    const d = getDict(s.language);
    const valEl = trigger.querySelector<HTMLElement>('.combo-value');
    if (valEl) {
      valEl.textContent = model || d.modelPlaceholderPick(loadedModels.length);
      valEl.classList.toggle('combo-placeholder', !model);
      valEl.classList.toggle('mono', Boolean(model));
    }
    let countEl = trigger.querySelector<HTMLElement>('.combo-count');
    if (loadedModels.length > 0 && model && !state.testing.llm) {
      if (!countEl) {
        countEl = document.createElement('span');
        countEl.className = 'combo-count';
        trigger.insertBefore(countEl, trigger.querySelector('.combo-chevron'));
      }
      countEl.textContent = String(loadedModels.length);
    } else if (countEl) {
      countEl.remove();
    }
    trigger.focus({ preventScroll: true });
  }
  updateCloudModelListInPlace();
}

function isKeyInputDirty(): boolean {
  const sttKey = document.getElementById('key-input-stt') as HTMLInputElement | null;
  const llmKey = document.getElementById('key-input-llm') as HTMLInputElement | null;
  return Boolean(sttKey?.value || llmKey?.value);
}

function isEditingTextInput(): boolean {
  const active = document.activeElement;
  if (active && root.contains(active) && active.id !== 'model-combo-search' && /^(INPUT|TEXTAREA)$/.test(active.tagName)) {
    return true;
  }
  return isKeyInputDirty();
}

function cloudLlmStatusSpec(s: Settings, d: ReturnType<typeof getDict>): { cls: string; text: string; spin: boolean } {
  const zh = s.language === 'zh';
  const isLoading = state.testing.llm;
  const loadedModels = state.llmTest?.ok ? state.llmTest.models : [];
  const hasModels = loadedModels.length > 0;
  const loadFailed = Boolean(state.llmTest && !state.llmTest.ok);
  const emptyList = Boolean(state.llmTest?.ok && !loadedModels.length);
  if (isLoading) return { cls: 'is-loading', text: d.statusLoadingModels, spin: true };
  if (loadFailed && state.llmTest) return { cls: 'is-error', text: connectionMessage(state.llmTest, zh), spin: false };
  if (emptyList) return { cls: 'is-warn', text: d.statusNoModels, spin: false };
  if (hasModels && state.llmTest) return { cls: 'is-ok', text: d.statusModelsLoaded(loadedModels.length, state.llmTest.latencyMs), spin: false };
  return { cls: '', text: d.statusWaitingKey, spin: false };
}

function syncCloudLlmStatusInPlace(): void {
  const s = state.draft;
  if (!s) return;
  const d = getDict(s.language);
  const keyConfigured = Boolean(state.cloudLlmKey?.configured);
  const isLoading = state.testing.llm;
  const refreshBtn = document.getElementById('cloud-llm-refresh') as HTMLButtonElement | null;
  if (refreshBtn) {
    refreshBtn.disabled = isLoading || !keyConfigured;
    refreshBtn.textContent = isLoading ? d.refreshingModels : d.refreshModels;
  }
  const statusEl = document.getElementById('cloud-llm-status');
  if (statusEl) {
    const spec = cloudLlmStatusSpec(s, d);
    statusEl.className = spec.cls ? `status-pill ${spec.cls}` : 'status-pill';
    const dot = document.createElement('span');
    dot.className = spec.spin ? 'status-spin' : 'status-dot';
    const label = document.createElement('span');
    label.textContent = spec.text;
    statusEl.replaceChildren(dot, label);
  }
  const trigger = document.getElementById('model-combo-trigger') as HTMLButtonElement | null;
  if (trigger) {
    const loadedModels = state.llmTest?.ok ? state.llmTest.models : [];
    trigger.disabled = isLoading || !keyConfigured;
    trigger.classList.toggle('is-loading', isLoading);
    const valEl = trigger.querySelector<HTMLElement>('.combo-value');
    if (valEl) {
      const triggerText = isLoading
        ? d.modelPlaceholderLoading
        : !keyConfigured
          ? s.cloudModel || d.modelPlaceholderNoKey
          : s.cloudModel || d.modelPlaceholderPick(loadedModels.length);
      const triggerIsPlaceholder = isLoading || !s.cloudModel;
      valEl.textContent = triggerText;
      valEl.classList.toggle('combo-placeholder', triggerIsPlaceholder);
      valEl.classList.toggle('mono', !triggerIsPlaceholder);
    }
  }
}

async function runConnectionTest(
  service: 'stt' | 'llm',
  isCloud: boolean,
  opts: { openOnSuccess?: boolean; replace?: boolean } = {}
): Promise<void> {
  const s = state.draft;
  if (!s) return;
  if (!opts.replace && state.testing[service]) return;
  const url =
    service === 'stt'
      ? isCloud ? activeCloudSttUrl(s) : s.sttUrl
      : isCloud ? activeCloudLlmUrl(s) : s.localLlmUrl;
  if (!url) return;
  const provider = service === 'stt' ? (isCloud ? s.cloudSttProvider : null) : isCloud ? s.cloudProvider : null;
  const mode = s.modelMode;
  const revision = ++connectionRevision[service];
  if (service === 'llm' && isCloud) {
    lastAutoLoadedLlmTarget = `${provider}|${url}`;
    state.modelPickerOpen = false;
  }
  state.testing[service] = true;
  if (!isEditingTextInput()) {
    renderPreservingScroll();
  } else if (service === 'llm' && isCloud) {
    syncCloudLlmStatusInPlace();
  }
  const res = await api.testConnection(service, url, provider, isCloud).catch((e): ConnectionTestResult => ({
    service,
    ok: false,
    latencyMs: 0,
    statusCode: null,
    isLanHttp: false,
    message: String(e),
    models: [],
  }));
  if (revision !== connectionRevision[service]) return;
  state.testing[service] = false;
  const now = state.draft;
  if (!now || now.modelMode !== mode) {
    if (!isEditingTextInput()) renderPreservingScroll();
    else if (service === 'llm' && isCloud) syncCloudLlmStatusInPlace();
    return;
  }
  const sameTarget = service === 'stt'
    ? isCloud ? now.cloudSttProvider === provider && activeCloudSttUrl(now) === url : now.sttUrl === url
    : isCloud ? now.cloudProvider === provider && activeCloudLlmUrl(now) === url : now.localLlmUrl === url;
  if (sameTarget && service === 'stt') state.sttTest = res;
  if (sameTarget && service === 'llm') {
    state.llmTest = res;
    if (isCloud && res.ok && res.models.length && opts.openOnSuccess && isCloudLlmVisible() && !isEditingTextInput()) {
      state.modelManualMode = false;
      state.modelPickerSearch = '';
      const idx = now.cloudModel ? res.models.indexOf(now.cloudModel) : -1;
      state.modelPickerActiveIndex = idx >= 0 ? idx : 0;
      state.modelPickerOpen = true;
    }
  }
  if (!isEditingTextInput()) {
    renderPreservingScroll();
    if (sameTarget && service === 'llm' && isCloud && state.modelPickerOpen) {
      const search = document.getElementById('model-combo-search');
      if (search) {
        const items = filteredCloudModels();
        if (items.length) search.setAttribute('aria-activedescendant', modelOptionId(state.modelPickerActiveIndex));
        search.focus({ preventScroll: true });
      }
      document.getElementById('model-combo-list')?.querySelector<HTMLElement>('.combo-option.is-active')?.scrollIntoView({ block: 'nearest' });
    }
  } else if (service === 'llm' && isCloud) {
    syncCloudLlmStatusInPlace();
  }
}

async function maybeAutoLoadCloudModels(): Promise<void> {
  const s = state.draft;
  if (!s || s.modelMode === 'local' || !isCloudLlmVisible()) return;
  if (!state.cloudLlmKey?.configured) return;
  const url = activeCloudLlmUrl(s);
  if (!url) return;
  const targetKey = `${s.cloudProvider}|${url}`;
  if (state.testing.llm || lastAutoLoadedLlmTarget === targetKey) return;
  await runConnectionTest('llm', true, { openOnSuccess: false });
}

function connectionMessage(res: ConnectionTestResult, zh: boolean): string {
  if (res.ok) {
    if (res.service === 'llm' && !res.models.length) {
      return zh ? '已连接，服务未列出模型。可手动填写模型 ID。' : 'Connected. No models listed. Enter a model ID manually.';
    }
    if (res.isLanHttp) return zh ? '连接成功，局域网 HTTP 未加密' : 'Connected over unencrypted LAN HTTP.';
    return zh ? '连接成功' : 'Connected';
  }
  if (res.statusCode === 401 || res.statusCode === 403 || /Keychain/.test(res.message))
    return zh ? '请检查此服务在钥匙串中的 API 密钥。' : 'Check the API key for this service in Keychain.';
  if (res.statusCode === 429)
    return zh ? '服务暂时限制请求，请稍后重试。' : 'Too many requests. Try again later.';
  if (res.message.includes('complete model list'))
    return zh ? '模型列表未加载完整，请重新加载。' : 'Could not load the complete model list. Try again.';
  if (res.message.includes('did not return a model list'))
    return zh ? '服务未返回有效的模型列表，请检查接口地址。' : 'Invalid model list. Check the endpoint URL.';
  if (res.message.includes('timed out')) return zh ? '连接超时，请重试。' : 'Connection timed out. Try again.';
  if (res.message.includes('loopback')) return zh ? '本地模式只能连接这台电脑上的服务。' : 'Use a loopback address in local mode.';
  if (res.message.startsWith('Cloud endpoints')) return zh ? '云端接口必须使用 HTTPS。' : 'Use HTTPS for a cloud endpoint.';
  if (res.statusCode) return (zh ? '连接失败' : 'Connection failed') + ' (HTTP ' + res.statusCode + ')';
  return zh ? '无法连接服务，请检查接口地址和服务状态。' : 'Check the service URL and availability.';
}

function renderTestResult(res: ConnectionTestResult | null): string {
  if (!res) return '';
  const cls = res.ok ? 'notice-emerald' : 'notice-rose';
  const icon = res.ok ? ICON.check(13) : ICON.alert(13);
  const message = connectionMessage(res, state.draft?.language === 'zh');
  return `<div class="notice ${cls}">${icon}<span>${esc(message)} · ${res.latencyMs} ms</span></div>`;
}

function renderPermissionsSection(d: ReturnType<typeof getDict>): string {
  const p = state.permissions;
  return `
    <div class="section-head">
      <h2>${esc(d.permTitle)}</h2>
      <p>${esc(d.permSub)}</p>
    </div>
    <div class="card">
      <div class="row-between">
        <div class="field-meta">
          <div class="field-title">${ICON.screen(13)} ${esc(d.screenTitle)}</div>
          <div class="field-desc">${esc(d.screenDesc)}</div>
        </div>
        <span id="perm-screen">${permBadge(p?.screenRecording, d)}</span>
      </div>
      <div class="row-wrap">
        <button class="btn btn-sm" data-action="req-screen">${esc(d.requestPerm)}</button>
        <button class="btn btn-sm btn-ghost" data-action="open-settings" data-pane="screen_recording">${esc(d.openSettings)}</button>
      </div>
    </div>
    <div class="card">
      <div class="row-between">
        <div class="field-meta">
          <div class="field-title">${ICON.mic(13)} ${esc(d.micTitle)}</div>
          <div class="field-desc">${esc(d.micDesc)}</div>
        </div>
        <span id="perm-mic">${permBadge(p?.microphone, d)}</span>
      </div>
      <div class="row-wrap">
        <button class="btn btn-sm" data-action="req-mic">${esc(d.requestPerm)}</button>
        <button class="btn btn-sm btn-ghost" data-action="open-settings" data-pane="microphone">${esc(d.openSettings)}</button>
      </div>
    </div>
    <div class="row-wrap">
      <button class="btn btn-sm" data-action="recheck-perms">${ICON.refresh(13)} ${esc(d.recheck)}</button>
      <span id="permission-status" class="muted-small" role="status"></span>
    </div>
    <div class="notice">${ICON.info(13)}<span>${esc(d.permRestartHint)}</span></div>
  `;
}

function renderSessionLockNotice(s: Settings, locked: boolean): string {
  if (!locked) return '';
  return `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(
    s.language === 'zh'
      ? '当前会话进行中，模型模式、端点地址、云端授权确认与音频设备已锁定。请先结束会话后再修改。'
      : 'Session is open. Model mode, endpoints, cloud consent, and audio devices are locked until you end the session.'
  )}</span></div>`;
}

function renderModeCards(d: ReturnType<typeof getDict>, s: Settings, dis: string): string {
  return `<div class="mode-grid">
    ${(['local', 'cloud', 'hybrid'] as ModelMode[])
      .map((m) => {
        const title = m === 'local' ? d.modeLocal : m === 'cloud' ? d.modeCloud : d.modeHybrid;
        const desc = m === 'local' ? d.modeLocalDesc : m === 'cloud' ? d.modeCloudDesc : d.modeHybridDesc;
        const icon = m === 'local' ? ICON.cpu(14) : ICON.cloud(14);
        return `<button class="mode-card ${s.modelMode === m ? 'is-selected' : ''}" data-action="set-mode" data-mode="${m}" ${dis}>
          <div class="mode-title">${icon} ${esc(title)}</div>
          <div class="mode-desc">${esc(desc)}</div>
        </button>`;
      })
      .join('')}
  </div>`;
}

function renderAudioDevicesCard(
  d: ReturnType<typeof getDict>,
  s: Settings,
  dis: string,
  includeReminders: boolean
): string {
  const zh = s.language === 'zh';
  const reminders = s.callReminders;
  const clients = { zoom: 'Zoom', teams: 'Microsoft Teams', facetime: 'FaceTime' } as const;
  const micOptions = [
    `<option value="" ${!s.micDevice ? 'selected' : ''}>${esc(d.systemDefault)}</option>`,
    ...state.devices.map(
      (dev) =>
        `<option value="${esc(dev.name)}" ${s.micDevice === dev.name ? 'selected' : ''}>${esc(dev.name)}${dev.isDefault ? ' ★' : ''}</option>`
    ),
  ].join('');
  const loopbackDevices = state.devices.filter((dev) => dev.looksLikeLoopback);
  const loopbackList = loopbackDevices.length > 0 ? loopbackDevices : state.devices;
  const loopbackOptions = [
    `<option value="" ${!s.loopbackDevice ? 'selected' : ''}>${esc(d.systemDefault)}</option>`,
    ...loopbackList.map(
      (dev) =>
        `<option value="${esc(dev.name)}" ${s.loopbackDevice === dev.name ? 'selected' : ''}>${esc(dev.name)}</option>`
    ),
  ].join('');

  return `
    <div class="card">
      <div class="card-header">
        <div class="card-title">${ICON.mic(13)} ${esc(d.audioDevicesTitle)}</div>
        <button class="btn btn-xs" data-action="refresh-devices">${ICON.refresh(12)} ${esc(d.recheck)}</button>
      </div>
      <div class="form-grid-2">
        <label class="field">
          <span class="field-label">${esc(d.micSelect)}</span>
          <select class="select" data-bind="micDevice" ${dis}>${micOptions}</select>
        </label>
        <label class="field">
          <span class="field-label">${esc(d.sysAudioMode)}</span>
          <select class="select" data-bind="systemAudioMode" ${dis}>
            <option value="disabled" ${s.systemAudioMode === 'disabled' ? 'selected' : ''}>${esc(d.sysDisabled)}</option>
            <option value="loopback" ${s.systemAudioMode === 'loopback' ? 'selected' : ''}>${esc(d.sysLoopback)}</option>
            <option value="screen_capture_kit" ${s.systemAudioMode === 'screen_capture_kit' ? 'selected' : ''}>${esc(d.sysSck)}</option>
          </select>
        </label>
      </div>
      ${
        s.systemAudioMode === 'loopback'
          ? `<label class="field">
              <span class="field-label">${esc(d.loopbackSelect)}</span>
              <select class="select" data-bind="loopbackDevice" ${dis}>${loopbackOptions}</select>
            </label>`
          : ''
      }
      ${
        s.systemAudioMode === 'screen_capture_kit'
          ? `<div class="notice">${ICON.info(13)}<span>${esc(d.sckNote)}</span></div>`
          : ''
      }
      ${
        includeReminders
          ? ''
          : `<div class="wizard-hint-row muted-small">${esc(d.callReminderWizardHint)}</div>`
      }
    </div>
    ${
      includeReminders
        ? `<div class="card">
            <div class="row-between">
              <div class="field-meta">
                <div class="field-title" id="reminder-label">${zh ? '通话提醒' : 'Call reminders'}</div>
                <div class="field-desc">${zh ? '仅在本机检测所选应用的麦克风和播放活动，不采集声音。' : 'Checks microphone and playback activity locally, without capturing audio.'}</div>
              </div>
              <label class="switch">
                <input type="checkbox" role="switch" aria-labelledby="reminder-label" data-bind="call-enabled" ${reminders.enabled ? 'checked' : ''} />
                <span class="switch-track"></span>
              </label>
            </div>
            ${reminders.enabled ? `<div class="call-clients" role="group" aria-labelledby="reminder-label">
              ${(Object.keys(clients) as (keyof typeof clients)[]).map(key => `
                <label class="row-between">${clients[key]}<input type="checkbox" data-bind="call-${key}" ${reminders[key] ? 'checked' : ''} /></label>`).join('')}
            </div>` : ''}
            <div class="muted-small">${zh ? '需要 macOS 14.2 或更高版本。仅支持桌面应用，提醒不会自动开始或结束录音。' : 'Requires macOS 14.2 or later. Desktop apps only. Reminders never start or stop recording.'}</div>
          </div>`
        : ''
    }
  `;
}

function renderModelsServiceCards(d: ReturnType<typeof getDict>, s: Settings, dis: string): string {
  const zh = s.language === 'zh';
  const llmCatalog = PROVIDER_CATALOG[s.cloudProvider];
  const sttCatalog = PROVIDER_CATALOG[s.cloudSttProvider];
  const tested = state.llmTest?.ok;
  const models = tested ? state.llmTest!.models : s.modelMode === 'local' ? [] : llmCatalog.models;
  const catalogLabel = tested ? d.listedModels(models.length) : d.modelExamples;
  const modelPicker = models.length
    ? `<div id="model-picker" class="field">
        <span class="field-label">${esc(catalogLabel)}</span>
        <div class="input-group">
          ${models.length > 8 ? `<input type="search" id="model-search" class="input" placeholder="${esc(d.modelFilter)}" aria-label="${esc(d.modelFilter)}" />` : ''}
          <select id="model-options" class="select" aria-label="${esc(catalogLabel)}">
            <option value="">${esc(d.modelManual)}</option>
            ${models.map(m => `<option value="${esc(m)}" ${m === (s.modelMode === 'local' ? s.localLlmModel : s.cloudModel) ? 'selected' : ''}>${esc(m)}</option>`).join('')}
          </select>
        </div>
      </div>`
    : tested ? `<span class="muted-small" id="model-picker">${esc(d.modelEmpty)}</span>` : '';

  return `
    ${
      s.modelMode !== 'cloud'
        ? `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.mic(13)} ${esc(d.sttTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="stt" data-cloud="0" ${state.testing.stt ? 'disabled' : ''}>
                ${esc(state.testing.stt ? d.testing : d.testConn)}
              </button>
            </div>
            <div class="form-grid-2">
              <label class="field">
                <span class="field-label">${esc(d.endpointUrl)}</span>
                <input class="input mono" type="url" data-bind="sttUrl" value="${esc(s.sttUrl)}" placeholder="http://127.0.0.1:8178/v1" ${dis} />
              </label>
              <label class="field">
                <span class="field-label">${esc(d.model)}</span>
                <input class="input mono" type="text" data-bind="sttModel" value="${esc(s.sttModel)}" placeholder="whisper-large-v3-turbo" />
              </label>
            </div>
            <label class="field">
              <span class="field-label">${esc(d.sttLang)}</span>
              <select class="select" data-bind="sttLanguage">
                <option value="auto" ${s.sttLanguage === 'auto' ? 'selected' : ''}>${esc(d.sttAuto)}</option>
                <option value="en" ${s.sttLanguage === 'en' ? 'selected' : ''}>English (en)</option>
                <option value="zh" ${s.sttLanguage === 'zh' ? 'selected' : ''}>中文 (zh)</option>
              </select>
            </label>
            ${renderTestResult(state.sttTest)}
          </div>`
        : `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.cloud(13)} ${esc(d.cloudSttTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="stt" data-cloud="1" ${state.testing.stt ? 'disabled' : ''}>
                ${esc(state.testing.stt ? d.testing : d.testConn)}
              </button>
            </div>
            <div class="form-grid-2">
              <label class="field">
                <span class="field-label">${esc(d.provider)}</span>
                <select class="select" data-bind="cloudSttProvider" ${dis}>
                  ${(['openai', 'custom'] as CloudProvider[])
                    .map(
                      (p) =>
                        `<option value="${p}" ${s.cloudSttProvider === p ? 'selected' : ''}>${esc(PROVIDER_CATALOG[p].label)}</option>`
                    )
                    .join('')}
                </select>
              </label>
              <label class="field">
                <span class="field-label">${esc(d.model)}</span>
                <input class="input mono" type="text" data-bind="cloudSttModel" value="${esc(s.cloudSttModel)}" placeholder="whisper-1" />
              </label>
            </div>
            <label class="field">
              <span class="field-label">${esc(d.endpointUrl)}</span>
              <input class="input mono" type="url" data-bind="cloudSttUrl" value="${esc(s.cloudSttUrl)}" placeholder="${esc(sttCatalog.defaultUrl || 'https://...')}" ${dis} />
            </label>
            <div class="field">
              <span class="field-label">${ICON.key(12)} ${esc(d.apiKeyLabel)}</span>
              <div class="input-group">
                <input class="input mono" id="key-input-stt" type="password" autocomplete="off" placeholder="${esc(d.apiKeyPlaceholder)}" />
                <button class="btn btn-sm" data-action="save-key" data-target="stt">${esc(d.saveKey)}</button>
                ${state.cloudSttKey?.configured ? `<button class="btn btn-sm btn-danger" data-action="delete-key" data-target="stt">${esc(d.removeKey)}</button>` : ''}
              </div>
              <span class="muted-small">${esc(
                state.cloudSttKey?.error
                  ? state.cloudSttKey.error
                  : state.cloudSttKey?.configured
                    ? d.keyConfigured(state.cloudSttKey.origin)
                    : d.keyMissing
              )}</span>
            </div>
            ${renderTestResult(state.sttTest)}
          </div>`
    }

    ${
      s.modelMode === 'local'
        ? `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.cpu(13)} ${esc(d.localLlmTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="llm" data-cloud="0" ${state.testing.llm ? 'disabled' : ''}>
                ${esc(state.testing.llm ? d.testing : d.discoverModels)}
              </button>
            </div>
            <div class="form-grid-2">
              <label class="field">
                <span class="field-label">${esc(d.endpointUrl)}</span>
                <input class="input mono" type="url" data-bind="localLlmUrl" value="${esc(s.localLlmUrl)}" placeholder="http://127.0.0.1:11434/v1" ${dis} />
              </label>
              <label class="field">
                <span class="field-label">${esc(d.model)}</span>
                <input class="input mono" type="text" data-bind="localLlmModel" value="${esc(s.localLlmModel)}" placeholder="qwen3:8b" />
              </label>
            </div>
            ${modelPicker}
            <div id="model-result">${renderTestResult(state.llmTest)}</div>
          </div>`
        : (() => {
            const isLoading = state.testing.llm;
            const keyConfigured = Boolean(state.cloudLlmKey?.configured);
            const loadedModels = state.llmTest?.ok ? state.llmTest.models : [];
            const hasModels = loadedModels.length > 0;
            const loadFailed = Boolean(state.llmTest && !state.llmTest.ok);
            const emptyList = Boolean(state.llmTest?.ok && !loadedModels.length);
            const showManual = state.modelManualMode || emptyList || loadFailed;
            const triggerDisabled = isLoading || !keyConfigured;
            const triggerText = isLoading
              ? d.modelPlaceholderLoading
              : !keyConfigured
                ? s.cloudModel || d.modelPlaceholderNoKey
                : s.cloudModel || d.modelPlaceholderPick(loadedModels.length);
            const triggerIsPlaceholder = isLoading || !s.cloudModel;
            const statusSpec = cloudLlmStatusSpec(s, d);
            const statusCls = statusSpec.cls ? `status-pill ${statusSpec.cls}` : 'status-pill';
            const statusHtml = `<span id="cloud-llm-status" class="${statusCls}"><span class="${statusSpec.spin ? 'status-spin' : 'status-dot'}"></span><span>${esc(statusSpec.text)}</span></span>`;
            const labelAction = showManual && hasModels
              ? `<button class="field-action" type="button" data-action="model-combo-list">${esc(d.backToModelList)}</button>`
              : !showManual && !keyConfigured
                ? `<button class="field-action" type="button" data-action="model-combo-manual">${esc(d.manualModelShort)}</button>`
                : '';
            const endpointLabel = s.cloudProvider === 'custom'
              ? activeCloudLlmUrl(s) || ''
              : llmCatalog.defaultUrl;
            return `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.cloud(13)} ${esc(d.cloudLlmTitle)}</div>
              <button id="cloud-llm-refresh" class="btn btn-xs" type="button" data-action="test-conn" data-service="llm" data-cloud="1" ${isLoading || !keyConfigured ? 'disabled' : ''}>
                ${esc(isLoading ? d.refreshingModels : d.refreshModels)}
              </button>
            </div>
            <div class="form-grid-2-llm">
              <label class="field">
                <div class="field-label-row">
                  <span class="field-label">${esc(d.provider)}</span>
                </div>
                <select class="select" data-bind="cloudProvider" ${dis}>
                  ${(Object.keys(PROVIDER_CATALOG) as CloudProvider[])
                    .map(
                      (p) =>
                        `<option value="${p}" ${s.cloudProvider === p ? 'selected' : ''}>${esc(providerLabel(p, zh))}</option>`
                    )
                    .join('')}
                </select>
              </label>
              <div class="field">
                <div class="field-label-row">
                  <span class="field-label">${esc(showManual ? d.manualModelLabel : d.availableModels)}</span>
                  ${labelAction}
                </div>
                ${
                  showManual
                    ? `<input class="input mono" id="cloud-model-manual" type="text" data-bind="cloudModel" value="${esc(s.cloudModel)}" placeholder="${esc(llmCatalog.models[0] || 'model-id')}" />`
                    : `<div class="combo" id="model-combo-wrap">
                        <button
                          type="button"
                          id="model-combo-trigger"
                          class="combo-trigger ${state.modelPickerOpen ? 'is-open' : ''} ${isLoading ? 'is-loading' : ''}"
                          data-action="model-combo-toggle"
                          aria-haspopup="listbox"
                          aria-expanded="${state.modelPickerOpen}"
                          aria-controls="model-combo-popover"
                          ${triggerDisabled ? 'disabled' : ''}
                        >
                          <span class="combo-value ${triggerIsPlaceholder ? 'combo-placeholder' : 'mono'}">${esc(triggerText)}</span>
                          ${hasModels && s.cloudModel && !isLoading ? `<span class="combo-count">${loadedModels.length}</span>` : ''}
                          <span class="combo-chevron" aria-hidden="true">▾</span>
                        </button>
                        <div class="combo-popover" id="model-combo-popover" ${state.modelPickerOpen ? '' : 'hidden'}>
                          <div class="combo-search-wrap">
                            <input
                              type="search"
                              id="model-combo-search"
                              class="combo-search"
                              value="${esc(state.modelPickerSearch)}"
                              placeholder="${esc(d.modelSearchPlaceholder)}"
                              aria-label="${esc(d.modelSearchPlaceholder)}"
                              autocomplete="off"
                            />
                          </div>
                          <div class="combo-list" id="model-combo-list" role="listbox" aria-label="${esc(d.availableModels)}">
                            ${renderCloudModelListHtml(s, d)}
                          </div>
                          <div class="combo-footer">
                            <button type="button" class="combo-manual-btn" data-action="model-combo-manual">
                              <span>✎</span><span>${esc(d.manualModelAction)}</span>
                            </button>
                          </div>
                        </div>
                      </div>`
                }
              </div>
            </div>
            ${
              s.cloudProvider === 'custom'
                ? `<label class="field">
                    <span class="field-label">${esc(d.endpointUrl)}</span>
                    <input class="input mono" type="url" data-bind="cloudCustomUrl" value="${esc(s.cloudCustomUrl)}" placeholder="https://example.com/v1" ${dis} />
                  </label>`
                : ''
            }
            <div class="endpoint-line">
              <span class="mono">${esc(endpointLabel)}</span>
              ${statusHtml}
            </div>
            <div class="card-divider"></div>
            <div class="field">
              <span class="field-label">${ICON.key(12)} ${esc(d.apiKeyLabel)}</span>
              <div class="input-group">
                <input class="input mono" id="key-input-llm" type="password" autocomplete="off" placeholder="${esc(d.apiKeyPlaceholder)}" />
                <button class="btn btn-sm btn-primary" type="button" data-action="save-key" data-target="llm">${esc(d.saveKey)}</button>
                ${keyConfigured ? `<button class="btn btn-sm btn-danger" type="button" data-action="delete-key" data-target="llm">${esc(d.removeKey)}</button>` : ''}
              </div>
              <span class="muted-small">${esc(
                state.cloudLlmKey?.error
                  ? state.cloudLlmKey.error
                  : keyConfigured
                    ? d.keyConfigured(state.cloudLlmKey!.origin)
                    : d.keyMissing
              )}</span>
            </div>
          </div>`;
          })()}
    }
  `;
}

function renderDataFlowCard(
  d: ReturnType<typeof getDict>,
  s: Settings,
  dis: string,
  locked: boolean
): string {
  const flowHtml = dataFlowRows(s)
    .map(
      (row) =>
        `<div class="df-cell"><div class="df-stage">${esc(row.stage)}</div><div class="df-dest mono">${esc(row.dest)}</div></div>`
    )
    .join('');
  return `
    <div class="card">
      <div class="card-title">${ICON.info(13)} ${esc(d.dataFlowTitle)}</div>
      <div class="dataflow-grid">${flowHtml}</div>
      ${
        s.modelMode !== 'local'
          ? `<label class="checkbox-label">
              <input type="checkbox" data-bind="cloudDisclosureAccepted" ${s.cloudDisclosureAccepted ? 'checked' : ''} ${dis} />
              <span>${esc(d.cloudAckLabel)}</span>
            </label>
            <div class="field-desc" id="cloud-destination">${esc(disclosure(s))}</div>
            <label class="checkbox-label">
              <input type="checkbox" data-bind="rememberManualMount" ${s.rememberManualMount ? 'checked' : ''} ${canRememberMount(s) ? '' : 'disabled'} />
              <span>${esc(d.ctxRemember)}</span>
            </label>
            <p class="field-desc">${esc(locked && state.snapshot?.settings.rememberManualMount ? d.ctxRevokeLive : d.ctxRememberHint)}</p>`
          : ''
      }
    </div>
  `;
}

function renderModelsSection(d: ReturnType<typeof getDict>): string {
  const s = state.draft!;
  const locked = isSessionOpen();
  const dis = locked ? 'disabled' : '';
  const tabs: ModelsTab[] = ['mode', 'audio', 'model'];
  const segmented = tabs
    .map((id, i) => {
      const active = state.modelsTab === id;
      return `<button type="button" role="tab" id="models-tab-${id}" aria-controls="models-panel" aria-selected="${active}" tabindex="${active ? 0 : -1}" class="seg-btn ${active ? 'is-active' : ''}" data-action="set-models-tab" data-models-tab="${id}">${esc(d.modelsTabs[i])}</button>`;
    })
    .join('');
  const panel =
    state.modelsTab === 'mode'
      ? `${renderModeCards(d, s, dis)}${renderDataFlowCard(d, s, dis, locked)}`
      : state.modelsTab === 'audio'
        ? renderAudioDevicesCard(d, s, dis, true)
        : renderModelsServiceCards(d, s, dis);
  return `
    <div class="section-head">
      <h2>${esc(d.modelsTitle)}</h2>
      <p>${esc(d.modelsSub)}</p>
    </div>
    ${renderSessionLockNotice(s, locked)}
    <div class="seg models-seg" role="tablist" aria-label="${esc(d.modelsTitle)}">${segmented}</div>
    <div class="models-panel" id="models-panel" role="tabpanel" aria-labelledby="models-tab-${state.modelsTab}" tabindex="0">${panel}</div>
  `;
}

function renderOnboardingModelsSubstep(d: ReturnType<typeof getDict>): string {
  const s = state.draft!;
  const locked = isSessionOpen();
  const dis = locked ? 'disabled' : '';
  const sub = Math.max(0, Math.min(3, state.onboardingSubstep));
  const dots = d.substeps
    .map(
      (label, i) =>
        `<button type="button" class="substep-dot ${i === sub ? 'is-active' : i < sub ? 'is-done' : ''}" data-action="set-substep" data-substep="${i}" aria-label="${esc(label)}" title="${esc(label)}"${i === sub ? ' aria-current="step"' : ''}></button>`
    )
    .join('');
  const body =
    sub === 0
      ? renderModeCards(d, s, dis)
      : sub === 1
        ? renderAudioDevicesCard(d, s, dis, false)
        : sub === 2
          ? renderModelsServiceCards(d, s, dis)
          : renderDataFlowCard(d, s, dis, locked);
  return `
    <div class="substep-bar">
      <span class="muted-small">${esc(d.substepLabel(sub + 1, d.substeps[sub]))}</span>
      <div class="substep-dots" aria-label="${esc(d.substepsAria)}">${dots}</div>
    </div>
    ${renderSessionLockNotice(s, locked)}
    <div class="wizard-subhead">
      <h2>${esc(d.substepTitles[sub])}</h2>
      <p>${esc(d.substepLeads[sub])}</p>
    </div>
    ${body}
  `;
}

function renderOverlaySection(d: ReturnType<typeof getDict>): string {
  const s = state.draft!;
  const prot = state.snapshot?.protection;
  const scMap = new Map((state.snapshot?.shortcuts ?? []).map((item) => [item.id, item]));
  const renderScRow = (id: string, field: keyof Settings['shortcuts'], label: string) => {
    const reg = scMap.get(id);
    const badge = reg
      ? reg.registered
        ? `<span class="badge badge-emerald">${esc(d.scRegistered)}</span>`
        : `<span class="badge badge-rose" title="${esc(reg.error ?? '')}">${esc(d.scFailed)}</span>`
      : '';
    return `<div class="field">
      <div class="row-between">
        <span class="field-label">${esc(label)}</span>
        ${badge}
      </div>
      <input class="input mono" type="text" data-shortcut="${field}" value="${esc(s.shortcuts[field])}" />
      ${reg && !reg.registered && reg.error ? `<span class="muted-small">${esc(reg.error)}</span>` : ''}
    </div>`;
  };
  return `
    <div class="section-head">
      <h2>${esc(d.overlayTitle)}</h2>
      <p>${esc(d.overlaySub)}</p>
    </div>
    <div class="card">
      <div class="row-between">
        <div class="field-meta">
          <div class="field-title">${esc(d.exclusionTitle)}</div>
          <div class="field-desc">${esc(d.exclusionDesc)}</div>
        </div>
        <label class="switch">
          <input type="checkbox" data-bind="requestScreenShareExclusion" ${s.requestScreenShareExclusion ? 'checked' : ''} />
          <span class="switch-track"></span>
        </label>
      </div>
      ${
        prot
          ? `<div class="muted-small">${esc(
              `Readback NSWindowSharingNone: ${prot.readbackSharingNone === null ? 'n/a' : String(prot.readbackSharingNone)} · ${prot.caveat}`
            )}</div>`
          : ''
      }
      <div class="field">
        <div class="row-between">
          <span class="field-label">${esc(d.opacityTitle)}</span>
          <span class="kbd" id="opacity-label">${s.overlayOpacity}%</span>
        </div>
        <input class="range" type="range" min="78" max="100" step="1" data-bind="overlayOpacity" value="${s.overlayOpacity}" />
        <span class="muted-small">${esc(d.opacityHint)}</span>
      </div>
      <div class="row-between">
        <div class="field-meta">
          <div class="field-title">${esc(d.trayTitle)}</div>
          <div class="field-desc">${esc(d.trayDesc)}</div>
        </div>
        <label class="switch">
          <input type="checkbox" data-bind="showMenuBarIcon" ${s.showMenuBarIcon ? 'checked' : ''} />
          <span class="switch-track"></span>
        </label>
      </div>
    </div>
    <div class="card">
      <div class="card-title">${ICON.sliders(13)} ${esc(d.shortcutsTitle)}</div>
      ${renderScRow('toggle_overlay', 'toggleOverlay', d.scToggleOverlay)}
      ${renderScRow('resume_interaction', 'resumeInteraction', d.scResumeInteraction)}
      ${renderScRow('toggle_session', 'toggleSession', d.scToggleSession)}
      ${renderScRow('snapshot_ask', 'snapshotAsk', d.scSnapshotAsk)}
    </div>
  `;
}

function meetingTime(value: string): string {
  return new Date(value).toLocaleString(state.draft?.language === 'zh' ? 'zh-CN' : 'en-US', {
    dateStyle: 'medium', timeStyle: 'medium',
  });
}

async function openSavedSession(id: string, justEnded = false): Promise<void> {
  state.meeting?.panel?.leave();
  const view: MeetingView = { id, detail: null, failed: false };
  state.meeting = view;
  state.deleteConfirm = null;
  render();
  try {
    const detail = await api.readSavedSession(id);
    if (state.meeting !== view || state.tab !== 'archive') return;
    if (detail.format === 'json' && detail.data.sessionId !== id) throw new Error('Unexpected meeting ID');
    if (detail.review && detail.review.sessionId !== id) throw new Error('Unexpected review ID');
    const local = detail.format === 'json' ? detail.data.template && detail.data.mode === 'local'
      : detail.data.split('\n## ')[0].includes('- Recap sections: ') && detail.data.split('\n## ')[0].includes('- Mode: `Local`');
    view.panel = ReviewPanel.open(id, detail, () => local ? { ...state.snapshot!, llmDestination: state.snapshot!.localDestination } : state.snapshot!, () => {
      if (state.meeting !== view || state.tab !== 'archive') return;
      const panel = document.getElementById('meeting-review');
      if (!panel) return;
      panel.innerHTML = view.panel!.html(state.draft!.language);
      const log = panel.querySelector('.review-log');
      if (log) log.scrollTop = log.scrollHeight;
      panel.querySelector('[role="alert"],[role="status"]')?.scrollIntoView({block: 'nearest'});
    });
    view.detail = view.panel.detail;
  } catch {
    view.failed = true;
  }
  if (state.meeting !== view || state.tab !== 'archive') return;
  render();
  document.getElementById('meeting-title')?.focus();
  if (justEnded) view.panel?.auto();
}

function renderMeeting(d: ReturnType<typeof getDict>, view: MeetingView, banner: string): string {
  const outcome=state.snapshot?.archiveOutcome;
  const recent=outcome?.sessionId===view.id ? outcome : null;
  const zh=state.draft!.language==='zh';
  if(recent?.seriesLinkFailed)banner+=`<div class="notice notice-amber" role="status">${zh?'会议已保存，未能自动归入系列。请手动归入。':'Meeting saved. Automatic linking failed. Add it to a series manually.'}</div>`;
  const detail = view.detail;
  const record = detail?.format === 'json' ? detail.data : null;
  const started = record?.startedAt ?? state.sessions.find(s => s.sessionId === view.id)?.startedAt;
  if (record?.transcriptionIssue && !banner) {
    banner = `<div class="notice notice-amber" role="status">${esc(d.ovIncomplete)}</div>`;
  }
  const tx = record?.segments ?? [];
  const answers = record?.answers ?? [];
  const snaps = record?.snapshots ?? [];
  const speakerCounts = new Map<string, number>();
  if (record?.speakerNames) {
    for (const seg of tx) {
      const label = record.speakerNames[seg.segmentId];
      if (label) speakerCounts.set(label, (speakerCounts.get(label) ?? 0) + 1);
    }
  }
  const canEditSpeakers = !!record && !isSessionOpen();
  const speakerGroupsHtml = canEditSpeakers && speakerCounts.size > 0
    ? `<div class="speaker-groups"><span class="muted-small">${zh ? '本场发言人（点击重命名或合并）' : 'Meeting speakers (click to rename or merge)'}</span>${Array.from(speakerCounts.entries()).map(([name, count]) => `<button type="button" class="btn btn-xs" data-action="rename-speaker-group" data-name="${esc(name)}">${esc(formatSpeakerLabel(name, zh))} · ${count}</button>`).join('')}</div>`
    : '';
  const body = view.failed ? `<div class="notice notice-rose" role="alert">${esc(d.readError)}</div>`
    : !detail ? `<div role="status">${esc(d.reading)}</div>`
    : detail.format === 'markdown' ? `<div class="card"><div class="meeting-text">${esc(detail.data)}</div></div>`
    : `
      ${tx.length ? `<section class="card">
        <div class="card-header">
          <h3 class="card-title">${esc(d.savedTranscript)} · ${tx.length}</h3>
          <button class="btn btn-sm btn-primary" data-action="meeting-draft">${esc(d.meetingDraft)}</button>
        </div>
        <div class="muted-small">${esc(d.draftScope)}</div>
        ${speakerGroupsHtml}
        <div class="meeting-lines">${tx.map((seg, i) => {
          const rawLabel = record?.speakerNames?.[seg.segmentId];
          const labelText = seg.channel === 'imported'
            ? (rawLabel ? formatSpeakerLabel(rawLabel, zh) : (zh ? '导入录音' : 'Imported audio'))
            : [rawLabel ? formatSpeakerLabel(rawLabel, zh) : '', seg.channel === 'system_audio' ? d.chSys : d.chMic].filter(Boolean).join(' · ');
          const ts = new Date(seg.timestamp).toLocaleTimeString('en-GB');
          return `<div id="speech-${i + 1}" tabindex="-1">
            <span class="meeting-source">${canEditSpeakers
              ? `<button type="button" class="meeting-speaker-btn${rawLabel ? ' confirmed' : ''}" data-action="edit-saved-speaker" data-id="${esc(seg.segmentId)}" data-time="${esc(ts)}">${esc(labelText)}</button>`
              : esc(labelText)}
              <time>${esc(ts)}</time></span>
            <span class="meeting-text">${esc(seg.text)}</span></div>`;
        }).join('')}</div>
      </section>` : ''}
      ${answers.length ? `<section class="card"><h3 class="card-title">${esc(d.savedAnswers)} · ${answers.length}</h3>
        ${answers.map(a => `<article class="meeting-entry">
          <strong>${esc(a.question)}</strong>
          <div class="muted-small">${esc(a.model)} · ${esc(a.status === 'completed' ? d.ovDone : a.status === 'cancelled' ? d.ovCancelled : d.ovFailed)}</div>
          <div class="meeting-text">${esc(a.content)}</div>
        </article>`).join('')}</section>` : ''}
      ${snaps.length ? `<section class="card"><h3 class="card-title">${esc(d.savedSnapshots)} · ${snaps.length}</h3>
        ${snaps.map(s => `<article class="meeting-entry">
          <div class="muted-small">${esc(meetingTime(s.capturedAt))} · ${esc(s.appName)} · ${esc(s.windowTitle)}</div>
          <strong>${esc(s.question)}</strong>
          <div class="meeting-text">${esc(s.observations)}</div>
        </article>`).join('')}</section>` : ''}
      ${tx.length + answers.length + snaps.length ? '' : `<div class="card">${esc(d.emptyDetail)}</div>`}`;
  return `<div class="section-head">
    <button class="btn btn-sm" data-action="back-sessions">‹ ${esc(d.backSessions)}</button>
    ${!isSessionOpen()?`<button class="btn btn-sm" data-action="open-series" data-id="${esc(view.id)}">${recent?.seriesId?(zh?'更新系列简报':'Update series brief'):(zh?'会议系列':'Meeting series')}</button>`:''}
    ${record?.template && !isSessionOpen() ? `<button class="btn btn-sm" data-action="reuse-template">${state.draft!.language==='zh'?'复用模板':'Reuse template'}</button>`:''}
    <h2 id="meeting-title" tabindex="-1">${esc(record?.template?.name || d.localMeeting)}${started ? ' · ' + esc(meetingTime(started)) : ''}</h2>
  </div>${banner}
    ${record && !isSessionOpen() && !tx.some(t=>t.channel==='imported') ? '<section id="meeting-audio" class="card meeting-replay"></section>' : ''}
    <div id="meeting-review">${view.panel?.html(state.draft!.language) ?? ''}</div><div id="personal-notes"></div>${body}`;
}

function renderArchiveCard(d: ReturnType<typeof getDict>, includeSessions: boolean): string {
  const s = state.draft!;
  const dir = state.snapshot?.defaultArchiveDir ?? '';
  const banner = includeSessions ? state.lastArchiveBanner : null;
  const bannerHtml = banner
    ? `<div class="notice ${
        banner.status === 'saved'
          ? 'notice-emerald'
          : banner.status === 'partial_failure'
            ? 'notice-amber'
            : 'notice-rose'
      }">
        <span style="flex:1;">${esc(formatArchiveOutcome(banner, s.language))}</span>
        <button class="btn btn-xs btn-ghost" data-action="dismiss-archive-banner">×</button>
      </div>`
    : '';
  if (includeSessions && state.meeting) {
    return renderMeeting(d, state.meeting, banner?.sessionId === state.meeting.id ? bannerHtml : '');
  }
  const sessionsHtml = state.sessionsFailed ? `<div class="notice notice-rose">${esc(d.listError)}</div>` :
    state.sessions.length === 0
      ? `<div class="muted-small">${esc(d.noSessions)}</div>`
      : state.sessions
          .map(
            (sess) => {
              const isHighlighted = state.highlightedSessionId === sess.sessionId;
              return `<div class="session-item ${isHighlighted ? 'is-highlighted' : ''}" data-session-id="${esc(sess.sessionId)}">
              <div class="field-meta">
                <div class="row-wrap">
                  <span class="field-title">${esc(meetingTime(sess.startedAt))}</span>
                  ${isHighlighted ? `<span class="badge badge-accent">${esc(d.justSavedBadge)}</span>` : ''}
                </div>
                <div class="muted-small">${esc(d.sessionCounts(sess.segmentCount, sess.answerCount, sess.snapshotCount ?? 0))}</div>
              </div>
              <div class="row-wrap">
                ${state.deleteConfirm === sess.sessionId
                  ? `<span>${esc(d.confirmDelete)}</span>
                    <button class="btn btn-xs" data-action="delete-session">${esc(d.ovCancel)}</button>
                    <button class="btn btn-xs btn-danger" data-action="confirm-delete-session" data-id="${esc(sess.sessionId)}">${esc(d.deleteBtn)}</button>`
                  : `<button class="btn btn-xs" data-action="open-session" data-id="${esc(sess.sessionId)}">${esc(d.openSaved)}</button>
                    <button class="btn btn-xs btn-ghost" data-action="delete-session" aria-label="${esc(d.deleteBtn)}" title="${esc(d.deleteBtn)}" data-id="${esc(sess.sessionId)}">${ICON.trash(12)}</button>`}
              </div>
            </div>`;
            }
          )
          .join('');

  return `
    ${
      includeSessions
        ? `${state.drafts.length ? `<div class="card">
            <div class="card-header">
              <div class="card-title">${esc(d.draftsTitle)} · ${state.drafts.length}</div>
            </div>
            ${renderDraftItems(d)}
          </div>` : ''}<div class="card">
            <div class="card-header">
              <div class="card-title">${esc(d.savedSessions)}</div>
              <button class="btn btn-sm" data-action="import-audio" ${isSessionOpen()?'disabled':''}>${s.language==='zh'?'导入录音':'Import audio'}</button>
              <button class="btn btn-sm" data-action="voice-note">${s.language==='zh'?'语音笔记':'Voice note'}</button>
              <button class="btn btn-xs" data-action="refresh-sessions">${ICON.refresh(12)}</button>
            </div>
            ${bannerHtml}
            ${sessionsHtml}
          </div>`
        : ''
    }
    <div class="card">
      <div class="card-title">${ICON.archive(13)} ${esc(d.archiveTitle)}</div>
      <div class="muted-small mono">${esc(dir)}</div>
      <div class="form-grid-2">
        <div class="field">
          <span class="field-label">${esc(d.saveScope)}</span>
          <label class="checkbox-label"><input type="checkbox" data-bind="saveTranscripts" ${s.saveTranscripts ? 'checked' : ''} /><span>${esc(d.saveTx)}</span></label>
          <label class="checkbox-label"><input type="checkbox" data-bind="saveAnswers" ${s.saveAnswers ? 'checked' : ''} /><span>${esc(d.saveAns)}</span></label>
          <label class="checkbox-label"><input type="checkbox" data-bind="autoLocalSummary" ${s.autoLocalSummary ? 'checked' : ''} ${s.saveAnswers ? '' : 'disabled'} /><span>${esc(d.autoLocalSummary)}</span></label>
        </div>
        <div class="field">
          <span class="field-label">${esc(d.saveFormats)}</span>
          <label class="checkbox-label"><input type="checkbox" data-bind="exportJson" ${s.exportJson ? 'checked' : ''} /><span>JSON</span></label>
          <label class="checkbox-label"><input type="checkbox" data-bind="exportMarkdown" ${s.exportMarkdown ? 'checked' : ''} /><span>Markdown</span></label>
        </div>
      </div>
      <div class="field">
        <span class="field-label">${esc(d.snapshotArchiveLabel)}</span>
        <select class="select" data-bind="snapshotArchiveMode">
          <option value="image_and_summary" ${s.snapshotArchiveMode === 'image_and_summary' ? 'selected' : ''}>${esc(d.snapshotArchiveImage)}</option>
          <option value="summary_only" ${s.snapshotArchiveMode === 'summary_only' ? 'selected' : ''}>${esc(d.snapshotArchiveSummary)}</option>
          <option value="disabled" ${s.snapshotArchiveMode === 'disabled' ? 'selected' : ''}>${esc(d.snapshotArchiveDisabled)}</option>
        </select>
        <span class="muted-small">${esc(d.snapshotArchiveHint)}</span>
      </div>
      <div class="field">
        <span class="field-label">${esc(d.mirrorTitle)}</span>
        <div class="input-group">
          <input class="input mono" type="text" readonly value="${esc(s.mirrorFolder ?? '')}" placeholder="—" />
          <button class="btn btn-sm" data-action="pick-folder">${ICON.folder(13)} ${esc(d.chooseFolder)}</button>
          ${s.mirrorFolder ? `<button class="btn btn-sm btn-ghost" data-action="clear-folder">${esc(d.clearFolder)}</button>` : ''}
        </div>
        <span class="muted-small">${esc(d.mirrorDesc)}</span>
      </div>
    </div>
  `;
}

function renderOnboarding(): string {
  const s = state.draft!;
  const d = getDict(s.language);
  const stepper = d.steps
    .map((label, idx) => {
      const cls = idx === state.step ? 'is-active' : idx < state.step ? 'is-done' : '';
      return `<button class="step-item ${cls}" data-action="set-step" data-step="${idx}">
        <span class="step-num">${idx < state.step ? ICON.check(11) : idx + 1}</span>
        <span>${esc(label)}</span>
      </button>`;
    })
    .join('');

  let body = '';
  if (state.step === 0) {
    body = `
      <div class="hero-center">
        <div class="logo-hero">${logoSvg(30)}</div>
        <h1 class="hero-title">${esc(d.welcomeTitle)}</h1>
        <p class="hero-sub">${esc(d.welcomeSub)}</p>
        <div class="chip-row">
          <span class="highlight-chip">${ICON.check(12)} ${esc(d.chipNoAccount)}</span>
          <span class="highlight-chip">${ICON.cpu(12)} ${esc(d.chipLocalFirst)}</span>
          <span class="highlight-chip">${ICON.shield(12)} ${esc(d.chipBestEffort)}</span>
        </div>
      </div>
      <div class="card">
        <div class="row-between">
          <span class="field-title">${esc(d.language)}</span>
          <div class="seg">
            <button class="seg-btn ${s.language === 'en' ? 'is-active' : ''}" data-action="set-lang" data-lang="en">English</button>
            <button class="seg-btn ${s.language === 'zh' ? 'is-active' : ''}" data-action="set-lang" data-lang="zh">中文</button>
          </div>
        </div>
        <div class="row-between">
          <span class="field-title">${esc(d.appearance)}</span>
          <div class="seg">
            <button class="seg-btn ${s.appearance === 'system' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="system">${esc(d.appearSystem)}</button>
            <button class="seg-btn ${s.appearance === 'dark' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="dark">${esc(d.appearDark)}</button>
            <button class="seg-btn ${s.appearance === 'light' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="light">${esc(d.appearLight)}</button>
          </div>
        </div>
      </div>
    `;
  } else if (state.step === 1) {
    body = renderPermissionsSection(d);
  } else if (state.step === 2) {
    body = renderOnboardingModelsSubstep(d);
  } else {
    body = `${renderOverlaySection(d)}${renderArchiveCard(d, false)}`;
  }

  const isLast = state.step === 3;
  return `
    <div class="onb-shell">
      <header class="onb-header">
        <div class="row-wrap"><span class="logo-inline">${logoSvg(14)}</span><span class="onb-title">${esc(d.appName)}</span></div>
        <span class="onb-step-label">${esc(d.stepOf(state.step + 1))}</span>
      </header>
      <nav class="stepper" aria-label="Setup steps">${stepper}</nav>
      <main class="onb-body">${body}</main>
      <footer class="onb-footer">
        ${
          state.step === 0
            ? `<button class="btn btn-ghost btn-sm" data-action="skip-defaults" ${state.saving ? 'disabled' : ''}>${esc(d.skipDefaults)}</button>`
            : `<button class="btn btn-sm" data-action="prev-step">${esc(d.back)}</button>`
        }
        <div class="row-wrap">
          ${
            isLast
              ? `<button class="btn btn-primary" data-action="finish-onboarding" ${state.saving ? 'disabled' : ''}>${esc(d.finishOpen)}</button>`
              : `<button class="btn btn-primary" data-action="next-step">${esc(state.step === 0 ? d.getStarted : d.continue)}</button>`
          }
        </div>
      </footer>
    </div>
  `;
}

function overlayToggle(): string {
  const d = getDict(state.draft!.language);
  const visible = state.snapshot?.overlayVisible;
  const key = state.snapshot?.shortcuts.find(s => s.id === 'toggle_overlay' && s.registered)?.accelerator
    .replace(/(CommandOrControl|CmdOrCtrl|Command|Cmd|Meta|Super)\+/gi, '⌘')
    .replace(/Shift\+/gi, '⇧').replace(/(Alt|Option)\+/gi, '⌥').replace(/(Control|Ctrl)\+/gi, '⌃');
  return `<button class="btn btn-sm btn-primary" data-action="open-overlay"
    title="${esc(visible ? d.hideOverlayHint : d.openOverlayBtn)}">
    ${visible ? ICON.eyeOff() : ICON.expand()} ${esc(visible ? d.hideOverlayBtn : d.openOverlayBtn)}
    ${key ? `<kbd>${esc(key)}</kbd>` : ''}</button>`;
}

function renderPreferences(): string {
  const s = state.draft!;
  const d = getDict(s.language);
  const navItems: Array<{ id: PrefTab; label: string; icon: string }> = [
    { id: 'general', label: d.nav.general, icon: ICON.gear(14) },
    { id: 'permissions', label: d.nav.permissions, icon: ICON.shield(14) },
    { id: 'models', label: d.nav.models, icon: ICON.cpu(14) },
    { id: 'context', label: d.nav.context, icon: ICON.fileText(14) },
    { id: 'overlay', label: d.nav.overlay, icon: ICON.sliders(14) },
    { id: 'archive', label: d.nav.archive, icon: ICON.archive(14) },
  ];

  let content = '';
  if (state.tab === 'general') {
    content = `
      <div class="section-head">
        <h2>${esc(d.nav.general)}</h2>
        <p>${esc(d.welcomeSub)}</p>
      </div>
      <div class="card">
        <div class="row-between">
          <span class="field-title">${esc(d.language)}</span>
          <div class="seg">
            <button class="seg-btn ${s.language === 'en' ? 'is-active' : ''}" data-action="set-lang" data-lang="en">English</button>
            <button class="seg-btn ${s.language === 'zh' ? 'is-active' : ''}" data-action="set-lang" data-lang="zh">中文</button>
          </div>
        </div>
        <div class="row-between">
          <span class="field-title">${esc(d.appearance)}</span>
          <div class="seg">
            <button class="seg-btn ${s.appearance === 'system' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="system">${esc(d.appearSystem)}</button>
            <button class="seg-btn ${s.appearance === 'dark' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="dark">${esc(d.appearDark)}</button>
            <button class="seg-btn ${s.appearance === 'light' ? 'is-active' : ''}" data-action="set-appearance" data-appearance="light">${esc(d.appearLight)}</button>
          </div>
        </div>
        <label class="field">
          <span class="field-label">${esc(d.sysPromptLabel)}</span>
          <textarea class="textarea" data-bind="systemPrompt">${esc(s.systemPrompt)}</textarea>
        </label>
      </div>
      <div class="row-wrap">
        <button class="btn btn-sm" data-action="rerun-setup">${esc(d.rerunSetup)}</button>
      </div>
    `;
  } else if (state.tab === 'permissions') {
    content = renderPermissionsSection(d);
  } else if (state.tab === 'models') {
    content = renderModelsSection(d);
  } else if (state.tab === 'context') {
    content = renderContextSection(d);
  } else if (state.tab === 'overlay') {
    content = renderOverlaySection(d);
  } else {
    content = state.meeting ? renderArchiveCard(d, true) : `
      <div class="section-head">
        <h2>${esc(d.archiveTitle)}</h2>
        <p>${esc(d.archiveSub)}</p>
      </div>
      ${renderArchiveCard(d, true)}
    `;
  }

  const modeLabel = s.modelMode === 'local' ? d.modeLocal : s.modelMode === 'cloud' ? d.modeCloud : d.modeHybrid;
  return `
    <div class="pref-layout">
      <aside class="pref-sidebar">
        <div class="pref-brand"><span class="logo-inline">${logoSvg(14)}</span><span>${esc(d.appName)}</span></div>
        <button class="pref-nav-btn" data-action="open-series">${ICON.folder(16)}<span>${s.language==='zh'?'会议系列':'Meeting series'}</span></button>
        ${navItems
          .map(
            (item) => `<button class="pref-nav-btn ${state.tab === item.id ? 'is-active' : ''}" data-action="set-tab" data-tab="${item.id}">
              ${item.icon}<span>${esc(item.label)}</span>${
                item.id === 'context' && state.snapshot?.mountedContext
                  ? `<span class="nav-pill">${esc(d.ctxMountedPill)}</span>`
                  : ''
              }
            </button>`
          )
          .join('')}
        <div class="pref-sidebar-footer">
          <span>v${esc(state.snapshot?.version ?? '0.1.0')} · ${esc(modeLabel)}</span>
          <span>${esc(d.ovPhase[state.snapshot?.sessionPhase ?? 'idle'])}</span>
        </div>
      </aside>
      <div class="pref-main">
        <div class="pref-topbar">
          <span class="badge badge-accent">${esc(modeLabel)}</span>
          <div class="row-wrap">
            ${isSessionOpen() ? '' : `<button class="btn btn-sm btn-primary" data-action="new-meeting">${ICON.play(12)} ${s.language === 'zh' ? '新建会议' : 'New meeting'}</button>`}
            ${overlayToggle()}
          </div>
        </div>
        <main class="pref-content">
          ${renderDraftBanner(d)}
          ${renderDraftPreviewCard(d)}
          ${content}
        </main>
        <footer class="pref-footer">
          <span class="muted-small">${esc(d.compactFooterHint)}</span>
          <button class="btn btn-sm btn-primary" data-action="save-settings" ${state.snapshot?.template || state.saving ? 'disabled' : ''}>${esc(d.saveSettings)}</button>
        </footer>
      </div>
    </div>
  `;
}

let replay: ReturnType<typeof playback> | undefined;
function render(): void {
  replay?.dispose();
  replay = undefined;
  if (!state.draft || !state.snapshot) {
    root.innerHTML = `<div class="hero-center"><p class="hero-sub">Loading OpenGlance…</p></div>`;
    return;
  }
  applyAppearance(state.draft.appearance);
  root.innerHTML = isOnboarding() ? renderOnboarding() : renderPreferences();
  const player = document.getElementById('meeting-audio');
  const meeting = state.meeting;
  const notes = document.getElementById('personal-notes');
  if (notes && meeting?.detail) {
    void savedNotes(notes, meeting.id, meeting.detail.format === 'json' ? meeting.detail.data.segments : [],
      state.draft.language === 'zh', state.snapshot?.sessionId === meeting.id);
  }
  if (player && meeting?.detail?.format === 'json') {
    replay = playback(player, meeting.id, meeting.detail.data.segments, state.draft.language === 'zh');
  }
  updatePermissionControls();
  if (!isOnboarding() && state.tab === 'context' && state.ctxView === 'editor') {
    updateEditorPreviewInPlace();
  }
}

function validateBeforeFinish(s: Settings): string | null {
  if ((s.modelMode === 'cloud' || s.modelMode === 'hybrid') && !s.cloudDisclosureAccepted) {
    return s.language === 'zh'
      ? '请先在「音频与模型」步骤勾选云端数据去向确认。'
      : 'Accept the cloud data-flow notice in Audio & AI before finishing.';
  }
  if (!s.exportJson && !s.exportMarkdown) {
    return s.language === 'zh'
      ? '至少需要保留一种归档格式（JSON 或 Markdown）。'
      : 'Enable at least one archive format (JSON or Markdown).';
  }
  return null;
}

async function commitSettings(next: Settings, openOverlayAfter: boolean): Promise<boolean> {
  const wasOnboarding = isOnboarding();
  state.saving = true;
  render();
  try {
    const snap = await api.saveSettings(next);
    state.snapshot = snap;
    state.draft = cloneSettings(snap.settings);
    state.rerunOnboarding = false;
    if (wasOnboarding && !isOnboarding()) {
      api.setMainWindowMode(false).catch(() => {});
    }
    if (openOverlayAfter) {
      await api.showOverlay();
    }
    showToast(next.language === 'zh' ? '设置已保存。' : 'Settings saved.');
    return true;
  } catch (err) {
    showToast(String(err));
    return false;
  } finally {
    state.saving = false;
    render();
  }
}

document.addEventListener('click', (event) => {
  if (!state.modelPickerOpen) return;
  const el = event.target as HTMLElement | null;
  if (!el?.closest('#model-combo-wrap')) {
    closeModelPickerInPlace();
  }
});

root.addEventListener('click', async (event) => {
  const target = (event.target as HTMLElement).closest<HTMLElement>('[data-action]');
  if (!target || !state.draft) return;
  const action = target.dataset.action;
  const s = state.draft;
  if (action?.startsWith('review-') && action !== 'review-draft') {
    await state.meeting?.panel?.click(action);
    return;
  }
  if (state.ctxDraft.dirty && (action === 'ctx-new' || action === 'ctx-edit' || (action === 'ctx-import' && state.ctxView !== 'editor'))) {
    state.confirmDiscardDraft = false;
    state.ctxView = 'library';
    render();
    showToast(getDict(s.language).draftBusy);
    return;
  }

  switch (action) {
    case 'set-models-tab':
      selectModelsTab((target.dataset.modelsTab as ModelsTab) ?? 'mode', true);
      break;
    case 'set-substep': {
      const nextSub = Math.max(0, Math.min(3, Number(target.dataset.substep ?? '0')));
      state.onboardingSubstep = nextSub;
      render();
      if (nextSub === 1 || nextSub === 2) {
        await Promise.all([refreshPermissionsAndDevices(), refreshCredentialStatuses()]);
        if (isOnboarding() && state.step === 2 && state.onboardingSubstep === nextSub && !hasActiveFormEdit()) {
          renderPreservingScroll();
        }
        if (nextSub === 2) void maybeAutoLoadCloudModels();
      }
      break;
    }
    case 'set-step':
      {
        const nextStep = Math.max(0, Math.min(3, Number(target.dataset.step ?? '0')));
        if (nextStep === 2 && state.step !== 2) {
          state.onboardingSubstep = state.step > 2 ? 3 : 0;
        }
        state.step = nextStep;
        render();
        if (nextStep === 1 || nextStep === 2) {
          const expectedSub = state.onboardingSubstep;
          await Promise.all([refreshPermissionsAndDevices(), refreshCredentialStatuses()]);
          if (
            isOnboarding() &&
            state.step === nextStep &&
            (nextStep !== 2 || state.onboardingSubstep === expectedSub) &&
            !hasActiveFormEdit()
          ) {
            renderPreservingScroll();
          }
          if (nextStep === 2 && expectedSub === 2) void maybeAutoLoadCloudModels();
        }
      }
      break;
    case 'prev-step':
      if (state.step === 2 && state.onboardingSubstep > 0) {
        state.onboardingSubstep -= 1;
      } else {
        state.step = Math.max(0, state.step - 1);
        if (state.step === 2) state.onboardingSubstep = 3;
      }
      render();
      if (state.step === 2 && state.onboardingSubstep === 2) {
        await refreshCredentialStatuses();
        if (isOnboarding() && state.step === 2 && state.onboardingSubstep === 2 && !hasActiveFormEdit()) {
          renderPreservingScroll();
        }
        void maybeAutoLoadCloudModels();
      }
      break;
    case 'next-step':
      if (state.step === 2 && state.onboardingSubstep < 3) {
        state.onboardingSubstep += 1;
        const expectedSub = state.onboardingSubstep;
        render();
        if (state.onboardingSubstep === 1 || state.onboardingSubstep === 2) {
          await Promise.all([refreshPermissionsAndDevices(), refreshCredentialStatuses()]);
          if (isOnboarding() && state.step === 2 && state.onboardingSubstep === expectedSub && !hasActiveFormEdit()) {
            renderPreservingScroll();
          }
          if (expectedSub === 2) void maybeAutoLoadCloudModels();
        }
      } else {
        state.step = Math.min(3, state.step + 1);
        if (state.step === 2) state.onboardingSubstep = 0;
        const expectedStep = state.step;
        const expectedSub = state.onboardingSubstep;
        render();
        if (state.step === 1 || state.step === 2) {
          await Promise.all([refreshPermissionsAndDevices(), refreshCredentialStatuses()]);
          if (
            isOnboarding() &&
            state.step === expectedStep &&
            (expectedStep !== 2 || state.onboardingSubstep === expectedSub) &&
            !hasActiveFormEdit()
          ) {
            renderPreservingScroll();
          }
          if (expectedStep === 2 && expectedSub === 2) void maybeAutoLoadCloudModels();
        }
      }
      break;
    case 'set-tab':
      state.meeting?.panel?.leave();
      state.meeting = null;
      state.deleteConfirm = null;
      state.tab = (target.dataset.tab as PrefTab) ?? 'general';
      if (state.tab === 'permissions') {
        render();
        await refreshPermissions();
        return;
      }
      if (state.tab === 'models') {
        render();
        const expectedModelsTab = state.modelsTab;
        await Promise.all([refreshPermissionsAndDevices(), refreshCredentialStatuses()]);
        if (!isOnboarding() && state.tab === 'models' && state.modelsTab === expectedModelsTab && !hasActiveFormEdit()) {
          renderPreservingScroll();
        }
        if (expectedModelsTab === 'model') void maybeAutoLoadCloudModels();
        return;
      }
      if (state.tab === 'context') {
        await refreshContextPacks();
      }
      if (state.tab === 'archive') {
        await refreshSessions();
      }
      render();
      break;
    case 'dismiss-archive-banner':
      state.lastArchiveBanner = null;
      render();
      break;
    case 'ctx-reload':
      await refreshContextPacks();
      render();
      break;
    case 'ctx-resume':
      state.confirmDiscardDraft = false;
      state.ctxView = 'editor';
      render();
      schedulePreviewRefresh(true);
      break;
    case 'ctx-ask-discard':
    case 'ctx-keep':
      state.confirmDiscardDraft = action === 'ctx-ask-discard';
      render();
      break;
    case 'ctx-discard':
      if (!state.confirmDiscardDraft || state.ctxSaving) return;
      cancelScheduledPreview();
      state.ctxPreviewSeq++;
      state.ctxDraft = emptyContextDraft();
      state.confirmDiscardDraft = false;
      state.ctxPreview = null;
      state.ctxPreviewError = null;
      state.ctxPreviewLoading = false;
      render();
      break;
    case 'ctx-new':
      cancelScheduledPreview();
      state.ctxDeleteConfirmId = null;
      state.ctxDraft = emptyContextDraft();
      state.ctxPreview = null;
      state.ctxPreviewError = null;
      state.ctxPreviewLoading = false;
      state.ctxView = 'editor';
      render();
      break;
    case 'ctx-edit': {
      const id = target.dataset.id;
      const pack = state.packs.find((p) => p.id === id);
      if (!pack) return;
      cancelScheduledPreview();
      state.ctxDeleteConfirmId = null;
      state.ctxDraft = {
        id: pack.id,
        title: pack.title,
        sourceLabel: pack.sourceLabel,
        content: pack.content,
        updatedAt: pack.updatedAt,
        dirty: false,
      };
      state.ctxPreview = {
        redactedContent: pack.content,
        redactedCount: pack.redactedCount,
        estimatedTokens: pack.estimatedTokens,
        budget: CONTEXT_TOKEN_BUDGET,
        overBudget: pack.overBudget,
      };
      state.ctxPreviewError = null;
      state.ctxPreviewLoading = false;
      state.ctxView = 'editor';
      render();
      schedulePreviewRefresh(true);
      break;
    }
    case 'ctx-back-library':
      if (state.ctxSaving) return;
      cancelScheduledPreview();
      state.confirmDiscardDraft = false;
      state.ctxView = 'library';
      state.ctxMountTargetId = null;
      state.ctxMountCloudConfirmedKey = null;
      render();
      break;
    case 'ctx-import': {
      const fileInput = document.getElementById('ctx-file-input') as HTMLInputElement | null;
      fileInput?.click();
      break;
    }
    case 'ctx-copy-prompt': {
      const d = getDict(s.language);
      try {
        await navigator.clipboard.writeText(d.ctxPromptText);
        showToast(d.ctxPromptCopied);
      } catch {
        showToast(d.ctxPromptCopyFailed);
      }
      break;
    }
    case 'ctx-save':
      await saveContextDraft(false);
      break;
    case 'ctx-save-mount':
      await saveContextDraft(true);
      break;
    case 'ctx-delete-ask':
      state.ctxDeleteConfirmId = target.dataset.id ?? null;
      render();
      break;
    case 'ctx-delete-cancel':
      state.ctxDeleteConfirmId = null;
      render();
      break;
    case 'ctx-delete-confirm': {
      const id = target.dataset.id;
      if (!id) return;
      const d = getDict(s.language);
      try {
        state.packs = await api.deleteContextPack(id);
        state.ctxDeleteConfirmId = null;
        showToast(d.ctxDeletedMsg);
      } catch (err) {
        showToast(String(err));
      }
      render();
      break;
    }
    case 'ctx-open-mount': {
      const id = target.dataset.id;
      if (!id) return;
      state.ctxDeleteConfirmId = null;
      state.ctxMountTargetId = id;
      state.ctxMountAllowAuto = false;
      state.ctxMountCloudConfirmedKey = null;
      state.ctxView = 'mount';
      render();
      break;
    }
    case 'ctx-confirm-mount': {
      const pack = state.packs.find((p) => p.id === state.ctxMountTargetId);
      const dest = state.snapshot?.llmDestination;
      if (!pack || !dest) return;
      const d = getDict(s.language);
      try {
        await api.mountContextPack({
          packId: pack.id,
          expectedUpdatedAt: pack.updatedAt,
          allowAutoAnswer: state.ctxMountAllowAuto,
          confirmCloudDestinationKey: dest.isCloud && !reuseManualMount(pack) ? state.ctxMountCloudConfirmedKey : null,
          reuseManualDestinationKey: reuseManualMount(pack) ? dest.key : null,
        });
        state.ctxMountTargetId = null;
        state.ctxMountCloudConfirmedKey = null;
        state.ctxView = 'library';
        showToast(d.ctxMountedMsg(pack.title));
        render();
      } catch (err) {
        showToast(String(err));
        state.ctxMountCloudConfirmedKey = null;
        await refreshContextPacks();
        render();
      }
      break;
    }
    case 'ctx-detach': {
      const d = getDict(s.language);
      try {
        await api.detachContextPack();
        showToast(d.ctxDetachedMsg);
      } catch (err) {
        showToast(String(err));
      }
      render();
      break;
    }
    case 'set-lang':
      s.language = (target.dataset.lang as Language) ?? 'en';
      render();
      break;
    case 'set-appearance':
      s.appearance = (target.dataset.appearance as Appearance) ?? 'light';
      render();
      break;
    case 'set-mode':
      if (isSessionOpen()) return;
      s.modelMode = (target.dataset.mode as ModelMode) ?? 'local';
      invalidateConnection('stt');
      invalidateConnection('llm');
      render();
      if (await refreshCredentialStatuses() && !hasActiveFormEdit()) {
        renderPreservingScroll();
      }
      if (state.draft?.modelMode !== 'local') void maybeAutoLoadCloudModels();
      break;
    case 'req-screen':
      await refreshPermissions(api.requestScreenPermission);
      break;
    case 'req-mic':
      await refreshPermissions(api.requestMicPermission);
      break;
    case 'open-settings': {
      const pane = target.dataset.pane === 'microphone' ? 'microphone' : 'screen_recording';
      api.openSystemSettings(pane).catch((e) => showToast(String(e)));
      break;
    }
    case 'recheck-perms':
      await refreshPermissions();
      break;
    case 'refresh-devices':
      state.devices = await api.listAudioDevices().catch(() => []);
      render();
      break;
    case 'save-key': {
      const which = target.dataset.target === 'stt' ? 'stt' : 'llm';
      const inputId = which === 'stt' ? 'key-input-stt' : 'key-input-llm';
      const input = document.getElementById(inputId) as HTMLInputElement | null;
      if (!input) return;
      const secret = input.value;
      const provider = which === 'stt' ? s.cloudSttProvider : s.cloudProvider;
      const url = which === 'stt' ? activeCloudSttUrl(s) : activeCloudLlmUrl(s);
      if (!url) {
        showToast(s.language === 'zh' ? '请先填写端点 URL。' : 'Enter an endpoint URL first.');
        return;
      }
      const res = await api.saveApiKey(provider, url, secret).catch((e) => ({
        provider,
        origin: url,
        configured: false,
        error: String(e),
      }));
      const now = state.draft;
      const stillSameTarget = Boolean(
        now &&
          (which === 'stt'
            ? now.cloudSttProvider === provider && activeCloudSttUrl(now) === url
            : now.cloudProvider === provider && activeCloudLlmUrl(now) === url)
      );
      if (!stillSameTarget) {
        showToast(res.error ?? (s.language === 'zh' ? '先前供应商的密钥已更新至钥匙串。' : 'API key updated in Keychain for the previous provider.'));
        break;
      }
      if (document.getElementById(inputId) === input) {
        input.value = '';
      }
      if (!res.error) invalidateConnection(which);
      if (which === 'stt') state.cloudSttKey = res;
      else {
        state.cloudLlmKey = res;
        state.modelManualMode = false;
      }
      const d = getDict(s.language);
      if (!res.error && which === 'llm' && res.configured && now && now.modelMode !== 'local') {
        showToast(d.keySavedAutoLoading);
        render();
        await runConnectionTest('llm', true, { openOnSuccess: true, replace: true });
        break;
      }
      showToast(res.error ?? (s.language === 'zh' ? '密钥已更新至钥匙串。' : 'API key updated in Keychain.'));
      render();
      break;
    }
    case 'delete-key': {
      const which = target.dataset.target === 'stt' ? 'stt' : 'llm';
      const provider = which === 'stt' ? s.cloudSttProvider : s.cloudProvider;
      const url = which === 'stt' ? activeCloudSttUrl(s) : activeCloudLlmUrl(s);
      const res = await api.deleteApiKey(provider, url).catch((e) => ({
        provider,
        origin: url,
        configured: false,
        error: String(e),
      }));
      const now = state.draft;
      const stillSameTarget = Boolean(
        now &&
          (which === 'stt'
            ? now.cloudSttProvider === provider && activeCloudSttUrl(now) === url
            : now.cloudProvider === provider && activeCloudLlmUrl(now) === url)
      );
      if (!stillSameTarget) {
        showToast(res.error ?? (s.language === 'zh' ? '已删除先前供应商的密钥。' : 'API key removed for the previous provider.'));
        break;
      }
      if (!res.error) invalidateConnection(which);
      if (which === 'stt') state.cloudSttKey = res;
      else {
        state.cloudLlmKey = res;
        state.modelManualMode = false;
      }
      showToast(res.error ?? (s.language === 'zh' ? '已删除密钥。' : 'API key removed.'));
      render();
      break;
    }
    case 'test-conn': {
      const service = target.dataset.service === 'stt' ? 'stt' : 'llm';
      const isCloud = target.dataset.cloud === '1';
      await runConnectionTest(service, isCloud, { openOnSuccess: false });
      break;
    }
    case 'model-combo-toggle': {
      if (state.testing.llm || !state.cloudLlmKey?.configured) break;
      if (state.modelPickerOpen) closeModelPickerInPlace();
      else openModelPickerInPlace();
      break;
    }
    case 'model-combo-select': {
      const picked = target.dataset.model;
      if (picked) {
        selectCloudModelInPlace(picked);
      }
      break;
    }
    case 'model-combo-manual': {
      state.modelManualMode = true;
      state.modelPickerOpen = false;
      renderPreservingScroll();
      document.getElementById('cloud-model-manual')?.focus({ preventScroll: true });
      break;
    }
    case 'model-combo-list': {
      state.modelManualMode = false;
      renderPreservingScroll();
      document.getElementById('model-combo-trigger')?.focus({ preventScroll: true });
      break;
    }
    case 'pick-folder': {
      const folder = await api.pickFolder();
      if (folder) {
        s.mirrorFolder = folder;
        render();
      }
      break;
    }
    case 'clear-folder':
      s.mirrorFolder = null;
      render();
      break;
    case 'open-session':
      if (target.dataset.id) await openSavedSession(target.dataset.id);
      break;
    case 'edit-saved-speaker': {
      const view = state.meeting;
      if (!view || view.detail?.format !== 'json' || !target.dataset.id || isSessionOpen()) return;
      const rec = view.detail.data;
      const zh = state.draft?.language === 'zh';
      openSpeakerDialog({
        sessionId: view.id,
        saved: true,
        segments: rec.segments,
        segmentId: target.dataset.id,
        time: target.dataset.time ?? '',
        speakerNames: rec.speakerNames ?? {},
        zh,
        isStillCurrent: () => state.meeting?.id === view.id && !isSessionOpen(),
        onDone: (_msg, res) => {
          if (state.meeting?.id === view.id) {
            void openSavedSession(view.id).then(() => {
              if (res.markdownError) {
                showToast(zh ? '已更新 JSON，但同步 Markdown 失败。' : 'JSON updated, but syncing Markdown failed.');
              }
            });
          }
        },
        onError: (msg) => showToast(msg),
      });
      return;
    }
    case 'rename-speaker-group': {
      const view = state.meeting;
      if (!view || view.detail?.format !== 'json' || !target.dataset.name || isSessionOpen()) return;
      const zh = state.draft?.language === 'zh';
      openGroupRenameDialog({
        sessionId: view.id,
        saved: true,
        fromName: target.dataset.name,
        speakerNames: view.detail.data.speakerNames ?? {},
        zh,
        onDone: (_msg, res) => {
          if (state.meeting?.id === view.id) {
            void openSavedSession(view.id).then(() => {
              if (res.markdownError) {
                showToast(zh ? '已更新 JSON，但同步 Markdown 失败。' : 'JSON updated, but syncing Markdown failed.');
              }
            });
          }
        },
        onError: (msg) => showToast(msg),
      });
      return;
    }
    case 'jump-speech': {
      replay?.jump(Number(target.dataset.line));
      const row = document.getElementById('speech-' + target.dataset.line);
      row?.focus({ preventScroll: true });
      row?.scrollIntoView({ block: 'center' });
      return;
    }
    case 'back-sessions': {
      const id = state.meeting?.id;
      state.meeting?.panel?.leave();
      state.meeting = null;
      if (id && !state.sessions.some(s => s.sessionId === id)) await refreshSessions();
      render();
      if (id) root.querySelector<HTMLElement>(`[data-action="open-session"][data-id="${CSS.escape(id)}"]`)?.focus();
      break;
    }
    case 'review-draft':
    case 'meeting-draft': {
      const detail = state.meeting?.detail;
      if (!detail) return;
      const notes = action === 'review-draft';
      const content = notes ? detail.review?.summary
        : detail.format === 'json' ? detail.data.segments.map(seg => seg.text).join('\n') : '';
      if (!content?.trim()) return;
      const started = detail.format === 'json' ? detail.data.startedAt : state.sessions.find(r => r.sessionId === state.meeting?.id)?.startedAt;
      const d = getDict(s.language);
      if (state.ctxDraft.dirty || state.ctxSaving) {
        showToast(d.draftBusy);
        return;
      }
      if (new TextEncoder().encode(content).length > CONTEXT_MAX_BYTES) {
        showToast(d.draftLarge);
        return;
      }
      cancelScheduledPreview();
      state.ctxDraft = {
        ...emptyContextDraft(), dirty: true, content,
        title: started ? `${d.localMeeting} · ${meetingTime(started)}` : d.localMeeting,
        sourceLabel: notes ? d.noteSource : d.savedTranscript,
      };
      state.ctxPreview = null;
      state.ctxPreviewError = null;
      state.tab = 'context';
      state.meeting?.panel?.leave();
      state.meeting = null;
      state.ctxView = 'editor';
      render();
      schedulePreviewRefresh(true);
      document.getElementById('ctx-title-input')?.focus();
      break;
    }
    case 'refresh-sessions':
      state.deleteConfirm = null;
      await Promise.all([refreshSessions(), refreshDrafts()]);
      render();
      break;
    case 'preview-draft': {
      const id = target.dataset.id;
      if (!id) return;
      state.draftDiscardConfirm = null;
      const preview = await api.previewDraft(id).catch((err) => {
        showToast(getDict(state.draft!.language).draftActionFailed + ' ' + String(err));
        return null;
      });
      if (preview) {
        state.draftPreview = preview;
        render();
      }
      break;
    }
    case 'close-draft-preview':
      state.draftPreview = null;
      state.draftDiscardConfirm = null;
      render();
      break;
    case 'discard-draft':
      state.draftDiscardConfirm = target.dataset.id ?? null;
      render();
      break;
    case 'cancel-discard-draft':
      state.draftDiscardConfirm = null;
      render();
      break;
    case 'confirm-discard-draft': {
      const id = target.dataset.id;
      if (!id || state.draftDiscardConfirm !== id || state.draftBusy) return;
      state.draftBusy = true;
      state.draftDiscardConfirm = null;
      render();
      try {
        await api.discardDraft(id);
        if (state.draftPreview?.summary.sessionId === id) state.draftPreview = null;
        await refreshDrafts();
        showToast(getDict(state.draft!.language).draftDiscarded);
      } catch {
        showToast(getDict(state.draft!.language).draftActionFailed);
      } finally {
        state.draftBusy = false;
        render();
      }
      break;
    }
    case 'recover-draft': {
      const id = target.dataset.id;
      if (!id || state.draftBusy) return;
      state.draftBusy = true;
      state.draftDiscardConfirm = null;
      render();
      try {
        const outcome = await api.recoverDraft(id);
        if (outcome.status === 'failed') {
          state.lastArchiveBanner = outcome;
          state.tab = 'archive';
          showToast(formatArchiveOutcome(outcome, state.draft!.language));
        } else {
          state.draftPreview = null;
          state.tab = 'archive';
          state.highlightedSessionId = outcome.sessionId;
          state.lastArchiveBanner = outcome;
          await Promise.all([refreshDrafts(), refreshSessions()]);
          void openSavedSession(outcome.sessionId, false);
          showToast(getDict(state.draft!.language).draftRecovered);
        }
      } catch {
        showToast(getDict(state.draft!.language).draftActionFailed);
      } finally {
        state.draftBusy = false;
        render();
      }
      break;
    }
    case 'delete-session':
      state.deleteConfirm = target.dataset.id ?? null;
      render();
      break;
    case 'confirm-delete-session': {
      const id = target.dataset.id;
      if (!id || state.deleteConfirm !== id) return;
      state.deleteConfirm = null;
      target.setAttribute('disabled', '');
      const deleted = await api.deleteSavedSession(id).catch(() => false);
      if (deleted) ReviewPanel.forget(id);
      if (deleted && state.highlightedSessionId === id) {
        state.lastArchiveBanner = null;
        state.highlightedSessionId = null;
      }
      await refreshSessions();
      render();
      showToast(deleted ? (s.language === 'zh' ? '本地记录已删除。' : 'Local record deleted.') : getDict(s.language).deleteFailed);
      break;
    }
    case 'skip-defaults': {
      const next: Settings = {
        ...cloneSettings(s),
        modelMode: 'local',
        cloudDisclosureAccepted: false,
        onboardingCompleted: true,
      };
      await commitSettings(next, true);
      break;
    }
    case 'finish-onboarding': {
      const err = validateBeforeFinish(s);
      if (err) {
        if ((s.modelMode === 'cloud' || s.modelMode === 'hybrid') && !s.cloudDisclosureAccepted) {
          state.step = 2;
          state.onboardingSubstep = 3;
          render();
          root.querySelector<HTMLInputElement>('[data-bind="cloudDisclosureAccepted"]')?.focus();
        }
        showToast(err);
        return;
      }
      await commitSettings({ ...cloneSettings(s), onboardingCompleted: true }, true);
      break;
    }
    case 'save-settings': {
      const saved = await commitSettings(cloneSettings(s), false);
      const latest = state.draft;
      if (
        saved &&
        latest &&
        (latest.modelMode === 'cloud' || latest.modelMode === 'hybrid') &&
        !latest.cloudDisclosureAccepted
      ) {
        state.tab = 'models';
        state.modelsTab = 'mode';
        render();
        root.querySelector<HTMLInputElement>('[data-bind="cloudDisclosureAccepted"]')?.focus();
        showToast(getDict(latest.language).cloudAckSavedHint);
      }
      break;
    }
    case 'import-audio':
      if (!isSessionOpen()) {
        try {
          await openAudioImport(outcome => {
            state.lastArchiveBanner = outcome;
            void refreshSessions().then(render);
          }, id => { state.tab='archive'; void openSavedSession(id); });
        } catch { showToast(s.language==='zh'?'无法打开录音导入，请检查本地设置。':'Could not open audio import. Check local settings.'); }
      }
      break;
    case 'voice-note':
      try { await openVoiceNotes(); }
      catch { showToast(s.language==='zh'?'无法打开语音笔记。':'Could not open voice notes.'); }
      break;
    case 'open-series':
      try {
        await openSeries({sessionId:target.dataset.id, open:id=>{state.tab='archive';void openSavedSession(id);},
          continue:(id,focusId)=>void newMeeting(undefined,id,focusId)});
      } catch { showToast(s.language==='zh'?'无法读取会议系列，请检查本地归档。':'Could not load meeting series. Check your archive.'); }
      break;
    case 'reuse-template':
      if (state.meeting?.detail?.format === 'json') await newMeeting(state.meeting.detail.data.template);
      break;
    case 'new-meeting':
      await newMeeting();
      break;
    case 'open-overlay':
      await (state.snapshot?.overlayVisible ? api.hideOverlay() : api.showOverlay()).catch((e) => showToast(String(e)));
      break;
    case 'rerun-setup':
      state.rerunOnboarding = true;
      state.step = 0;
      state.onboardingSubstep = 0;
      api.setMainWindowMode(true).catch(() => {});
      render();
      break;
  }
});

root.addEventListener('keydown', (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.id === 'model-combo-trigger') {
    if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && !state.modelPickerOpen) {
      event.preventDefault();
      openModelPickerInPlace();
      return;
    }
    if (event.key === 'Escape' && state.modelPickerOpen) {
      event.preventDefault();
      closeModelPickerInPlace();
      return;
    }
  }
  if (target?.id === 'model-combo-search' && state.modelPickerOpen && state.draft) {
    const items = filteredCloudModels();
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      state.modelPickerActiveIndex = Math.min(Math.max(0, items.length - 1), state.modelPickerActiveIndex + 1);
      updateCloudModelListInPlace();
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      state.modelPickerActiveIndex = Math.max(0, state.modelPickerActiveIndex - 1);
      updateCloudModelListInPlace();
      return;
    }
    if (event.key === 'Enter' && items.length) {
      event.preventDefault();
      const idx = Math.min(Math.max(0, state.modelPickerActiveIndex), items.length - 1);
      selectCloudModelInPlace(items[idx]);
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      closeModelPickerInPlace();
      document.getElementById('model-combo-trigger')?.focus({ preventScroll: true });
      return;
    }
  }
  const tab = target?.closest<HTMLButtonElement>('.models-seg [role="tab"]');
  if (!tab) return;
  const tabs: ModelsTab[] = ['mode', 'audio', 'model'];
  const idx = tabs.indexOf((tab.dataset.modelsTab as ModelsTab) ?? 'mode');
  if (idx < 0) return;
  let nextIdx = -1;
  if (event.key === 'ArrowRight') nextIdx = (idx + 1) % tabs.length;
  else if (event.key === 'ArrowLeft') nextIdx = (idx - 1 + tabs.length) % tabs.length;
  else if (event.key === 'Home') nextIdx = 0;
  else if (event.key === 'End') nextIdx = tabs.length - 1;
  if (nextIdx >= 0) {
    event.preventDefault();
    selectModelsTab(tabs[nextIdx], true);
  }
});

root.addEventListener('input', (event) => {
  const el = event.target as HTMLInputElement | HTMLTextAreaElement;
  const panel = state.meeting?.panel;
  if (panel && el.id === 'review-question') { panel.question = el.value; return; }
  if (panel && el.id === 'review-editor') { panel.edit = el.value; return; }
  if (panel && el.id === 'review-scope') { panel.scope = el.value as ReviewScope; return; }
  const s = state.draft;
  if (!s) return;
  if (el.id === 'model-combo-search') {
    state.modelPickerSearch = el.value;
    state.modelPickerActiveIndex = 0;
    updateCloudModelListInPlace();
    return;
  }
  if (el.id === 'model-search') {
    const options = document.getElementById('model-options') as HTMLSelectElement;
    const term = el.value.trim().toLowerCase();
    const matches = (state.llmTest?.models ?? []).filter(m => m.toLowerCase().includes(term));
    const d = getDict(s.language);
    options.replaceChildren(new Option(d.listedModels(matches.length), ''), ...matches.map(m => new Option(m, m)));
    return;
  }
  if (el.dataset.bind === 'cloudModel' || el.dataset.bind === 'localLlmModel') {
    const options = document.getElementById('model-options') as HTMLSelectElement | null;
    if (options) {
      options.value = el.value;
      if (options.selectedIndex === -1) options.selectedIndex = 0;
    }
  }
  if (el.dataset.bind === 'cloudCustomUrl' || el.dataset.bind === 'localLlmUrl') {
    document.getElementById('model-picker')?.remove();
    document.getElementById('model-result')?.remove();
  }
  if (el.id === 'ctx-title-input') {
    state.ctxDraft.title = el.value;
    state.ctxDraft.dirty = true;
    return;
  }
  if (el.id === 'ctx-source-input') {
    state.ctxDraft.sourceLabel = el.value;
    state.ctxDraft.dirty = true;
    return;
  }
  if (el.id === 'ctx-content-input') {
    state.ctxDraft.content = el.value;
    state.ctxDraft.dirty = true;
    schedulePreviewRefresh(false);
    return;
  }
  if (el.dataset.bind === 'overlayOpacity') {
    s.overlayOpacity = Math.max(78, Math.min(100, Number(el.value) || 92));
    const lbl = document.getElementById('opacity-label');
    if (lbl) lbl.textContent = `${s.overlayOpacity}%`;
    return;
  }
  if (el.dataset.shortcut) {
    const key = el.dataset.shortcut as keyof Settings['shortcuts'];
    s.shortcuts[key] = el.value;
    return;
  }
  const bind = el.dataset.bind;
  if (!bind) return;
  if (bind === 'sttUrl') {
    s.sttUrl = el.value;
    invalidateConnection('stt');
  } else if (bind === 'sttModel') s.sttModel = el.value;
  else if (bind === 'cloudSttUrl') {
    s.cloudSttUrl = el.value;
    invalidateConnection('stt');
    state.cloudSttKey = null;
    s.cloudDisclosureAccepted = false;
  } else if (bind === 'cloudSttModel') s.cloudSttModel = el.value;
  else if (bind === 'localLlmUrl') {
    s.localLlmUrl = el.value;
    invalidateConnection('llm');
  } else if (bind === 'localLlmModel') s.localLlmModel = el.value;
  else if (bind === 'cloudCustomUrl') {
    s.cloudCustomUrl = el.value;
    invalidateConnection('llm');
    state.cloudLlmKey = null;
    s.cloudDisclosureAccepted = false;
  } else if (bind === 'cloudModel') s.cloudModel = el.value;
  else if (bind === 'systemPrompt') s.systemPrompt = el.value;

  if (['sttUrl', 'cloudSttUrl', 'localLlmUrl', 'cloudCustomUrl'].includes(bind)) {
    const rows = dataFlowRows(s);
    root.querySelectorAll<HTMLElement>('.dataflow-grid .df-dest').forEach((cell, i) => {
      cell.textContent = rows[i].dest;
    });
    const destination = document.getElementById('cloud-destination');
    if (destination) destination.textContent = disclosure(s);
    const consent = root.querySelector<HTMLInputElement>('[data-bind="cloudDisclosureAccepted"]');
    if (consent) consent.checked = s.cloudDisclosureAccepted;
    const remember = root.querySelector<HTMLInputElement>('[data-bind="rememberManualMount"]');
    if (remember) remember.disabled = !canRememberMount(s);
  }
});

root.addEventListener('change', async (event) => {
  const el = event.target as HTMLInputElement | HTMLSelectElement;
  const s = state.draft;
  if (!s) return;
  if (el.id === 'model-options') {
    const key = s.modelMode === 'local' ? 'localLlmModel' : 'cloudModel';
    const input = root.querySelector<HTMLInputElement>(`[data-bind="${key}"]`);
    if (input && el.value) input.value = s[key] = el.value;
    if (!el.value) input?.select();
    return;
  }
  if (el.id === 'ctx-file-input' && el instanceof HTMLInputElement) {
    const file = el.files?.[0];
    el.value = '';
    if (file) {
      await handleContextFileImport(file);
    }
    return;
  }
  if (el.id === 'ctx-mount-auto' && el instanceof HTMLInputElement) {
    state.ctxMountAllowAuto = el.checked;
    state.ctxMountCloudConfirmedKey = null;
    render();
    document.getElementById('ctx-mount-auto')?.focus({preventScroll:true});
    return;
  }
  if (el.id === 'ctx-mount-cloud-confirm' && el instanceof HTMLInputElement) {
    const dest = state.snapshot?.llmDestination;
    state.ctxMountCloudConfirmedKey = el.checked && dest?.isCloud ? dest.key : null;
    const btn = document.getElementById('ctx-mount-submit') as HTMLButtonElement | null;
    if (btn && dest) {
      const pack = state.packs.find((p) => p.id === state.ctxMountTargetId);
      const isStopping = state.snapshot?.sessionPhase === 'stopping';
      btn.disabled =
        !pack ||
        pack.overBudget ||
        hasUnsavedRoutingChanges() ||
        isStopping ||
        !dest.configured ||
        (dest.isCloud && state.ctxMountCloudConfirmedKey !== dest.key);
    }
    return;
  }
  const bind = el.dataset.bind;
  if (!bind) return;

  if (el instanceof HTMLInputElement && el.type === 'checkbox') {
    if (bind.startsWith('call-')) {
      const key = bind.slice(5);
      if (key === 'enabled' || key === 'zoom' || key === 'teams' || key === 'facetime') {
        s.callReminders = { ...s.callReminders, [key]: el.checked };
      }
    } else if (bind === 'cloudDisclosureAccepted') {
      s.cloudDisclosureAccepted = el.checked;
      if (!el.checked) s.rememberManualMount = false;
    }
    else if (bind === 'rememberManualMount') {
      if (isSessionOpen() && !el.checked) {
        state.saving = true;
        render();
        try {
          state.snapshot = await api.revokeManualApproval();
          if (state.draft) {
            state.draft.rememberManualMount = false;
            state.draft.manualApproval = null;
          }
          state.ctxMountCloudConfirmedKey = null;
        } catch (err) {
          showToast(String(err));
        } finally {
          state.saving = false;
        }
      } else s.rememberManualMount = el.checked;
    }
    else if (bind === 'requestScreenShareExclusion') {
      s.requestScreenShareExclusion = el.checked;
      try {
        state.snapshot = await api.setScreenShareExclusion(el.checked);
      } catch (err) {
        s.requestScreenShareExclusion = !el.checked;
        showToast(String(err));
      }
      render();
      return;
    }
    else if (bind === 'showMenuBarIcon') s.showMenuBarIcon = el.checked;
    else if (bind === 'saveTranscripts') s.saveTranscripts = el.checked;
    else if (bind === 'saveAnswers') s.saveAnswers = el.checked;
    else if (bind === 'autoLocalSummary') s.autoLocalSummary = el.checked;
    else if (bind === 'exportJson') s.exportJson = el.checked;
    else if (bind === 'exportMarkdown') s.exportMarkdown = el.checked;
    render();
    return;
  }

  if (bind === 'micDevice') s.micDevice = el.value || null;
  else if (bind === 'loopbackDevice') s.loopbackDevice = el.value || null;
  else if (bind === 'systemAudioMode') {
    s.systemAudioMode = el.value as SystemAudioMode;
    render();
  } else if (bind === 'snapshotArchiveMode') {
    s.snapshotArchiveMode = el.value as SnapshotArchiveMode;
  } else if (bind === 'sttLanguage') s.sttLanguage = el.value;
  else if (bind === 'cloudProvider') {
    switchProvider(s, el.value as CloudProvider, providerDrafts);
    invalidateConnection('llm');
    state.cloudLlmKey = null;
    state.modelManualMode = false;
    render();
    if (await refreshCredentialStatuses()) {
      if (!isEditingTextInput()) renderPreservingScroll();
      void maybeAutoLoadCloudModels();
    }
  } else if (bind === 'cloudSttProvider') {
    s.cloudSttProvider = el.value as CloudProvider;
    s.cloudSttUrl = PROVIDER_CATALOG[s.cloudSttProvider].defaultUrl;
    invalidateConnection('stt');
    s.cloudDisclosureAccepted = false;
    state.cloudSttKey = null;
    render();
    if (await refreshCredentialStatuses() && !hasActiveFormEdit()) {
      renderPreservingScroll();
    }
  } else if (bind === 'cloudCustomUrl' || bind === 'cloudSttUrl') {
    if (bind === 'cloudCustomUrl') state.cloudLlmKey = null;
    else state.cloudSttKey = null;
    if (await refreshCredentialStatuses()) {
      if (!hasActiveFormEdit()) renderPreservingScroll();
      if (bind === 'cloudCustomUrl') void maybeAutoLoadCloudModels();
    }
  }
});

window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
  if (state.draft?.appearance === 'system') {
    applyAppearance('system');
  }
});

async function newMeeting(reuse?: import('./lib/types').MeetingTemplate, seriesId?:string, scope?:string | import('./lib/series-api').Agenda): Promise<void> {
  if (isSessionOpen() || document.querySelector('.meeting-picker')) return;
  if (isOnboarding()) { showToast(state.draft?.language === 'zh' ? '请先完成初始设置。' : 'Complete setup first.'); return; }
  try {
    await chooseMeeting(tab => {
      root.querySelector<HTMLButtonElement>(`[data-action="set-tab"][data-tab="${tab}"]`)?.click();
    }, reuse, seriesId, scope);
  } catch (e) { showToast(String(e)); }
}

async function boot(): Promise<void> {
  const snap = await api.getSnapshot();
  state.snapshot = snap;
  state.draft = cloneSettings(snap.settings);
  if (snap.sessionPhase === 'ended' && snap.archiveOutcome && snap.archiveOutcome.status !== 'failed') {
    state.lastArchiveOutcomeKey = `${snap.archiveOutcome.sessionId}:${snap.archiveOutcome.status}:${snap.archiveOutcome.localPath ?? ''}:${snap.archiveOutcome.mirrorPath ?? ''}`;
  }
  await Promise.all([
    refreshPermissionsAndDevices(),
    refreshCredentialStatuses(),
    refreshSessions(),
    refreshDrafts(),
    refreshContextPacks(),
  ]);
  render();
  void maybeAutoLoadCloudModels();

  await api.onChooseMeeting(() => void newMeeting());
  await api.onSnapshot((nextSnap) => {
    const prevPhase = state.snapshot?.sessionPhase;
    const visibilityChanged = state.snapshot?.overlayVisible !== nextSnap.overlayVisible;
    const prevDestKey = state.snapshot?.llmDestination.key;
    state.snapshot = nextSnap;
    if (replay && isSessionOpen()) {
      replay.dispose();
      replay = undefined;
      document.getElementById('meeting-audio')?.remove();
    }
    const toggle = root.querySelector('[data-action="open-overlay"]');
    if (visibilityChanged && toggle) toggle.outerHTML = overlayToggle();
    if (prevDestKey !== nextSnap.llmDestination.key) {
      state.ctxMountCloudConfirmedKey = null;
    }
    const endedOutcome = nextSnap.archiveOutcome ?? null;
    const endedOutcomeKey =
      nextSnap.sessionPhase === 'ended' && endedOutcome && endedOutcome.status !== 'failed'
        ? `${endedOutcome.sessionId}:${endedOutcome.status}:${endedOutcome.localPath ?? ''}:${endedOutcome.mirrorPath ?? ''}`
        : null;
    if (endedOutcomeKey && endedOutcomeKey !== state.lastArchiveOutcomeKey) {
      state.lastArchiveOutcomeKey = endedOutcomeKey;
      const wasOnboarding = isOnboarding();
      state.rerunOnboarding = false;
      if (wasOnboarding && !isOnboarding()) {
        api.setMainWindowMode(false).catch(() => {});
      }
      state.tab = 'archive';
      state.highlightedSessionId = endedOutcome!.sessionId;
      state.lastArchiveBanner = endedOutcome;
      void openSavedSession(endedOutcome!.sessionId, endedOutcome!.status === 'saved');
      void refreshSessions().then(() => {
        if (state.tab === 'archive' && !state.meeting) render();
      });
    } else if (prevPhase !== nextSnap.sessionPhase && nextSnap.sessionPhase === 'ended') {
      refreshSessions().then(render);
    } else if (state.tab === 'context' && state.ctxView === 'editor') {
      // Preserve editor focus and in-progress draft typing during snapshot updates.
      return;
    } else if (prevPhase !== nextSnap.sessionPhase || state.tab === 'overlay' || state.tab === 'models' || state.tab === 'context' || isOnboarding()) {
      render();
    }
  });
}

boot().catch((err) => {
  root.innerHTML = `<div class="hero-center"><p class="hero-sub">${esc(String(err))}</p></div>`;
});
