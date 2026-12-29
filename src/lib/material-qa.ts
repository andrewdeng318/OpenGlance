import { questionVoice } from './dictation';
import { api } from './api';
import { esc } from './dom';
import { ICON, logoSvg } from './icons';
import { seriesApi, type MaterialAnswer } from './series-api';
import type { ContextPack, LlmDestination } from './types';
import { searchReason } from './model-selection';

interface Options {
  id: string;
  series: Record<string, string>;
  packs: ContextPack[];
  local?: LlmDestination;
  tr: (zh: string, en: string) => string;
  date: (value: string) => string;
  switchTo: (id: string) => void;
}

export function mountMaterials(board: HTMLElement, { id, series, packs, local, tr, date, switchTo }: Options) {
  const model = local?.configured && !local.isCloud ? local : undefined;
  const lookup = searchReason(local, tr) || tr('本机原文检索', 'On-device search');
  const back = tr('返回系列资料', 'Back to materials');
  const noPacks = tr('请先在系列资料中引用资料或核对新版。', 'Link materials or approve revisions in this series first.');
  const prompt = tr('输入问题，例如首批开放多少个名额？','Ask a question, such as how many places are available.');
  let pending = '';
  let points: MaterialAnswer['points'] = [];
  board.innerHTML = `<aside class="sidebar">
    <div class="brand"><button class="brand-name" data-do="materials" aria-label="${back}">‹ ${logoSvg(18)} OpenGlance</button>
      <div class="brand-sub">${tr('会议系列工作台','Series workspace')}</div></div>
    <div class="nav-group"><label class="nav-label" for="source-series">${tr('会议系列','Meeting series')}</label>
      <select class="text-input" id="source-series">${Object.entries(series).map(([key,title])=>
        `<option value="${esc(key)}" ${key===id?'selected':''}>${esc(title)}</option>`).join('')}</select>
      <div class="nav-label">${tr('已核准资料','Approved sources')} (${packs.length})</div>
      ${packs.map((p,i)=>`<button class="series-btn" data-source="${i+1}" title="${esc(p.title)}">
        <span class="series-title">[${i+1}] ${esc(p.title)}</span><span class="series-meta">${date(p.updatedAt)}</span></button>`).join('')}
    </div>
    <div class="sidebar-footer"><button class="btn" data-do="materials">${back}</button>
      <button class="btn" data-do="exit">${tr('返回设置','Back to settings')}</button></div>
    </aside>
    <main class="workspace materials-qa">
      <header class="ws-header"><div class="header-top"><h1 class="ws-title">${tr('资料问答与引用','Ask your materials')}</h1>
        <span class="badge badge-ok">${tr('仅限核准资料','Approved sources only')}</span></div>
        <div class="ws-status">${tr('点击编号核对原文和版本。问题和回答不会保存。','Select a number to see the source version. Questions and answers are temporary.')}</div></header>
      <div class="ws-body">
        <section class="brief-section"><div class="section-head"><h2 class="section-title">${ICON.fileText(14)}${tr('当前回答','Answer')}</h2>
           <span class="section-count" id="source-mode"></span></div>
           <div id="response" class="note" role="status">${packs.length?tr('在下方提问，或从左侧查看已核准的原文。','Ask below or choose a source on the left.'):noPacks}</div></section>
        <section class="brief-section" ${packs.length?'':'hidden'}><div class="section-head"><h2 class="section-title">${ICON.check(14)}${tr('选中资料摘录','Selected excerpt')}</h2>
          <span class="section-count" id="source-version"></span></div>
          <div class="note" id="excerpt" aria-live="polite"></div></section>
      </div>
      <form class="source-question"><div class="section-head"><label class="section-title" for="source-input">${ICON.info(14)}${tr('提问','Question')}</label>
        <span class="section-count" title="${esc(model?.endpoint??lookup)}">${model?esc(model.label):lookup}</span></div>
        <div class="header-actions"><input type="text" id="source-input" class="text-input" maxlength="1500" autocomplete="off" required placeholder="${prompt}" ${packs.length?'':'disabled'}>
        <button class="btn btn-primary" ${packs.length?'':'disabled'}>${model?tr('生成回答','Ask model'):tr('查原文','Search')}</button></div></form>
    </main>`;
  const get = <T extends HTMLElement = HTMLElement>(s:string) => board.querySelector<T>(s)!;
  const select = get<HTMLSelectElement>('#source-series');
  const form = get<HTMLFormElement>('.source-question');
  const input = get<HTMLInputElement>('#source-input');
  const submit = get<HTMLButtonElement>('form button');
  const submitText = submit.textContent;
  const voice = questionVoice();
  voice.bind(input, tr);
  const response = get('#response');
  const mode = get('#source-mode');
  const excerpt = get('#excerpt');
  const sources = board.querySelectorAll<HTMLButtonElement>('[data-source]');
  const cancel = () => {
    if (pending) void api.cancelReview('series:'+id, pending).catch(()=>{});
    pending = '';
    input.disabled = !packs.length;
    submit.textContent = submitText;
  };

  function show(number: number, point?: number) {
    const pack = packs[number-1];
    if(!pack) return;
    const quote = point === undefined ? pack.content : points[point].source.quote;
    const version = get('#source-version');
    version.textContent = date(pack.updatedAt);
    version.title = pack.updatedAt;
    excerpt.innerHTML = `<div class="source-name"><strong>[${number}] ${esc(pack.title)}</strong>
      <span class="badge badge-ok">${tr('已核准','Approved')}</span></div>${esc(quote)}`;
    excerpt.scrollTop = 0;
    sources.forEach(b=>b.setAttribute('aria-pressed',String(Number(b.dataset.source)===number)));
    response.querySelectorAll('button').forEach((b,i)=>b.setAttribute('aria-pressed',String(i===point)));
  }
  select.onchange = () => {
    const next = select.value;
    select.value = id;
    if (next!==id) {
      voice.reset();
      cancel();
      input.value = '';
      response.textContent = '';
      switchTo(next);
    }
  };
  sources.forEach((b,i)=>b.onclick=()=>show(i+1));
  show(1);
  form.onsubmit = async e => {
    e.preventDefault();
    if(pending) {
      cancel();
      response.textContent = tr('已停止。','Stopped.');
      return;
    }
    if(!input.value.trim() || !packs.length) return;
    const request = pending = crypto.randomUUID();
    input.disabled = true;
    submit.textContent = tr('停止','Stop');
    mode.textContent = '';
    response.textContent = tr('正在核对资料…','Checking sources…');
    try {
      const result = await seriesApi.askMaterials(id,packs,request,model?.key??'',input.value);
      if(pending!==request || !form.isConnected) return;
      points = result.points;
      mode.textContent = result.model || lookup;
      const warning = !points.length ? tr('没有找到足够的依据。请换个关键词或补充资料。','Insufficient evidence. Try other keywords or add materials.')
        : result.model ? tr('部分问题缺少资料支持。','Part of the question lacks supporting evidence.')
        : model ? tr('未获得有效的 AI 回答，当前仅显示原文摘录。','No usable AI answer. Showing source excerpts only.')
        : tr('当前为原文摘录。使用 AI 总结需配置本地模型并开启保存回答。','Source excerpts only. AI summaries require a local model and saved answers enabled.');
      response.innerHTML = points.map(({text,source},i)=>`<div>${esc(text)} <button class="badge badge-accent"
        aria-label="${esc(tr('查看原文','Read source')+' '+source.document+' · '+packs[source.document-1].title)}"
        data-cite="${i}">[${source.document}]</button></div>`).join('')+
        (result.missing?`<div class="quiet"><span class="badge badge-warn">${tr('待核实','To verify')}</span> ${warning}</div>`:'');
      response.querySelectorAll('button').forEach((b,i)=>b.onclick=()=>show(points[i].source.document,i));
      if(points.length) show(points[0].source.document,0);
      get('.ws-body').scrollTop = 0;
    } catch {
      if(pending===request) response.textContent = tr('无法核对资料或模型。请返回系列资料，刷新后重试。','Could not verify materials or model. Reopen Materials and try again.');
    } finally {
      if(pending===request) {
        pending = '';
        input.disabled = false;
        submit.textContent = submitText;
        input.focus();
        input.select();
      }
    }
  };
  return () => { voice.reset(); cancel(); };
}
