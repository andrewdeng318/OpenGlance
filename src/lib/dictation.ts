import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { ICON } from './icons';

type Translate = (zh: string, en: string) => string;
interface Take {
  id: string;
  draft: string;
  from: number;
  to: number;
  phase: 'opening' | 'listening' | 'processing';
  shared: boolean;
  start: number;
  expired: boolean;
}

// Keep a single controller across overlay re-renders. Project panels own theirs
// only as long as the original panel is mounted.
export function questionVoice() {
  let input: HTMLInputElement;
  let tr: Translate;
  let take: Take | undefined;
  let error = '';
  let timer = 0;
  let unlisten: UnlistenFn | undefined;
  let scope: Node = document;
  let observer: MutationObserver | undefined;
  const slot = document.createElement('span');
  slot.className = 'voice-slot';
  const message = document.createElement('span');
  message.className = 'voice-error';
  message.setAttribute('role', 'status');

  const release = (id: string) => void invoke('cancel_dictation', { id }).catch(() => {});
  function reset() {
    const old = take;
    take = undefined;
    error = '';
    clearInterval(timer);
    unlisten?.();
    unlisten = undefined;
    observer?.disconnect();
    document.removeEventListener('keydown', key, true);
    scope.removeEventListener('focusin', focus, true);
    document.removeEventListener('visibilitychange', hidden);
    if (old) release(old.id);
    if (input?.isConnected) paint();
  }

  function current(job: Take) {
    if (take !== job) return false;
    if (!input.isConnected || input.disabled || input.value !== job.draft || !slot.isConnected) {
      reset();
      return false;
    }
    return true;
  }

  function cancel() {
    const old = take;
    reset();
    if (old && input.isConnected && input.value === old.draft) {
      input.focus();
      input.setSelectionRange(old.from, old.to);
    }
  }
  function key(e: KeyboardEvent) {
    if (e.key !== 'Escape' || e.isComposing) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    cancel();
  }
  function focus(e: Event) {
    const field = e.composedPath()[0];
    if (field instanceof HTMLElement && field.matches('input,textarea,select,[contenteditable=true]') && field !== input) reset();
  }
  function hidden() { if (document.hidden) reset(); }

  function failed(job: Take, reason: unknown) {
    if (!current(job)) return;
    cancel();
    switch (reason) {
      case 'permission': error = tr('请先在系统设置允许麦克风访问。','Allow microphone access in System Settings.'); break;
      case 'busy': error = tr('请先结束另一处听写。','Finish the other dictation first.'); break;
      case 'unavailable': error = tr('请检查麦克风和系统访问权限。','Check the microphone and system access.'); break;
      case 'empty': error = tr('没听到语音，草稿已保留。','No speech detected. Draft preserved.'); break;
      case 'cancelled': error = tr('听写已中断，草稿已保留。','Dictation interrupted. Draft preserved.'); break;
      case 'length': error = tr('超出字数限制，请分段听写。','Too long. Dictate a shorter question.'); break;
      default: error = tr('请检查本机语音服务，草稿已保留。','Check local speech settings. Draft preserved.');
    }
    paint();
  }

  async function stop(job: Take) {
    if (!current(job) || job.phase !== 'listening') return;
    job.phase = 'processing';
    clearInterval(timer);
    paint(true);
    try {
      const text = (await invoke<string>('stop_dictation', { id: job.id })).replace(/[\r\n]+/g, ' ').trim();
      if (!current(job)) return;
      if (!text) return failed(job, 'empty');
      const claimedAt = Date.now();
      const visible = await invoke<boolean>('claim_dictation', { id: job.id });
      if (!current(job)) return;
      if (!visible || document.hidden || Math.abs(Date.now() - claimedAt) >= 500) return reset();
      if (input.maxLength >= 0 && job.draft.length + text.length - (job.to - job.from) > input.maxLength) {
        return failed(job, 'length');
      }
      input.setRangeText(text, job.from, job.to, 'end');
      reset();
      input.dispatchEvent(new Event('input', { bubbles: true }));
      input.focus();
    } catch (err) { failed(job, err); }
  }

  async function start() {
    if (take || input.disabled || !input.isConnected) return;
    const job: Take = {
      id: crypto.randomUUID(), draft: input.value, from: input.selectionStart ?? input.value.length,
      to: input.selectionEnd ?? input.value.length, phase: 'opening', shared: false, start: 0, expired: false,
    };
    take = job;
    error = '';
    paint(true);
    document.addEventListener('keydown', key, true);
    scope = input.getRootNode();
    scope.addEventListener('focusin', focus, true);
    document.addEventListener('visibilitychange', hidden);
    observer = new MutationObserver(() => current(job));
    observer.observe(scope, { childList: true, subtree: true });
    try {
      const off = await listen<['reset' | 'limit', string | null]>('dictation-control', e => {
        if (take !== job) return;
        if (e.payload[0] === 'reset') return reset();
        if (e.payload[1] !== job.id) return;
        job.expired = true;
        void stop(job);
      });
      if (!current(job)) return off();
      unlisten = off;
      await invoke('reserve_dictation', { id: job.id });
      if (!current(job)) return release(job.id);
      job.start = performance.now();
      job.shared = await invoke<boolean>('start_dictation', { id: job.id });
      if (!current(job)) return release(job.id);
      job.phase = 'listening';
      if (job.expired || performance.now() - job.start >= 30000) return void stop(job);
      paint(true);
      timer = window.setInterval(() => {
        if (!current(job)) return;
        const seconds = Math.floor((performance.now() - job.start) / 1000);
        if (seconds >= 30) return void stop(job);
        const clock = slot.querySelector('time');
        if (clock) clock.textContent = seconds + '/30s';
      }, 500);
    } catch (err) { failed(job, err); }
  }

  function paint(moveFocus = false) {
    const job = take;
    const row = input.parentElement!;
    row.classList.toggle('voice-active', !!job);
    row.classList.toggle('voice-failed', !!error);
    message.textContent = error;
    if (!job) {
      const label = tr('本机听写 · 最长 30 秒 · 不自动发送','Dictate locally · Up to 30s · Review before sending');
      slot.innerHTML = `<button type="button" class="btn voice-mic" title="${label}" aria-label="${label}">${ICON.mic(15)}</button>`;
      slot.querySelector('button')!.onclick = start;
      return;
    }
    const listening = job.phase === 'listening';
    const status = listening ? tr('听写中','Listening') :
      job.phase === 'opening' ? tr('准备麦克风…','Opening microphone…') : tr('正在本机转写…','Transcribing locally…');
    slot.innerHTML = `<span role="status">${listening ? '● ' : ''}${job.shared && listening ? tr('会议中 · ','In call · ') : ''}${status}</span>
      ${listening ? `<time>${Math.floor((performance.now()-job.start)/1000)}/30s</time>
      <button class="btn voice-stop" type="button">${tr('停止','Stop')}</button>` : ''}
      <button class="btn voice-cancel" type="button" title="Esc">${tr('取消','Cancel')}</button>`;
    const finish = slot.querySelector<HTMLButtonElement>('.voice-stop');
    if (finish) finish.onclick = () => void stop(job);
    slot.querySelector<HTMLButtonElement>('.voice-cancel')!.onclick = cancel;
    if (moveFocus) slot.querySelector('button')!.focus({ preventScroll: true });
  }

  function bind(field: HTMLInputElement, translate: Translate) {
    input = field;
    tr = translate;
    input.after(slot);
    input.parentElement!.append(message);
    input.addEventListener('input', () => { if (error || take) reset(); });
    input.form?.addEventListener('submit', e => {
      if (take) { e.preventDefault(); e.stopImmediatePropagation(); }
    }, true);
    paint();
  }
  return { bind, reset };
}
