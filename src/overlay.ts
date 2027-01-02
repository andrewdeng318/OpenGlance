import './styles/tokens.css';
import './styles/app.css';
import './styles/dictation.css';
import { api, type CaptionMode, type Suggestion } from './lib/api';
import { editMaterials, syncMaterials } from './lib/live-materials';
import { formatSpeakerLabel, openSpeakerDialog } from './lib/speakers';
import { applyAppearance, esc, renderSafeMarkdown } from './lib/dom';
import { formatAnswerError, formatArchiveOutcome, getDict } from './lib/i18n';
import { annotate } from './lib/annotations';
import { questionVoice } from './lib/dictation';
import { ICON, logoSvg } from './lib/icons';
import type {
  AnswerRecord,
  AppSnapshot,
  ArchiveOutcome,
  MeetingAnswerLanguage,
  EndProcessing,
  AudioLevels,
  AutoAnswerSource,
  ChannelStatus,
  PendingSnapshotPreview,
  SystemAudioMode,
  TranscriptSegment,
} from './lib/types';

type NoticeTone = 'default' | 'emerald' | 'amber' | 'rose';

interface OverlayState {
  snapshot: AppSnapshot | null;
  segments: TranscriptSegment[];
  captions: Map<string, string>;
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
  endPrompt: 'end' | 'quit' | 'discard' | 'retry' | null;
  includeTranscript: boolean;
  questionDraft: string;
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

const voice = questionVoice();
const state: OverlayState = {
  snapshot: null,
  segments: [],
  captions: new Map(),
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
  endPrompt: null,
  includeTranscript: false,
  questionDraft: '',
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

let previewSeq = 0;
async function loadPendingSnapshot(): Promise<void> {
  const seq = ++previewSeq;
  const preview = await api.getPendingSnapshot().catch(() => null);
  if (seq !== previewSeq || (preview && preview.sessionId !== state.snapshot?.sessionId)) return;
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
        <div class="snap-privacy">${esc(willArchive ? d.ovSnapPrivacy : `${archiveTag} · ${d.ovSnapPrivacy}`)}</div>
      </div>
    </div>
    <label class="checkbox-label snap-scope">
      <input type="checkbox" id="snap-inc-tx" ${state.includeTranscript ? 'checked' : ''} />
      <span id="snap-tx-scope">${esc(state.includeTranscript ? d.ovIncludeTx : d.ovNoTranscript)}</span>
    </label>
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

const SPLIT_DEFAULT_TX = 108;
const SPLIT_MIN_TX = 72;
const SPLIT_MIN_ANSWER = 96;
const SPLIT_BAR_FALLBACK = 10;
const SPLIT_KEY_STEP = 8;
const SPLIT_KEY_SHIFT_STEP = 32;
const SCROLL_PIN_THRESHOLD = 24;

interface SplitMetrics {
  tx: number;
  answer: number;
  min: number;
  max: number;
  disabled: boolean;
}

interface ScrollIntent {
  txAuto: boolean;
  txTop: number;
  ansBottom: boolean;
  ansTop: number;
}

interface ActiveDragState {
  pointerId: number;
  startY: number;
  lastY: number;
  startTx: number;
  scrollIntent: ScrollIntent;
}

let transcriptRatio: number | null = null;
let disposeSplit: (() => void) | null = null;
let lastTxScrollTop = 0;
let txExpectedScrollTop: number | null = null;
let lastAnswerViewKey = '';
let lastAnswerScrollTop = 0;
let answerPinnedBottom = true;
let answerExpectedScrollTop: number | null = null;

function resolveSplit(available: number, ratio: number | null): SplitMetrics {
  const safeAvailable = Number.isFinite(available) && available > 0 ? available : 0;
  const clampedRatio = ratio !== null && Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : null;
  if (safeAvailable >= SPLIT_MIN_TX + SPLIT_MIN_ANSWER) {
    const min = SPLIT_MIN_TX;
    const max = safeAvailable - SPLIT_MIN_ANSWER;
    const target = clampedRatio === null ? SPLIT_DEFAULT_TX : clampedRatio * safeAvailable;
    const tx = Math.min(max, Math.max(min, target));
    return { tx, answer: safeAvailable - tx, min, max, disabled: max - min < 1 };
  }
  const half = safeAvailable / 2;
  return { tx: half, answer: half, min: half, max: half, disabled: true };
}

function isNearBottom(el: HTMLElement): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight < SCROLL_PIN_THRESHOLD;
}

function maxScrollTop(el: HTMLElement): number {
  return Math.max(0, el.scrollHeight - el.clientHeight);
}

function setScrollTopSafe(el: HTMLElement, target: number, pane: 'tx' | 'answer'): void {
  const clamped = Math.min(maxScrollTop(el), Math.max(0, target));
  const changed = Math.abs(el.scrollTop - clamped) > 0.5;
  if (changed) {
    el.scrollTop = clamped;
  }
  const actual = el.scrollTop;
  if (pane === 'tx') {
    lastTxScrollTop = actual;
    if (changed) txExpectedScrollTop = actual;
  } else {
    lastAnswerScrollTop = actual;
    if (changed) answerExpectedScrollTop = actual;
  }
}

function captureScrollIntent(
  txPane: HTMLElement | null,
  ansPane: HTMLElement | null,
  useTracked = false
): ScrollIntent {
  if (useTracked) {
    return {
      txAuto: state.autoScrollTx,
      txTop: lastTxScrollTop,
      ansBottom: answerPinnedBottom,
      ansTop: lastAnswerScrollTop,
    };
  }
  return {
    txAuto: state.autoScrollTx,
    txTop: txPane ? txPane.scrollTop : lastTxScrollTop,
    ansBottom: ansPane ? isNearBottom(ansPane) : answerPinnedBottom,
    ansTop: ansPane ? ansPane.scrollTop : lastAnswerScrollTop,
  };
}

function applyScrollIntent(
  txPane: HTMLElement | null,
  ansPane: HTMLElement | null,
  intent: ScrollIntent
): void {
  if (txPane) {
    setScrollTopSafe(txPane, intent.txAuto ? txPane.scrollHeight : intent.txTop, 'tx');
  }
  if (ansPane) {
    setScrollTopSafe(ansPane, intent.ansBottom ? ansPane.scrollHeight : intent.ansTop, 'answer');
  }
}

let cueEpoch=0;
let cueMessage='';
type CueList = Awaited<ReturnType<typeof api.liveCues>>;
let cueView: { tasks:boolean; rows:CueList; epoch:number } | undefined;

function clearCues() {
  ++cueEpoch;
  cueView=undefined;
  cueMessage='';
}

const HINT_SNOOZE_MS = 5 * 60 * 1000;
const HINT_REFRESH_MS = 450;
let hintEnabled = false;
let hintViewOpen = false;
let hintEpoch = 0;
let hintRows: Suggestion[] = [];
let hintMessage = '';
const hintDismissed = new Set<string>();
const hintSnoozed = new Map<string, number>();
let hintRefreshTimer: ReturnType<typeof setTimeout> | undefined;
let hintSnoozeTimer: ReturnType<typeof setTimeout> | undefined;

function clearHintTimers(): void {
  if (hintRefreshTimer !== undefined) {
    clearTimeout(hintRefreshTimer);
    hintRefreshTimer = undefined;
  }
  if (hintSnoozeTimer !== undefined) {
    clearTimeout(hintSnoozeTimer);
    hintSnoozeTimer = undefined;
  }
}

function purgeExpiredSnoozes(now = Date.now()): boolean {
  let removed = false;
  for (const [id, until] of hintSnoozed) {
    if (until <= now) {
      hintSnoozed.delete(id);
      removed = true;
    }
  }
  return removed;
}

function visibleHints(): Suggestion[] {
  const now = Date.now();
  return hintRows.filter((item) => (item.expiresAt == null || item.expiresAt > now) &&
    !hintDismissed.has(item.id) && !hintSnoozed.has(item.id));
}

function activeSnoozedCount(): number {
  return hintSnoozed.size;
}

function suspendHints(): void {
  ++hintEpoch;
  clearHintTimers();
  hintViewOpen = false;
  hintRows = [];
  hintMessage = '';
}

function disableHints(): void {
  suspendHints();
  hintEnabled = false;
}

function resetHints(): void {
  disableHints();
  hintDismissed.clear();
  hintSnoozed.clear();
}

function isHintSessionReady(snap: AppSnapshot | null): snap is AppSnapshot {
  return Boolean(
    snap &&
      ['active', 'paused'].includes(snap.sessionPhase) &&
      !state.pendingSnapshot &&
      state.aiStatus !== 'queued' &&
      state.aiStatus !== 'streaming'
  );
}

function scheduleSnoozeWake(): void {
  if (hintSnoozeTimer !== undefined) {
    clearTimeout(hintSnoozeTimer);
    hintSnoozeTimer = undefined;
  }
  if (!hintEnabled) return;
  const now = Date.now();
  let earliest = Infinity;
  for (const row of hintRows) {
    if (row.expiresAt != null) earliest = Math.min(earliest, row.expiresAt);
  }
  for (const until of hintSnoozed.values()) {
    if (until > now && until < earliest) earliest = until;
  }
  if (!Number.isFinite(earliest)) return;
  hintSnoozeTimer = setTimeout(() => {
    hintSnoozeTimer = undefined;
    if (!hintEnabled) return;
    if (hintViewOpen) renderAnswerBody();
    void refreshHints(true);
  }, Math.max(0, Math.min(earliest - now, HINT_SNOOZE_MS)));
}

function scheduleHintRefresh(): void {
  if (!hintEnabled || !isHintSessionReady(state.snapshot)) return;
  if (hintRefreshTimer !== undefined) return;
  hintRefreshTimer = setTimeout(() => {
    hintRefreshTimer = undefined;
    void refreshHints(false);
  }, HINT_REFRESH_MS);
}

function onHintScopeChanged(): void {
  ++hintEpoch;
  if (hintRefreshTimer !== undefined) {
    clearTimeout(hintRefreshTimer);
    hintRefreshTimer = undefined;
  }
  hintRows = [];
  hintMessage = '';
  if (hintEnabled && isHintSessionReady(state.snapshot)) {
    void refreshHints(false);
  }
}

async function refreshHints(forceRender = false): Promise<void> {
  const snap = state.snapshot;
  if (!hintEnabled || !isHintSessionReady(snap)) return;
  const epoch = ++hintEpoch;
  const includeTranscript = state.includeTranscript;
  const scope = snap.questionScope;
  const current = () => epoch === hintEpoch && hintEnabled && isHintSessionReady(state.snapshot) &&
    state.includeTranscript === includeTranscript && state.snapshot.sessionId === snap.sessionId &&
    JSON.stringify(state.snapshot.questionScope) === JSON.stringify(scope);
  try {
    const expired = purgeExpiredSnoozes();
    const rows = await api.liveSuggestions(includeTranscript, scope, [...hintDismissed, ...hintSnoozed.keys()]);
    if (!current()) return;
    const changed = hintMessage || JSON.stringify(rows) !== JSON.stringify(hintRows);
    hintRows = rows;
    hintMessage = '';
    scheduleSnoozeWake();
    if (hintViewOpen && (changed || expired || forceRender)) {
      renderAnswerBody();
    }
  } catch {
    if (!current()) return;
    hintRows = [];
    hintMessage =
      snap.settings.language === 'zh'
        ? '会议或资料已变化，请重试。'
        : 'The meeting or materials changed. Try again.';
    if (hintViewOpen) renderAnswerBody();
  }
}

function renderHintCards(pane: HTMLElement, snap: AppSnapshot): void {
  const zh = snap.settings.language === 'zh';
  const head = document.createElement('div');
  head.className = 'hint-head';
  const info = document.createElement('span');
  info.textContent = zh
    ? '本机线索 · 不自动发送或改简报'
    : 'Local hints · Never sent or saved to the brief';
  const off = document.createElement('button');
  off.type = 'button';
  off.className = 'btn btn-xs';
  off.textContent = zh ? '关闭' : 'Turn off';
  off.onclick = () => {
    disableHints();
    renderAnswerBody();
  };
  head.append(info, off);
  pane.append(head);

  if (hintMessage) {
    const warning = document.createElement('div');
    warning.className = 'notice notice-amber';
    warning.textContent = hintMessage;
    pane.append(warning);
    return;
  }

  const shown = visibleHints();
  const snoozedCount = activeSnoozedCount();
  if (!shown.length) {
    const empty = document.createElement('div');
    empty.className = 'muted-small';
    empty.textContent = snoozedCount
      ? zh
        ? `当前无待处理提示 · 已暂缓 ${snoozedCount} 条`
        : `No active hints · ${snoozedCount} snoozed`
      : zh
        ? '当前无新的冲突、异议或待确认问题。'
        : 'No possible conflicts, objections, or open questions right now.';
    pane.append(empty);
    if (snoozedCount) {
      const restore = document.createElement('button');
      restore.type = 'button';
      restore.className = 'btn btn-xs';
      restore.textContent = zh ? '恢复暂缓' : 'Show snoozed';
      restore.onclick = () => {
        hintSnoozed.clear();
        void refreshHints(true);
      };
      pane.append(restore);
    }
    return;
  }

  const list = document.createElement('div');
  list.className = 'hint-list';
  for (const item of shown) {
    const card = document.createElement('div');
    card.className = `hint-card is-${item.kind}`;
    const top = document.createElement('div');
    top.className = 'hint-top';
    const badge = document.createElement('span');
    badge.className = 'hint-badge';
    if (item.kind === 'contradiction') {
      badge.textContent = zh ? '可能冲突 · 请核对' : 'Possible conflict · Verify';
    } else if (item.kind === 'objection') {
      badge.textContent = item.sourceQuote
        ? zh
          ? '异议或风险 · 请核对'
          : 'Objection or risk · Verify'
        : zh
          ? '异议或风险 · 未找到匹配资料'
          : 'Objection or risk · Unverified';
    } else {
      badge.textContent = item.sourceQuote
        ? zh
          ? '待确认问题'
          : 'Open question'
        : zh
          ? '待确认问题 · 未匹配资料'
          : 'Open question · No match';
    }
    top.append(badge);
    if (item.callRef) {
      const meta = document.createElement('span');
      meta.className = 'hint-meta';
      meta.textContent = (zh ? '本次会议 · ' : 'Current call · ') + item.callRef;
      top.append(meta);
    }
    card.append(top);
    if (item.callQuote) {
      const q = document.createElement('div');
      q.className = 'hint-quote';
      q.textContent = item.callQuote;
      card.append(q);
    }
    if (item.sourceQuote) {
      const s = document.createElement('div');
      s.className = 'hint-source';
      s.textContent = (item.sourceRef ? `${item.sourceRef}: ` : '') + item.sourceQuote;
      card.append(s);
    }
    const acts = document.createElement('div');
    acts.className = 'hint-actions';
    const dismiss = document.createElement('button');
    dismiss.type = 'button';
    dismiss.dataset.hintAction = `dismiss-${item.id}`;
    dismiss.className = 'btn btn-xs';
    dismiss.textContent = zh ? '忽略' : 'Dismiss';
    dismiss.onclick = () => {
      hintDismissed.add(item.id);
      renderAnswerBody();
      void refreshHints();
    };
    const snooze = document.createElement('button');
    snooze.type = 'button';
    snooze.dataset.hintAction = `snooze-${item.id}`;
    snooze.className = 'btn btn-xs';
    snooze.textContent = zh ? '暂缓 5 分钟' : 'Snooze 5 min';
    snooze.onclick = () => {
      hintSnoozed.set(item.id, Date.now() + HINT_SNOOZE_MS);
      hintRows = hintRows.filter(row => row.id !== item.id);
      scheduleSnoozeWake();
      renderAnswerBody();
      void refreshHints();
    };
    acts.append(dismiss, snooze);
    card.append(acts);
    list.append(card);
  }
  pane.append(list);
}

function liveTools(pane:HTMLElement, snap:AppSnapshot) {
  const zh=snap.settings.language==='zh';
  const bar=document.createElement('div');
  bar.className='live-tools';
  bar.setAttribute('role','group');
  bar.setAttribute('aria-label',zh?'会中助手':'Meeting tools');
  const cloud=snap.template?.cloud ?? snap.llmDestination.isCloud;
  const recap=zh?'近 5 分钟':'Last 5 min';
  const local=zh?'本机':'Local';
  const model=cloud?(zh?'云端':'Cloud'):local;
  const next=zh?'建议追问':'Next question';
  const actions=zh?'未完成事项':'Open actions';
  const use=(label:string, tip:string, action:()=>void, pressed?:boolean)=>{
    const button=document.createElement('button');
    button.type='button';
    button.className='btn btn-xs';
    button.title=tip;
    button.textContent=label;
    if(pressed!==undefined)button.setAttribute('aria-pressed',String(pressed));
    button.onclick=action;
    bar.append(button);
  };
  const fail=(message:string)=>{
    clearCues();
    cueMessage=message;
    renderAnswerBody();
  };
  use(recap+' · '+model,zh?'只回顾本场转写，不附加项目资料':'Only this call’s transcript, without project material',async()=>{
    if(!state.includeTranscript) {
      fail(zh?'请勾选「附带转写」后再回顾本场会议。':'Enable Transcript to recap this meeting.');
      return;
    }
    hintViewOpen = false;
    clearCues();
    const epoch=cueEpoch;
    try {
      await api.askQuestion('/catchup 5',true,snap.questionScope);
    } catch (error) {
      if(epoch===cueEpoch)fail(String(error));
    }
  });
  const open=async(tasks:boolean)=>{
    const close=cueView?.tasks===tasks;
    hintViewOpen = false;
    clearCues();
    if(close){renderAnswerBody();return;}
    const epoch=cueEpoch;
    try {
      const rows=await api.liveCues(tasks,state.includeTranscript,snap.questionScope);
      if(epoch!==cueEpoch)return;
      cueView={tasks,rows,epoch};
      renderAnswerBody();
      document.querySelector<HTMLButtonElement>('.live-tools [aria-pressed=true]')?.focus({preventScroll:true});
    } catch {
      if(epoch===cueEpoch)fail(zh?'会议或资料已变化，请重试。':'The meeting or materials changed. Try again.');
    }
  };
  use(next,local,()=>void open(false),cueView?.tasks===false);
  use(actions,local,()=>void open(true),cueView?.tasks===true);
  const hintCount = hintEnabled ? visibleHints().length : 0;
  const hintLabel = (zh ? '主动提示' : 'Hints') + (hintCount ? ` · ${hintCount}` : '');
  const hintBtn = document.createElement('button');
  hintBtn.type = 'button';
  hintBtn.className = 'btn btn-xs';
  hintBtn.dataset.hintToggle = '1';
  hintBtn.title = zh
    ? '默认关闭。仅在本机提示可能的冲突、异议与待确认问题'
    : 'Off by default. Local-only hints for possible conflicts, objections, and open questions';
  hintBtn.textContent = hintLabel;
  hintBtn.setAttribute('aria-pressed', String(hintEnabled && hintViewOpen));
  hintBtn.onclick = () => {
    if (hintEnabled && hintViewOpen) {
      disableHints();
      renderAnswerBody();
      return;
    }
    clearCues();
    suspendHints();
    hintEnabled = true;
    hintViewOpen = true;
    renderAnswerBody();
    void refreshHints(true);
  };
  bar.append(hintBtn);
  pane.append(bar);
  if (cueMessage) {
    const warning=document.createElement('div');
    warning.className='notice notice-amber';
    warning.textContent=cueMessage;
    pane.append(warning);
  }
  if(!cueView)return;
  const {rows,tasks}=cueView;
  const add=(value:string,css:string)=>{
    const node=document.createElement('div');
    node.className=css;
    node.textContent=value;
    pane.append(node);
  };
  if(!rows.length){
    add(zh?'没有找到足够的依据。请核对转写或本次资料。':'Insufficient evidence. Check Transcript or attached materials.','muted-small');
    return;
  }
  add(local+' · '+(tasks?(zh?'可能的待办，请核对当前进度':'Possible actions. Verify their status.'):
    (zh?'建议追问，请核对原文':'Suggested questions. Check the excerpts.')),'muted-small');
  for(const row of rows) {
    const label=row.project?(zh?'项目资料':'Project'):(zh?'本次会议':'Current call');
    add(label+' · '+row.reference,'cue-source');
    add(row.quote,'cue-quote');
    if(!tasks) {
      const date=/日期|时间|截止|周[一二三四五六日]|\b(date|when|deadline|by)\b/i.test(row.quote);
      add(date?(zh?'这个时间已经确认了吗？由谁确认？':'Is that date confirmed, and by whom?'):
        row.project?(zh?'这条记录现在还有效吗？有什么变化？':'Does this still apply? What changed?'):
        (zh?'这点接下来怎么推进，由谁负责？':'What happens next, and who will own it?'),'cue-question');
    }
  }
}

function answerViewKey(): string {
  if (cueView) return 'cue:'+cueView.epoch;
  if (hintViewOpen && hintEnabled) return 'hints:active';
  if (state.aiStatus === 'streaming') return `stream:${state.activeRequestId ?? ''}`;
  if (state.aiStatus === 'queued') return `queued:${state.activeRequestId ?? ''}`;
  const ans = currentAnswer();
  return ans ? `ans:${ans.answerId}` : `empty:${state.streamingError ?? ''}`;
}

function updateJumpLatestButton(): void {
  const btn = document.getElementById('ov-jump-latest') as HTMLButtonElement | null;
  if (!btn) return;
  const shouldHide = !state.txHiddenBelow || state.segments.length === 0;
  if (btn.hidden === shouldHide) return;
  const txPane = document.getElementById('ov-transcript');
  const prevTop = txPane ? txPane.scrollTop : lastTxScrollTop;
  btn.hidden = shouldHide;
  if (txPane && !state.autoScrollTx) {
    setScrollTopSafe(txPane, prevTop, 'tx');
  }
}

function clearActiveSplit(): void {
  txExpectedScrollTop = null;
  answerExpectedScrollTop = null;
  if (disposeSplit) {
    const cleanup = disposeSplit;
    disposeSplit = null;
    cleanup();
  }
}

function bindSplit(
  splitEl: HTMLElement,
  splitterEl: HTMLElement,
  txPane: HTMLElement,
  ansPane: HTMLElement,
  d: ReturnType<typeof getDict>
): () => void {
  let disposed = false;
  let rafId: number | null = null;
  let pendingY: number | null = null;
  let lastAppliedTx: number | null = null;
  let lastAppliedDisabled: boolean | null = null;
  let lastAppliedPercent: number | null = null;
  let activeDrag: ActiveDragState | null = null;

  const measureAvailable = (): number | null => {
    if (disposed || !splitEl.isConnected || !splitterEl.isConnected) return null;
    const trackHeight = splitEl.clientHeight;
    if (!Number.isFinite(trackHeight)) return null;
    const measuredBar = splitterEl.getBoundingClientRect().height;
    const barHeight = Number.isFinite(measuredBar) && measuredBar > 0 ? measuredBar : SPLIT_BAR_FALLBACK;
    return Math.max(0, trackHeight - barHeight);
  };

  const applySplit = (scrollIntent?: ScrollIntent): { available: number; metrics: SplitMetrics } | null => {
    const available = measureAvailable();
    if (available === null) return null;
    const metrics = resolveSplit(available, transcriptRatio);
    const percent = available > 0 ? Math.min(100, Math.max(0, Math.round((metrics.tx / available) * 100))) : 0;

    if (lastAppliedTx === null || Math.abs(metrics.tx - lastAppliedTx) >= 0.01) {
      splitEl.style.setProperty('--ov-tx-height', `${metrics.tx}px`);
      lastAppliedTx = metrics.tx;
    }
    splitEl.classList.toggle(
      'is-compact',
      available < SPLIT_MIN_TX + SPLIT_MIN_ANSWER && (metrics.tx < 48 || metrics.answer < 48)
    );
    if (lastAppliedDisabled !== metrics.disabled) {
      if (metrics.disabled) splitterEl.setAttribute('aria-disabled', 'true');
      else splitterEl.removeAttribute('aria-disabled');
      lastAppliedDisabled = metrics.disabled;
    }
    if (lastAppliedPercent !== percent) {
      splitterEl.setAttribute('aria-valuenow', String(percent));
      splitterEl.setAttribute('aria-valuetext', d.ovSplitValue(percent));
      lastAppliedPercent = percent;
    }
    if (scrollIntent) {
      applyScrollIntent(txPane, ansPane, scrollIntent);
    }
    return { available, metrics };
  };

  const adjustSplit = (targetPx: number, scrollIntent: ScrollIntent, forceReset = false): boolean => {
    const available = measureAvailable();
    if (available === null || available <= 0) return false;
    const current = resolveSplit(available, transcriptRatio);
    if (current.disabled) return false;
    if (forceReset) {
      transcriptRatio = null;
      applySplit(scrollIntent);
      return true;
    }
    const clamped = Math.min(current.max, Math.max(current.min, targetPx));
    if (!Number.isFinite(clamped) || Math.abs(clamped - current.tx) < 0.01) return false;
    transcriptRatio = Math.min(1, Math.max(0, clamped / available));
    applySplit(scrollIntent);
    return true;
  };

  const cancelPendingFrame = (): void => {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
  };

  const endDrag = (): void => {
    cancelPendingFrame();
    pendingY = null;
    if (!activeDrag) return;
    const pointerId = activeDrag.pointerId;
    activeDrag = null;
    splitterEl.classList.remove('is-dragging');
    try {
      if (splitterEl.hasPointerCapture(pointerId)) {
        splitterEl.releasePointerCapture(pointerId);
      }
    } catch {
      // Ignore capture errors when pointer is already released or element detached.
    }
  };

  const flushDragMove = (): void => {
    if (!activeDrag || pendingY === null) return;
    const targetPx = activeDrag.startTx + (pendingY - activeDrag.startY);
    pendingY = null;
    adjustSplit(targetPx, activeDrag.scrollIntent);
  };

  const onPointerDown = (event: PointerEvent): void => {
    if (disposed || !event.isPrimary || event.button !== 0 || activeDrag) return;
    const available = measureAvailable();
    if (available === null) return;
    const current = resolveSplit(available, transcriptRatio);
    if (current.disabled) return;
    try {
      splitterEl.setPointerCapture(event.pointerId);
    } catch {
      return;
    }
    event.preventDefault();
    activeDrag = {
      pointerId: event.pointerId,
      startY: event.clientY,
      lastY: event.clientY,
      startTx: current.tx,
      scrollIntent: captureScrollIntent(txPane, ansPane),
    };
    splitterEl.classList.add('is-dragging');
  };

  const onPointerMove = (event: PointerEvent): void => {
    if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
    activeDrag.lastY = event.clientY;
    pendingY = event.clientY;
    if (rafId === null) {
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        flushDragMove();
      });
    }
  };

  const onPointerUp = (event: PointerEvent): void => {
    if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
    activeDrag.lastY = event.clientY;
    pendingY = event.clientY;
    cancelPendingFrame();
    flushDragMove();
    endDrag();
  };

  const onPointerCancel = (event: PointerEvent): void => {
    if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
    endDrag();
  };

  const onLostPointerCapture = (event: PointerEvent): void => {
    if (!activeDrag || event.pointerId !== activeDrag.pointerId) return;
    endDrag();
  };

  const onWindowBlur = (): void => {
    endDrag();
  };

  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.isComposing || event.ctrlKey || event.altKey || event.metaKey) return;
    const step = event.shiftKey ? SPLIT_KEY_SHIFT_STEP : SPLIT_KEY_STEP;
    let delta: number | null = null;
    let edge: 'min' | 'max' | null = null;
    if (event.key === 'ArrowUp') delta = step;
    else if (event.key === 'ArrowDown') delta = -step;
    else if (event.key === 'Home') edge = 'min';
    else if (event.key === 'End') edge = 'max';
    else return;

    event.preventDefault();
    const available = measureAvailable();
    if (available === null) return;
    const current = resolveSplit(available, transcriptRatio);
    if (current.disabled) return;
    const targetPx = edge === 'min' ? current.min : edge === 'max' ? current.max : current.tx + (delta ?? 0);
    adjustSplit(targetPx, captureScrollIntent(txPane, ansPane));
  };

  const onDblClick = (): void => {
    adjustSplit(SPLIT_DEFAULT_TX, captureScrollIntent(txPane, ansPane), true);
  };

  const onTxScroll = (): void => {
    if (txExpectedScrollTop !== null) {
      const matched = Math.abs(txPane.scrollTop - txExpectedScrollTop) <= 1;
      txExpectedScrollTop = null;
      if (matched) return;
    }
    lastTxScrollTop = txPane.scrollTop;
    const nearBottom = isNearBottom(txPane);
    state.autoScrollTx = nearBottom;
    if (nearBottom && state.txHiddenBelow) {
      state.txHiddenBelow = false;
      updateJumpLatestButton();
    }
  };

  const onAnsScroll = (): void => {
    if (answerExpectedScrollTop !== null) {
      const matched = Math.abs(ansPane.scrollTop - answerExpectedScrollTop) <= 1;
      answerExpectedScrollTop = null;
      if (matched) return;
    }
    lastAnswerScrollTop = ansPane.scrollTop;
    answerPinnedBottom = isNearBottom(ansPane);
  };

  splitterEl.addEventListener('pointerdown', onPointerDown);
  splitterEl.addEventListener('pointermove', onPointerMove);
  splitterEl.addEventListener('pointerup', onPointerUp);
  splitterEl.addEventListener('pointercancel', onPointerCancel);
  splitterEl.addEventListener('lostpointercapture', onLostPointerCapture);
  splitterEl.addEventListener('keydown', onKeyDown);
  splitterEl.addEventListener('dblclick', onDblClick);
  txPane.addEventListener('scroll', onTxScroll);
  ansPane.addEventListener('scroll', onAnsScroll);
  window.addEventListener('blur', onWindowBlur);

  const observer =
    typeof ResizeObserver !== 'undefined'
      ? new ResizeObserver(() => {
          if (disposed) return;
          const intent = activeDrag ? activeDrag.scrollIntent : captureScrollIntent(txPane, ansPane, true);
          const result = applySplit(intent);
          if (activeDrag && result) {
            if (result.metrics.disabled) {
              endDrag();
            } else {
              cancelPendingFrame();
              pendingY = null;
              activeDrag.startTx = result.metrics.tx;
              activeDrag.startY = activeDrag.lastY;
            }
          }
        })
      : null;
  observer?.observe(splitEl);

  applySplit();

  return () => {
    if (disposed) return;
    disposed = true;
    endDrag();
    observer?.disconnect();
    splitterEl.removeEventListener('pointerdown', onPointerDown);
    splitterEl.removeEventListener('pointermove', onPointerMove);
    splitterEl.removeEventListener('pointerup', onPointerUp);
    splitterEl.removeEventListener('pointercancel', onPointerCancel);
    splitterEl.removeEventListener('lostpointercapture', onLostPointerCapture);
    splitterEl.removeEventListener('keydown', onKeyDown);
    splitterEl.removeEventListener('dblclick', onDblClick);
    txPane.removeEventListener('scroll', onTxScroll);
    ansPane.removeEventListener('scroll', onAnsScroll);
    window.removeEventListener('blur', onWindowBlur);
  };
}

function dotClass(status: ChannelStatus): string {
  if (status === 'active') return 'is-active';
  if (status === 'starting' || status === 'no_signal' || status === 'muted') return 'is-warn';
  if (status === 'failed' || status === 'disconnected') return 'is-err';
  return '';
}

function visibleCaptureSource(
  manual: boolean | undefined,
  templateSource: AutoAnswerSource | undefined,
  systemAudioMode: SystemAudioMode,
): 'none' | AutoAnswerSource {
  if (manual) return 'none';
  // System audio off means there is no second voice to label, even if the template listens to both sides.
  if (systemAudioMode === 'disabled') return templateSource === 'system_audio' ? 'none' : 'microphone';
  return templateSource ?? 'all';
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

function renderAnswerBody(restoreOverride?: { key: string; top: number; pinned: boolean }): void {
  const pane = document.getElementById('ov-answer-body');
  if (!pane || !state.snapshot) return;
  const nextKey = answerViewKey();
  const sameView = restoreOverride ? restoreOverride.key === nextKey : nextKey === lastAnswerViewKey;
  const prevTop = restoreOverride ? restoreOverride.top : pane.scrollTop;
  const prevPinned = restoreOverride ? restoreOverride.pinned : isNearBottom(pane);
  const focusedHint = document.activeElement as HTMLElement | null;

  try {
    renderAnswerContent(pane);
    if (focusedHint?.matches('[data-hint-action], [data-hint-toggle]')) {
      const key = focusedHint.dataset.hintAction;
      const action = key && pane.querySelector<HTMLElement>(`[data-hint-action="${key}"]`);
      (action || pane.querySelector<HTMLElement>('[data-hint-toggle]'))?.focus({ preventScroll: true });
    }
  } finally {
    lastAnswerViewKey = nextKey;
    if (sameView) {
      const scrollToEnd = state.aiStatus === 'streaming' && prevPinned;
      setScrollTopSafe(pane, scrollToEnd ? pane.scrollHeight : prevTop, 'answer');
      answerPinnedBottom = scrollToEnd ? true : isNearBottom(pane);
    } else {
      setScrollTopSafe(pane, 0, 'answer');
      answerPinnedBottom = isNearBottom(pane);
    }
  }
}

function renderAnswerContent(pane: HTMLElement): void {
  if (!state.snapshot) return;
  const d = getDict(state.snapshot.settings.language);
  const ans = currentAnswer();
  const isBusy = state.aiStatus === 'queued' || state.aiStatus === 'streaming';

  pane.textContent = '';

  if (!isBusy && !state.pendingSnapshot && ['active','paused'].includes(state.snapshot.sessionPhase)) {
    liveTools(pane,state.snapshot);
    if(cueView)return;
    if (hintViewOpen && hintEnabled) {
      renderHintCards(pane, state.snapshot);
      return;
    }
  }

  if (state.aiStatus === 'queued') {
    const wait = document.createElement('div');
    wait.className = 'answer-waiting';
    wait.textContent = d.ovWaiting;
    const bar = document.createElement('div');
    bar.className = 'shimmer-bar';
    pane.append(wait, bar);
    if (ans && ans.content) {
      const prevLabel = document.createElement('div');
      prevLabel.className = 'muted-small';
      prevLabel.textContent = `${d.ovPrevious} · ${ans.model}`;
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
      notice.textContent = formatAnswerError(state.streamingError, state.snapshot.settings.language);
      pane.appendChild(notice);
      return;
    }
    const empty = document.createElement('div');
    empty.className = 'muted-small';
    empty.textContent = pane.querySelector('.live-tools')
      ? (state.snapshot.settings.language==='zh'?'选择快捷操作，或在下方输入问题。追问和待办只在本机整理。':
        'Choose a shortcut or type below. Questions and actions from the shortcuts stay local.')
      : d.ovIdle;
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
    notice.textContent = formatAnswerError(state.streamingError, state.snapshot.settings.language);
    pane.appendChild(notice);
  }

  const head = document.createElement('div');
  head.className = 'row-between answer-head';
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
  modelTag.title = `${ans.providerLabel} / ${ans.model}`;
  modelTag.textContent = ans.model;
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
  if (ans.content) actions.append(copyBtn, pinBtn);
  if (ans.status !== 'completed' && !ans.snapshotId && !ans.snapshotSourceLabel) {
    const edit = document.createElement('button');
    edit.className = 'btn btn-xs';
    edit.dataset.action = 'edit-question';
    edit.textContent = d.ovRetryEdit;
    actions.appendChild(edit);
  }

  head.append(meta, actions);
  pane.appendChild(head);

  const q = document.createElement('div');
  q.className = 'answer-question';
  q.textContent = ans.question;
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
    errBox.textContent = formatAnswerError(ans.error, state.snapshot.settings.language, !!ans.content.trim());
    pane.appendChild(errBox);
  }
}

let pendingAutomatic: {sessionId: string; enabled: boolean; context: boolean} | null = null;
let pendingAnswerLanguage: { sessionId: string; language: MeetingAnswerLanguage | null } | null = null;

let captionStream: { id: string; mode: CaptionMode } | null = null;
let captionPending = false;
let captionSequence = 0;

function showCaptionOptions(anchor: HTMLElement, snap: AppSnapshot) {
  const session = snap.sessionId;
  if (!session || !['active', 'paused'].includes(snap.sessionPhase) || captionPending) return;
  const destination = snap.localDestination;
  const available = destination?.configured && !destination.isCloud;
  const zh = snap.settings.language === 'zh';
  const choices = [
    ['', zh ? '关闭' : 'Off', zh ? '仅显示原文' : 'Original only'],
    ['auto', zh ? '中 ⇄ 英自动' : 'Chinese ⇄ English', zh ? '按每段原文选择方向' : 'Detect each turn'],
    ['chinese', zh ? '仅译为中文' : 'To Chinese', zh ? '仅翻译英文原文' : 'English speech only'],
    ['english', zh ? '仅译为英文' : 'To English', zh ? '仅翻译中文原文' : 'Chinese speech only'],
  ] as const;
  const menu = document.createElement('dialog');
  menu.className = 'caption-menu';
  menu.setAttribute('aria-label', zh ? '字幕翻译' : 'Caption translation');
  menu.innerHTML = `<strong>${zh ? '字幕翻译 · 仅本地' : 'Caption translation · Local only'}</strong>
    <small>${zh ? '只影响字幕显示，不改变 AI 回答语言。' : 'Only affects captions. AI answer language is separate.'}</small>
    <small>${available ? esc(destination.model)+' · '+esc(destination.endpoint) :
      zh ? '结束本场后，打开「音频与 AI 模型」，在「模式与去向」选本地，再到「转写与模型」填写本地服务地址、选择模型并保存。之后可以切回原来的模式。' :
      'After this meeting, open Audio & AI Models. Select Local under Mode & Privacy, then set the local service URL and model under Speech & Models and save. You can switch back to your previous mode afterward.'}</small>
    ${!available ? `<button type="button" data-caption-settings>${zh ? '打开设置' : 'Open settings'}</button>` : ''}
    ${choices.map(([mode,label,hint]) => `<button type="button" data-mode="${mode}"
      aria-pressed="${mode === (captionStream?.mode ?? '')}" ${mode && !available ? 'disabled' : ''}>
      ${label}<small>${hint}</small></button>`).join('')}
    <small>${zh ? '只翻译开启后的新发言。暂停时保留译文，恢复后继续翻译。译文不写入纪要或 AI 问答，结束会议后清除。' :
      'New speech only. Pausing keeps translations, and resuming translates new speech. Translations stay out of notes and answers and clear when the meeting ends.'}</small>`;
  menu.onclose = () => menu.remove();
  menu.onclick = async event => {
    const choice = (event.target as HTMLElement).closest<HTMLButtonElement>('button');
    if (!choice) { if (event.target === menu) menu.close(); return; }
    if (choice.hasAttribute('data-caption-settings')) {
      menu.close();
      try { await api.openPreferences(); } catch {
        setNotice(zh ? '无法打开设置。' : 'Could not open settings.', 'amber');
        render();
      }
      return;
    }
    const mode = choice.dataset.mode as CaptionMode | '';
    menu.close();
    if (mode === (captionStream?.mode ?? '') || !anchor.isConnected || captionPending) return;
    const seq = ++captionSequence;
    captionPending = true;
    anchor.setAttribute('disabled','');
    try {
      const id = await api.setLiveCaptions(session, mode || null, destination?.key ?? '', snap.captionEpoch);
      if (seq !== captionSequence) return;
      state.captions.clear();
      captionStream = id && mode ? { id, mode } : null;
    } catch {
      if (seq === captionSequence) setNotice(zh ? '未能切换双语字幕，请核对本地模型。' : 'Could not switch captions. Check the local model.', 'amber');
    } finally {
      if (seq === captionSequence) {
        captionPending = false;
        render();
        document.getElementById('ov-captions')?.focus();
      }
    }
  };
  const bounds = anchor.getBoundingClientRect();
  root.appendChild(menu);
  menu.showModal();
  menu.style.top = Math.max(4, Math.min(bounds.bottom + 3, innerHeight - menu.offsetHeight - 5))+'px';
}

function editSpeaker(snap: AppSnapshot, id: string, time: string) {
  const session = snap.sessionId;
  if (!session) return;
  openSpeakerDialog({
    sessionId: session,
    saved: false,
    segments: state.segments,
    segmentId: id,
    time,
    speakerNames: snap.speakerNames ?? {},
    speakerHints: snap.speakerMode ? (snap.speakerHints ?? {}) : {},
    speakerOverlaps: snap.speakerMode ? (snap.speakerOverlaps ?? []) : [],
    zh: snap.settings.language === 'zh',
    isStillCurrent: () => session === state.snapshot?.sessionId,
    onDone: (msg) => setNotice(msg),
    onError: (msg) => setNotice(msg, 'amber'),
  });
}

function renderTranscriptRows(restoreScrollTop?: number, append = false): void {
  const pane = document.getElementById('ov-transcript');
  const rows = document.getElementById('ov-transcript-rows');
  if (!pane || !rows || !state.snapshot) return;
  const d = getDict(state.snapshot.settings.language);
  const prevScrollTop = restoreScrollTop !== undefined ? restoreScrollTop : pane.scrollTop;
  const incremental = append && state.segments.length > 1 && rows.children.length === state.segments.length - 1;
  if (!incremental) rows.textContent = '';
  if (state.segments.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'muted-small';
    empty.textContent = state.snapshot.sessionPhase === 'stopping' ? d.ovWaitingFinal : d.ovNoSegments;
    rows.appendChild(empty);
    state.txHiddenBelow = false;
    updateJumpLatestButton();
    setScrollTopSafe(pane, 0, 'tx');
    return;
  }
  for (const seg of incremental ? state.segments.slice(-1) : state.segments) {
    const row = document.createElement('div');
    row.className = 'tx-row';
    const snap = state.snapshot;
    const zh = snap.settings.language === 'zh';
    const name = snap.speakerNames?.[seg.segmentId];
    const overlap = snap.speakerMode && !name && (snap.speakerOverlaps ?? []).includes(seg.segmentId);
    const hint = snap.speakerMode && !name && !overlap && snap.speakerHints?.[seg.segmentId];
    const srcLabel = seg.channel === 'system_audio' ? d.ovSys : d.ovMic;
    const ch = document.createElement('button');
    ch.type = 'button';
    ch.className = 'tx-channel';
    ch.textContent = name
      ? formatSpeakerLabel(name, zh)
      : overlap
        ? (zh ? '重叠未知' : 'Overlap?')
        : hint
          ? (zh ? '发言人 ' : 'Speaker ') + hint + '?'
          : srcLabel;
    if (name) ch.classList.add('confirmed');
    else if (overlap) ch.classList.add('overlap');
    else if (hint) ch.classList.add('suggested');
    ch.title = (seg.channel === 'system_audio' ? d.chSys : d.chMic) + (overlap
      ? (zh ? ' · 重叠未知，已锁定' : ' · Overlap unknown, locked')
      : (zh ? ' · 管理发言人' : ' · Manage speaker'));
    ch.disabled = !['active','paused'].includes(snap.sessionPhase);
    ch.setAttribute('aria-haspopup', 'dialog');
    ch.onclick = () => editSpeaker(snap, seg.segmentId, ch.querySelector('time')?.textContent ?? '');
    const bothSources = visibleCaptureSource(snap.template?.manual, snap.template?.source, snap.settings.systemAudioMode) === 'all';
    if ((name || hint || overlap) && bothSources) {
      const src = document.createElement('span');
      src.className = 'tx-src';
      src.textContent = srcLabel;
      ch.appendChild(src);
    }
    if (seg.timestamp) {
      const time = document.createElement('time');
      time.textContent = new Date(seg.timestamp).toLocaleTimeString('en-GB', { hour12: false });
      ch.appendChild(time);
    }
    const txt = document.createElement('span');
    txt.className = 'tx-text';
    txt.textContent = seg.text;
    txt.id = 'tx-' + seg.segmentId;
    const translation = state.captions?.get(seg.segmentId);
    if (translation) {
      const subtitle = document.createElement('span');
      subtitle.className = 'tx-translation';
      subtitle.textContent = translation;
      txt.appendChild(subtitle);
    }
    row.append(ch, txt);
    rows.appendChild(row);
  }
  if (state.autoScrollTx) {
    state.txHiddenBelow = false;
    updateJumpLatestButton();
    setScrollTopSafe(pane, pane.scrollHeight, 'tx');
  } else {
    updateJumpLatestButton();
    setScrollTopSafe(pane, prevScrollTop, 'tx');
  }
}


let writingNote = false;
let noteDraft = '';
let noting = false;

function toggleNotes(open: boolean) {
  writingNote = open;
  voice.reset();
  render();
  document.getElementById(open ? 'ov-note' : 'ov-ask-input')?.focus();
}

async function recordNote(star: boolean, text = '') {
  const snap = state.snapshot;
  if (!snap?.sessionId || noting || !['active','paused'].includes(snap.sessionPhase) ||
      state.endPrompt || state.pendingSnapshot || (!star && !text.trim())) return;
  const zh = snap.settings.language === 'zh';
  noting = true;
  try {
    const count = await annotate(snap.sessionId,text,star,state.segments.at(-1)?.segmentId ?? null);
    if (snap.sessionId !== state.snapshot?.sessionId) return;
    if (!star && noteDraft === text) noteDraft = '';
    const message = star ? (zh ? '已标记时间' : 'Time marked') : (zh ? '已记下' : 'Noted');
    const privacy = snap.template?.ephemeral ? (zh ? '结束后清除' : 'Cleared on end') : (zh ? '私人笔记' : 'Private notes');
    setNotice(`${message} · ${privacy} ${count}`, 'emerald');
  } catch (err) {
    if (snap.sessionId !== state.snapshot?.sessionId) return;
    setNotice(String(err) === 'limit' ? (zh ? '本场笔记已达 500 条。' : '500 notes per meeting.') :
      (zh ? '未能记录，请重试。' : 'Could not add note. Try again.'), 'rose');
  } finally {
    if (snap.sessionId === state.snapshot?.sessionId) { noting = false; render(); }
  }
}

let clockSync = 0;
let endProcessing: EndProcessing = { kind: 'archive' };
let endSubmitting = false;
let discardBack: 'end' | 'quit' | 'retry' | null = null;

function endDestination(snap: AppSnapshot) {
  return snap.template?.cloud === false ? snap.localDestination : snap.llmDestination;
}

function renderEndDialog(snap: AppSnapshot): string {
  const zh = snap.settings.language === 'zh';
  const tr = (cn: string, en: string) => zh ? cn : en;
  const discard = state.endPrompt === 'discard';
  const retry = state.endPrompt === 'retry';
  const recap = endProcessing.kind === 'recap';
  const destination = endDestination(snap);
  const canRecap = snap.settings.saveAnswers && destination?.configured &&
    (!destination.isCloud || snap.settings.cloudDisclosureAccepted);
  const recapHint = !canRecap ? tr('当前模型或归档设置不支持生成纪要。','The current model or archive settings do not support recaps.')
    : destination.isCloud ? tr('本机归档后，用已授权的云端模型生成纪要。','After local archive, create a recap with your authorized cloud model.')
    : tr('本机归档后，用本地模型生成纪要。','After local archive, create a recap using your local model.');
  const title = discard ? tr('不保存就结束？','End without saving?') : tr('结束会议','End meeting');
  const subtitle = discard ? tr('请确认是否丢弃本场未保存的内容','Confirm whether to discard unsaved content')
    : state.endPrompt === 'quit' ? tr('退出前请选择会后处理方式','Choose what to do before quitting') : tr('选择会后处理方式','Choose what to do after the meeting');
  const submit = discard ? tr('不保存并结束','Discard and end') : endSubmitting ? tr('正在保存…','Saving…')
    : retry ? tr('重试保存','Retry save') : recap ? tr('保存并生成纪要','Save and generate recap') : tr('保存并结束','Save and end');
  const disabled = endSubmitting ? 'disabled' : '';
  return `<dialog id="meeting-end" class="ov-end-dialog" aria-labelledby="meeting-end-title" aria-describedby="meeting-end-description" data-session="${esc(snap.sessionId ?? '')}">
    <div class="ov-end-body"><header><span class="ov-end-icon">${ICON.fileText(17)}</span><div><h2 id="meeting-end-title">${title}</h2><p id="meeting-end-description">${subtitle}</p></div></header>
    ${discard ? `<p class="ov-end-callout notice-amber">${snap.template?.ephemeral ? tr('仅会中模式不会归档。结束后会清空本场内容。','Live-only meetings are not archived. Ending clears this meeting.') : tr('结束后不会保留本场未保存的内容。此操作无法撤销。','Unsaved content will be lost. This cannot be undone.')}</p>` : `
      <fieldset class="ov-end-options" ${disabled} ${retry ? 'disabled' : ''}><legend>${tr('保存到本机','Save on this Mac')}</legend>
        <label><input id="ov-end-archive" type="radio" name="ov-end-action" value="archive" ${recap ? '' : 'checked'}><span><strong>${tr('仅保存','Save only')}</strong><small>${tr('按当前隐私设置保留本场转写和问答。','Retain transcripts and answers according to your privacy settings.')}</small></span></label>
        <label><input id="ov-end-recap" type="radio" name="ov-end-action" value="recap" ${recap ? 'checked' : ''} ${canRecap ? '' : 'disabled'}><span><strong>${tr('保存并生成纪要','Save and generate recap')}</strong><small>${recapHint}${canRecap ? ' · ' + esc(destination.model) : ''}</small></span></label>
      </fieldset>
      <p class="ov-end-callout">${snap.keepingAudio ? tr('录音：本场已保留，随会议保存到本机。','Recording: saved on this Mac with the meeting.') : tr('录音：本场未保留，只保存已有内容。','No recording was kept. Existing content will be saved.')}</p>
      ${retry ? `<p class="ov-end-callout notice-rose" role="alert">${tr('保存失败。会议已暂停，内容仍在，可以重试。','Save failed. The meeting is paused and its content is available for retry.')}</p>` : ''}`}
      ${noteDraft.trim() ? `<p class="ov-end-callout notice-amber">${tr('未点「记录」的笔记草稿将丢失。','Unsubmitted note draft will be lost.')}</p>` : ''}
    </div><footer>
      ${!discard ? `<button type="button" class="btn btn-xs btn-ghost ov-end-discard" data-action="end-discard" ${disabled}>${tr('不保存…','Discard…')}</button>` : ''}
      <button type="button" class="btn btn-xs" data-action="end-cancel" ${disabled}>${discard && discardBack ? tr('返回保存选项','Back to save options') : tr('返回会议','Return to meeting')}</button>
      <button type="button" class="btn btn-xs ${discard ? 'btn-danger' : 'btn-primary'}" data-action="${discard ? 'end-confirm-discard' : 'end-save'}" ${disabled}>${submit}</button>
    </footer></dialog>`;
}
function elapsedTime(snap: AppSnapshot): string {
  const delta = snap.sessionPhase === 'active' ? performance.now() - clockSync : 0;
  const seconds = Math.floor(((snap.recordingElapsedMs ?? 0) + delta) / 1000);
  const parts = [Math.floor(seconds / 60) % 60, seconds % 60];
  if (seconds >= 3600) parts.unshift(Math.floor(seconds / 3600));
  return parts.map(n => String(n).padStart(2, '0')).join(':');
}

function render(): void {
  const snap = state.snapshot;
  if (!snap) return;
  applyVisualPrefs(snap);
  const d = getDict(snap.settings.language);
  const phase = snap.sessionPhase;
  const isActive = phase === 'active';
  const isPaused = phase === 'paused';
  const isSaving = phase === 'stopping';
  const isBusy = state.aiStatus === 'queued' || state.aiStatus === 'streaming';

  const tpl = snap.template;
  const zh = snap.settings.language === 'zh';
  const auto = pendingAutomatic?.sessionId === snap.sessionId ? pendingAutomatic : null;
  const automatic = !tpl?.manual && (auto?.enabled ?? snap.automaticAnswers);
  const trigger = automatic ? (zh ? '自动' : 'Auto') : (zh ? '手动' : 'Manual');
  const privacy = tpl?.ephemeral ? (zh ? '不留档' : 'Live only') :
    snap.keepingAudio ? (zh ? '保留录音' : 'Keeping audio') : '';
  const compactMode = [trigger,privacy].filter(Boolean).join(' · ');
  const hide = `<button class="btn-icon" data-action="hide-overlay" title="${esc(d.hideOverlayHint)}" aria-label="${esc(d.hideOverlayBtn)}">${ICON.eyeOff()}</button>`;
  const phaseHtml = `<span class="badge phase-tag ${isActive ? 'badge-emerald' : isPaused ? 'badge-amber' : ''}">${esc(isActive && tpl?.manual ? (zh ? '输入中' : 'Text') : d.ovPhase[phase])}${isActive || isPaused ? ` <time id="ov-timer">${elapsedTime(snap)}</time>` : ''}</span>`;
  if (snap.overlayMode === 'pill' || snap.clickThrough || state.endPrompt || state.pendingSnapshot || isSaving) voice.reset();
  if (snap.overlayMode === 'pill') {
    clearActiveSplit();
    root.innerHTML = `
      <div class="overlay-pill" data-drag-surface="1">
        <div class="overlay-left">
          <span class="logo-inline">${logoSvg(13)}</span>
          ${phaseHtml}
          ${tpl ? `<span class="live-mode" title="${esc(tpl.name)}">${compactMode}</span>` : ''}
          <span class="level-group" data-source="${visibleCaptureSource(tpl?.manual, tpl?.source, snap.settings.systemAudioMode)}">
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
                : isSaving ? '' : `<button class="btn btn-xs btn-primary" data-action="start" title="${esc(d.ovStart)}">${ICON.play(11)}</button>`
          }
          ${
            isActive || isPaused
              ? `<button class="btn btn-xs btn-danger" data-action="pill-end" title="${esc(d.ovEnd)}">${ICON.stop(11)}</button>`
              : ''
          }
          <button class="btn-icon" data-action="expand" title="${esc(d.ovExpand)}">${ICON.expand(13)}</button>
          ${hide}
        </div>
      </div>
    `;
    updateMetersInPlace();
    return;
  }

  const focused = document.activeElement;
  const restoreAnswerControl = ['ov-answer-language', 'ov-transcript-help', 'ov-auto-answer', 'ov-auto-context'].includes(focused?.id ?? '');
  const voiceFocus = focused instanceof HTMLButtonElement && focused.closest('.voice-slot') ? focused.classList[1] : null;
  const promptFocus = focused instanceof HTMLButtonElement && focused.closest('#meeting-end')
    ? focused.dataset.action : null;
  const editing = focused instanceof HTMLInputElement || focused instanceof HTMLTextAreaElement
    ? { id: focused.id, start: focused.selectionStart, end: focused.selectionEnd } : null;
  const prevTxPane = document.getElementById('ov-transcript');
  const prevTxScrollTop = prevTxPane ? prevTxPane.scrollTop : lastTxScrollTop;
  const prevAnsPane = document.getElementById('ov-answer-body');
  const prevAnsRestore = {
    key: lastAnswerViewKey,
    top: prevAnsPane ? prevAnsPane.scrollTop : lastAnswerScrollTop,
    pinned: prevAnsPane ? isNearBottom(prevAnsPane) : answerPinnedBottom,
  };
  const prevSplitFocused = document.activeElement?.id === 'ov-split';
  clearActiveSplit();
  const modeTag = tpl ? [tpl.name, trigger, tpl.cloud ? (zh ? '云端' : 'Cloud') : (zh ? '本地' : 'Local'), privacy].filter(Boolean).join(' · ') :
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
    : tpl ? '' : `<span class="badge">${esc(d.ovCtxNone)}</span>`;

  root.innerHTML = `
    <div class="overlay-shell">
      <header class="overlay-topbar" data-drag-surface="1">
        <div class="overlay-left">
          <span class="logo-inline">${logoSvg(13)}</span>
          ${phaseHtml}
          ${tpl ? `<span class="live-mode" title="${esc(tpl.name)}">${compactMode}</span>` : ''}
          <span class="level-group" data-source="${visibleCaptureSource(tpl?.manual, tpl?.source, snap.settings.systemAudioMode)}">
            <span class="level-item" title="${esc(d.ovMic)}"><span id="ov-mic-dot" class="level-dot ${dotClass(state.micStatus)}"></span><span>${esc(d.ovMic)}</span><span class="level-meter"><span id="ov-mic-fill" class="level-fill"></span></span></span>
            <span class="level-item" title="${esc(d.ovSys)}"><span id="ov-sys-dot" class="level-dot ${dotClass(state.sysStatus)}"></span><span>${esc(d.ovSys)}</span><span class="level-meter"><span id="ov-sys-fill" class="level-fill"></span></span></span>
          </span>
        </div>
        <div class="overlay-right">
          <span class="badge shield ${protClass}" role="img" aria-label="${esc(protLabel)}" title="${esc(protLabel)} · ${esc(snap.protection.caveat)}">${snap.protection.requested ? ICON.shield(13) : ICON.shieldOff(13)}</span>
          <button class="btn-icon ${snap.clickThrough ? 'is-active' : ''}" data-action="click-through" title="${esc(d.ovClickThrough)}">${ICON.cursor(13)}</button>
          <button class="btn-icon" data-action="prefs" title="${esc(d.ovSettings)}">${ICON.gear(13)}</button>
          <button class="btn-icon" data-action="collapse" title="${esc(d.ovCollapse)}">${ICON.minimize(13)}</button>
          ${hide}
        </div>
      </header>

      <div class="overlay-status-bar">
        <div class="row-wrap">
          ${
            isActive
              ? `<button class="btn btn-xs" data-action="pause">${ICON.pause(11)} ${esc(d.ovPause)}</button>`
              : isPaused
                ? `<button class="btn btn-xs btn-primary" data-action="resume">${ICON.play(11)} ${esc(d.ovResume)}</button>`
                : isSaving ? '' : `<button class="btn btn-xs btn-primary" data-action="start">${ICON.play(11)} ${esc(d.ovStart)}</button>`
          }
          ${
            isActive || isPaused
              ? `${tpl?.ephemeral ? '' : `<button class="btn btn-xs" data-action="save-now" title="${esc(d.ovSaveNow)}" aria-label="${esc(d.ovSaveNow)}">${ICON.archive(12)} <span>${esc(d.ovSaveNow)}</span></button>`}
                 <button class="btn btn-xs" data-action="ask-end">${ICON.stop(11)} ${esc(d.ovEnd)}</button>`
              : ''
          }
          ${isSaving
            ? `<span class="muted-small" role="status">${esc(d.ovFinalizing)}</span>`
            : `<button class="btn btn-xs" data-action="capture-snapshot" title="${esc(d.ovSnapAsk)}" aria-label="${esc(d.ovSnapAsk)}" ${state.snapshotCapturing ? 'disabled' : ''}>${ICON.screen(11)} <span>${esc(state.snapshotCapturing ? d.ovSnapCapturing : d.ovSnapAsk)}</span></button>${ctxChipHtml}`}
          ${isActive || isPaused ? `<button class="btn btn-xs" data-action="materials" ${snap.pendingSnapshotId || state.endPrompt ? 'disabled' : ''}>${zh ? '＋ 资料' : '+ Materials'}</button>` : ''}
        </div>
        <span class="muted-small meeting-mode" title="${esc(modeTag)}">${esc(modeTag)}</span>
      </div>

      ${
        state.notice && !state.endPrompt
          ? `<div class="end-confirm-bar overlay-notice ${state.noticeTone !== 'default' ? `is-${state.noticeTone}` : ''}">
              <span role="status">${esc(state.notice)}</span>
              <button class="btn btn-xs btn-ghost" data-action="dismiss-notice" aria-label="${esc(d.dismissNotice)}">×</button>
            </div>`
          : ''
      }

      ${state.endPrompt ? '' : renderSnapshotCard(d, isBusy)}

      <div class="overlay-split">
        <section id="ov-transcript" class="transcript-pane" aria-label="${esc(d.ovTranscriptLabel)}">
          <div class="tx-heading"><span>${esc(d.ovTranscriptLabel)}</span>
          ${(isActive || isPaused) && snap.localSpeech && !tpl?.manual ? `<button type="button" class="btn btn-xs" id="ov-speakers"
            aria-pressed="${snap.speakerMode}">${zh ? '区分发言人' : 'Speakers'} · ${snap.speakerMode ? zh ? '开' : 'On' : zh ? '关' : 'Off'}</button>` : ''}
          ${(isActive || isPaused) && !tpl?.manual ? `<button type="button" class="btn btn-xs" id="ov-captions" aria-haspopup="dialog"
            aria-pressed="${!!captionStream}" ${captionPending ? 'disabled' : ''}>
            ${zh ? '字幕翻译' : 'Caption translation'} · ${captionStream ? {auto:'中 ⇄ EN',chinese:'→ 中',english:'→ EN'}[captionStream.mode] : zh ? '关' : 'Off'} ▾</button>` : ''}</div>
          <div id="ov-transcript-rows" class="tx-rows"></div>
          <button type="button" id="ov-jump-latest" class="btn btn-xs btn-ghost tx-jump-latest" data-action="jump-latest"${state.txHiddenBelow && state.segments.length > 0 ? '' : ' hidden'}>${esc(d.ovJumpLatest)}</button>
        </section>
        <div
          id="ov-split"
          class="overlay-splitter"
          role="separator"
          tabindex="0"
          aria-orientation="horizontal"
          aria-controls="ov-transcript ov-answer-body"
          aria-label="${esc(d.ovSplitLabel)}"
          aria-valuemin="0"
          aria-valuemax="100"
          aria-valuenow="0"
        ></div>
        <div class="ov-answer-group">${isActive || isPaused ? `<div class="ov-answer-language-row"><span>${esc(d.ovAnswerLabel)}</span><label for="ov-answer-language">${zh ? '回答语言' : 'Answer language'}</label>
          <select id="ov-answer-language" class="input" ${pendingAnswerLanguage?.sessionId === snap.sessionId ? 'disabled' : ''}>
          ${([['',zh ? '自动' : 'Automatic'],['chinese',zh ? '中文' : 'Chinese'],['english',zh ? '英文' : 'English'],['bilingual',zh ? '中英双语' : 'English + Chinese']] as const).map(([value,label]) => `<option value="${value}" ${(pendingAnswerLanguage?.sessionId === snap.sessionId ? pendingAnswerLanguage?.language ?? '' : snap.answerLanguage ?? '') === value ? 'selected' : ''}>${label}</option>`).join('')}
          </select></div>${tpl?.manual ? '' : `<div class="ov-auto-row">
            <label><input type="checkbox" id="ov-auto-answer" ${automatic ? 'checked' : ''} ${auto ? 'disabled' : ''}>${zh ? '本场自动回答' : 'Automatic answers'}</label>
            <span class="ov-auto-status" role="status">${automatic ? (zh ? '自动回答已开启' : 'Auto answers on') : (zh ? '手动提问' : 'Manual questions')}</span>
            ${automatic ? `<label title="${zh ? '随自动提问发送最近最多 18 段转写。' : 'Send up to 18 recent transcript turns with automatic questions.'}"><input type="checkbox" id="ov-auto-context" ${(auto?.context ?? snap.automaticTranscript) ? 'checked' : ''} ${auto ? 'disabled' : ''}>${zh ? '自动回答附带最近转写' : 'Include recent transcript automatically'}</label>` : ''}
          </div>`}` : ''}
        <section id="ov-answer-body" class="answer-pane" aria-label="${esc(d.ovAnswerLabel)}" aria-live="polite"></section></div>
      </div>

      ${
        state.endPrompt
          ? renderEndDialog(snap)
          : snap.callEndId != null && (isActive || isPaused)
            ? `<div class="end-confirm-bar call-end" id="meeting-end" role="group" data-session="${esc(snap.sessionId ?? '')}" data-call="${snap.callEndId}">
                <span role="status"><strong>${zh ? '通话可能已结束' : 'The call may have ended'}</strong>
                  ${isPaused ? (zh ? '录音已暂停' : 'Recording paused') : (zh ? '录音仍在继续' : 'Recording continues')}</span>
                <div class="row-wrap">
                  <button class="btn btn-xs" data-action="call-keep">${isPaused ? (zh ? '保持暂停' : 'Stay paused') : (zh ? '继续录音' : 'Keep recording')}</button>
                  <button class="btn btn-xs btn-primary" data-action="call-finish">${tpl?.ephemeral ? (zh ? '返回会议' : 'Return to meeting') : esc(d.ovSaveEnd)}</button>
                </div>
              </div>`
          : ''
      }

      ${writingNote && (isActive || isPaused) ? `
      <form class="ask-bar note-bar" id="ov-note-form">
        <button type="button" class="btn btn-xs" id="ov-return-ask" aria-label="${zh?'返回 AI 提问':'Return to AI questions'}">‹ AI</button>
        <input id="ov-note" class="input" maxlength="1000" autocomplete="off" value="${esc(noteDraft)}"
          aria-label="${zh?'私人笔记，不发给 AI':'Private note, never sent to AI'}"
          placeholder="${tpl?.ephemeral ? (zh?'临时笔记 · 结束清除':'Note · live only') : (zh?'私人笔记 · 仅本机':'Private note · local')}">
        <button type="button" class="btn btn-sm" data-star title="${zh?'标记此刻':'Highlight now'} ⌘⌥B" aria-label="${zh?'星标此刻':'Highlight now'}">☆</button>
        <button type="submit" class="btn btn-sm btn-primary">${zh?'记录':'Add'}</button>
      </form>` : `
      <form class="ask-bar" id="ov-ask-form">
        ${isActive || isPaused ? `<button type="button" class="btn btn-xs" id="ov-write-note" title="${zh ? '私人笔记' : 'Private notes'} ⌘⌥N">${zh?'笔记':'Note'}${noteDraft?' •':''}</button>` : ''}
        <input id="ov-ask-input" class="input" type="text" ${isSaving ? 'disabled' : ''} autocomplete="off" value="${esc(state.questionDraft)}" aria-label="${esc(d.ovAskPlaceholder)}" placeholder="${esc(d.ovAskPlaceholder)}" />
        <span class="ov-transcript-option"><label class="checkbox-label">
          <input type="checkbox" id="ov-inc-tx" ${isSaving ? 'disabled' : ''} ${state.includeTranscript ? 'checked' : ''} />
          ${zh ? '附带最近转写' : 'Include recent transcript'}
        </label><span class="ov-transcript-help"><button type="button" id="ov-transcript-help" class="btn btn-xs" aria-label="${zh ? '了解附带最近转写' : 'About including recent transcript'}" aria-describedby="ov-transcript-tip" aria-expanded="false">?</button>
          <span id="ov-transcript-tip" role="tooltip">${zh ? '手动提问时，把最近最多 18 段转写和问题一起发给当前模型。默认关闭。' : 'Send up to 18 recent transcript turns with a manual question to the current model. Off by default.'}</span></span></span>
        ${
          isBusy
            ? `<button class="btn btn-sm btn-danger" type="button" data-action="stop-gen">${ICON.stop(11)} ${esc(d.ovStopGen)}</button>`
            : `<button class="btn btn-sm btn-primary" type="submit" ${isSaving ? 'disabled' : ''}>${ICON.sparkles(12)} ${esc(d.ovSend)}</button>`
        }
      </form>`}
    </div>
  `;

  document.getElementById('ov-speakers')?.addEventListener('click', async () => {
    if (!snap.sessionId) return;
    try {
      await api.liveSpeaker(snap.sessionId, !snap.speakerMode, null, null);
      if (!snap.speakerMode) {
        setNotice(zh
          ? '本地流式区分已开启。点击左侧可确认、重命名、拆分或合并；重叠片段保持未知。'
          : 'Local streaming diarization active. Click a label to confirm, rename, split, or merge. Overlaps stay unknown.');
      }
    } catch (err) {
      setNotice(err === 'unavailable'
        ? (zh ? '本机流式说话人模型不可用，普通转写不受影响。' : 'Local speaker diarization model unavailable. Ordinary transcription is unaffected.')
        : (zh ? '未能切换发言人区分。' : 'Could not switch speaker suggestions.'), 'amber');
    }
    if (snap.sessionId === state.snapshot?.sessionId) render();
  });
  document.getElementById('ov-captions')?.addEventListener('click', e => showCaptionOptions(e.currentTarget as HTMLElement, snap));
  for (const id of ['ov-auto-answer','ov-auto-context']) {
    document.getElementById(id)?.addEventListener('change', async () => {
      if (!snap.sessionId || snap.sessionId !== state.snapshot?.sessionId || pendingAutomatic) return;
      const enabled = document.querySelector<HTMLInputElement>('#ov-auto-answer')?.checked ?? false;
      const context = enabled && (document.querySelector<HTMLInputElement>('#ov-auto-context')?.checked ?? false);
      const request = { sessionId: snap.sessionId, enabled, context };
      pendingAutomatic = request;
      render();
      try {
        await api.setMeetingAutomaticAnswers(request.sessionId, enabled, context);
        if (state.snapshot?.sessionId === request.sessionId) {
          state.snapshot.automaticAnswers = enabled;
          state.snapshot.automaticTranscript = context;
        }
      } catch {
        if (state.snapshot?.sessionId === request.sessionId) setNotice(zh ? '未能更改自动回答，请重试。' : 'Could not change automatic answers. Try again.', 'amber');
      } finally {
        if (pendingAutomatic === request) pendingAutomatic = null;
        if (state.snapshot?.sessionId === request.sessionId) {
          const restore = document.activeElement === document.body;
          render();
          if (restore) document.getElementById(id)?.focus({preventScroll:true});
        }
      }
    });
  }
  const answerLanguage = document.querySelector<HTMLSelectElement>('#ov-answer-language');
  answerLanguage?.addEventListener('change', async () => {
    if (!snap.sessionId || snap.sessionId !== state.snapshot?.sessionId || pendingAnswerLanguage) return;
    const request = { sessionId: snap.sessionId, language: (answerLanguage.value || null) as MeetingAnswerLanguage | null };
    pendingAnswerLanguage = request;
    answerLanguage.disabled = true;
    try {
      await api.setMeetingAnswerLanguage(request.sessionId, request.language);
      if (state.snapshot?.sessionId === request.sessionId) state.snapshot.answerLanguage = request.language;
    } catch {
      if (state.snapshot?.sessionId === request.sessionId) setNotice(zh ? '未能切换回答语言，请重试。' : 'Could not change answer language. Try again.', 'amber');
    } finally {
      if (pendingAnswerLanguage === request) pendingAnswerLanguage = null;
      if (state.snapshot?.sessionId === request.sessionId) {
        const restore = document.activeElement === document.body || document.activeElement === answerLanguage;
        render();
        if (restore) document.getElementById('ov-answer-language')?.focus({preventScroll:true});
      }
    }
  });
  const help = document.getElementById('ov-transcript-help');
  help?.addEventListener('click', () => help.setAttribute('aria-expanded', String(help.getAttribute('aria-expanded') !== 'true')));
  help?.addEventListener('blur', () => help.setAttribute('aria-expanded', 'false'));
  help?.addEventListener('keydown', event => {
    if (event.key === 'Escape') document.getElementById('ov-inc-tx')?.focus();
  });
  if (restoreAnswerControl && focused?.id) document.getElementById(focused.id)?.focus({preventScroll:true});
  const splitEl = root.querySelector('.overlay-split') as HTMLElement | null;
  const splitterEl = document.getElementById('ov-split');
  const txPane = document.getElementById('ov-transcript');
  const ansPane = document.getElementById('ov-answer-body');
  if (splitEl && splitterEl && txPane && ansPane) {
    disposeSplit = bindSplit(splitEl, splitterEl, txPane, ansPane, d);
  }
  renderTranscriptRows(prevTxScrollTop);
  renderAnswerBody(prevAnsRestore);
  updateMetersInPlace();
  const endDialog = document.querySelector<HTMLDialogElement>('.ov-end-dialog');
  if (endDialog) {
    endDialog.addEventListener('cancel', event => { event.preventDefault(); closeEndPrompt(); });
    endDialog.addEventListener('change', event => {
      const radio = event.target as HTMLInputElement;
      if (radio.name !== 'ov-end-action') return;
      endProcessing = radio.value === 'recap' ? { kind: 'recap', destinationKey: endDestination(snap).key } : { kind: 'archive' };
      render();
    });
    endDialog.showModal();
    const selector = promptFocus ? `[data-action="${promptFocus}"]` : editing?.id?.startsWith('ov-end-') ? `#${editing.id}` : '[data-action="end-cancel"]';
    endDialog.querySelector<HTMLElement>(selector)?.focus({ preventScroll: true });
  }
  if (prevSplitFocused && splitterEl) {
    splitterEl.focus({ preventScroll: true });
  }

  if (editing?.id) {
    const field = document.getElementById(editing.id) as HTMLInputElement | HTMLTextAreaElement | null;
    field?.focus({ preventScroll: true });
    if (editing.start !== null && editing.end !== null) field?.setSelectionRange(editing.start, editing.end);
  }
  document.getElementById('ov-write-note')?.addEventListener('click', () => toggleNotes(true));
  document.getElementById('ov-return-ask')?.addEventListener('click', () => toggleNotes(false));
  const note = document.querySelector<HTMLInputElement>('#ov-note');
  if (note) {
    note.oninput = () => { noteDraft = note.value; };
    note.form!.onsubmit = e => { e.preventDefault(); void recordNote(false, note.value); };
    note.form!.querySelector<HTMLButtonElement>('[data-star]')!.onclick = () => void recordNote(true);
  }
  const incTx = document.querySelector<HTMLInputElement>('#ov-inc-tx');
  const snapTx = document.getElementById('snap-inc-tx') as HTMLInputElement | null;
  const syncTranscript = (checked: boolean) => {
    if (incTx) incTx.checked = checked;
    state.includeTranscript = checked;
    clearCues();
    onHintScopeChanged();
    renderAnswerBody();
    if (snapTx) snapTx.checked = checked;
    const scope = document.getElementById('snap-tx-scope');
    if (scope) scope.textContent = checked ? d.ovIncludeTx : d.ovNoTranscript;
  };
  incTx?.addEventListener('change', () => syncTranscript(incTx.checked));
  snapTx?.addEventListener('change', () => syncTranscript(snapTx.checked));
  const form = document.getElementById('ov-ask-form');
  form?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const input = document.getElementById('ov-ask-input') as HTMLInputElement | null;
    const question = input?.value.trim() ?? '';
    if (!question || isBusy || isSaving || state.pendingSnapshot || state.snapshot?.sessionId !== snap.sessionId) return;
    clearCues();
    hintViewOpen = false;
    state.questionDraft = '';
    if (input) input.value = '';
    state.streamingError = null;
    try {
      await api.askQuestion(question, state.includeTranscript, snap.questionScope);
    } catch (err) {
      if (snap.sessionId !== state.snapshot?.sessionId) return;
      if (!state.questionDraft) state.questionDraft = question;
      state.streamingError = String(err);
      state.aiStatus = 'failed';
      render();
    }
  });

  const askInput = document.getElementById('ov-ask-input') as HTMLInputElement | null;
  if (askInput) voice.bind(askInput, (cn, en) => zh ? cn : en);
  if (voiceFocus) root.querySelector<HTMLButtonElement>(`.voice-slot .${voiceFocus}`)?.focus({ preventScroll: true });
  askInput?.addEventListener('input', () => { state.questionDraft = askInput.value; });
  askInput?.addEventListener('keydown', (e) => {
    if (e.isComposing || e.keyCode === 229) return;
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
    if (e.isComposing || e.keyCode === 229) return;
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
      const sendBtn = document.getElementById('ov-snap-send-btn') as HTMLButtonElement | null;
      if (sendBtn && !sendBtn.disabled) {
        sendBtn.click();
      }
    }
  });
}

function showEndPrompt(prompt: 'end' | 'quit' | 'discard', sessionId: string | null | undefined): void {
  const snap = state.snapshot;
  if (!snap || !sessionId || sessionId !== snap.sessionId || !['active', 'paused'].includes(snap.sessionPhase)) return;
  document.querySelector<HTMLDialogElement>('.live-materials')?.close();
  if (endSubmitting) return;
  if (prompt === 'discard') discardBack = state.endPrompt === 'discard' ? null : state.endPrompt;
  else { endProcessing = { kind: 'archive' }; discardBack = null; }
  state.endPrompt = snap.template?.ephemeral ? 'discard' : prompt;
  render();
  root.querySelector<HTMLButtonElement>('.ov-end-dialog [data-action="end-cancel"]')?.focus();
}

function closeEndPrompt(): void {
  if (endSubmitting || !state.endPrompt) return;
  state.endPrompt = state.endPrompt === 'discard' ? discardBack : null;
  discardBack = null;
  render();
  root.querySelector<HTMLButtonElement>(state.endPrompt ? '[data-action="end-discard"]' : '[data-action="ask-end"]')?.focus();
}

document.addEventListener('keydown', (event) => {
  if (!event.isComposing && !state.endPrompt && !state.pendingSnapshot && !document.querySelector('dialog[open]') &&
      (document.getElementById('ov-write-note') || document.getElementById('ov-note'))) {
    if (event.metaKey && event.altKey && !event.repeat && ['KeyN','KeyB'].includes(event.code)) {
      event.preventDefault();
      if (event.code === 'KeyN') toggleNotes(true);
      else void recordNote(true);
      return;
    }
    if (writingNote && event.key === 'Escape') { event.preventDefault(); toggleNotes(false); return; }
  }
  if (event.key !== 'Escape' || event.isComposing || !state.endPrompt) return;
  event.preventDefault();
  closeEndPrompt();
});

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
  const sessionId = state.snapshot?.sessionId;
  const promptSession = target.closest<HTMLElement>('#meeting-end')?.dataset.session;
  if (promptSession && promptSession !== sessionId) return;
  try {
    switch (action) {
      case 'start':
        await api.chooseMeeting();
        break;
      case 'pause':
        await api.pauseSession();
        break;
      case 'resume':
        await api.resumeSession();
        break;
      case 'ask-end':
      case 'pill-end':
        if (action === 'pill-end') await api.setOverlayMode('expanded');
        showEndPrompt('end', sessionId);
        break;
      case 'end-cancel':
        closeEndPrompt();
        break;
      case 'call-keep':
      case 'call-finish': {
        const id = Number(target.closest<HTMLElement>('[data-call]')?.dataset.call);
        if (action === 'call-finish' && noteDraft.trim()) { showEndPrompt('end',promptSession); break; }
        if (promptSession && id === state.snapshot?.callEndId) await api.answerCallReminder(id, action === 'call-finish');
        break;
      }
      case 'end-save':
      case 'end-confirm-discard': {
        const save = action === 'end-save';
        if (!promptSession || !state.endPrompt || endSubmitting || save === (state.endPrompt === 'discard')) return;
        endSubmitting = true;
        render();
        try {
          const outcome = await api.endSession(save, promptSession, save ? endProcessing : null);
          if (state.snapshot?.sessionId !== promptSession) return;
          if (outcome) applyArchiveOutcomeNotice(outcome);
          state.endPrompt = outcome?.status === 'failed' ? 'retry' : null;
        } finally {
          endSubmitting = false;
          render();
          if (state.endPrompt === 'retry') root.querySelector<HTMLButtonElement>('[data-action="end-save"]')?.focus();
        }
        break;
      }
      case 'end-discard':
        showEndPrompt('discard', promptSession);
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
          if (preview.sessionId !== state.snapshot?.sessionId) return;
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
        previewSeq++;
        await api.discardPendingSnapshot();
        state.pendingSnapshot = null;
        state.pendingSnapshotFetchId = null;
        state.snapshotQuestionForId = null;
        state.snapshotError = null;
        render();
        break;
      case 'edit-question': {
        if (writingNote) toggleNotes(false);
        const answer = currentAnswer();
        const input = document.getElementById('ov-ask-input') as HTMLInputElement | null;
        if (input && answer) {
          if (!input.value) input.value = state.questionDraft = answer.question;
          input.focus();
        }
        break;
      }
      case 'send-snapshot': {
        const preview = state.pendingSnapshot;
        const q = state.snapshotQuestion.trim();
        if (!preview || !q || preview.sessionId !== state.snapshot?.sessionId || preview.destinationChanged || !preview.visionSupported) return;
        state.streamingError = null;
        try {
          await api.askSnapshotQuestion({
            snapshotId: preview.snapshotId,
            expectedDestinationKey: preview.destinationKey,
            question: q,
            includeTranscript: state.includeTranscript,
          });
          if (state.pendingSnapshot?.snapshotId !== preview.snapshotId) return;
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
      case 'hide-overlay':
        await api.hideOverlay();
        break;
      case 'materials':
        if (state.snapshot && await editMaterials(state.snapshot, () => state.snapshot)) {
          setNotice(state.snapshot.settings.language === 'zh' ? '本场资料已更新，将用于后续回答。' : 'Materials updated for future answers.', 'emerald');
          render();
        }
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
      case 'jump-latest': {
        state.autoScrollTx = true;
        state.txHiddenBelow = false;
        updateJumpLatestButton();
        const txPane = document.getElementById('ov-transcript');
        if (txPane) setScrollTopSafe(txPane, txPane.scrollHeight, 'tx');
        break;
      }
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
  window.setInterval(() => {
    if (state.snapshot?.sessionPhase !== 'active') return;
    const timer = document.getElementById('ov-timer');
    if (timer) timer.textContent = elapsedTime(state.snapshot);
  }, 1000);
  const snap = await api.getSnapshot();
  // The overlay may have reloaded while the native session stayed active.
  if (snap.sessionId && ['active', 'paused'].includes(snap.sessionPhase)) {
    await api.setLiveCaptions(snap.sessionId, null, '', snap.captionEpoch).catch(() => {});
  }
  syncFromSnapshot(snap);
  if (snap.pendingSnapshotId) {
    await loadPendingSnapshot();
  }
  render();

  await api.onMeetingQuit((sessionId) => showEndPrompt('quit', sessionId));

  await api.onSnapshot((next) => {
    syncMaterials(next);
    syncFromSnapshot(next);
    if (next.pendingSnapshotId && next.pendingSnapshotId !== state.pendingSnapshotFetchId) {
      loadPendingSnapshot().then(render);
    } else if (!next.pendingSnapshotId) {
      previewSeq++;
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
    if (state.snapshot?.sessionPhase !== 'active') return;
    if (levels.micLevel >= 0) {
      state.micLevel = levels.micLevel;
      state.micStatus = levels.micStatus;
    }
    if (levels.sysLevel >= 0) {
      state.sysLevel = levels.sysLevel;
      state.sysStatus = levels.sysStatus;
    }
    const code = levels.micError || levels.sysError;
    if (code) {
      const d = getDict(state.snapshot.settings.language);
      const labels: Record<string, string> = {
        sck_permission: d.sckPermission, sck_format: d.sckFormat, sck_failed: d.sckFailed,
        tap_unavailable: d.tapUnavailable,
        device_disconnected: d.audioDisconnected, input_format: d.audioInputFormat,
      };
      const input = levels.micError ? d.ovMic : d.ovSys;
      setNotice([input, labels[code] ?? d.audioInputFailed].join(' · '), 'rose');
      render();
    }
    updateMetersInPlace();
  });

  await api.onAudioNotice(() => {
    if (!state.snapshot) return;
    setNotice(getDict(state.snapshot.settings.language).ovSttFailure, 'amber');
    render();
  });

  await api.onLiveCaption(event => {
    if (state.snapshot?.sessionId !== event.sessionId || captionStream?.id !== event.streamId) return;
    const text = event.translation || (state.snapshot.settings.language === 'zh' ? '本段翻译不可用' : 'Translation unavailable');
    state.captions.set(event.segmentId, text);
    const line = document.getElementById('tx-' + event.segmentId);
    if (!line || line.querySelector('.tx-translation')) return;
    const sub = document.createElement('span');
    sub.className = 'tx-translation';
    sub.textContent = text;
    line.appendChild(sub);
    const pane = document.getElementById('ov-transcript');
    if (pane && state.autoScrollTx) setScrollTopSafe(pane, pane.scrollHeight, 'tx');
  });
  await api.onTranscriptSegment((seg, sessionId, hint, overlap) => {
    if (!sessionId || state.snapshot?.sessionId !== sessionId || state.segments.some(s => s.segmentId === seg.segmentId)) return;
    if (state.snapshot.speakerMode) {
      if (overlap) {
        state.snapshot.speakerOverlaps ??= [];
        if (!state.snapshot.speakerOverlaps.includes(seg.segmentId)) state.snapshot.speakerOverlaps.push(seg.segmentId);
        delete state.snapshot.speakerHints[seg.segmentId];
      } else if (hint) {
        state.snapshot.speakerHints[seg.segmentId] = hint;
      }
    }
    const last = state.segments.at(-1);
    const append = !last || Date.parse(seg.timestamp) >= Date.parse(last.timestamp);
    if (append) {
      state.segments.push(seg);
    } else {
      const index = state.segments.findIndex(s => Date.parse(s.timestamp) > Date.parse(seg.timestamp));
      state.segments.splice(index < 0 ? state.segments.length : index, 0, seg);
    }
    if (!state.autoScrollTx) {
      state.txHiddenBelow = true;
    }
    renderTranscriptRows(undefined, append);
    if (hintEnabled) scheduleHintRefresh();
  });

  await api.onAiState((payload) => {
    const currentSessionId = state.snapshot?.sessionId ?? null;
    if (payload.sessionId !== undefined && (payload.sessionId ?? null) !== currentSessionId) {
      return;
    }
    if (payload.status === 'queued') {
      clearCues();
      suspendHints();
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

function transcriptChoice(previous: AppSnapshot | null, next: AppSnapshot, checked: boolean): boolean {
  if (!previous || previous.sessionId !== next.sessionId ||
      previous.llmDestination.key !== next.llmDestination.key ||
      previous.template?.cloud !== next.template?.cloud) {
    return false;
  }
  return checked;
}

function syncFromSnapshot(snap: AppSnapshot): void {
  if (snap.sessionPhase === 'paused' && snap.retryEndId != null && snap.retryEndId !== state.snapshot?.retryEndId) {
    state.endPrompt = 'retry';
  } else if (snap.sessionPhase !== 'paused' && state.endPrompt === 'retry') {
    state.endPrompt = null;
  }
  clockSync = performance.now();
  const sessionChanged = state.snapshot?.sessionId !== snap.sessionId;
  if (sessionChanged) { pendingAutomatic = null; pendingAnswerLanguage = null; endProcessing = { kind: 'archive' }; discardBack = null; }
  if (sessionChanged || snap.sessionPhase !== state.snapshot?.sessionPhase || !snap.overlayVisible) voice.reset();
  if (sessionChanged || !['active','paused'].includes(snap.sessionPhase)) document.querySelector<HTMLDialogElement>('.speaker-menu')?.close();
  if (!['active','paused'].includes(snap.sessionPhase) || sessionChanged || snap.pendingSnapshotId ||
      snap.aiStatus==='queued' || snap.aiStatus==='streaming' ||
      JSON.stringify(state.snapshot?.questionScope)!==JSON.stringify(snap.questionScope)) clearCues();
  const prevScopeJson = JSON.stringify(state.snapshot?.questionScope);
  const prevIncludeTx = state.includeTranscript;
  if (sessionChanged || !['active', 'paused'].includes(snap.sessionPhase)) {
    ++captionSequence;
    captionPending = false;
    captionStream = null;
    state.captions.clear();
  }
  state.includeTranscript = transcriptChoice(state.snapshot, snap, state.includeTranscript);
  state.snapshot = snap;
  if (sessionChanged || !['active', 'paused'].includes(snap.sessionPhase)) {
    resetHints();
  } else if (snap.pendingSnapshotId || snap.aiStatus === 'queued' || snap.aiStatus === 'streaming') {
    suspendHints();
  } else if (prevScopeJson !== JSON.stringify(snap.questionScope) || prevIncludeTx !== state.includeTranscript) {
    onHintScopeChanged();
  }
  state.micStatus = snap.micStatus;
  state.sysStatus = snap.sysStatus;
  state.segments = snap.segments;
  if (snap.sessionPhase === 'stopping') {
    state.sysStatus = 'unavailable';
    state.micStatus = 'unavailable';
    state.sysLevel = 0;
    state.micLevel = 0;

    if (!endSubmitting) state.endPrompt = null;
    state.activeRequestId = null;
    state.aiStatus = 'idle';
    state.streamingText = '';
    state.streamingError = null;
  }
  if (sessionChanged) {
    previewSeq++;
    writingNote = noting = false;
    noteDraft = '';
    state.questionDraft = '';
    state.notice = null;
    state.snapshotError = null;
    state.pendingSnapshot = null;
    state.pendingSnapshotFetchId = null;
    state.snapshotQuestion = '';
    state.snapshotQuestionForId = null;
    state.answers = snap.answers;
    state.activeAnswerIdx = snap.answers.length - 1;
    state.activeRequestId = snap.activeRequestId;
    state.aiStatus = snap.aiStatus;
    state.streamingText = '';
    state.streamingError = null;
    state.endPrompt = null;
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
  clearActiveSplit();
  root.innerHTML = `<div class="overlay-shell"><div class="answer-pane">${esc(String(err))}</div></div>`;
});
