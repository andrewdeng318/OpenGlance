import './styles/tokens.css';
import './styles/app.css';
import { api } from './lib/api';
import { applyAppearance, esc, renderSafeMarkdown } from './lib/dom';
import { formatArchiveOutcome, getDict } from './lib/i18n';
import { ICON, logoSvg } from './lib/icons';
import type {
  AnswerRecord,
  AppSnapshot,
  ArchiveOutcome,
  AudioLevels,
  ChannelStatus,
  PendingSnapshotPreview,
  TranscriptSegment,
} from './lib/types';

type NoticeTone = 'default' | 'emerald' | 'amber' | 'rose';

interface OverlayState {
  snapshot: AppSnapshot | null;
  segments: TranscriptSegment[];
  answers: AnswerRecord[];
  activeAnswerIdx: number;
  activeRequestId: string | null;
  aiStatus: string;
  streamingText: string;
  streamingError: string | null;
  micLevel: number;
  micStatus: ChannelStatus;
  sysLevel: number;
  sysStatus: ChannelStatus;
  notice: string | null;
  noticeTone: NoticeTone;
  endConfirmOpen: boolean;
  includeTranscript: boolean;
  copiedId: string | null;
  autoScrollTx: boolean;
  txHiddenBelow: boolean;
  lastArchiveKey: string | null;
  pendingSnapshot: PendingSnapshotPreview | null;
  pendingSnapshotFetchId: string | null;
  snapshotQuestion: string;
  snapshotQuestionForId: string | null;
  snapshotError: string | null;
  snapshotCapturing: boolean;
}

const state: OverlayState = {
  snapshot: null,
  segments: [],
  answers: [],
  activeAnswerIdx: -1,
  activeRequestId: null,
  aiStatus: 'idle',
  streamingText: '',
  streamingError: null,
  micLevel: 0,
  micStatus: 'unavailable',
  sysLevel: 0,
  sysStatus: 'unavailable',
  notice: null,
  noticeTone: 'default',
  endConfirmOpen: false,
  includeTranscript: true,
  copiedId: null,
  autoScrollTx: true,
  txHiddenBelow: false,
  lastArchiveKey: null,
  pendingSnapshot: null,
  pendingSnapshotFetchId: null,
  snapshotQuestion: '',
  snapshotQuestionForId: null,
  snapshotError: null,
  snapshotCapturing: false,
};

function setNotice(message: string | null, tone: NoticeTone = 'default'): void {
  state.notice = message;
  state.noticeTone = tone;
}

function archiveTone(outcome: ArchiveOutcome): NoticeTone {
  if (outcome.status === 'saved') return 'emerald';
  if (outcome.status === 'partial_failure') return 'amber';
  if (outcome.status === 'failed') return 'rose';
  return 'default';
}

function applyArchiveOutcomeNotice(outcome: ArchiveOutcome): void {
  const lang = state.snapshot?.settings.language ?? 'en';
  setNotice(formatArchiveOutcome(outcome, lang), archiveTone(outcome));
}

async function loadPendingSnapshot(): Promise<void> {
  const preview = await api.getPendingSnapshot().catch(() => null);
  state.pendingSnapshot = preview;
  state.pendingSnapshotFetchId = preview?.snapshotId ?? null;
  if (preview) {
    state.snapshotError = null;
    if (state.snapshotQuestionForId !== preview.snapshotId) {
      const d = getDict(state.snapshot?.settings.language ?? 'en');
      state.snapshotQuestion = d.ovSnapDefaultQuestion;
      state.snapshotQuestionForId = preview.snapshotId;
    }
  } else {
    state.snapshotQuestionForId = null;
  }
}

function formatCaptureTime(iso: string): string {
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return iso.slice(11, 19);
  return dt.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
}

function renderSnapshotCard(d: ReturnType<typeof getDict>, isBusy: boolean): string {
  if (state.snapshotError) {
    return `<div class="snap-card is-error" role="alert">
      <div class="field-title">${ICON.alert(13)} ${esc(d.ovSnapErrorTitle)}</div>
      <div class="muted-small">${esc(state.snapshotError)}</div>
      <div class="row-wrap">
        <button class="btn btn-xs btn-primary" data-action="open-screen-perms">${esc(d.ovSnapOpenPerms)}</button>
        <button class="btn btn-xs" data-action="capture-snapshot" ${state.snapshotCapturing ? 'disabled' : ''}>${esc(d.ovSnapRecapture)}</button>
        <button class="btn btn-xs btn-ghost" data-action="dismiss-snap-error">${esc(d.ovCancel)}</button>
      </div>
    </div>`;
  }
  const preview = state.pendingSnapshot;
  if (!preview) return '';
  const willArchive = preview.sessionId !== null && preview.archiveMode !== 'disabled';
  const archiveTag =
    preview.sessionId === null
      ? d.ovSnapNonArchiveNoSession
      : preview.archiveMode === 'disabled'
        ? d.ovSnapNonArchiveDisabled
        : preview.archiveMode === 'summary_only'
          ? d.ovSnapSummaryOnlyTag
          : d.ovSnapLocalArchiveTag;
  const visionBadge = preview.visionSupported
    ? `<span class="badge badge-emerald">${esc(d.ovSnapVisionOk(preview.destinationLabel))}</span>`
    : `<span class="badge badge-rose" title="${esc(preview.visionReason ?? '')}">${esc(d.ovSnapVisionNo(preview.destinationLabel))}</span>`;
  const canSend =
    preview.visionSupported &&
    !preview.destinationChanged &&
    !isBusy &&
    state.snapshotQuestion.trim().length > 0;
  const sourceText = `${preview.appName} · ${preview.windowTitle} · ${formatCaptureTime(preview.capturedAt)}`;

  return `<div class="snap-card" role="region" aria-label="${esc(d.ovSnapHead)}">
    <div class="snap-head">
      <div class="snap-head-left">
        <span>${esc(d.ovSnapHead)}</span>
        <span class="snap-meta" title="${esc(sourceText)}">${esc(sourceText)}</span>
      </div>
      <span class="badge badge-amber">${esc(d.ovSnapAwaitConfirm)}</span>
    </div>
    <div class="snap-preview-row">
      <div class="snap-thumb-col">
        <div class="snap-thumb">
          <img src="${esc(preview.previewDataUrl)}" alt="${esc(preview.windowTitle)}" />
        </div>
        <span class="snap-thumb-tag">${esc(archiveTag)}</span>
      </div>
      <div class="snap-details">
        <div class="row-wrap">
          ${visionBadge}
          ${preview.contextPackTitle ? `<span class="badge badge-accent">${esc(d.ovSnapCtxAttached(preview.contextPackTitle))}</span>` : ''}
        </div>
        ${preview.destinationChanged ? `<div class="notice notice-amber">${esc(d.ovSnapDestChanged)}</div>` : ''}
        ${!preview.visionSupported && preview.visionReason ? `<div class="notice notice-rose">${esc(preview.visionReason)}</div>` : ''}
        <textarea id="ov-snap-question" class="snap-input" placeholder="${esc(d.ovSnapPlaceholder)}">${esc(state.snapshotQuestion)}</textarea>
        <div class="snap-privacy">${esc(willArchive ? d.ovSnapPrivacy : `${archiveTag}. ${d.ovSnapPrivacy}`)}</div>
      </div>
    </div>
    <div class="snap-foot">
      <div class="row-wrap">
        <button class="btn btn-xs" data-action="capture-snapshot" ${state.snapshotCapturing || isBusy ? 'disabled' : ''}>${esc(d.ovSnapRecapture)}</button>
        <button class="btn btn-xs btn-danger" data-action="discard-snapshot" ${isBusy ? 'disabled' : ''}>${esc(d.ovSnapDiscard)}</button>
      </div>
      <button id="ov-snap-send-btn" class="btn btn-xs btn-primary" data-action="send-snapshot" ${canSend ? '' : 'disabled'}>${ICON.sparkles(11)} ${esc(d.ovSnapSend)}</button>
    </div>
  </div>`;
}

const root = document.getElementById('overlay-root') as HTMLElement;

function dotClass(status: ChannelStatus): string {
  if (status === 'active') return 'is-active';
  if (status === 'starting' || status === 'no_signal' || status === 'muted') return 'is-warn';
  if (status === 'failed' || status === 'disconnected') return 'is-err';
  return '';
}

function applyVisualPrefs(snap: AppSnapshot): void {
  applyAppearance(snap.settings.appearance);
  const alpha = Math.max(78, Math.min(100, snap.settings.overlayOpacity)) / 100;
  document.documentElement.style.setProperty('--overlay-alpha', String(alpha));
}

function updateMetersInPlace(): void {
  const micDot = document.getElementById('ov-mic-dot');
  const micFill = document.getElementById('ov-mic-fill');
  const sysDot = document.getElementById('ov-sys-dot');
  const sysFill = document.getElementById('ov-sys-fill');
  if (micDot) micDot.className = `level-dot ${dotClass(state.micStatus)}`;
  if (micFill) micFill.style.width = `${Math.round(Math.max(0, Math.min(1, state.micLevel)) * 100)}%`;
  if (sysDot) sysDot.className = `level-dot ${dotClass(state.sysStatus)}`;
  if (sysFill) sysFill.style.width = `${Math.round(Math.max(0, Math.min(1, state.sysLevel)) * 100)}%`;
}

function currentAnswer(): AnswerRecord | null {
  if (state.answers.length === 0) return null;
  if (state.activeAnswerIdx >= 0 && state.activeAnswerIdx < state.answers.length) {
    return state.answers[state.activeAnswerIdx];
  }
  return state.answers[state.answers.length - 1];
}

function renderAnswerBody(): void {
  const pane = document.getElementById('ov-answer-body');
  if (!pane || !state.snapshot) return;
  const d = getDict(state.snapshot.settings.language);
  const ans = currentAnswer();
  const isBusy = state.aiStatus === 'queued' || state.aiStatus === 'streaming';

  pane.textContent = '';

  if (state.aiStatus === 'queued') {
    const wait = document.createElement('div');
    wait.className = 'muted-small';
    wait.textContent = d.ovWaiting;
    const bar = document.createElement('div');
    bar.className = 'shimmer-bar';
    pane.append(wait, bar);
    if (ans && ans.content) {
      const prevLabel = document.createElement('div');
      prevLabel.className = 'muted-small';
      prevLabel.textContent = `${ans.providerLabel} / ${ans.model}`;
      const prevBody = document.createElement('div');
      renderSafeMarkdown(prevBody, ans.content);
      pane.append(prevLabel, prevBody);
    }
    return;
  }

  if (state.aiStatus === 'streaming') {
    const meta = document.createElement('div');
    meta.className = 'muted-small';
    meta.textContent = d.ovStreaming;
    const body = document.createElement('div');
    renderSafeMarkdown(body, state.streamingText);
    pane.append(meta, body);
    return;
  }

  if (!ans) {
    if (state.streamingError) {
      const notice = document.createElement('div');
      notice.className = 'notice notice-rose';
      notice.textContent = `${d.ovFailed}: ${state.streamingError}`;
      pane.appendChild(notice);
      return;
    }
    const empty = document.createElement('div');
    empty.className = 'muted-small';
    empty.textContent = d.ovIdle;
    pane.appendChild(empty);
    return;
  }

  if (
    (state.aiStatus === 'failed' || state.aiStatus === 'timeout') &&
    state.streamingError &&
    ans.error !== state.streamingError
  ) {
    const notice = document.createElement('div');
    notice.className = 'notice notice-rose';
    notice.textContent = `${d.ovFailed}: ${state.streamingError}`;
    pane.appendChild(notice);
  }

  const head = document.createElement('div');
  head.className = 'row-between';
  const meta = document.createElement('div');
  meta.className = 'row-wrap';
  const badge = document.createElement('span');
  badge.className = `badge ${
    ans.status === 'completed'
      ? 'badge-emerald'
      : ans.status === 'cancelled'
        ? 'badge-amber'
        : ans.status === 'failed' || ans.status === 'timeout'
          ? 'badge-rose'
          : ''
  }`;
  badge.textContent =
    ans.status === 'completed'
      ? d.ovDone
      : ans.status === 'cancelled'
        ? d.ovCancelled
        : ans.status === 'failed' || ans.status === 'timeout'
          ? d.ovFailed
          : ans.status;
  const modelTag = document.createElement('span');
  modelTag.className = 'muted-small mono';
  modelTag.textContent = `${ans.providerLabel} / ${ans.model}`;
  meta.append(badge, modelTag);
  if (ans.status === 'completed' && ans.contextPackTitle) {
    const groundedTag = document.createElement('span');
    groundedTag.className = 'badge badge-accent';
    groundedTag.title = ans.contextPackTitle;
    groundedTag.textContent = d.ovGrounded(ans.contextPackTitle);
    meta.append(groundedTag);
  }
  if (ans.snapshotSourceLabel) {
    const snapTag = document.createElement('span');
    snapTag.className = 'badge badge-emerald';
    snapTag.title = ans.snapshotSourceLabel;
    snapTag.textContent = d.ovSnapAnswerBadge;
    meta.append(snapTag);
  }

  const actions = document.createElement('div');
  actions.className = 'row-wrap';
  if (state.answers.length > 1) {
    const idx = state.activeAnswerIdx >= 0 ? state.activeAnswerIdx : state.answers.length - 1;
    const prevBtn = document.createElement('button');
    prevBtn.className = 'btn btn-xs btn-ghost';
    prevBtn.textContent = '‹';
    prevBtn.disabled = idx <= 0;
    prevBtn.dataset.action = 'prev-answer';
    const counter = document.createElement('span');
    counter.className = 'muted-small mono';
    counter.textContent = `${idx + 1}/${state.answers.length}`;
    const nextBtn = document.createElement('button');
    nextBtn.className = 'btn btn-xs btn-ghost';
    nextBtn.textContent = '›';
    nextBtn.disabled = idx >= state.answers.length - 1;
    nextBtn.dataset.action = 'next-answer';
    actions.append(prevBtn, counter, nextBtn);
  }
  const copyBtn = document.createElement('button');
  copyBtn.className = 'btn btn-xs btn-ghost';
  copyBtn.dataset.action = 'copy-answer';
  copyBtn.dataset.id = ans.answerId;
  copyBtn.textContent = state.copiedId === ans.answerId ? d.ovCopied : d.ovCopy;
  const pinBtn = document.createElement('button');
  pinBtn.className = `btn btn-xs ${ans.pinned ? 'btn-primary' : 'btn-ghost'}`;
  pinBtn.dataset.action = 'pin-answer';
  pinBtn.dataset.id = ans.answerId;
  pinBtn.textContent = ans.pinned ? d.ovPinned : d.ovPin;
  actions.append(copyBtn, pinBtn);

  head.append(meta, actions);
  pane.appendChild(head);

  const q = document.createElement('div');
  q.className = 'muted-small';
  q.textContent = `Q: ${ans.question}`;
  pane.appendChild(q);

  if (ans.content) {
    const body = document.createElement('div');
    renderSafeMarkdown(body, ans.content);
    pane.appendChild(body);
  }
  if (ans.snapshotArchivedPath) {
    const archNote = document.createElement('div');
    archNote.className = 'snap-archived-note';
    archNote.textContent = d.ovSnapArchivedNote(ans.snapshotArchivedPath);
    pane.appendChild(archNote);
  }
  if (ans.error && !isBusy) {
    const errBox = document.createElement('div');
    errBox.className = `notice ${ans.status === 'cancelled' ? 'notice-amber' : 'notice-rose'}`;
    errBox.textContent = ans.error;
    pane.appendChild(errBox);
  }
}

function renderTranscriptRows(): void {
  const pane = document.getElementById('ov-transcript');
  if (!pane || !state.snapshot) return;
  const d = getDict(state.snapshot.settings.language);
  const prevScrollTop = pane.scrollTop;
  pane.textContent = '';
  if (state.segments.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'muted-small';
    empty.textContent = d.ovNoSegments;
    pane.appendChild(empty);
    state.txHiddenBelow = false;
    return;
  }
  for (const seg of state.segments) {
    const row = document.createElement('div');
    row.className = 'tx-row';
    const ch = document.createElement('span');
    ch.className = 'tx-channel';
    ch.textContent = seg.channel === 'system_audio' ? d.chSys : d.chMic;
    const txt = document.createElement('span');
    txt.className = 'tx-text';
    txt.textContent = seg.text;
    row.append(ch, txt);
    pane.appendChild(row);
  }
  if (state.autoScrollTx) {
    pane.scrollTop = pane.scrollHeight;
    state.txHiddenBelow = false;
  } else {
    pane.scrollTop = prevScrollTop;
  }
}

function render(): void {
  const snap = state.snapshot;
  if (!snap) return;
  applyVisualPrefs(snap);
  const d = getDict(snap.settings.language);
  const phase = snap.sessionPhase;
  const isActive = phase === 'active';
  const isPaused = phase === 'paused';
  const isBusy = state.aiStatus === 'queued' || state.aiStatus === 'streaming';

  if (snap.overlayMode === 'pill') {
    root.innerHTML = `
      <div class="overlay-pill" data-drag-surface="1">
        <div class="overlay-left">
          <span class="logo-inline">${logoSvg(13)}</span>
          <span class="badge ${isActive ? 'badge-emerald' : isPaused ? 'badge-amber' : ''}">${esc(d.ovPhase[phase])}</span>
          <span class="level-group">
            <span class="level-item"><span id="ov-mic-dot" class="level-dot ${dotClass(state.micStatus)}"></span><span class="level-meter"><span id="ov-mic-fill" class="level-fill"></span></span></span>
            <span class="level-item"><span id="ov-sys-dot" class="level-dot ${dotClass(state.sysStatus)}"></span><span class="level-meter"><span id="ov-sys-fill" class="level-fill"></span></span></span>
          </span>
        </div>
        <div class="overlay-right">
          ${
            isActive
              ? `<button class="btn btn-xs" data-action="pause" title="${esc(d.ovPause)}">${ICON.pause(11)}</button>`
              : isPaused
                ? `<button class="btn btn-xs btn-primary" data-action="resume" title="${esc(d.ovResume)}">${ICON.play(11)}</button>`
                : `<button class="btn btn-xs btn-primary" data-action="start" title="${esc(d.ovStart)}">${ICON.play(11)}</button>`
          }
          ${
            isActive || isPaused
              ? `<button class="btn btn-xs btn-danger" data-action="pill-end" title="${esc(d.ovEnd)}">${ICON.stop(11)}</button>`
              : ''
          }
          <button class="btn-icon" data-action="expand" title="${esc(d.ovExpand)}">${ICON.expand(13)}</button>
        </div>
      </div>
    `;
    updateMetersInPlace();
    return;
  }

  const prevInput = (document.getElementById('ov-ask-input') as HTMLInputElement | null)?.value ?? '';
  const prevTxPane = document.getElementById('ov-transcript');
  const prevTxScrollTop = prevTxPane ? prevTxPane.scrollTop : 0;
  const modeTag =
    snap.settings.modelMode === 'local' ? d.modeLocal : snap.settings.modelMode === 'cloud' ? d.modeCloud : d.modeHybrid;
  const protLabel = snap.protection.requested ? d.ovExclusionReq : d.ovVisible;
  const protClass = snap.protection.requested ? 'badge-accent' : 'badge-amber';
  const mountedCtx = snap.mountedContext;
  const ctxNeedsConsent = Boolean(mountedCtx && mountedCtx.cloudConsentRequired && !mountedCtx.cloudConsentGranted);
  const ctxChipHtml = mountedCtx
    ? `<span class="ctx-chip ${ctxNeedsConsent ? 'is-warn' : ''}" title="${esc(
        ctxNeedsConsent ? `${d.ovCtxConsentWarn}: ${mountedCtx.title}` : mountedCtx.title
      )}">
        <span class="ctx-chip-label">${esc(
          ctxNeedsConsent ? `${d.ovCtxConsentWarn} · ${mountedCtx.title}` : mountedCtx.title
        )}</span>
        <button class="ctx-chip-x" type="button" data-action="detach-context" title="${esc(d.ovCtxDetach)}" aria-label="${esc(d.ovCtxDetach)}">${ICON.x(10)}</button>
      </span>`
    : `<span class="badge">${esc(d.ovCtxNone)}</span>`;

  root.innerHTML = `
    <div class="overlay-shell">
      <header class="overlay-topbar" data-drag-surface="1">
        <div class="overlay-left">
          <span class="logo-inline">${logoSvg(13)}</span>
          <span class="badge ${isActive ? 'badge-emerald' : isPaused ? 'badge-amber' : ''}">${esc(d.ovPhase[phase])}</span>
          <span class="level-group">
            <span class="level-item" title="${esc(d.ovMic)}"><span id="ov-mic-dot" class="level-dot ${dotClass(state.micStatus)}"></span><span>${esc(d.ovMic)}</span><span class="level-meter"><span id="ov-mic-fill" class="level-fill"></span></span></span>
            <span class="level-item" title="${esc(d.ovSys)}"><span id="ov-sys-dot" class="level-dot ${dotClass(state.sysStatus)}"></span><span>${esc(d.ovSys)}</span><span class="level-meter"><span id="ov-sys-fill" class="level-fill"></span></span></span>
          </span>
        </div>
        <div class="overlay-right">
          <span class="badge ${protClass}" title="${esc(snap.protection.caveat)}">${snap.protection.requested ? ICON.shield(11) : ICON.shieldOff(11)} ${esc(protLabel)}</span>
          <button class="btn-icon ${snap.clickThrough ? 'is-active' : ''}" data-action="click-through" title="${esc(d.ovClickThrough)}">${ICON.cursor(13)}</button>
          <button class="btn-icon" data-action="prefs" title="${esc(d.ovSettings)}">${ICON.gear(13)}</button>
          <button class="btn-icon" data-action="collapse" title="${esc(d.ovCollapse)}">${ICON.minimize(13)}</button>
        </div>
      </header>

      <div class="overlay-status-bar">
        <div class="row-wrap">
          ${
            isActive
              ? `<button class="btn btn-xs" data-action="pause">${ICON.pause(11)} ${esc(d.ovPause)}</button>`
              : isPaused
                ? `<button class="btn btn-xs btn-primary" data-action="resume">${ICON.play(11)} ${esc(d.ovResume)}</button>`
                : `<button class="btn btn-xs btn-primary" data-action="start">${ICON.play(11)} ${esc(d.ovStart)}</button>`
          }
          ${
            isActive || isPaused
              ? `<button class="btn btn-xs" data-action="save-now">${ICON.archive(11)} ${esc(d.ovSaveNow)}</button>
                 <button class="btn btn-xs btn-danger" data-action="ask-end">${ICON.stop(11)} ${esc(d.ovEnd)}</button>`
              : ''
          }
          <button class="btn btn-xs" data-action="capture-snapshot" ${state.snapshotCapturing || phase === 'stopping' ? 'disabled' : ''}>${ICON.screen(11)} ${esc(state.snapshotCapturing ? d.ovSnapCapturing : d.ovSnapAsk)}</button>
          ${ctxChipHtml}
        </div>
        <span class="muted-small">${esc(modeTag)}</span>
      </div>

      ${
        state.notice
          ? `<div class="end-confirm-bar ${state.noticeTone !== 'default' ? `is-${state.noticeTone}` : ''}">
              <span>${esc(state.notice)}</span>
              <button class="btn btn-xs btn-ghost" data-action="dismiss-notice">×</button>
            </div>`
          : ''
      }

      ${renderSnapshotCard(d, isBusy)}

      <section id="ov-transcript" class="transcript-pane" aria-label="Transcript"></section>
      ${
        state.txHiddenBelow
          ? `<div class="overlay-status-bar"><span class="muted-small"></span><button class="btn btn-xs btn-ghost" data-action="jump-latest">${esc(d.ovJumpLatest)}</button></div>`
          : ''
      }
      <section id="ov-answer-body" class="answer-pane" aria-live="polite"></section>

      ${
        state.endConfirmOpen
          ? `<div class="end-confirm-bar">
              <span>${esc(d.ovEndPrompt)}</span>
              <div class="row-wrap">
                <button class="btn btn-xs btn-primary" data-action="end-save">${esc(d.ovSaveEnd)}</button>
                <button class="btn btn-xs btn-danger" data-action="end-discard">${esc(d.ovDiscardEnd)}</button>
                <button class="btn btn-xs btn-ghost" data-action="end-cancel">${esc(d.ovCancel)}</button>
              </div>
            </div>`
          : ''
      }

      <form class="ask-bar" id="ov-ask-form">
        <input id="ov-ask-input" class="input" type="text" value="${esc(prevInput)}" placeholder="${esc(d.ovAskPlaceholder)}" ${isBusy ? 'disabled' : ''} />
        <label class="checkbox-label" title="${esc(d.ovIncludeTx)}">
          <input type="checkbox" id="ov-inc-tx" ${state.includeTranscript ? 'checked' : ''} />
        </label>
        ${
          isBusy
            ? `<button class="btn btn-sm btn-danger" type="button" data-action="stop-gen">${ICON.stop(11)} ${esc(d.ovStopGen)}</button>`
            : `<button class="btn btn-sm btn-primary" type="submit">${ICON.sparkles(12)} ${esc(d.ovSend)}</button>`
        }
      </form>
    </div>
  `;

  renderTranscriptRows();
  if (!state.autoScrollTx) {
    const restoredTx = document.getElementById('ov-transcript');
    if (restoredTx) restoredTx.scrollTop = prevTxScrollTop;
  }
  renderAnswerBody();
  updateMetersInPlace();

  const txPane = document.getElementById('ov-transcript');
  txPane?.addEventListener('scroll', () => {
    const nearBottom = txPane.scrollHeight - txPane.scrollTop - txPane.clientHeight < 24;
    state.autoScrollTx = nearBottom;
    if (nearBottom) state.txHiddenBelow = false;
  });

  const form = document.getElementById('ov-ask-form');
  form?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const input = document.getElementById('ov-ask-input') as HTMLInputElement | null;
    const incTx = document.getElementById('ov-inc-tx') as HTMLInputElement | null;
    const question = input?.value.trim() ?? '';
    if (!question) return;
    state.includeTranscript = incTx?.checked ?? true;
    if (input) input.value = '';
    state.streamingError = null;
    try {
      await api.askQuestion(question, state.includeTranscript);
    } catch (err) {
      state.streamingError = String(err);
      state.aiStatus = 'failed';
      state.notice = String(err);
      render();
    }
  });

  const askInput = document.getElementById('ov-ask-input') as HTMLInputElement | null;
  askInput?.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
      form?.dispatchEvent(new Event('submit', { cancelable: true }));
    }
  });

  const snapInput = document.getElementById('ov-snap-question') as HTMLTextAreaElement | null;
  snapInput?.addEventListener('input', () => {
    state.snapshotQuestion = snapInput.value;
    const sendBtn = document.getElementById('ov-snap-send-btn') as HTMLButtonElement | null;
    const preview = state.pendingSnapshot;
    if (sendBtn && preview) {
      sendBtn.disabled =
        !preview.visionSupported ||
        preview.destinationChanged ||
        isBusy ||
        state.snapshotQuestion.trim().length === 0;
    }
  });
  snapInput?.addEventListener('keydown', (e) => {
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
      const sendBtn = document.getElementById('ov-snap-send-btn') as HTMLButtonElement | null;
      if (sendBtn && !sendBtn.disabled) {
        sendBtn.click();
      }
    }
  });
}

root.addEventListener('mousedown', (event) => {
  const el = event.target as HTMLElement;
  if (el.closest('button, input, textarea, select, label, a')) return;
  if (el.closest('[data-drag-surface="1"]')) {
    api.startDragging().catch(() => {});
  }
});

root.addEventListener('click', async (event) => {
  const target = (event.target as HTMLElement).closest<HTMLElement>('[data-action]');
  if (!target) return;
  const action = target.dataset.action;
  try {
    switch (action) {
      case 'start':
        await api.startSession();
        break;
      case 'pause':
        await api.pauseSession();
        break;
      case 'resume':
        await api.resumeSession();
        break;
      case 'ask-end':
        state.endConfirmOpen = true;
        render();
        break;
      case 'pill-end':
        await api.setOverlayMode('expanded');
        state.endConfirmOpen = true;
        render();
        break;
      case 'end-cancel':
        state.endConfirmOpen = false;
        render();
        break;
      case 'end-save':
        state.endConfirmOpen = false;
        {
          const outcome = await api.endSession(true);
          if (outcome) {
            applyArchiveOutcomeNotice(outcome);
            if (outcome.status === 'failed') {
              render();
            }
          }
        }
        break;
      case 'end-discard':
        state.endConfirmOpen = false;
        await api.endSession(false);
        break;
      case 'save-now': {
        const outcome = await api.saveCurrentSession();
        applyArchiveOutcomeNotice(outcome);
        render();
        break;
      }
      case 'capture-snapshot': {
        state.snapshotCapturing = true;
        state.snapshotError = null;
        render();
        try {
          const preview = await api.captureSnapshot();
          state.pendingSnapshot = preview;
          state.pendingSnapshotFetchId = preview.snapshotId;
          const d = getDict(state.snapshot?.settings.language ?? 'en');
          state.snapshotQuestion = d.ovSnapDefaultQuestion;
          state.snapshotQuestionForId = preview.snapshotId;
        } catch (err) {
          state.snapshotError = String(err);
        } finally {
          state.snapshotCapturing = false;
          render();
        }
        break;
      }
      case 'discard-snapshot':
        await api.discardPendingSnapshot();
        state.pendingSnapshot = null;
        state.pendingSnapshotFetchId = null;
        state.snapshotQuestionForId = null;
        state.snapshotError = null;
        render();
        break;
      case 'send-snapshot': {
        const preview = state.pendingSnapshot;
        const q = state.snapshotQuestion.trim();
        if (!preview || !q) return;
        state.streamingError = null;
        try {
          await api.askSnapshotQuestion({
            snapshotId: preview.snapshotId,
            expectedDestinationKey: preview.destinationKey,
            question: q,
            includeTranscript: state.includeTranscript,
          });
          state.pendingSnapshot = null;
          state.pendingSnapshotFetchId = null;
          state.snapshotQuestionForId = null;
          state.snapshotError = null;
          render();
        } catch (err) {
          setNotice(String(err), 'rose');
          render();
        }
        break;
      }
      case 'open-screen-perms':
        await api.openSystemSettings('screen_recording');
        break;
      case 'dismiss-snap-error':
        state.snapshotError = null;
        render();
        break;
      case 'dismiss-notice':
        setNotice(null);
        render();
        break;
      case 'click-through':
        await api.setClickThrough(!(state.snapshot?.clickThrough ?? false));
        break;
      case 'prefs':
        await api.openPreferences();
        break;
      case 'detach-context':
        await api.detachContextPack();
        break;
      case 'collapse':
        await api.setOverlayMode('pill');
        break;
      case 'expand':
        await api.setOverlayMode('expanded');
        break;
      case 'stop-gen':
        await api.cancelAiRequest();
        break;
      case 'jump-latest':
        state.autoScrollTx = true;
        state.txHiddenBelow = false;
        render();
        break;
      case 'prev-answer':
        state.activeAnswerIdx = Math.max(
          0,
          (state.activeAnswerIdx >= 0 ? state.activeAnswerIdx : state.answers.length - 1) - 1
        );
        renderAnswerBody();
        break;
      case 'next-answer':
        state.activeAnswerIdx = Math.min(
          state.answers.length - 1,
          (state.activeAnswerIdx >= 0 ? state.activeAnswerIdx : state.answers.length - 1) + 1
        );
        renderAnswerBody();
        break;
      case 'copy-answer': {
        const id = target.dataset.id;
        const ans = state.answers.find((a) => a.answerId === id);
        if (ans && navigator.clipboard) {
          await navigator.clipboard.writeText(ans.content);
          state.copiedId = ans.answerId;
          renderAnswerBody();
          window.setTimeout(() => {
            if (state.copiedId === ans.answerId) {
              state.copiedId = null;
              renderAnswerBody();
            }
          }, 1600);
        }
        break;
      }
      case 'pin-answer': {
        const id = target.dataset.id;
        if (id) {
          await api.togglePinAnswer(id);
        }
        break;
      }
    }
  } catch (err) {
    setNotice(String(err), 'rose');
    render();
  }
});

window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
  if (state.snapshot?.settings.appearance === 'system') {
    applyAppearance('system');
  }
});

async function boot(): Promise<void> {
  const snap = await api.getSnapshot();
  syncFromSnapshot(snap);
  if (snap.pendingSnapshotId) {
    await loadPendingSnapshot();
  }
  render();

  await api.onSnapshot((next) => {
    syncFromSnapshot(next);
    if (next.pendingSnapshotId && next.pendingSnapshotId !== state.pendingSnapshotFetchId) {
      loadPendingSnapshot().then(render);
    } else if (!next.pendingSnapshotId && state.pendingSnapshot) {
      state.pendingSnapshot = null;
      state.pendingSnapshotFetchId = null;
      state.snapshotQuestionForId = null;
    }
    render();
  });

  await api.onSnapshotPreviewReady(async () => {
    await loadPendingSnapshot();
    render();
  });

  await api.onSnapshotError((payload) => {
    state.snapshotError = payload.message;
    state.snapshotCapturing = false;
    render();
  });

  await api.onAudioLevels((levels: AudioLevels) => {
    if (levels.micLevel >= 0) {
      state.micLevel = levels.micLevel;
      state.micStatus = levels.micStatus;
      if (levels.micError) setNotice(levels.micError, 'rose');
    }
    if (levels.sysLevel >= 0) {
      state.sysLevel = levels.sysLevel;
      state.sysStatus = levels.sysStatus;
      if (levels.sysError) setNotice(levels.sysError, 'rose');
    }
    updateMetersInPlace();
  });

  await api.onAudioNotice((note) => {
    setNotice(note.message, 'amber');
    render();
  });

  await api.onTranscriptSegment((seg) => {
    state.segments.push(seg);
    if (state.autoScrollTx) {
      renderTranscriptRows();
    } else {
      const wasHidden = state.txHiddenBelow;
      state.txHiddenBelow = true;
      if (!wasHidden) render();
      else renderTranscriptRows();
    }
  });

  await api.onAiState((payload) => {
    const currentSessionId = state.snapshot?.sessionId ?? null;
    if (payload.sessionId !== undefined && (payload.sessionId ?? null) !== currentSessionId) {
      return;
    }
    if (payload.status === 'queued') {
      state.activeRequestId = payload.requestId;
      state.aiStatus = 'queued';
      state.streamingText = '';
      state.streamingError = null;
      render();
      return;
    }
    if (state.activeRequestId && payload.requestId !== state.activeRequestId) {
      return;
    }
    if (payload.status === 'streaming') {
      if (state.activeRequestId !== payload.requestId) {
        return;
      }
      state.activeRequestId = payload.requestId;
      state.aiStatus = 'streaming';
      if (payload.delta) {
        state.streamingText += payload.delta;
      }
      renderAnswerBody();
      return;
    }
    // Terminal state
    state.aiStatus = payload.status;
    state.activeRequestId = null;
    state.streamingError = payload.error ?? null;
    if (payload.record) {
      const idx = state.answers.findIndex((a) => a.answerId === payload.record!.answerId);
      if (idx >= 0) state.answers[idx] = payload.record;
      else state.answers.push(payload.record);
      state.activeAnswerIdx = state.answers.length - 1;
    }
    render();
  });
}

function syncFromSnapshot(snap: AppSnapshot): void {
  const sessionChanged = state.snapshot?.sessionId !== snap.sessionId;
  state.snapshot = snap;
  state.micStatus = snap.micStatus;
  state.sysStatus = snap.sysStatus;
  state.segments = snap.segments;
  if (sessionChanged) {
    state.answers = snap.answers;
    state.activeAnswerIdx = snap.answers.length - 1;
    state.activeRequestId = snap.activeRequestId;
    state.aiStatus = snap.aiStatus;
    state.streamingText = '';
    state.streamingError = null;
    state.endConfirmOpen = false;
    state.autoScrollTx = true;
    state.txHiddenBelow = false;
  } else {
    // Preserve an idle-asked answer if no session is open.
    if (snap.sessionId !== null) {
      state.answers = snap.answers;
      if (state.activeAnswerIdx >= state.answers.length) {
        state.activeAnswerIdx = state.answers.length - 1;
      }
    }
    if (!state.activeRequestId) {
      state.aiStatus = snap.aiStatus;
    }
  }
  const archiveKey =
    (snap.archiveStatus === 'saved' || snap.archiveStatus === 'partial_failure' || snap.archiveStatus === 'failed')
    && (snap.archiveOutcome || snap.archiveMessage)
      ? `${snap.sessionId ?? ''}:${snap.archiveStatus}:${snap.archiveOutcome?.localPath ?? ''}:${snap.archiveOutcome?.mirrorPath ?? ''}:${snap.archiveOutcome?.mirrorError ?? ''}:${snap.archiveOutcome?.snapshotError ?? ''}`
      : null;
  if (archiveKey !== state.lastArchiveKey) {
    state.lastArchiveKey = archiveKey;
    if (archiveKey) {
      if (snap.archiveOutcome) {
        applyArchiveOutcomeNotice(snap.archiveOutcome);
      } else if (snap.archiveMessage) {
        const tone: NoticeTone =
          snap.archiveStatus === 'saved'
            ? 'emerald'
            : snap.archiveStatus === 'partial_failure'
              ? 'amber'
              : 'rose';
        setNotice(snap.archiveMessage, tone);
      }
    }
  }
}

boot().catch((err) => {
  root.innerHTML = `<div class="overlay-shell"><div class="answer-pane">${esc(String(err))}</div></div>`;
});
