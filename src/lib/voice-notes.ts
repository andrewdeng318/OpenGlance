import { invoke } from '@tauri-apps/api/core';
import { api } from './api';
import { esc } from './dom';
import { seriesApi } from './series-api';

interface Destination { model: string; endpoint: string; label: string }
interface VoiceStatus {
  phase: 'idle' | 'recording' | 'paused' | 'transcribing' | 'review' | string;
  id: string | null;
  elapsedMs: number;
  createdAt: string | null;
  destination: string;
  transcript: string | null;
  error: string | null;
  limited: boolean;
}
interface NoteDetail {
  id: string;
  title: string;
  createdAt: string;
  durationMs: number;
  transcript: string;
  project: string | null;
  audio: boolean;
  attached: boolean;
}
interface NoteHit extends Omit<NoteDetail, 'transcript'> { excerpt: string }

const clipMs = 15000;
let opening = false;

function clock(ms: number) {
  const total = Math.max(0, Math.round(ms / 1000));
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`;
}

function seconds(ms: number) {
  return (ms / 1000).toFixed(3).replace(/\.?0+$/, '');
}

function parseSeconds(value: string) {
  const text = value.trim();
  if (!/^\d{1,4}(\.\d{1,3})?$/.test(text)) return null;
  const ms = Math.round(Number(text) * 1000);
  return ms > 0 && ms <= 600000 ? ms : null;
}

function localStamp(iso: string) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function isoFromLocal(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}

function cause(err: unknown) {
  return typeof err === 'string' ? err : err instanceof Error ? err.message : String(err);
}

export async function openVoiceNotes() {
  if (opening || document.querySelector('.note-dialog')) return;
  opening = true;
  try {
    await mountVoiceNotes();
  } finally {
    opening = false;
  }
}

async function mountVoiceNotes() {
  const [snap, book] = await Promise.all([api.getSnapshot(), seriesApi.book()]);
  const tr = (zh: string, en: string) => snap.settings.language === 'zh' ? zh : en;
  const dialog = document.createElement('dialog');
  dialog.className = 'note-dialog';
  const projects = Object.entries(book.series)
    .map(([id, name]) => `<option value="${esc(id)}">${esc(name)}</option>`)
    .join('');
  dialog.innerHTML = `<div class="note-head"><h2 id="note-title">${tr('语音笔记', 'Voice note')}</h2>
      <button type="button" class="btn btn-ghost btn-sm" id="close">${tr('关闭', 'Close')}</button></div>
    <p class="field-desc">${tr('只用麦克风。不会开始会议、系统音频或自动回答。保存的录音只留在这台 Mac，不进入镜像、导出或代理访问。', 'Microphone only. This does not start a meeting, system audio, or an automatic answer. Saved audio stays on this Mac and is excluded from mirrors, exports, and agent access.')}</p>
    <p class="field-desc">${tr('开始录音后，语音才会发往下面这个本机服务。不会改用云端语音。', 'Recording sends speech only to the local service below. It never switches to a cloud speech service.')}</p>
    <p><bdi id="destination"></bdi></p>
    <div class="note-actions">
      <button type="button" class="btn btn-primary btn-sm" id="record">${tr('录音', 'Record')}</button>
      <button type="button" class="btn btn-sm" id="pause" hidden>${tr('暂停', 'Pause')}</button>
      <button type="button" class="btn btn-sm" id="resume" hidden>${tr('继续', 'Resume')}</button>
      <button type="button" class="btn btn-sm" id="stop" hidden>${tr('停止', 'Stop')}</button>
      <button type="button" class="btn btn-ghost btn-sm" id="cancel" hidden>${tr('取消', 'Cancel')}</button>
      <time id="clock">00:00</time>
      <span id="phase-label"></span>
    </div>
    <p role="status" id="message"></p>
    <form id="editor" hidden>
      <label class="field">${tr('标题', 'Title')}<input class="input" id="title" maxlength="120" required></label>
      <div class="note-actions">
        <label class="field">${tr('日期', 'Date')}<input class="input" id="when" type="datetime-local" required></label>
        <label class="field">${tr('时长（秒）', 'Duration (seconds)')}<input class="input" id="duration" inputmode="decimal" required></label>
      </div>
      <label class="field">${tr('转写', 'Transcript')}<textarea class="textarea" id="transcript" required></textarea></label>
      <label class="field">${tr('项目（可选）', 'Project (optional)')}<select class="select" id="project"><option value="">${tr('不放入项目', 'No project')}</option>${projects}</select></label>
      <div class="note-actions">
        <button type="button" class="btn btn-primary btn-sm" id="save-text">${tr('只保存文字', 'Save text')}</button>
        <button type="button" class="btn btn-sm" id="save-audio">${tr('保存并保留录音', 'Save and keep audio')}</button>
        <button type="button" class="btn btn-sm" id="update" hidden>${tr('保存修改', 'Save changes')}</button>
        <button type="button" class="btn btn-sm" id="retry" hidden>${tr('重试转写', 'Retry transcription')}</button>
        <button type="button" class="btn btn-ghost btn-sm" id="discard" hidden>${tr('丢弃', 'Discard')}</button>
        <button type="button" class="btn btn-sm" id="attach" hidden>${tr('附加文字到项目', 'Attach text to project')}</button>
      </div>
    </form>
    <div class="note-player" id="player" hidden>
      <button type="button" class="btn btn-sm" id="play">${tr('播放', 'Play')}</button>
      <input id="seek" type="range" min="0" value="0" step="1" aria-label="${tr('录音进度', 'Seek recording')}">
      <time id="play-clock">00:00</time>
      <button type="button" class="btn btn-ghost btn-sm" id="remove-audio">${tr('移除录音', 'Remove audio')}</button>
      <button type="button" class="btn btn-danger btn-sm" id="delete">${tr('删除笔记', 'Delete note')}</button>
    </div>
    <div id="confirm" hidden>
      <p id="confirm-copy"></p>
      <div class="note-actions"><button type="button" class="btn btn-sm" id="confirm-no">${tr('返回', 'Back')}</button>
        <button type="button" class="btn btn-danger btn-sm" id="confirm-yes">${tr('确认', 'Confirm')}</button></div>
    </div>
    <label class="field">${tr('搜索标题或正文', 'Search title or text')}<input class="input" id="query" type="search"></label>
    <div id="results" class="note-results"></div>`;
  const pick = <T extends HTMLElement>(id: string) => dialog.querySelector<T>('#' + id)!;
  const message = pick('message');
  const editor = pick<HTMLFormElement>('editor');
  const player = pick('player');
  const confirm = pick('confirm');
  const title = pick<HTMLInputElement>('title');
  const when = pick<HTMLInputElement>('when');
  const duration = pick<HTMLInputElement>('duration');
  const transcript = pick<HTMLTextAreaElement>('transcript');
  const project = pick<HTMLSelectElement>('project');
  const seek = pick<HTMLInputElement>('seek');
  let shown = '';
  let take: VoiceStatus | null = null;
  let note: NoteDetail | null = null;
  let filled = false;
  let timer = 0;
  let position = 0;
  let audio: AudioContext | undefined;
  let playToken = 0;
  let pending: 'audio' | 'delete' | 'close' | null = null;
  let busy = false;
  let frame = 0;
  let origin = 0;
  let originAt = 0;
  const say = (text: string) => { message.textContent = text; };
  const explain = (code: string | null) => {
    switch (code) {
      case null: case '': return '';
      case 'mic_start': return tr('录音未开始。请检查所选麦克风和系统访问权限。', 'Recording did not start. Check the selected microphone and system access.');
      case 'permission': return tr('请先允许麦克风访问。这一条还没开始。', 'Allow microphone access first. Nothing was recorded.');
      case 'busy': return tr('请先结束会议或其他录音。', 'Finish the meeting or the other recording first.');
      case 'destination': return tr('本机语音服务不可用或已变化。请核对上面的地址后再录音。', 'The local speech service is unavailable or changed. Check the address above before recording.');
      case 'unavailable': return tr('麦克风中断了。这一条还在，可以重试转写或丢弃。', 'The microphone stopped. This take is kept for retry or discard.');
      case 'empty': return tr('没有听到语音。这一条还在，可以重试或丢弃。', 'No speech detected. This take is kept for retry or discard.');
      case 'transcription': return tr('转写失败。这一条还在，可以重试或丢弃。', 'Transcription failed. This take is kept for retry or discard.');
      case 'disabled': return tr('归档设置关闭了保存转写，所以这条不能保存。', 'Transcript saving is off in Archive, so this note cannot be saved.');
      case 'duration': return tr('保留录音时，时长必须与录音一致。', 'While audio is kept, the duration has to match the recording.');
      case 'project': return tr('所选项目已不存在。', 'That project is no longer available.');
      default: return tr('没有完成。这一条仍可重试或丢弃。', 'That did not finish. You can retry or discard this take.');
    }
  };

  function stopPlay() {
    playToken += 1;
    cancelAnimationFrame(frame);
    audio?.close().catch(() => {});
    audio = undefined;
    pick('play').textContent = tr('播放', 'Play');
  }

  function paint(at: number) {
    if (!note) return;
    seek.value = String(Math.min(note.durationMs, Math.max(0, Math.round(at))));
    pick<HTMLTimeElement>('play-clock').textContent = `${clock(at)} / ${clock(note.durationMs)}`;
  }

  function follow(token: number, ctx: AudioContext) {
    const step = () => {
      if (token !== playToken || !note) return;
      paint(Math.min(note.durationMs, originAt + (ctx.currentTime - origin) * 1000));
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
  }

  function showLive(next: VoiceStatus) {
    const recording = next.phase === 'recording';
    const paused = next.phase === 'paused';
    const working = next.phase === 'transcribing';
    pick('record').hidden = recording || paused || working || next.phase === 'review';
    pick('pause').hidden = !recording;
    pick('resume').hidden = !paused;
    pick('stop').hidden = !(recording || paused);
    pick('cancel').hidden = next.phase === 'idle' || next.phase === 'review';
    pick<HTMLTimeElement>('clock').textContent = clock(next.elapsedMs);
    pick('phase-label').textContent = recording ? tr('录音中', 'Recording') : paused ? tr('已暂停', 'Paused') : working ? tr('转写中', 'Transcribing') : '';
    if (next.limited) say(tr('已到 10 分钟，录音已停止增长。', 'The 10-minute limit is reached. The recording is no longer growing.'));
    else if (recording) say(tr('正在录音。只用麦克风。', 'Recording. Microphone only.'));
    else if (paused) say(tr('已暂停。录音还在。', 'Paused. This take is kept.'));
    else if (working) say(tr('正在转写…', 'Transcribing…'));
  }

  function fill(next: { title?: string; createdAt: string | null; durationMs: number; transcript: string; project: string | null }) {
    title.value = next.title?.trim() || next.transcript.split('\n')[0]?.slice(0, 80) || tr('语音笔记', 'Voice note');
    when.value = localStamp(next.createdAt || new Date().toISOString());
    duration.value = seconds(next.durationMs);
    transcript.value = next.transcript;
    project.value = next.project || '';
    filled = true;
  }

  function showDraft(next: VoiceStatus) {
    editor.hidden = false;
    player.hidden = true;
    if (!filled) fill({ createdAt: next.createdAt, durationMs: next.elapsedMs, transcript: next.transcript || '', project: null });
    const ready = Boolean(next.transcript) && snap.settings.saveTranscripts;
    pick('save-text').hidden = !ready;
    pick('save-audio').hidden = !ready;
    pick('update').hidden = true;
    pick('attach').hidden = true;
    pick('retry').hidden = !next.error;
    pick('discard').hidden = false;
    showLive({ ...next, phase: 'review' });
    if (next.error) say(explain(next.error));
    else if (!snap.settings.saveTranscripts) say(explain('disabled'));
    else say(tr('请核对文字后再保存。', 'Review the text before saving.'));
  }

  function savedMatches() {
    if (!note) return false;
    return title.value === note.title
      && transcript.value === note.transcript
      && (project.value || null) === note.project
      && when.value === localStamp(note.createdAt)
      && parseSeconds(duration.value) === note.durationMs;
  }

  function showSaved(saved: NoteDetail, notice?: string) {
    note = saved;
    take = null;
    editor.hidden = false;
    fill(saved);
    pick('save-text').hidden = true;
    pick('save-audio').hidden = true;
    pick('update').hidden = !snap.settings.saveTranscripts;
    pick('retry').hidden = true;
    pick('discard').hidden = true;
    pick('attach').hidden = false;
    pick('record').hidden = false;
    pick('pause').hidden = true;
    pick('resume').hidden = true;
    pick('stop').hidden = true;
    pick('cancel').hidden = true;
    player.hidden = false;
    pick('play').hidden = !saved.audio;
    seek.hidden = !saved.audio;
    seek.max = String(saved.durationMs);
    pick<HTMLTimeElement>('play-clock').textContent = `${clock(position)} / ${clock(saved.durationMs)}`;
    pick('remove-audio').hidden = !saved.audio;
    say(notice ?? (saved.attached
      ? tr('已附加到所选项目。录音和简报都没有改动。', 'Attached to the selected project. Audio and the brief were not changed.')
      : tr('笔记已保存。附加会只复制已核对的文字。', 'Note saved. Attach copies the reviewed text only.')));
  }

  async function search() {
    const hits = await invoke<NoteHit[]>('voice_note_search', { input: { query: pick<HTMLInputElement>('query').value, project: null } });
    pick('results').innerHTML = hits.map(hit => `<button type="button" class="btn note-hit" data-id="${esc(hit.id)}">${esc(hit.title)} · ${clock(hit.durationMs)}${hit.audio ? ' · ' + tr('有录音', 'audio') : ''}${hit.attached ? ' · ' + tr('已附加', 'attached') : ''}<br>${esc(hit.excerpt)}</button>`).join('')
      || `<p class="field-desc">${tr('没有匹配的笔记。', 'No matching notes.')}</p>`;
  }

  async function refresh() {
    const next = await invoke<VoiceStatus>('voice_note_status');
    take = next.phase === 'idle' ? null : next;
    if (next.phase === 'recording' || next.phase === 'paused' || next.phase === 'transcribing') showLive(next);
    else if (next.phase === 'review') {
      window.clearInterval(timer);
      showDraft(next);
    }
    else if (!note) {
      pick('record').hidden = false;
      pick('pause').hidden = true;
      pick('resume').hidden = true;
      pick('stop').hidden = true;
      pick('cancel').hidden = true;
    }
    return next;
  }

  function watch() {
    window.clearInterval(timer);
    timer = window.setInterval(() => { void refresh().catch(err => say(explain(cause(err)))); }, 250);
  }

  async function play() {
    if (!note?.audio) return;
    if (audio) { stopPlay(); return; }
    const token = ++playToken;
    const ctx = audio = new AudioContext();
    pick('play').textContent = tr('暂停', 'Pause');
    let offset = Math.min(position, note.durationMs);
    let ticking = false;
    const pump = async () => {
      if (token !== playToken || !note || offset >= note.durationMs) {
        if (token === playToken) stopPlay();
        return;
      }
      const at = offset;
      offset += clipMs;
      const data = await invoke<ArrayBuffer>('voice_note_clip', { id: note.id, offset: at });
      if (token !== playToken) return;
      const buffer = await ctx.decodeAudioData(data.slice(0));
      const node = ctx.createBufferSource();
      node.buffer = buffer;
      node.connect(ctx.destination);
      node.onended = () => { position = Math.min(note?.durationMs || at, at + Math.round(buffer.duration * 1000)); void pump(); };
      node.start();
      origin = ctx.currentTime;
      originAt = at;
      position = at;
      paint(at);
      if (!ticking) {
        ticking = true;
        follow(token, ctx);
      }
    };
    await pump();
  }

  async function save(keepAudio: boolean) {
    const createdAt = isoFromLocal(when.value);
    const durationMs = parseSeconds(duration.value);
    if (!createdAt || !durationMs) { say(tr('请检查日期和时长。', 'Check the date and duration.')); return; }
    const saved = await invoke<NoteDetail>('voice_note_save', { input: {
      title: title.value, createdAt, durationMs, transcript: transcript.value, keepAudio, project: project.value || null,
    } });
    position = 0;
    showSaved(saved);
    await search();
  }

  function finish() {
    window.clearInterval(timer);
    cancelAnimationFrame(frame);
    stopPlay();
    dialog.close();
    dialog.remove();
  }

  function requestClose() {
    if (pending === 'close') return;
    if (take) { ask('close'); return; }
    finish();
  }

  dialog.addEventListener('cancel', event => { event.preventDefault(); requestClose(); });
  dialog.addEventListener('close', () => dialog.remove());
  pick('close').onclick = () => requestClose();
  pick('record').onclick = async () => {
    if (busy || take) return;
    try {
      const destination = await invoke<Destination>('voice_note_destination');
      if (destination.label !== shown) {
        shown = destination.label;
        pick('destination').textContent = shown;
        say(explain('destination'));
        return;
      }
      take = await invoke<VoiceStatus>('voice_note_start', { expected: shown });
      note = null;
      filled = false;
      editor.hidden = true;
      player.hidden = true;
      stopPlay();
      showLive(take);
      watch();
    } catch (err) {
      if (cause(err) === 'permission') {
        const report = await api.requestMicPermission().catch(() => null);
        if (report?.microphone === 'granted') {
          say(tr('麦克风已允许。请再按一次录音。', 'Microphone allowed. Press Record again.'));
          return;
        }
      }
      say(explain(cause(err)));
    }
  };
  pick('pause').onclick = async () => {
    try {
      const next = await invoke<VoiceStatus>('voice_note_pause');
      take = next;
      showLive(next);
    } catch (err) { say(explain(cause(err))); }
  };
  pick('resume').onclick = async () => {
    try {
      const next = await invoke<VoiceStatus>('voice_note_resume');
      take = next;
      showLive(next);
    } catch (err) { say(explain(cause(err))); }
  };
  pick('stop').onclick = async () => {
    if (busy) return;
    busy = true;
    pick<HTMLButtonElement>('stop').disabled = true;
    window.clearInterval(timer);
    say(tr('正在转写…', 'Transcribing…'));
    try {
      const next = await invoke<VoiceStatus>('voice_note_stop');
      take = next;
      filled = false;
      showDraft(next);
    } catch (err) {
      if (cause(err) !== 'cancelled') {
        say(explain(cause(err)));
        watch();
      }
    } finally {
      busy = false;
      pick<HTMLButtonElement>('stop').disabled = false;
    }
  };
  pick('cancel').onclick = pick('discard').onclick = async () => {
    try {
      await invoke('voice_note_discard');
      take = null;
      filled = false;
      editor.hidden = true;
      stopPlay();
      await refresh();
      say(tr('已丢弃这一条。', 'This take was discarded.'));
    } catch (err) { say(explain(cause(err))); }
  };
  pick('retry').onclick = async () => {
    if (busy) return;
    busy = true;
    pick<HTMLButtonElement>('retry').disabled = true;
    say(tr('正在重试转写…', 'Retrying transcription…'));
    try {
      const next = await invoke<VoiceStatus>('voice_note_retry');
      take = next;
      filled = false;
      showDraft(next);
    } catch (err) {
      if (cause(err) !== 'cancelled') say(explain(cause(err)));
    } finally {
      busy = false;
      pick<HTMLButtonElement>('retry').disabled = false;
    }
  };
  pick('save-text').onclick = () => void save(false).catch(err => say(explain(cause(err))));
  pick('save-audio').onclick = () => void save(true).catch(err => say(explain(cause(err))));
  pick('update').onclick = async () => {
    if (!note) return;
    const createdAt = isoFromLocal(when.value);
    const durationMs = parseSeconds(duration.value);
    if (!createdAt || !durationMs) { say(tr('请检查日期和时长。', 'Check the date and duration.')); return; }
    try {
      showSaved(await invoke<NoteDetail>('voice_note_update', { input: {
        id: note.id, title: title.value, createdAt, durationMs, transcript: transcript.value, project: project.value || null,
      } }));
      await search();
    } catch (err) { say(explain(cause(err))); }
  };
  pick('attach').onclick = async () => {
    if (!note || busy) return;
    if (!savedMatches()) {
      say(tr('先保存修改，再附加已保存的文字。', 'Save your edits before attaching the saved text.'));
      return;
    }
    if (!note.project) { say(tr('先选择一个项目并保存，再附加文字。', 'Choose a project and save before attaching the text.')); return; }
    try {
      showSaved(await invoke<NoteDetail>('voice_note_attach', { id: note.id }));
      await search();
    } catch (err) { say(explain(cause(err))); }
  };
  pick('play').onclick = () => void play().catch(err => { stopPlay(); say(explain(cause(err))); });
  seek.oninput = () => {
    const next = Number(seek.value);
    const wasPlaying = Boolean(audio);
    if (wasPlaying) stopPlay();
    position = next;
    paint(next);
    if (wasPlaying) void play().catch(err => { stopPlay(); say(explain(cause(err))); });
  };
  function ask(kind: 'audio' | 'delete' | 'close') {
    pending = kind;
    confirm.hidden = false;
    pick('confirm-copy').textContent = kind === 'audio'
      ? tr('移除本机录音？文字会保留。', 'Remove the local audio? The text stays.')
      : kind === 'close'
        ? tr('丢弃未保存的这一条？', 'Discard this unsaved take?')
        : tr('删除这条笔记及其录音？', 'Delete this note and its audio?');
  }
  pick('remove-audio').onclick = () => ask('audio');
  pick('delete').onclick = () => ask('delete');
  pick('confirm-no').onclick = () => { pending = null; confirm.hidden = true; };
  pick('confirm-yes').onclick = async () => {
    const kind = pending;
    if (!kind || (kind !== 'close' && !note)) return;
    pending = null;
    confirm.hidden = true;
    try {
      if (kind === 'close') {
        await invoke('voice_note_discard');
        take = null;
        finish();
        return;
      }
      if (kind === 'audio') {
        stopPlay();
        showSaved(await invoke<NoteDetail>('voice_note_remove_audio', { id: note!.id }));
      } else {
        stopPlay();
        await invoke('voice_note_delete', { id: note!.id });
        note = null;
        filled = false;
        editor.hidden = true;
        player.hidden = true;
        say(tr('笔记和录音已删除。', 'The note and its audio were deleted.'));
      }
      await search();
    } catch (err) { say(explain(cause(err))); }
  };
  pick<HTMLInputElement>('query').oninput = () => { void search().catch(err => say(explain(cause(err)))); };
  pick('results').onclick = async event => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>('[data-id]');
    if (!button) return;
    try {
      stopPlay();
      position = 0;
      if (take) {
        say(tr('先处理当前这条，再打开其他笔记。', 'Finish or discard this take before opening another note.'));
        return;
      }
      showSaved(await invoke<NoteDetail>('voice_note_read', { id: button.dataset.id }), tr('已打开笔记。', 'Note opened.'));
    } catch (err) { say(explain(cause(err))); }
  };
  editor.onsubmit = event => event.preventDefault();

  document.body.append(dialog);
  try {
    dialog.showModal();
  } catch (err) {
    dialog.remove();
    throw err;
  }
  try {
    const destination = await invoke<Destination>('voice_note_destination');
    shown = destination.label;
    pick('destination').textContent = shown;
  } catch {
    say(explain('destination'));
    pick<HTMLButtonElement>('record').disabled = true;
  }
  if (!snap.settings.saveTranscripts) say(explain('disabled'));
  let current: VoiceStatus | null = null;
  try { current = await refresh(); } catch (err) { say(explain(cause(err))); }
  if (current && (current.phase === 'recording' || current.phase === 'paused' || current.phase === 'transcribing')) watch();
  try { await search(); } catch (err) { say(explain(cause(err))); }
}
