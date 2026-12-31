import { invoke } from '@tauri-apps/api/core';
import type { TranscriptSegment } from './types';

interface Recording {
  id: string;
  durationMs: number;
  anchors: Record<string, number>;
  gaps: [string, number, number][];
}

function time(ms: number) {
  const seconds = Math.floor(ms / 1000);
  const mmss = [Math.floor(seconds / 60) % 60, seconds % 60];
  if (seconds >= 3600) mmss.unshift(Math.floor(seconds / 3600));
  return mmss.map(n => String(n).padStart(2, '0')).join(':');
}

export function playback(host: HTMLElement, id: string, turns: TranscriptSegment[], zh: boolean) {
  const tr = (cn: string, en: string) => zh ? cn : en;
  const item = <T extends HTMLElement = HTMLButtonElement>(name: string) => host.querySelector<T>('[data-replay="'+name+'"]')!;
  const unavailable = tr('本机没有可用录音。文字记录仍可查看。','No local recording available. Text is still available.');
  let gone = false;
  let context: AudioContext | undefined;
  let stop = () => {};
  // Opening a search result can precede the local recording metadata.
  let requestedLine: number | undefined;
  let jump = (line: number) => { requestedLine = line; };
  function clear() {
    stop();
    for (const el of document.querySelectorAll('.meeting-lines .replay-link')) el.remove();
    document.querySelector('.meeting-lines .replay-current')?.classList.remove('replay-current');
  }

  async function mount() {
    // An interrupted save can leave only a staging file. Keep deletion available.
    const info = await invoke<Recording | null>('meeting_audio_info', { id }).catch((err): Recording | null =>
      err === 'audio' ? { id, durationMs: 0, anchors: {}, gaps: [] } : null);
    if (gone || !host.isConnected) return;
    if (!info || info.id !== id) {
      host.textContent = unavailable;
      return;
    }
    const {durationMs: total, gaps, anchors} = info;
    const label = tr('播放本机录音','Play local recording');
    const pause = tr('暂停播放','Pause recording');
    const speedLabel = tr('倍速','Speed');
    host.innerHTML = `<div class="replay-controls">
      <button type="button" class="btn btn-sm btn-primary" data-replay="play" aria-label="${label}">▶</button>
      <input type="range" data-replay="slider" min="0" max="${total}" step="1" value="0" aria-label="${tr('录音进度','Seek recording')}">
      <time data-replay="clock"></time>
      <select data-replay="speed" aria-label="${speedLabel}">${[0.75,1,1.25,1.5,2].map(n => '<option value="'+n+'" '+(n===1?'selected':'')+'>'+n+'×</option>').join('')}</select>
      <button type="button" class="btn btn-xs btn-danger" data-replay="remove">${tr('删除录音，保留文字','Delete recording, keep text')}</button>
    </div>
    <div class="replay-confirm" data-replay="confirm" hidden>
      <span>${tr('删除本机录音？转写与纪要会保留。','Delete local audio? Transcript and recap will be kept.')}</span>
      <button type="button" class="btn btn-xs" data-replay="cancel">${tr('取消','Cancel')}</button>
      <button type="button" class="btn btn-xs btn-danger" data-replay="delete">${tr('删除录音','Delete audio')}</button>
    </div>
    <div role="status" data-replay="status"></div>
    ${gaps.length ? '<details><summary>'+tr('录音缺口','Recording gaps')+' · '+gaps.length+'</summary><div data-replay="gaps"></div></details>' : ''}`;
    const gapName = (channel: string) => channel === 'microphone' ? tr('麦克风','Microphone') : tr('系统音频','System audio');
    if (gaps.length) item('gaps').textContent = gaps.map(([c, from, to]) => gapName(c)+' '+time(from)+'–'+time(to)).join(' · ');
    const play = item('play'), speed = item<HTMLSelectElement>('speed'), slider = item<HTMLInputElement>('slider');
    const clock = item('clock'), status = item('status'), confirm = item('confirm');
    const marks: {ms:number; row:HTMLElement}[] = [];
    let position = 0, playing = false, startAt = 0, startMs = 0, rate = 1, serial = 0, timer = 0;
    let highlighted: HTMLElement | undefined;
    const scheduled = new Set<AudioBufferSourceNode>();
    function refresh() {
      if (playing && context && scheduled.size) {
        position = Math.min(total, startMs + Math.max(0, context.currentTime-startAt)*rate*1000);
      }
      const current = time(position);
      clock.textContent = current+' / '+time(total);
      slider.value = String(Math.round(position));
      slider.setAttribute('aria-valuetext', current);
      const next = marks.find(m => m.ms <= position)?.row;
      if (highlighted !== next) {
        highlighted?.classList.remove('replay-current');
        next?.classList.add('replay-current');
        highlighted = next;
      }
      const missing = gaps.filter(([,a,b]) => position >= a && position < b).map(([c]) => gapName(c));
      const message = missing.length ? tr('此处缺少录音 · ','Audio missing here · ')+missing.join(' / ') : '';
      if (status.textContent !== message) status.textContent = message;
    }
    stop = () => {
      if (playing) refresh();
      serial++;
      playing = false;
      clearInterval(timer);
      for (const node of scheduled) {
        node.onended = null;
        node.stop();
        node.disconnect();
      }
      scheduled.clear();
      play.textContent = '▶';
      play.setAttribute('aria-label', label);
    };
    function fail() {
      stop();
      status.textContent = tr('录音无法播放，请重试或删除本机录音。','Cannot play recording. Retry or delete the local audio.');
    }
    async function start() {
      if (gone || !host.isConnected || !confirm.hidden) return;
      stop();
      const job = serial;
      if (position >= total) position = 0;
      const current = () => !gone && serial === job && host.isConnected;
      playing = true;
      play.textContent = 'Ⅱ';
      play.setAttribute('aria-label', pause);
      rate = Number(speed.value);
      startMs = Math.floor(position);
      let offset = startMs, nextAt = 0;
      try {
        const ctx = context ??= new AudioContext();
        await ctx.resume();
        if (!current()) return;
        // Keep at most the current and next 15-second clip in memory.
        const load = async () => {
          if (offset >= total || !current()) return;
          const at = offset;
          offset += 15000;
          const data = await invoke<ArrayBuffer>('meeting_audio_clip', { id, offset: at });
          if (!current()) return;
          const buffer = await ctx.decodeAudioData(data);
          if (!current()) return;
          const node = ctx.createBufferSource();
          node.buffer = buffer;
          node.playbackRate.value = rate;
          node.connect(ctx.destination);
          const when = Math.max(nextAt, ctx.currentTime);
          if (!scheduled.size) {
            startAt = when;
            startMs = at;
          }
          scheduled.add(node);
          node.onended = () => {
            if (!current()) return;
            scheduled.delete(node);
            node.disconnect();
            if (at + 15000 >= total) {
              stop();
              position = total;
              refresh();
            } else void load().catch(() => { if (current()) fail(); });
          };
          node.start(when);
          nextAt = when + buffer.duration / rate;
        };
        await load();
        if (!current()) return;
        timer = window.setInterval(refresh, 120);
        await load();
      } catch { if (current()) fail(); }
    }
    function seek(ms: number, resume = playing) {
      stop();
      position = Math.max(0, Math.min(total, ms));
      refresh();
      if (resume && position < total) void start();
    }
    play.onclick = () => playing ? stop() : void start();
    speed.onchange = () => { if (playing) void start(); };
    let resumeSeek = false;
    slider.oninput = () => {
      resumeSeek ||= playing;
      seek(Number(slider.value), false);
    };
    slider.onchange = () => { if (resumeSeek) void start(); resumeSeek = false; };
    slider.onkeydown = e => {
      if (!['ArrowLeft','ArrowRight','ArrowDown','ArrowUp'].includes(e.key)) return;
      e.preventDefault();
      seek(position + (e.key==='ArrowLeft'||e.key==='ArrowDown'?-5000:5000));
    };
    turns.forEach((turn, i) => {
      const ms = anchors[turn.segmentId];
      const row = document.getElementById('speech-'+(i+1));
      if (!row || !Number.isFinite(ms) || ms < 0 || ms >= total) return;
      const link = document.createElement('button');
      link.type='button';
      link.className='speech-link replay-link';
      link.textContent='▶ '+time(ms);
      link.setAttribute('aria-label', label+' '+time(ms));
      link.onclick=()=>seek(ms,true);
      row.querySelector('.meeting-source')?.append(link);
      marks.push({ms,row});
    });
    marks.sort((a,b)=>b.ms-a.ms);
    jump = line => {
      const ms = anchors[turns[line-1]?.segmentId];
      if (Number.isFinite(ms)) seek(ms);
    };
    item('remove').onclick = () => {
      stop();
      confirm.hidden = false;
      item('cancel').focus();
    };
    item('cancel').onclick = () => { confirm.hidden = true; item('remove').focus(); };
    item('delete').onclick = async () => {
      host.inert = true;
      stop();
      try {
        await invoke('delete_meeting_audio', {id});
        if (gone) return;
        clear();
        jump = () => {};
        host.textContent = tr('录音已删除，文字已保留。','Recording deleted. Text kept.');
      } catch {
        status.textContent = tr('删除失败，请重试。','Could not delete audio. Try again.');
      } finally { host.inert = false; }
    };
    if (!total) {
      for (const control of [play, slider, clock, speed]) control.remove();
      status.textContent = tr('录音未保存完整，仍可单独删除。','Incomplete recording. You can still delete the audio separately.');
    } else if (requestedLine !== undefined) {
      refresh();
      jump(requestedLine);
    } else refresh();
  }
  const pauseOnHide = () => { if (document.hidden) stop(); };
  document.addEventListener('visibilitychange', pauseOnHide);
  window.addEventListener('blur', stopOnBlur);
  function stopOnBlur() { stop(); }
  void mount().catch(() => { if (!gone) host.textContent = unavailable; });
  return {
    jump: (line: number) => jump(line),
    dispose() {
      gone = true;
      document.removeEventListener('visibilitychange', pauseOnHide);
      window.removeEventListener('blur', stopOnBlur);
      clear();
      void context?.close();
    }
  };
}
