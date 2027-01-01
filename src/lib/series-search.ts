import { multipleDates, rankPassages } from './evidence-ranking';
import { questionVoice } from './dictation';
import { api } from './api';
import { searchSpeech, speechQuery } from './series-speech';
import { searchReason } from './model-selection';
import { esc } from './dom';
import { searchNotes, seriesApi, type Evidence, type Label, type SeriesAnswer, type SeriesTerm } from './series-api';
import type { LlmDestination } from './types';

interface Options {
  id: string;
  data: Evidence;
  glossary: SeriesTerm[];
  local: LlmDestination;
  tr: (zh: string, en: string) => string;
  names: Record<Label, string>;
  heading: (id: string) => string;
  date: (value: string) => string;
}

export function mountSearch(root: HTMLElement, { id, data, local, tr, names, heading, date, glossary }: Options) {
  const chosen = new Set<number>();
  const pins = new Set<number>();
  const excluded = new Set<number>();
  let stale = false;
  const ready = data.sources.filter(s => s.status === 'ready').length;
  const reason = searchReason(local, tr);
  let pending = '';
  let stopping = false;
  let answer: SeriesAnswer | undefined;
  const tags = [...new Set(data.items.map(i => i.heading).filter(Boolean))].slice(0, 4);
  root.classList.add('evidence-search');
  root.innerHTML = `<div class="es-filters">
    <div class="es-row"><input class="text-input" type="search" maxlength="120" aria-label="${tr('搜索本系列','Search this series')}"
      placeholder="${tr('搜索纪要、资料或输入 原话：关键词','Search notes, files or transcript:words')}">
    <label><input type="checkbox" data-auto checked> ${tr('自动推荐','Auto-suggest')}</label></div>
    <div class="es-row es-scope"><label><input type="checkbox" data-notes checked> ${tr('会议纪要','Meeting notes')} · ${ready}/${data.sources.length}</label>
    <label><input type="checkbox" data-files checked> ${tr('已批准资料','Approved files')} · ${new Set(data.items.flatMap(i=>i.file?[i.file.id]:[])).size}</label>
    <span>${!reason ? tr('本机模型','Local model') : tr('仅显示原文','Excerpts only')}
    ${ready < data.sources.length ? `<button data-do="records" class="es-link">${tr('查看缺失','Review gaps')}</button>` : ''}</span>
    <span class="es-tags">${tags.map(tag => `<button class="es-tag" data-tag="${esc(tag)}">${esc(tag)}</button>`).join('')}</span></div>
    </div><div class="es-tools es-row"></div><section class="es-results"></section>
    <form class="es-ask">
    <div class="es-row"><label for="es-question">${tr('向本地模型提问','Ask locally')} <span class="es-count"></span></label>
    <span class="es-selection"></span></div>
    <div class="es-row"><input class="text-input" id="es-question" maxlength="1500"
      placeholder="${tr('这个决定后来有什么变化？','What changed since the original decision?')}">
    <button type="submit" class="btn btn-primary"></button></div>
    <small>${reason || esc(local.model)+' · '+esc(local.endpoint)+' · '+tr('仅发送问题和勾选的摘录','Question and selected excerpts only')}</small>
    <small class="es-warning"></small>
    <div role="status"></div></form>`;
  const query = root.querySelector<HTMLInputElement>('[type=search]')!;
  const question = root.querySelector<HTMLInputElement>('#es-question')!;
  const auto = root.querySelector<HTMLInputElement>('[data-auto]')!;
  const warning = root.querySelector<HTMLElement>('.es-warning')!;
  const results = root.querySelector<HTMLElement>('.es-results')!;
  const tools = root.querySelector<HTMLElement>('.es-tools')!;
  const status = root.querySelector<HTMLElement>('[role=status]')!;
  const submit = root.querySelector<HTMLButtonElement>('[type=submit]')!;
  const voice = questionVoice();
  voice.bind(question, tr);
  const selection = root.querySelector<HTMLElement>('.es-selection')!;
  const chip = (n: number) => `<button type="button" class="es-tag" data-ref="${n}">E${n}</button>`;
  const notes = root.querySelector<HTMLInputElement>('[data-notes]')!;
  const files = root.querySelector<HTMLInputElement>('[data-files]')!;
  const sources = (n: number) => {
    const { file, heading: title, sources } = data.items[n - 1];
    if (file) return `<span title="${esc(file.updatedAt)}">${esc(title)} · ${esc(date(file.updatedAt))}</span>`;
    return sources.map(s => {
      const i = data.sources.findIndex(item => item.sessionId === s);
      const start = data.sources[i]?.startedAt;
      const version = data.sources[i]?.digest?.slice(0,8);
      const when = start ? date(start) : '';
      const name = heading(s);
      return `<button type="button" class="es-link" data-do="cite:${esc(s)}">M${i+1} · ${name}${when && name !== esc(when) ? ' · '+esc(when) : ''}${version?' · '+esc(version):''}</button>`;
    }).join(' ');
  };

  let speechRequest = 0;
  const form = root.querySelector('form')!;

  async function findSpeech(words: string) {
    const request = ++speechRequest;
    const current = () => request === speechRequest && root.isConnected;
    tools.textContent = tr('正在搜索本机转写…','Searching local transcripts…');
    results.replaceChildren();
    try {
      const hits = await searchSpeech(id, data.sources.map(s => s.sessionId), words);
      if (!current()) return;
      tools.textContent = tr(`原话 ${hits.length} 条 · 每场最多 3 条，共 30 条以内`,`${hits.length} spoken excerpts · Up to 3 per meeting, 30 total`);
      results.innerHTML = hits.map(hit => {
        const n = data.sources.findIndex(s => s.sessionId === hit.sessionId);
        if (n < 0) return '';
        const start = data.sources[n].startedAt;
        const name = heading(hit.sessionId);
        const when = start ? esc(date(start)) : '';
        const time = hit.markdown ? hit.timestamp.slice(11,19)+' UTC' : new Date(hit.timestamp).toLocaleTimeString('en-GB');
        return `<article><span>${esc(hit.excerpt)}</span>
          <div class="es-source"><button type="button" class="es-link" data-do="speech:${esc(hit.sessionId)}"
            data-line="${hit.line}" data-digest="${esc(hit.digest)}">M${n+1} · ${name}${when && name !== when ? ' · '+when : ''} · T${hit.line}${hit.speaker ? " · "+esc(hit.speaker) : ""} · ${esc(time)}</button></div></article>`;
      }).join('') || `<p class="quiet">${tr('没有匹配的原话，请检查姓名、会议日期或关键词。','No matching speech. Check the full name, date or topic.')}</p>`;
      results.scrollTop = 0;
    } catch (error) {
      if (!current()) return;
      tools.textContent = String(error) === 'disabled'
        ? tr('原话搜索需要开启保存转写和保存回答。','Speech search requires saving transcripts and answers.')
        : String(error) === 'invalid'
          ? tr('请检查日期或姓名，例如 原话：会议：上周 @李明：试点','Check the date or name. Try transcript:meeting:last-week @Sam Lee: pilot')
          : tr('无法读取本机转写，请重新打开系列。','Could not read transcripts. Reopen this series.');
    }
  }

  query.onkeydown = event => {
    if (event.key !== 'Enter' || event.isComposing || query.disabled) return;
    const words = speechQuery(query.value);
    if (words === undefined) return;
    event.preventDefault();
    if (words) void findSpeech(words);
  };

  function controls() {
    root.querySelector('.es-count')!.textContent = `${chosen.size} / 8`;
    selection.innerHTML = [...chosen].map(chip).join('');
    submit.textContent = stopping ? tr('正在停止…','Stopping…') : pending ? tr('停止','Stop') : tr('询问本地模型','Ask locally');
    submit.disabled = stale || stopping || (!pending && (!!reason || !chosen.size || !question.value.trim()));
    auto.disabled = notes.disabled = files.disabled = query.disabled = question.disabled = !!pending || stale;
    tools.inert = selection.inert = results.inert = !!pending || stale;
    warning.textContent = stale ? '' : multipleDates([...chosen].map(n=>data.items[n-1].text))
      ? tr('摘录中有多个日期，请核对变更或冲突。','Multiple dates in the excerpts. Check for changes or conflicts.')
      : !chosen.size && question.value.trim() ? tr('缺少依据，请手动选择摘录或换个问题。','No evidence selected. Choose excerpts or rephrase.') : '';
    root.querySelector<HTMLElement>('.es-tags')!.inert = !!pending;
  }

  function list() {
    speechRequest++;
    const words = speechQuery(query.value);
    form.inert = words !== undefined;
    if (form.inert && !stale) {
      answer = undefined;
      chosen.clear();
      voice.reset();
      controls();
      auto.disabled = notes.disabled = files.disabled = question.disabled = true;
      status.textContent = warning.textContent = '';
      results.replaceChildren();
      tools.setAttribute('role', 'status');
      tools.textContent = words
        ? tr('回车在本机搜索，不发送给模型。可按日期和姓名筛选，如 原话：会议：上周 @李明：试点','Press Enter to search locally without a model. Try transcript:meeting:last-week @Sam Lee: pilot')
        : tr('输入关键词、@姓名 或 会议：上周，按回车搜索。','Enter words, @Full Name or meeting:last-week and press Enter.');
      return;
    }
    tools.removeAttribute('role');
    answer = undefined;
    if (stale) return;
    const matches = searchNotes(data, query.value).filter(item => item.file ? files.checked : notes.checked);
    const ranked = rankPassages(matches, auto.checked ? question.value : '', glossary);
    const visible = new Set(matches.map(m => m.number));
    chosen.clear();
    for (const n of pins) if (visible.has(n)) chosen.add(n);
    if (auto.checked) {
      for (const {row,score} of ranked) {
        if (!score || chosen.size >= 4) break;
        if (!excluded.has(row.number)) chosen.add(row.number);
      }
    }
    ranked.sort((a,b) => Number(pins.has(b.row.number))-Number(pins.has(a.row.number))
      || Number(chosen.has(b.row.number))-Number(chosen.has(a.row.number)));
    const terms = query.value.trim().split(/\s+/).filter(Boolean).map(s => s.replace(/[.*+?^\x24{}()|[\]\\]/g, '\\$&'));
    const mark = (text: string) => terms.length
      ? text.split(new RegExp('('+terms.join('|')+')','ig')).map((s,i) => i%2 ? `<mark>${esc(s)}</mark>` : esc(s)).join('') : esc(text);
    tools.innerHTML = `<span>${tr('匹配','Matches')} ${matches.length}</span><div>
      <button class="es-link" data-clear>${tr('清空已选','Clear')}</button>
      <button class="es-link" data-all>${tr('选取匹配项（最多 8 条）','Select matches (up to 8)')}</button></div>`;
    results.innerHTML = ranked.map(({row:item}) => `<article data-number="${item.number}">
      <label><input type="checkbox" value="${item.number}"><strong>E${item.number}</strong><span>${mark(item.text)}</span></label>
      <div class="es-source">${sources(item.number)} ${item.label ? `<span>${names[item.label]}</span>` : ''}
      <button type="button" data-pin="${item.number}" class="es-link"></button>
      <button type="button" data-exclude="${item.number}" class="es-link"></button></div>
      </article>`).join('') || `<p class="quiet">${tr('没有匹配的内容，请核对范围或换个关键词。','Check the selected sources or try other keywords.')}</p>`;
    tools.querySelector('[data-clear]')!.addEventListener('click', () => { pins.clear(); excluded.clear(); auto.checked = false; list(); });
    tools.querySelector('[data-all]')!.addEventListener('click', () => {
      for (const {row} of ranked) {
        if (pins.size >= 8) break;
        if (!excluded.has(row.number)) pins.add(row.number);
      }
      list();
    });
    update();
  }

  function update() {
    for (const box of results.querySelectorAll<HTMLInputElement>('input')) {
      const n = Number(box.value);
      const row = box.closest('article')!;
      box.checked = chosen.has(n);
      const pin = row.querySelector<HTMLButtonElement>('[data-pin]')!;
      const exclude = row.querySelector<HTMLButtonElement>('[data-exclude]')!;
      pin.disabled = box.disabled = !box.checked && (chosen.size >= 8 || pins.size >= 8);
      pin.textContent = pins.has(n) ? tr('取消置顶','Unpin') : tr('置顶','Pin');
      exclude.textContent = excluded.has(n) ? tr('恢复','Restore') : tr('排除','Exclude');
      row.classList.toggle('es-excluded',excluded.has(n));
    }
    status.textContent = '';
    controls();
  }

  function showAnswer(result: SeriesAnswer, prompt: string) {
    answer = result;
    tools.innerHTML = `<button class="es-link" data-back>‹ ${tr('返回搜索结果','Back to results')}</button>
      <span>${esc(result.model)} · ${chosen.size} ${tr('条已选摘录','selected excerpts')}</span>`;
    tools.querySelector('[data-back]')!.addEventListener('click', list);
    const text = result.text.split(/(\[E\d+\])/).map((s,i) => i%2 ? chip(Number(s.slice(2,-1))) : esc(s)).join('');
    results.innerHTML = `<div class="es-answer"><b>${esc(prompt)}</b><p>${text}</p>
      ${result.citations.map(n => `<div>${chip(n)} ${sources(n)}</div>`).join('')}</div>`;
    results.scrollTop = 0;
  }
  root.addEventListener('click', event => {
    const button = (event.target as HTMLElement).closest('button');
    if (!button || pending) return;
    const n = Number(button.dataset.pin || button.dataset.exclude);
    if (n && !stale) {
      if (button.dataset.pin) {
        if (pins.has(n)) pins.delete(n);
        else if (pins.size < 8) { pins.add(n); excluded.delete(n); }
      } else if (excluded.has(n)) excluded.delete(n);
      else { excluded.add(n); pins.delete(n); }
      list();
      results.querySelector<HTMLButtonElement>(`[data-${button.dataset.pin?'pin':'exclude'}="${n}"]`)?.focus({preventScroll:true});
      return;
    }
    if (button.dataset.tag) { query.value = button.dataset.tag; list(); }
    if (button.dataset.ref) {
      const ref = Number(button.dataset.ref);
      if (!Number.isInteger(ref) || !chosen.has(ref)) return;
      if (!results.querySelector(`[data-number="${ref}"]`)) { query.value = ''; list(); }
      const box = results.querySelector<HTMLInputElement>(`[data-number="${ref}"] input`);
      box?.scrollIntoView({block:'center'});
      box?.focus();
    }
  });
  auto.onchange = query.oninput = list;
  notes.onchange = files.onchange = list;
  question.oninput = () => { if (answer || auto.checked) { list(); results.scrollTop = 0; } else controls(); };
  results.onchange = e => {
    const box = e.target as HTMLInputElement;
    const n = Number(box.value);
    if (box.checked && pins.size < 8) { pins.add(n); excluded.delete(n); }
    else { pins.delete(n); excluded.add(n); }
    list();
    results.querySelector<HTMLInputElement>(`input[value="${n}"]`)?.focus({preventScroll:true});
  };
  async function cancel() {
    if (!pending || stopping) return;
    stopping = true;
    controls();
    status.textContent = tr('正在停止…','Stopping…');
    try {
      await api.cancelReview('series:'+id,pending);
      status.textContent = tr('已请求停止。已发出的摘录无法撤回。','Stop requested. Excerpts already sent cannot be recalled.');
    } catch {
      status.textContent = tr('无法确认停止。本地模型可能仍在处理。','Stop unconfirmed. The local model may still be running.');
    } finally {
      pending = '';
      stopping = false;
      controls();
    }
  }
  form.onsubmit = async e => {
    e.preventDefault();
    if (form.inert || submit.disabled || reason) return;
    if (pending) return cancel();
    const prompt = question.value.trim();
    const request = pending = crypto.randomUUID();
    controls();
    status.textContent = tr('正在核对已选摘录…','Checking the selected excerpts…');
    try {
      const selected = [...chosen].map(n => data.items[n-1]);
      const result = await seriesApi.ask(id, data, request, local.key,
        selected.flatMap(item => item.file ? [] : [item.key]), prompt,
        selected.flatMap(item => item.file ? [item.file] : []));
      if (pending !== request || stopping) return;
      showAnswer(result, prompt);
      status.textContent = tr('回答已生成，点击编号核对原文。','Answer ready. Select a citation to check its source.');
    } catch (err) {
      if (pending !== request || stopping) return;
      if (String(err) === 'stale' || String(err) === 'destination') {
        stale = true;
        answer = undefined;
        results.replaceChildren();
        tools.replaceChildren();
        chosen.clear();
      }
      const errors: Record<string,string> = {
        citation:tr('回答缺少有效引用，请重试。','No valid citations. Try again.'),
        large:tr('所选内容过长，请减少摘录。','Choose fewer excerpts.'),
        stale:tr('纪要或资料版本有变化，请重新打开系列。','Notes or files changed. Reopen this series.'),
        destination:tr('模型已变更，请重新打开系列。','Model changed. Reopen this series.'),
      };
      status.textContent = errors[String(err)] ?? tr('未能回答，请检查本地模型。','Check your local model and try again.');
    } finally {
      if (pending === request && !stopping) { pending = ''; controls(); }
    }
  };
  list();
  return () => { speechRequest++; voice.reset(); void cancel(); };
}
