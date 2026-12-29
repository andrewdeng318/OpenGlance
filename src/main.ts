import './styles/tokens.css';
import './styles/app.css';
import { api } from './lib/api';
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
  type Language,
  type ModelMode,
  type PermissionReport,
  type SessionSummary,
  type Settings,
  type SnapshotArchiveMode,
  type SystemAudioMode,
} from './lib/types';

type PrefTab = 'general' | 'permissions' | 'models' | 'context' | 'overlay' | 'archive';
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

interface MainState {
  snapshot: AppSnapshot | null;
  draft: Settings | null;
  rerunOnboarding: boolean;
  step: number;
  tab: PrefTab;
  permissions: PermissionReport | null;
  devices: AudioDeviceInfo[];
  sessions: SessionSummary[];
  packs: ContextPack[];
  packsLoading: boolean;
  packsError: string | null;
  ctxView: ContextView;
  ctxDraft: ContextDraft;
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
  testingService: string | null;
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
  tab: 'general',
  permissions: null,
  devices: [],
  sessions: [],
  packs: [],
  packsLoading: false,
  packsError: null,
  ctxView: 'library',
  ctxDraft: emptyContextDraft(),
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
  testingService: null,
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

async function refreshCredentialStatuses(): Promise<void> {
  const s = state.draft;
  if (!s) return;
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
  state.cloudLlmKey = llm;
  state.cloudSttKey = stt;
}

async function refreshPermissionsAndDevices(): Promise<void> {
  const [perms, devs] = await Promise.all([
    api.checkPermissions().catch(() => null),
    api.listAudioDevices().catch(() => []),
  ]);
  if (perms) state.permissions = perms;
  state.devices = devs;
}

async function refreshSessions(): Promise<void> {
  state.sessions = await api.listSavedSessions().catch(() => []);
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
    saved.cloudDisclosureAccepted !== draft.cloudDisclosureAccepted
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

function renderContextMount(d: ReturnType<typeof getDict>): string {
  const pack = state.packs.find((p) => p.id === state.ctxMountTargetId);
  const dest = state.snapshot?.llmDestination;
  if (!pack || !dest) {
    return renderContextLibrary(d);
  }
  const mounted = state.snapshot?.mountedContext ?? null;
  const unsavedRouting = hasUnsavedRoutingChanges();
  const isStopping = state.snapshot?.sessionPhase === 'stopping';
  const cloudBlocked = dest.isCloud && (!dest.configured || state.ctxMountCloudConfirmedKey !== dest.key);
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
        dest.isCloud && dest.configured
          ? `<div class="notice notice-amber" style="flex-direction:column;gap:8px;">
              <label class="checkbox-label">
                <input id="ctx-mount-cloud-confirm" type="checkbox" ${state.ctxMountCloudConfirmedKey === dest.key ? 'checked' : ''} />
                <span>${esc(d.ctxMountCloudLabel(`${dest.endpoint} (${dest.model})`))}</span>
              </label>
              <span class="muted-small">${esc(d.ctxMountCloudHint)}</span>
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
    s.systemAudioMode === 'loopback'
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

function renderTestResult(res: ConnectionTestResult | null): string {
  if (!res) return '';
  const cls = res.ok ? 'notice-emerald' : 'notice-rose';
  const icon = res.ok ? ICON.check(13) : ICON.alert(13);
  const extra = res.models.length > 0 ? ` (${res.models.slice(0, 4).join(', ')}${res.models.length > 4 ? '…' : ''})` : '';
  return `<div class="notice ${cls}">${icon}<span>${esc(res.message)} · ${res.latencyMs}ms${esc(extra)}</span></div>`;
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
        ${permBadge(p?.screenRecording, d)}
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
        ${permBadge(p?.microphone, d)}
      </div>
      <div class="row-wrap">
        <button class="btn btn-sm" data-action="req-mic">${esc(d.requestPerm)}</button>
        <button class="btn btn-sm btn-ghost" data-action="open-settings" data-pane="microphone">${esc(d.openSettings)}</button>
      </div>
    </div>
    <div class="row-wrap">
      <button class="btn btn-sm" data-action="recheck-perms">${ICON.refresh(13)} ${esc(d.recheck)}</button>
    </div>
    <div class="notice">${ICON.info(13)}<span>${esc(d.permRestartHint)}</span></div>
  `;
}

function renderModelsSection(d: ReturnType<typeof getDict>): string {
  const s = state.draft!;
  const locked = isSessionOpen();
  const dis = locked ? 'disabled' : '';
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

  const llmCatalog = PROVIDER_CATALOG[s.cloudProvider];
  const sttCatalog = PROVIDER_CATALOG[s.cloudSttProvider];
  const llmModelsList = [
    ...llmCatalog.models,
    ...(state.llmTest?.ok && s.modelMode !== 'local' ? state.llmTest.models : []),
  ];
  const localModelsList = state.llmTest?.ok && s.modelMode === 'local' ? state.llmTest.models : [];

  const flowHtml = dataFlowRows(s)
    .map(
      (row) =>
        `<div class="df-cell"><div class="df-stage">${esc(row.stage)}</div><div class="df-dest mono">${esc(row.dest)}</div></div>`
    )
    .join('');

  return `
    <div class="section-head">
      <h2>${esc(d.modelsTitle)}</h2>
      <p>${esc(d.modelsSub)}</p>
    </div>
    ${
      locked
        ? `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(
            s.language === 'zh'
              ? '当前会话进行中，模型模式、端点地址、云端授权确认与音频设备已锁定。请先结束会话后再修改。'
              : 'Session is open. Model mode, endpoints, cloud consent, and audio devices are locked until you end the session.'
          )}</span></div>`
        : ''
    }
    <div class="mode-grid">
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
    </div>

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
          ? `<div class="notice notice-amber">${ICON.alert(13)}<span>${esc(d.sckPendingNote)}</span></div>`
          : ''
      }
    </div>

    ${
      s.modelMode !== 'cloud'
        ? `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.mic(13)} ${esc(d.sttTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="stt" data-cloud="0" ${state.testingService === 'stt' ? 'disabled' : ''}>
                ${esc(state.testingService === 'stt' ? d.testing : d.testConn)}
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
                <option value="auto" ${s.sttLanguage === 'auto' ? 'selected' : ''}>Auto</option>
                <option value="en" ${s.sttLanguage === 'en' ? 'selected' : ''}>English (en)</option>
                <option value="zh" ${s.sttLanguage === 'zh' ? 'selected' : ''}>中文 (zh)</option>
              </select>
            </label>
            ${renderTestResult(state.sttTest)}
          </div>`
        : `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.cloud(13)} ${esc(d.cloudSttTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="stt" data-cloud="1" ${state.testingService === 'stt' ? 'disabled' : ''}>
                ${esc(state.testingService === 'stt' ? d.testing : d.testConn)}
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
              <button class="btn btn-xs" data-action="test-conn" data-service="llm" data-cloud="0" ${state.testingService === 'llm' ? 'disabled' : ''}>
                ${esc(state.testingService === 'llm' ? d.testing : d.testConn)}
              </button>
            </div>
            <div class="form-grid-2">
              <label class="field">
                <span class="field-label">${esc(d.endpointUrl)}</span>
                <input class="input mono" type="url" data-bind="localLlmUrl" value="${esc(s.localLlmUrl)}" placeholder="http://127.0.0.1:11434/v1" ${dis} />
              </label>
              <label class="field">
                <span class="field-label">${esc(d.model)}</span>
                <input class="input mono" list="local-llm-models" type="text" data-bind="localLlmModel" value="${esc(s.localLlmModel)}" placeholder="qwen3:8b" />
                <datalist id="local-llm-models">
                  ${localModelsList.map((m) => `<option value="${esc(m)}"></option>`).join('')}
                </datalist>
              </label>
            </div>
            ${renderTestResult(state.llmTest)}
          </div>`
        : `<div class="card">
            <div class="card-header">
              <div class="card-title">${ICON.cloud(13)} ${esc(d.cloudLlmTitle)}</div>
              <button class="btn btn-xs" data-action="test-conn" data-service="llm" data-cloud="1" ${state.testingService === 'llm' ? 'disabled' : ''}>
                ${esc(state.testingService === 'llm' ? d.testing : d.testConn)}
              </button>
            </div>
            <div class="form-grid-2">
              <label class="field">
                <span class="field-label">${esc(d.provider)}</span>
                <select class="select" data-bind="cloudProvider" ${dis}>
                  ${(['openai', 'anthropic', 'gemini', 'custom'] as CloudProvider[])
                    .map(
                      (p) =>
                        `<option value="${p}" ${s.cloudProvider === p ? 'selected' : ''}>${esc(PROVIDER_CATALOG[p].label)}</option>`
                    )
                    .join('')}
                </select>
              </label>
              <label class="field">
                <span class="field-label">${esc(d.model)}</span>
                <input class="input mono" list="cloud-llm-models" type="text" data-bind="cloudModel" value="${esc(s.cloudModel)}" placeholder="${esc(llmCatalog.models[0] || 'model-id')}" />
                <datalist id="cloud-llm-models">
                  ${[...new Set(llmModelsList)].map((m) => `<option value="${esc(m)}"></option>`).join('')}
                </datalist>
              </label>
            </div>
            ${
              s.cloudProvider === 'custom'
                ? `<label class="field">
                    <span class="field-label">${esc(d.endpointUrl)}</span>
                    <input class="input mono" type="url" data-bind="cloudCustomUrl" value="${esc(s.cloudCustomUrl)}" placeholder="https://example.com/v1" ${dis} />
                  </label>`
                : `<div class="muted-small mono">${esc(llmCatalog.defaultUrl)}</div>`
            }
            <div class="field">
              <span class="field-label">${ICON.key(12)} ${esc(d.apiKeyLabel)}</span>
              <div class="input-group">
                <input class="input mono" id="key-input-llm" type="password" autocomplete="off" placeholder="${esc(d.apiKeyPlaceholder)}" />
                <button class="btn btn-sm" data-action="save-key" data-target="llm">${esc(d.saveKey)}</button>
                ${state.cloudLlmKey?.configured ? `<button class="btn btn-sm btn-danger" data-action="delete-key" data-target="llm">${esc(d.removeKey)}</button>` : ''}
              </div>
              <span class="muted-small">${esc(
                state.cloudLlmKey?.error
                  ? state.cloudLlmKey.error
                  : state.cloudLlmKey?.configured
                    ? d.keyConfigured(state.cloudLlmKey.origin)
                    : d.keyMissing
              )}</span>
            </div>
            ${renderTestResult(state.llmTest)}
          </div>`
    }

    <div class="card">
      <div class="card-title">${ICON.info(13)} ${esc(d.dataFlowTitle)}</div>
      <div class="dataflow-grid">${flowHtml}</div>
      ${
        s.modelMode !== 'local'
          ? `<label class="checkbox-label">
              <input type="checkbox" data-bind="cloudDisclosureAccepted" ${s.cloudDisclosureAccepted ? 'checked' : ''} ${dis} />
              <span>${esc(d.cloudAckLabel)}</span>
            </label>`
          : ''
      }
    </div>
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
  const sessionsHtml =
    state.sessions.length === 0
      ? `<div class="muted-small">${esc(d.noSessions)}</div>`
      : state.sessions
          .map(
            (sess) => {
              const isHighlighted = state.highlightedSessionId === sess.sessionId;
              return `<div class="session-item ${isHighlighted ? 'is-highlighted' : ''}" data-session-id="${esc(sess.sessionId)}">
              <div class="field-meta">
                <div class="row-wrap">
                  <span class="field-title mono">${esc(sess.startedAt.slice(0, 19).replace('T', ' '))} · ${esc(sess.mode)}</span>
                  ${isHighlighted ? `<span class="badge badge-accent">${esc(d.justSavedBadge)}</span>` : ''}
                </div>
                <div class="muted-small mono">${esc(sess.sessionId)} · ${esc(d.sessionCounts(sess.segmentCount, sess.answerCount, sess.snapshotCount ?? 0))}</div>
              </div>
              <button class="btn btn-xs btn-danger" data-action="delete-session" data-id="${esc(sess.sessionId)}">${ICON.trash(12)} ${esc(d.deleteBtn)}</button>
            </div>`;
            }
          )
          .join('');

  return `
    <div class="card">
      <div class="card-title">${ICON.archive(13)} ${esc(d.archiveTitle)}</div>
      <div class="muted-small mono">${esc(dir)}</div>
      <div class="form-grid-2">
        <div class="field">
          <span class="field-label">${esc(d.saveScope)}</span>
          <label class="checkbox-label"><input type="checkbox" data-bind="saveTranscripts" ${s.saveTranscripts ? 'checked' : ''} /><span>${esc(d.saveTx)}</span></label>
          <label class="checkbox-label"><input type="checkbox" data-bind="saveAnswers" ${s.saveAnswers ? 'checked' : ''} /><span>${esc(d.saveAns)}</span></label>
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
    ${
      includeSessions
        ? `<div class="card">
            <div class="card-header">
              <div class="card-title">${esc(d.savedSessions)}</div>
              <button class="btn btn-xs" data-action="refresh-sessions">${ICON.refresh(12)}</button>
            </div>
            ${bannerHtml}
            ${sessionsHtml}
          </div>`
        : ''
    }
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
    body = renderModelsSection(d);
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
    content = `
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
      <main class="pref-content">
        <div class="pref-topbar">
          <span class="badge badge-accent">${esc(modeLabel)}</span>
          <div class="row-wrap">
            <button class="btn btn-sm" data-action="open-overlay">${ICON.expand(12)} ${esc(d.openOverlayBtn)}</button>
            <button class="btn btn-sm btn-primary" data-action="save-settings" ${state.saving ? 'disabled' : ''}>${esc(d.saveSettings)}</button>
          </div>
        </div>
        ${content}
      </main>
    </div>
  `;
}

function render(): void {
  if (!state.draft || !state.snapshot) {
    root.innerHTML = `<div class="hero-center"><p class="hero-sub">Loading OpenGlance…</p></div>`;
    return;
  }
  applyAppearance(state.draft.appearance);
  root.innerHTML = isOnboarding() ? renderOnboarding() : renderPreferences();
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
  state.saving = true;
  render();
  try {
    const snap = await api.saveSettings(next);
    state.snapshot = snap;
    state.draft = cloneSettings(snap.settings);
    state.rerunOnboarding = false;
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

root.addEventListener('click', async (event) => {
  const target = (event.target as HTMLElement).closest<HTMLElement>('[data-action]');
  if (!target || !state.draft) return;
  const action = target.dataset.action;
  const s = state.draft;

  switch (action) {
    case 'set-step':
      state.step = Number(target.dataset.step ?? '0');
      render();
      break;
    case 'prev-step':
      state.step = Math.max(0, state.step - 1);
      render();
      break;
    case 'next-step':
      state.step = Math.min(3, state.step + 1);
      if (state.step === 1 || state.step === 2) {
        await refreshPermissionsAndDevices();
        await refreshCredentialStatuses();
      }
      render();
      break;
    case 'set-tab':
      state.tab = (target.dataset.tab as PrefTab) ?? 'general';
      if (state.tab === 'permissions' || state.tab === 'models') {
        await refreshPermissionsAndDevices();
      }
      if (state.tab === 'models') {
        await refreshCredentialStatuses();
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
      cancelScheduledPreview();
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
          confirmCloudDestinationKey: dest.isCloud ? state.ctxMountCloudConfirmedKey : null,
        });
        state.ctxMountTargetId = null;
        state.ctxMountCloudConfirmedKey = null;
        state.ctxView = 'library';
        showToast(d.ctxMountedMsg(pack.title));
        render();
      } catch (err) {
        showToast(String(err));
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
      state.sttTest = null;
      state.llmTest = null;
      await refreshCredentialStatuses();
      render();
      break;
    case 'req-screen':
      state.permissions = await api.requestScreenPermission().catch(() => state.permissions);
      render();
      break;
    case 'req-mic':
      state.permissions = await api.requestMicPermission().catch(() => state.permissions);
      render();
      break;
    case 'open-settings': {
      const pane = target.dataset.pane === 'microphone' ? 'microphone' : 'screen_recording';
      api.openSystemSettings(pane).catch((e) => showToast(String(e)));
      break;
    }
    case 'recheck-perms':
      await refreshPermissionsAndDevices();
      render();
      break;
    case 'refresh-devices':
      state.devices = await api.listAudioDevices().catch(() => []);
      render();
      break;
    case 'save-key': {
      const which = target.dataset.target === 'stt' ? 'stt' : 'llm';
      const input = document.getElementById(which === 'stt' ? 'key-input-stt' : 'key-input-llm') as HTMLInputElement | null;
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
      input.value = '';
      if (which === 'stt') state.cloudSttKey = res;
      else state.cloudLlmKey = res;
      showToast(res.error ?? (s.language === 'zh' ? '密钥已更新至钥匙串。' : 'API key updated in Keychain.'));
      render();
      break;
    }
    case 'delete-key': {
      const which = target.dataset.target === 'stt' ? 'stt' : 'llm';
      const provider = which === 'stt' ? s.cloudSttProvider : s.cloudProvider;
      const url = which === 'stt' ? activeCloudSttUrl(s) : activeCloudLlmUrl(s);
      const res = await api.deleteApiKey(provider, url);
      if (which === 'stt') state.cloudSttKey = res;
      else state.cloudLlmKey = res;
      showToast(res.error ?? (s.language === 'zh' ? '已删除密钥。' : 'API key removed.'));
      render();
      break;
    }
    case 'test-conn': {
      const service = target.dataset.service === 'stt' ? 'stt' : 'llm';
      const isCloud = target.dataset.cloud === '1';
      const url =
        service === 'stt'
          ? isCloud
            ? activeCloudSttUrl(s)
            : s.sttUrl
          : isCloud
            ? activeCloudLlmUrl(s)
            : s.localLlmUrl;
      const provider = service === 'stt' ? (isCloud ? s.cloudSttProvider : null) : isCloud ? s.cloudProvider : null;
      state.testingService = service;
      render();
      const res = await api.testConnection(service, url, provider, isCloud).catch((e): ConnectionTestResult => ({
        service,
        ok: false,
        latencyMs: 0,
        statusCode: null,
        isLanHttp: false,
        message: String(e),
        models: [],
      }));
      if (service === 'stt') state.sttTest = res;
      else state.llmTest = res;
      state.testingService = null;
      render();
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
    case 'refresh-sessions':
      await refreshSessions();
      render();
      break;
    case 'delete-session': {
      const id = target.dataset.id;
      if (!id) return;
      try {
        await api.deleteSavedSession(id);
        await refreshSessions();
        showToast(s.language === 'zh' ? '会话已删除。' : 'Session deleted.');
      } catch (err) {
        showToast(String(err));
      }
      render();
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
        showToast(err);
        return;
      }
      await commitSettings({ ...cloneSettings(s), onboardingCompleted: true }, true);
      break;
    }
    case 'save-settings':
      await commitSettings(cloneSettings(s), false);
      break;
    case 'open-overlay':
      await api.showOverlay().catch((e) => showToast(String(e)));
      break;
    case 'rerun-setup':
      state.rerunOnboarding = true;
      state.step = 0;
      render();
      break;
  }
});

root.addEventListener('input', (event) => {
  const el = event.target as HTMLInputElement | HTMLTextAreaElement;
  const s = state.draft;
  if (!s) return;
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
  if (bind === 'sttUrl') s.sttUrl = el.value;
  else if (bind === 'sttModel') s.sttModel = el.value;
  else if (bind === 'cloudSttUrl') {
    s.cloudSttUrl = el.value;
    state.sttTest = null;
    state.cloudSttKey = null;
    s.cloudDisclosureAccepted = false;
  } else if (bind === 'cloudSttModel') s.cloudSttModel = el.value;
  else if (bind === 'localLlmUrl') {
    s.localLlmUrl = el.value;
    state.llmTest = null;
  } else if (bind === 'localLlmModel') s.localLlmModel = el.value;
  else if (bind === 'cloudCustomUrl') {
    s.cloudCustomUrl = el.value;
    state.llmTest = null;
    state.cloudLlmKey = null;
    s.cloudDisclosureAccepted = false;
  } else if (bind === 'cloudModel') s.cloudModel = el.value;
  else if (bind === 'systemPrompt') s.systemPrompt = el.value;
});

root.addEventListener('change', async (event) => {
  const el = event.target as HTMLInputElement | HTMLSelectElement;
  const s = state.draft;
  if (!s) return;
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
    if (bind === 'cloudDisclosureAccepted') s.cloudDisclosureAccepted = el.checked;
    else if (bind === 'requestScreenShareExclusion') s.requestScreenShareExclusion = el.checked;
    else if (bind === 'showMenuBarIcon') s.showMenuBarIcon = el.checked;
    else if (bind === 'saveTranscripts') s.saveTranscripts = el.checked;
    else if (bind === 'saveAnswers') s.saveAnswers = el.checked;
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
    s.cloudProvider = el.value as CloudProvider;
    s.cloudModel = PROVIDER_CATALOG[s.cloudProvider].models[0] ?? '';
    state.llmTest = null;
    s.cloudDisclosureAccepted = false;
    await refreshCredentialStatuses();
    render();
  } else if (bind === 'cloudSttProvider') {
    s.cloudSttProvider = el.value as CloudProvider;
    s.cloudSttUrl = PROVIDER_CATALOG[s.cloudSttProvider].defaultUrl;
    state.sttTest = null;
    s.cloudDisclosureAccepted = false;
    await refreshCredentialStatuses();
    render();
  } else if (bind === 'cloudCustomUrl' || bind === 'cloudSttUrl') {
    await refreshCredentialStatuses();
    render();
  }
});

window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
  if (state.draft?.appearance === 'system') {
    applyAppearance('system');
  }
});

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
    refreshContextPacks(),
  ]);
  render();

  await api.onSnapshot((nextSnap) => {
    const prevPhase = state.snapshot?.sessionPhase;
    const prevDestKey = state.snapshot?.llmDestination.key;
    state.snapshot = nextSnap;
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
      state.rerunOnboarding = false;
      state.tab = 'archive';
      state.highlightedSessionId = endedOutcome!.sessionId;
      state.lastArchiveBanner = endedOutcome;
      showToast(formatArchiveOutcome(endedOutcome!, state.draft?.language ?? nextSnap.settings.language));
      refreshSessions().then(() => {
        render();
        const el = root.querySelector<HTMLElement>(
          `[data-session-id="${CSS.escape(endedOutcome!.sessionId)}"]`
        );
        el?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
      });
    } else if (prevPhase !== nextSnap.sessionPhase && nextSnap.sessionPhase === 'ended') {
      refreshSessions().then(render);
    } else if (state.tab === 'context' && state.ctxView === 'editor') {
      // Preserve editor focus and in-progress draft typing during snapshot updates.
      return;
    } else if (state.tab === 'overlay' || state.tab === 'models' || state.tab === 'context' || isOnboarding()) {
      render();
    }
  });
}

boot().catch((err) => {
  root.innerHTML = `<div class="hero-center"><p class="hero-sub">${esc(String(err))}</p></div>`;
});
