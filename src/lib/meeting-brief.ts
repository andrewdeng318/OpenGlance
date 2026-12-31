import { esc } from './dom';
import { materialSize } from './material-selection';
import type { ContextPack } from './types';
import { upToDate } from './series-api';
import { briefChanges, carryItems, followUpIds, seriesApi, type Agenda, type Book, type Edition, type Evidence, type Label } from './series-api';

export interface SeriesChoice {
  id: string;
  name: string;
  title: string;
  brief: Edition | null;
  linkOnly: boolean;
  materials: ContextPack[];
  recurringIds: string[];
  focusId?: string;
  agenda?: Agenda;
  vocabularyVersion?: string;
  format?: {version: string; headings: string[]};
}

type Translate = (zh: string, en: string) => string;

export async function prepareBrief(
  popup: HTMLDialogElement, book: Book, data: Evidence | null, id: string,
  current: SeriesChoice | undefined, initialFocus: string | Agenda | undefined, tr: Translate, draftTitle = ''
) {
  const root = popup.querySelector<HTMLElement>('#meeting-brief')!;
  const apply = popup.querySelector<HTMLButtonElement>('[data-do="use-series"]')!;
  const full = data?.approved?.text ? data.approved : null;
  const eligible = followUpIds(data);
  const same = current?.id === id;
  const scope = initialFocus ?? (same ? current.agenda ?? current.focusId : undefined);
  const focus = typeof scope === 'string' ? scope : undefined;
  const requested = typeof scope === 'object' ? scope : undefined;
  if (requested && requested.version !== full?.version) throw new Error('stale');
  const agenda = requested?.keys.length ? requested : undefined;
  const [glossary, library] = await Promise.all([seriesApi.vocabulary(id), seriesApi.materials(id)]);
  const pins = library.filter(ref => ref.approved);
  const canInclude = !!full || pins.some(upToDate) || glossary.terms.length > 0 || glossary.headings.length > 0;
  const linkOnly = !canInclude || requested?.keys.length === 0 || (same && current.linkOnly);
  const saved = same && !current.linkOnly ? current.materials : undefined;
  const temporary = saved?.filter(p=>!current?.recurringIds.includes(p.id) && !pins.some(r=>r.current.id===p.id)) ?? [];
  const chosenIds = new Set(pins.filter(r => {
    if (!upToDate(r)) return false;
    if (saved) return saved.some(p => p.id === r.current.id && p.updatedAt === r.current.updatedAt);
    // Attaching a voice note does not put it into the next meeting by itself.
    return r.current.sourceKind !== 'voice-note';
  }).map(r => r.current.id));
  const dates = new Map(data?.sources.map(s=>[s.sessionId,s.startedAt]));
  const source = (key:string) => {
    const time = dates.get(key);
    const date = time ? new Date(time).toLocaleString(tr('zh-CN','en'),{dateStyle:'medium',timeStyle:'short'}) : '';
    return esc([date,book.titles[key]].filter(Boolean).join(' · '));
  };
  let selected: SeriesChoice | undefined;
  let generation = 0;
  root.innerHTML=`<label class="field">${tr('本场标题（可选）','Meeting title (optional)')}
    <input id="series-title" type="text" maxlength="120" value="${esc(draftTitle)}"></label>
    <div class="prep-controls">
      <div class="group" role="group" aria-label="${tr('上下文承接方式','Context scope')}">
        <button id="whole" type="button">${tr('接续整个系列','Entire series')}</button>
        <button id="follow" type="button">${tr('跟进某一场','Follow up')}</button>
        ${agenda?`<button id="agenda" type="button">${tr('所选议程','Agenda')}</button>`:''}
      </div>
      <label><input type="checkbox" id="link-only" ${linkOnly?'checked':''} ${!canInclude?'disabled':''}>
        ${tr('仅关联不带入','Link only')}</label>
    </div>
    <select id="follow-meeting" aria-label="${tr('选择要跟进的会议','Meeting to follow up')}" hidden>
      ${eligible.map(key=>`<option value="${esc(key)}" ${key===focus?'selected':''}>${source(key)}</option>`).join('')}
    </select>
    ${glossary.headings.length?`<div class="glossary">
      <label><input type="checkbox" id="use-format" ${!same || current.linkOnly || !!current.format ? 'checked' : ''}>
        ${tr('本场使用项目纪要格式','Use project recap headings')}</label>
      <p>${esc(glossary.headings.join(' · '))}</p></div>`:''}
    ${glossary.terms.length?`<div class="glossary">
      <label><input type="checkbox" id="correct-terms" ${same && current.vocabularyVersion===glossary.version?'checked':''}>
        ${tr('本场转写使用系列术语纠错','Correct this meeting’s transcripts')} · ${glossary.terms.length}</label>
      <details><summary>${tr('查看术语','View glossary')}</summary>
        ${glossary.terms.map(t=>`<p>${esc(t.aliases.join(', '))} → <b>${esc(t.name)}</b></p>`).join('')}</details></div>`:''}
    <div class="prep-scroll"><div id="brief-preview"></div><div id="recurring"></div></div>
    <div class="prep-total" role="status"></div>`;
  const title = root.querySelector<HTMLInputElement>('#series-title')!;
  const whole = root.querySelector<HTMLButtonElement>('#whole')!;
  const follow = root.querySelector<HTMLButtonElement>('#follow')!;
  const chosen = root.querySelector<HTMLButtonElement>('#agenda');
  const format = root.querySelector<HTMLInputElement>('#use-format');
  const correct = root.querySelector<HTMLInputElement>('#correct-terms');
  const only = root.querySelector<HTMLInputElement>('#link-only')!;
  const meeting = root.querySelector<HTMLSelectElement>('#follow-meeting')!;
  const panel = root.querySelector<HTMLElement>('#brief-preview')!;
  const recurring = root.querySelector<HTMLElement>('#recurring')!;
  const total = root.querySelector<HTMLElement>('.prep-total')!;
  function refresh() {
    if (!selected) return;
    const recurring = selected.linkOnly ? [] : pins.filter(r=>upToDate(r) && chosenIds.has(r.current.id)).map(r=>r.current);
    selected.recurringIds = recurring.map(p=>p.id);
    selected.materials = selected.linkOnly ? [] : [...recurring, ...temporary];
    const size = materialSize(selected.materials, selected.brief?.text);
    total.classList.toggle('over', size.over);
    total.textContent = `${size.count} / 12 · ${size.tokens} / 4,000 tokens` +
      (size.over ? tr(' · 请减少资料',' · Remove material to continue') : '');
    apply.disabled = size.over;
  }
  recurring.onchange = e => {
    const input = e.target as HTMLInputElement;
    const key = input.dataset.pin;
    if (!key) return;
    if (input.checked) chosenIds.add(key); else chosenIds.delete(key);
    refresh();
  };

  function draw(brief:Edition, focusId?:string, subset?:Agenda) {
    const numbers = new Map(brief.sourceIds.map((key,i)=>[key,i+1]));
    const citation = (key:string) => {
      const time=dates.get(key);
      const date=time?new Date(time).toLocaleDateString(tr('zh-CN','en'),{dateStyle:'medium'}):tr('日期未知','Date unknown');
      return `<button type="button" data-source="${esc(key)}" title="${source(key)}"
        aria-label="${tr('查看依据','View evidence')} M${numbers.get(key)} · ${source(key)}">M${numbers.get(key)} · ${esc(date)}</button>`;
    };
    const previous = data?.previous;
    const changes = previous ? briefChanges(data!.items, brief, previous, tr) : null;
    const latest = brief.sourceIds.at(-1);
    const names = {
      current:tr('当前决定','Current decisions'), open:tr('待跟进','Open work'),
      conflicting:tr('待确认的分歧','Unresolved conflicts'), retired:tr('已完成或替代','Closed or superseded'),
      check:tr('待核对','To verify')
    };
    const order:Label[]=focusId?['open','conflicting','current']:['current','open','conflicting'];
    const rowsForBrief=carryItems(data!.items, brief);
    let question='', rank=0;
    const sections=order.map(label=>{
      // carryItems already limits open work to the scoped brief's exact meeting IDs.
      const items=rowsForBrief.filter(i=>brief.labels[i.key]===label &&
        (!subset||label==='open'||subset.keys.includes(i.key)) && (!focusId||label==='current'||i.sources.includes(focusId)));
      if(!items.length)return '';
      if(changes)items.sort((a,b)=>Number(changes.has(b.key))-Number(changes.has(a.key)));
      const rows=items.map(item=>{
        const refs=item.sources.filter(key=>numbers.has(key)).sort((a,b)=>numbers.get(b)!-numbers.get(a)!);
        const first=refs[0];
        const score=(label==='current'?0:brief.sourceIds.length)+numbers.get(first)!;
        if(first && score>rank) {
          rank=score;
          const next=label==='open'?tr('进展如何，下一步由谁跟进？','What changed and who takes the next step?'):
            label==='conflicting'?tr('本次以哪个方案为准？','Which option should we adopt?'):
              tr('这项决定现在仍然有效吗？','Does this decision still stand?');
          question=`<div class="prep-question"><strong>${tr('建议追问','Suggested question')}</strong>
            <p>${esc(item.text)} · ${next}</p><span class="prep-links">${citation(first)}</span></div>`;
        }
        const change=changes ? changes.get(item.key) :
          latest&&refs.length===1&&refs[0]===latest?tr('最近纳入的会议新增','New in latest included meeting'):'';
        return `<li>${change?`<span class="prep-tag">${change}</span>`:''}${esc(item.text)}
          <span class="prep-links">${refs.slice(0,1).map(citation).join('')}</span>
          ${refs.length>1?`<details><summary>${tr('更早依据','Earlier evidence')} · ${refs.length-1}</summary>
            <span class="prep-links">${refs.slice(1).map(citation).join('')}</span></details>`:''}</li>`;
      }).join('');
      return `<h3>${names[label]} · ${items.length}</h3><ul>${rows}</ul>`;
    }).join('');
    const closed=previous&&!focusId&&!subset?data!.items.filter(i=>brief.labels[i.key]==='retired'&&
      ['current','open','conflicting'].includes(previous.labels[i.key])):[];
    const missing=data!.sources.length-brief.sourceIds.length;
    panel.innerHTML=`<p class="sub">${focusId?tr('只跟进这场未决事项，保留系列最新决定。','Only unresolved work from this meeting, with current decisions.'):
      subset?tr('只带入已勾选的议程','Selected agenda only'):tr('已确认的整合简报','Approved brief')} · ${brief.estimatedTokens} tokens
      ${missing?' · '+tr(`${missing} 场未纳入`,`${missing} meetings excluded`):''}</p>
      <section class="prep-card">${sections}</section>${question}
      ${closed.length?`<details><summary>${tr('较上版已完成或替代，不带入','Closed since previous approval, excluded')} · ${closed.length}</summary>
        <ul>${closed.map(i=>`<li>${esc(i.text)}</li>`).join('')}</ul></details>`:''}
      <details><summary>${tr('查看将带入的完整原文','Inspect exact context')}</summary><pre>${esc(brief.text)}</pre></details>`;
    panel.querySelectorAll<HTMLButtonElement>('[data-source]').forEach(button=>{
      button.onclick=async()=>{
        const key=button.dataset.source!;
        const step=generation;
        const detail=document.createElement('dialog');
        detail.setAttribute('aria-label',tr('来源纪要','Source notes'));
        detail.innerHTML=`<h2>${source(key)}</h2><p>${tr('原纪要 · 仅供核对，不会额外带入','Source notes for review only. No additional context.')}</p>
          <div role="status">${tr('正在核对…','Checking…')}</div>
          <div class="actions"><button class="outline" type="button">${tr('返回简报','Back to brief')}</button></div>`;
        popup.append(detail);
        detail.addEventListener('close',()=>detail.remove(),{once:true});
        detail.querySelector('button')!.onclick=()=>detail.close();
        detail.showModal();
        const result=detail.querySelector<HTMLElement>('[role=status]')!;
        try {
          const checked=await seriesApi.preparation(id,focusId,subset?.keys,key);
          if (!detail.open || step!==generation) return;
          const excerpt=checked.items.filter(i=>i.sources.includes(key));
          if(checked.revision!==data!.revision || checked.approved?.version!==brief.version || !excerpt.length) throw new Error('stale');
          result.innerHTML=`<ul>${excerpt.map(i=>`<li>${i.heading?esc(i.heading)+' · ':''}${esc(i.text)}</li>`).join('')}</ul>`;
        } catch {
          result.textContent=tr('无法核对当前版本，请重新选择。','Cannot verify this version. Select it again.');
        }
      };
    });
  }

  async function update(focused:boolean, subset?:Agenda) {
    const step=++generation;
    const linked=only.checked;
    if (linked) subset=undefined;
    if (format) {
      format.disabled=linked;
      if (linked) format.checked=false;
    }
    if (correct) {
      correct.disabled=linked;
      if (linked) correct.checked=false;
    }
    const focusId=focused&&!linked?meeting.value:undefined;
    selected=undefined;
    apply.disabled=true;
    whole.disabled=linked;
    follow.disabled=linked||!full||!eligible.length;
    whole.setAttribute('aria-pressed',String(!focused&&!linked&&!subset));
    if(chosen) {
      chosen.disabled=linked;
      chosen.setAttribute('aria-pressed',String(!!subset&&!linked));
    }
    follow.setAttribute('aria-pressed',String(focused&&!linked));
    meeting.hidden=!focused||linked;
    panel.parentElement!.scrollTop=0;
    recurring.replaceChildren();
    total.textContent='';
    panel.textContent=tr('正在读取简报…','Loading brief…');
    let brief=linked?null:full;
    if(focusId || subset) {
      try {
        const scoped=await seriesApi.preparation(id,focusId,subset?.keys);
        if(step!==generation||!root.isConnected)return;
        if(!scoped.approved||scoped.revision!==data?.revision)throw new Error('stale');
        brief=scoped.approved;
      } catch {
        if(step===generation)panel.textContent=tr('会议或简报已更新，请重新选择。','The meeting or brief changed. Select it again.');
        return;
      }
    }
    if(brief)draw(brief,focusId,subset);
    else panel.innerHTML=`<p>${linked?tr('只归入系列，不带入简报或常用资料。','Link without the brief or recurring materials.'):
      tr('尚无已确认的简报，可先选用常用资料。','No approved brief yet. You can still use recurring materials.')}</p>`;
    if (pins.length) recurring.innerHTML=`<section class="prep-card"><h3>${tr('常用资料 · 仅调整本场','Recurring materials · this meeting only')}</h3>
      ${pins.map(ref=>`<div class="pin-row"><label><input type="checkbox" data-pin="${esc(ref.current.id)}"
        ${linked||!upToDate(ref)?'disabled':''} ${!linked&&chosenIds.has(ref.current.id)?'checked':''}>
        ${esc(ref.current.title)} · ${ref.current.estimatedTokens} tokens</label>
        ${upToDate(ref)?`<details><summary>${tr('查看原文','Review text')}</summary><pre>${esc(ref.current.content)}</pre></details>`:
          `<span class="sub">${ref.unavailable?tr('文件不可用，暂不带入。','Unavailable file excluded.'):tr('新版未带入，请在「系列资料」中核对。','New version excluded. Compare it in Materials.')}</span>`}</div>`).join('')}</section>`;
    selected={id,name:book.series[id],title:'',brief,focusId,agenda:subset,linkOnly:linked,materials:[],recurringIds:[]};
    refresh();
  }
  whole.onclick=()=>void update(false);
  follow.onclick=meeting.onchange=()=>void update(true);
  if(chosen)chosen.onclick=()=>void update(false,agenda);
  only.onchange=()=>void update(false,only.checked?undefined:agenda);
  if(focus&&!eligible.includes(focus))throw new Error('stale');
  await update(!!focus,agenda);
  return () => selected ? {...selected, title:title.value.trim(),
    format:format?.checked && !only.checked ? {version:glossary.version, headings:glossary.headings} : undefined,
    vocabularyVersion:correct?.checked?glossary.version:undefined} : undefined;
}
