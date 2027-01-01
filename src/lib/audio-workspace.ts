/// <reference types="vite/client" />
import common from '../styles/series.css?inline';
import styles from '../styles/audio-workspace.css?inline';
import { api } from './api';
import { type AudioSource, type Candidate, type AudioApproval, audioImport, assignSpeaker, localMinute, meetingStart } from './audio-import';
import { esc } from './dom';
import { formatArchiveOutcome } from './i18n';
import { logoSvg } from './icons';
import { seriesApi } from './series-api';
import type { ArchiveOutcome } from './types';

type Names = AudioApproval['names'];
interface Revision { candidate: Candidate; names: Names; model: string; sessionId?: string }

function time(ms: number) {
  return [Math.floor(ms / 3600000), Math.floor(ms / 60000) % 60, Math.floor(ms / 1000) % 60]
    .map(n => String(n).padStart(2, '0')).join(':');
}

export async function openAudioImport(saved: (outcome: ArchiveOutcome) => void, open: (id:string) => void) {
  const [snapshot, book] = await Promise.all([api.getSnapshot(), seriesApi.book()]);
  if (document.querySelector('.meeting-picker') || !['idle','ended'].includes(snapshot.sessionPhase)) return;
  const s = snapshot.settings;
  const tr = (zh: string, en: string) => s.language === 'zh' ? zh : en;
  const canSave = s.saveTranscripts && s.exportJson;
  const title = tr('导入录音或转写稿','Import audio or transcript');
  const dialog = document.createElement('dialog');
  dialog.className = 'meeting-picker';
  dialog.setAttribute('aria-label', title);
  const host = dialog.appendChild(document.createElement('div'));
  host.classList.toggle('dark', document.documentElement.dataset.theme === 'dark');
  const root = host.attachShadow({mode:'open'});
  root.innerHTML = `<style>${common}${styles}</style><div id="board">
    <aside class="sidebar">
      <div class="brand"><button class="brand-name" id="back">‹ ${logoSvg(18)} OpenGlance</button>
        <div class="brand-sub">${tr('本地文件','Local file')}</div></div>
      <div class="nav-group" id="source"></div>
      <div class="sidebar-footer"><button class="btn" id="return">${tr('返回归档','Back to archive')}</button></div>
    </aside>
    <main class="workspace">
      <header class="ws-header">
        <div class="header-top"><div class="title-block"><h1 class="ws-title">${title}</h1>
          <div class="ws-status">${tr('仅保存已核对的文字，原文件和历史记录保持不变。','Save reviewed text only. The source file and earlier notes stay intact.')}</div></div>
          <div class="header-actions"><button id="view" class="btn" hidden>${tr('打开记录','View saved')}</button>
          <button id="save" class="btn btn-primary" disabled>${tr('保存为新记录','Save as new')}</button></div></div>
      </header>
      <div class="ws-body">
        <div class="actions"><button class="btn" id="pick">＋ ${tr('选择本地文件','Choose file')}</button>
          <input class="text-input" maxlength="180" aria-label="${tr('本地转写模型','Local speech model')}" placeholder="${tr('本地转写模型','Local speech model')}" id="model" value="${esc(s.sttModel)}">
          <button class="btn btn-primary" id="run" disabled>${tr('开始转写','Transcribe')}</button>
          <button class="btn" id="cancel" hidden>${tr('取消','Cancel')}</button></div>
        <div class="notice-bar" id="speech-service">
          <div class="destination">${tr('本地语音服务','Local speech service')} · <bdi id="endpoint"></bdi></div>
          <label><input type="checkbox" id="separate"> ${tr('区分说话人（需服务支持）','Group speakers if supported')}</label>
        </div>
        <p class="quiet" id="speech-hint">${tr('点击开始后，录音才会发往以上地址。不会使用云端备用服务。','Only Transcribe sends audio to this address. No cloud fallback.')}</p>
        <progress id="progress" max="100" aria-label="${tr('转写进度','Transcription progress')}" hidden></progress>
        <p role="status" id="status"></p>
        <div id="approval" hidden>
          <label>${tr('会议开始时间','Meeting start')}<input type="datetime-local" class="text-input" required id="date"></label>
          <label>${tr('会议系列','Meeting series')}<select id="series"><option value="">${tr('独立会议','Standalone')}</option>
          ${Object.entries(book.series).map(([id, name])=>`<option value="${esc(id)}">${esc(name)}</option>`).join('')}</select></label>
          <label id="title-label" hidden>${tr('系列内标题','Title in series')}<input class="text-input" id="title" maxlength="120"></label>
        </div>
        <div id="compare"></div>
      </div>
    </main></div>
    <dialog aria-labelledby="confirm-title"><h2 class="modal-head" id="confirm-title"></h2>
      <p class="modal-body">${tr('未保存的候选转写和说话人修改会被丢弃。已保存的记录不变。','Unsaved text and speaker edits will be discarded. Saved records are kept.')}</p>
      <form method="dialog" class="modal-foot"><button class="btn" value="no" autofocus>${tr('返回','Back')}</button>
        <button class="btn" value="yes">${tr('继续','Continue')}</button></form></dialog>`;
  const get = <T extends HTMLElement = HTMLElement>(id: string) => root.querySelector<T>('#'+id)!;
  const input = (id:string) => get<HTMLInputElement>(id);
  const button = (id:string) => get<HTMLButtonElement>(id);
  const status = get('status'), compare = get('compare');
  const progress = get<HTMLProgressElement>('progress');
  const series = get<HTMLSelectElement>('series');
  const confirm = root.querySelector('dialog')!;
  let source: AudioSource | null = null;
  let revision: Revision | undefined, previous: Revision | undefined;
  let busy = false, running = false, cancelling = false;
  let player: AudioContext | undefined, clip: AudioBufferSourceNode | undefined;
  let playback = 0;
  let playing: HTMLButtonElement | undefined;
  let endpoint = '';
  // The native command also validates the saved destination before each chunk.
  try {
    const url = new URL(s.sttUrl);
    if (/^https?:$/.test(url.protocol) && /^(localhost|127(?:\.\d+){3}|\[::1\])$/.test(url.hostname)
        && !url.username && !url.password && !url.search && !url.hash) endpoint=s.sttUrl;
  } catch { /* Invalid settings stay blocked. */ }
  get('endpoint').textContent = endpoint || tr('请在模型与音频中设置本机地址','Set a loopback address in Models & Audio');
  const initial = tr('录音支持 WAV、M4A、MP3、AIFF、CAF、FLAC，最大 1 GB。支持 UTF-8 字幕、带时间戳的 TXT 或分段 JSON，最大 4 MB。均限 2 小时。','Up to 2 hours. WAV, M4A, MP3, AIFF, CAF or FLAC up to 1 GB. UTF-8 SRT, VTT, timed TXT or segmented JSON up to 4 MB.');
  const disabled = tr('请先启用保存转写和导出 JSON。','Enable transcript saving and JSON export first.');
  function controls() {
    button('save').disabled = busy || !revision || !canSave;
    button('view').hidden = !previous?.sessionId;
    const captions = !!source?.captions;
    for (const id of ['model','run','speech-service','speech-hint']) get(id).hidden = captions;
    button('run').disabled = busy || captions || !endpoint || !source || !input('model').value.trim();
    button('cancel').hidden = !running;
    button('cancel').disabled = cancelling;
    progress.hidden = !running;
    for (const id of ['pick','view','back','return']) button(id).disabled=busy;
    input('model').disabled=input('separate').disabled=busy;
    get('approval').inert = compare.inert = busy;
  }
  function stop() {
    playback++;
    clip?.stop();
    clip = undefined;
    if (playing) playing.textContent = tr('试听','Play');
    playing = undefined;
  }
  async function play(index:number, target:HTMLButtonElement) {
    const same = target === playing;
    stop();
    if (!source || source.captions || !revision || same) return;
    const serial = playback;
    playing = target;
    target.textContent = tr('停止','Stop');
    try {
      const context = player ??= new AudioContext();
      const resume = context.resume();
      const [, bytes] = await Promise.all([resume, audioImport.preview(source.id,revision.candidate.id,index)]);
      const buffer = await context.decodeAudioData(bytes);
      if (serial !== playback) return;
      clip = context.createBufferSource();
      clip.buffer = buffer;
      clip.connect(context.destination);
      clip.onended = () => { if (serial === playback) stop(); };
      clip.start();
    } catch {
      if (serial === playback) { stop(); status.textContent=tr('无法播放此片段。','Cannot play this clip.'); }
    }
  }
  function show() {
    const stats = get('source');
    stats.innerHTML = !source ? '' : `<div class="series-btn local-source">
      <b>${esc(source.name)}</b><span class="series-meta">${time(source.durationMs)}</span></div>`;
    const rows = revision?.candidate.turns ?? [];
    if (revision) {
      const groups = new Set(rows.flatMap(t=>t.cluster===null?[]:[t.cluster]));
      stats.insertAdjacentHTML('beforeend', `<p class="nav-label">${rows.length} ${tr('段转写','segments')} · ${groups.size} ${tr('个说话人分组','groups')}</p>`);
    }
    get('approval').hidden = !revision;
    const column = (item:Revision, editable:boolean) => `<section class="transcript ${editable?'candidate':''}">
      <h3>${editable?tr('候选转写','Candidate'):tr('已保存记录','Saved version')} · ${esc(item.model)}</h3>
      ${item.candidate.turns.map((turn,i)=>`<article><div class="turn">
        <time>${time(turn.startMs)}</time>
        ${turn.cluster!==null?`<span class="badge">${tr('组','Group ')}${turn.cluster+1}</span>`:''}
        ${editable?`${source?.captions ? '' : `<button class="btn compact" data-play="${i}">${tr('试听','Play')}</button>`}
        <input class="text-input" data-speaker="${i}" maxlength="120" placeholder="${tr('未知说话人','Unknown')}"
          aria-label="${tr('说话人','Speaker')} ${i+1}" value="${esc(item.names[i]??'')}">
        ${turn.cluster!==null?`<button class="btn compact" data-group="${i}">${tr('应用到本组','Apply to group')}</button>`:''}`:
        `<b>${esc(item.names[i]||tr('未知说话人','Unknown'))}</b>`}</div>
        <p>${esc(turn.text)}</p></article>`).join('')}</section>`;
    compare.innerHTML = (revision && !source?.captions ?`<p class="quiet">${tr('每段最多试听 15 秒。请核对分组，只有手动填写的姓名会保存。','Play up to 15 seconds per segment. Check grouping. Only names you enter are saved.')}</p>`:'') +
      `<div class="versions">${previous?column(previous,false):''}${revision?column(revision,true):''}</div>`;
    controls();
  }
  function confirmLoss(message: string) {
    if (!revision) return Promise.resolve(true);
    get('confirm-title').textContent = message;
    confirm.returnValue = 'no';
    return new Promise<boolean>(resolve=>{
      confirm.addEventListener('close',()=>resolve(confirm.returnValue==='yes'),{once:true});
      confirm.showModal();
    });
  }
  async function process(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    stop();
    controls();
    try { await action(); }
    catch(e) {
      const errors: Record<string,string> = {
        large:tr('录音超过 2 小时或识别结果过大，请拆分后再试。','Split long recordings or oversized responses into smaller files.'),
        sessionJson:tr('请检查会议是否已结束，转写是否完整，时间是否在两小时以内。','Check that the meeting ended, has a complete transcript and lasted up to two hours.'),
        timedJson:tr('请选择已结束的 OpenGlance 会议 JSON，或含 start、end（秒）和 text 的分段 JSON。','Choose a completed OpenGlance JSON meeting or segments with start and end in seconds and nonempty text.'),
        timedText:tr('请为每段加上时间戳，例如 [00:05] 试点开始。最多 5000 段，限 2 小时。','Use one timed turn per line, e.g. [00:05] Start the pilot. Limit 5,000 turns and 2 hours.'),
        captions:tr('请检查时间和格式，使用 UTF-8 的 SRT、VTT、带时间戳的 TXT 或分段 JSON，最多 4 MB、2 小时、5000 段。','Check timestamps and format. Use UTF-8 SRT, VTT, timed TXT or segmented JSON up to 4 MB, 2 hours and 5,000 turns.'),
        decode:tr('读取失败，请选择不超过 1 GB 的受支持录音文件。','Choose a supported recording up to 1 GB.'),
        file:tr('请选择支持的本地文件，最大 1 GB。','Choose a supported file up to 1 GB.'),
        destination:tr('本地地址已改变或模型无效，请检查设置后重新打开。','Check the local address and model, then reopen.'),
        speakersUnavailable:tr('服务未返回说话人分组。请检查模型，或关闭分组后重试。','No speaker groups returned. Check the model or turn grouping off and retry.'),
        network:tr('无法连接本地语音服务。','The local speech service is unavailable.'),
        transcription:tr('本地服务未能完成转写，请检查模型和录音格式。','The local service could not transcribe the recording. Check the model and format.'),
        segments:tr('本地服务返回了无效的时间戳或分组。','The service returned invalid timestamps or groups.'),
        incomplete:tr('本地服务未返回完整的转写。','The service returned an incomplete transcript.'),
        cancelled:tr('转写已取消。','Transcription cancelled.'),
        disabled, empty:tr('没有识别到语音。','No speech detected.'),
        invalid:tr('请核对标题或姓名，勿填入密钥。','Check the title and names for invalid text or secrets.'),
        busy:tr('已有录音正在处理。','A recording is already being processed.'),
      };
      status.textContent = errors[String(e)] ?? tr('操作未完成，已保存的记录不变。','Could not finish. Saved records are unchanged.');
    } finally { running = cancelling = busy = false; controls(); }
  }
  async function leave(view:boolean) {
    if (!await confirmLoss(tr('离开导入？','Leave import?'))) return;
    if (source) await audioImport.discard(source.id);
    source = null;
    dialog.close();
    dialog.remove();
    if (view && previous?.sessionId) open(previous.sessionId);
  }
  button('pick').onclick = () => void process(async()=>{
    if (!await confirmLoss(tr('更换文件？','Change file?'))) return;
    if (source) {
      await audioImport.discard(source.id);
      source = null;
      revision = previous = undefined;
      show();
    }
    input('title').value = input('date').value = series.value = '';
    get('title-label').hidden = true;
    status.textContent = tr('正在读取本地文件…','Reading local file…');
    source = await audioImport.choose();
    if (source && !dialog.isConnected) { await audioImport.discard(source.id); return; }
    if (source?.captions) {
      const {candidate, names, startedAt} = source.captions;
      if (startedAt) input('date').value = localMinute(startedAt);
      const model = /\.txt$/i.test(source.name) ? tr('本机 TXT · 时长估算','Local TXT · estimated duration')
        : /\.json$/i.test(source.name) ? tr('本机 JSON','Local JSON') : tr('本地字幕','Local subtitles');
      revision = {candidate, names, model};
      status.textContent = canSave
        ? tr('仅在本机读取。请核对文字、姓名和会议开始时间后保存。','Read locally. Review the text, names and meeting start before saving.')
        : disabled;
    } else {
      status.textContent = source ? tr('录音已就绪，请核对模型和服务地址。','Ready. Check the model and destination.') : initial;
    }
    show();
  });
  button('run').onclick = () => void process(async()=>{
    if (!source || source.captions || !endpoint || !await confirmLoss(tr('重新转写？','Transcribe again?'))) return;
    const id = source.id, model = input('model').value.trim(), separateSpeakers = input('separate').checked;
    progress.removeAttribute('value');
    status.textContent = tr('正在本地转写…','Transcribing locally…');
    const unlisten = await audioImport.progress(event=>{
      if (event.id===id && running && !cancelling) progress.value=event.percent;
    });
    try {
      running = true;
      revision = undefined;
      show();
      const candidate = await audioImport.transcribe(id,{endpoint,model,separateSpeakers});
      revision = {candidate,names:{},model};
      status.textContent = canSave ? tr('请核对转写和会议时间，确认后另存为一条新记录。','Review the text and meeting time before saving a new record.') : disabled;
      show();
    } finally { unlisten(); }
  });
  button('cancel').onclick = async()=>{
    if (source && running && !cancelling) {
      cancelling = true;
      controls();
      status.textContent = tr('正在取消…','Cancelling…');
      try { await audioImport.cancel(source.id); }
      catch { if (running) { cancelling=false; controls(); status.textContent=tr('取消失败，请重试。','Cancellation failed. Try again.'); } }
    }
  };
  compare.oninput = e => {
    const field = e.target as HTMLInputElement;
    if (revision && field.dataset.speaker!==undefined) {
      const i = Number(field.dataset.speaker);
      revision.names = assignSpeaker(revision.candidate,revision.names,i,field.value,false);
    }
  };
  compare.onclick = e => {
    const target = e.target as HTMLElement;
    if (!revision || busy) return;
    if (target.dataset.play!==undefined) void play(Number(target.dataset.play),target as HTMLButtonElement);
    if (target.dataset.group===undefined) return;
    const i = Number(target.dataset.group);
    revision.names = assignSpeaker(revision.candidate,revision.names,i,revision.names[i]??'',true);
    const names = revision.names;
    compare.querySelectorAll<HTMLInputElement>('[data-speaker]').forEach(field=>{
      field.value = names[Number(field.dataset.speaker)] ?? '';
    });
    status.textContent = tr('本组已更新，请核对后再保存。','Group updated. Review before saving.');
  };
  button('save').onclick = () => void process(async()=>{
    if (!source || !revision || !canSave) return;
    const date = input('date');
    if (!date.reportValidity()) return;
    const outcome = await audioImport.save({id:source.id,revision:revision.candidate.id,
      seriesId:series.value||null, title:series.value?input('title').value.trim():'',
      startedAt:meetingStart(date.value, source.captions?.startedAt), names:revision.names});
    status.textContent = formatArchiveOutcome(outcome,s.language);
    if (outcome.status==='failed') return;
    if (outcome.seriesLinkFailed) status.textContent+=tr(' 未能归入系列，请从归档手动添加。',' Could not link the series. Add it from the archive.');
    previous = {...revision,sessionId:outcome.sessionId};
    revision = undefined;
    show();
    saved(outcome);
  });
  input('model').oninput=controls;
  series.onchange=()=>{get('title-label').hidden=!series.value;};
  button('return').onclick=button('back').onclick=()=>void process(()=>leave(false));
  button('view').onclick=()=>void process(()=>leave(true));
  dialog.oncancel=e=>{e.preventDefault(); if (!confirm.open) void process(()=>leave(false));};
  dialog.onclose=()=>{
    stop();
    void player?.close();
    if (source) void audioImport.discard(source.id).catch(()=>{});
    dialog.remove();
  };
  status.textContent = initial;
  document.body.append(dialog);
  show();
  dialog.showModal();
}
