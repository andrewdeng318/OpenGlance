import { esc } from './dom';
import { briefChanges, briefItems, followUpIds, seriesApi, type Agenda, type Book, type Edition, type Evidence, type Label } from './series-api';

export interface SeriesChoice {
  id: string;
  name: string;
  title: string;
  brief: Edition | null;
  focusId?: string;
  agenda?: Agenda;
  vocabularyVersion?: string;
}

type Translate = (zh: string, en: string) => string;

export async function prepareBrief(
  popup: HTMLDialogElement, book: Book, data: Evidence | null, id: string,
  current: SeriesChoice | undefined, initialFocus: string | Agenda | undefined, tr: Translate
) {
  const root = popup.querySelector<HTMLElement>('#meeting-brief')!;
  const apply = popup.querySelector<HTMLButtonElement>('[data-do="use-series"]')!;
  const full = data?.approved?.text ? data.approved : null;
  const eligible = followUpIds(data);
  const same = current?.id === id;
  const scope = initialFocus ?? (same ? current.agenda ?? current.focusId : undefined);
  const focus = typeof scope === 'string' ? scope : undefined;
  const agenda = typeof scope === 'object' ? scope : undefined;
  if (agenda && agenda.version !== full?.version) throw new Error('stale');
  const glossary = await seriesApi.vocabulary(id);
  const dates = new Map(data?.sources.map(s=>[s.sessionId,s.startedAt]));
  const source = (key:string) => {
    const time = dates.get(key);
    const date = time ? new Date(time).toLocaleString(tr('zh-CN','en'),{dateStyle:'medium',timeStyle:'short'}) : '';
    return esc([date,book.titles[key]].filter(Boolean).join(' · '));
  };
  let selected: SeriesChoice | undefined;
  let generation = 0;
  root.innerHTML=`<label class="field">${tr('本场标题（可选）','Meeting title (optional)')}
    <input id="series-title" type="text" maxlength="120" value="${same?esc(current.title):''}"></label>
    <div class="prep-controls">
      <div class="group" role="group" aria-label="${tr('上下文承接方式','Context scope')}">
        <button id="whole" type="button">${tr('接续整个系列','Entire series')}</button>
        <button id="follow" type="button">${tr('跟进某一场','Follow up')}</button>
        ${agenda?`<button id="agenda" type="button">${tr('所选议程','Agenda')}</button>`:''}
      </div>
      <label><input type="checkbox" id="link-only" ${!full||same&&!current.brief?'checked':''} ${!full?'disabled':''}>
        ${tr('仅关联不带入','Link only')}</label>
    </div>
    <select id="follow-meeting" aria-label="${tr('选择要跟进的会议','Meeting to follow up')}" hidden>
      ${eligible.map(key=>`<option value="${esc(key)}" ${key===focus?'selected':''}>${source(key)}</option>`).join('')}
    </select>
    ${glossary.terms.length?`<div class="glossary">
      <label><input type="checkbox" id="correct-terms" ${same && current.vocabularyVersion===glossary.version?'checked':''}>
        ${tr('本场转写使用系列术语纠错','Correct this meeting’s transcripts')} · ${glossary.terms.length}</label>
      <details><summary>${tr('查看术语','View glossary')}</summary>
        ${glossary.terms.map(t=>`<p>${esc(t.aliases.join(', '))} → <b>${esc(t.name)}</b></p>`).join('')}</details></div>`:''}
    <div class="prep-scroll" aria-live="polite"></div>`;
  const title = root.querySelector<HTMLInputElement>('#series-title')!;
  const whole = root.querySelector<HTMLButtonElement>('#whole')!;
  const follow = root.querySelector<HTMLButtonElement>('#follow')!;
  const chosen = root.querySelector<HTMLButtonElement>('#agenda');
  const correct = root.querySelector<HTMLInputElement>('#correct-terms');
  const only = root.querySelector<HTMLInputElement>('#link-only')!;
  const meeting = root.querySelector<HTMLSelectElement>('#follow-meeting')!;
  const panel = root.querySelector<HTMLElement>('.prep-scroll')!;

  function draw(brief:Edition, focusId?:string, subset?:Agenda) {
    const numbers = new Map(brief.sourceIds.map((key,i)=>[key,i+1]));
    const previous = data?.previous;
    const changes = previous ? briefChanges(data!.items, brief, previous, tr) : null;
    const latest = brief.sourceIds.at(-1);
    const names = {
      current:tr('当前决定','Current decisions'), open:tr('待跟进','Open work'),
      conflicting:tr('待确认的分歧','Unresolved conflicts'), retired:tr('已完成或替代','Closed or superseded'),
      check:tr('待核对','To verify')
    };
    const order:Label[]=focusId?['open','conflicting','current']:['current','open','conflicting'];
    const rowsForBrief=briefItems(data!.items, brief.comparisons);
    const sections=order.map(label=>{
      const items=rowsForBrief.filter(i=>brief.labels[i.key]===label && (!subset||subset.keys.includes(i.key)) && (!focusId||label==='current'||i.sources.includes(focusId)));
      if(!items.length)return '';
      if(changes)items.sort((a,b)=>Number(changes.has(b.key))-Number(changes.has(a.key)));
      const rows=items.map(item=>{
        const refs=item.sources.filter(key=>numbers.has(key));
        const change=changes ? changes.get(item.key) :
          latest&&refs.length===1&&refs[0]===latest?tr('最近纳入的会议新增','New in latest included meeting'):'';
        return `<li>${change?`<span class="prep-tag">${change}</span>`:''}${esc(item.text)}
          <span class="prep-links">${refs.map(key=>`<button type="button" data-source="${esc(key)}" title="${source(key)}"
            aria-label="${tr('查看来源','Source')} M${numbers.get(key)} · ${source(key)}">M${numbers.get(key)}</button>`).join('')}</span></li>`;
      }).join('');
      const prompt=label==='open'?tr('进展如何，下一步由谁跟进？','What changed and who takes the next step?'):
        label==='conflicting'?tr('本次以哪个方案为准？','Which option should we adopt?'):'';
      return `<h3>${names[label]} · ${items.length}${prompt?' · '+prompt:''}</h3><ul>${rows}</ul>`;
    }).join('');
    const closed=previous&&!focusId&&!subset?data!.items.filter(i=>brief.labels[i.key]==='retired'&&
      ['current','open','conflicting'].includes(previous.labels[i.key])):[];
    const missing=data!.sources.length-brief.sourceIds.length;
    panel.innerHTML=`<p class="sub">${focusId?tr('只跟进这场未决事项，保留系列最新决定。','Only unresolved work from this meeting, with current decisions.'):
      subset?tr('只带入已勾选的议程','Selected agenda only'):tr('已确认的整合简报','Approved brief')} · ${brief.estimatedTokens} tokens
      ${missing?' · '+tr(`${missing} 场未纳入`,`${missing} meetings excluded`):''}</p>
      <section class="prep-card">${sections}</section>
      ${closed.length?`<details><summary>${tr('较上版已完成或替代，不带入','Closed since previous approval, excluded')} · ${closed.length}</summary>
        <ul>${closed.map(i=>`<li>${esc(i.text)}</li>`).join('')}</ul></details>`:''}
      <details><summary>${tr('查看将带入的完整原文','Inspect exact context')}</summary><pre>${esc(brief.text)}</pre></details>`;
    panel.querySelectorAll<HTMLButtonElement>('[data-source]').forEach(button=>{
      button.onclick=()=>{
        const key=button.dataset.source!;
        const excerpt=data!.items.filter(i=>i.sources.includes(key));
        const detail=document.createElement('dialog');
        detail.setAttribute('aria-label',tr('来源纪要','Source notes'));
        detail.innerHTML=`<h2>${source(key)}</h2><p>${tr('原纪要 · 仅供核对，不会额外带入','Source notes for review only. No additional context.')}</p>
          <ul>${excerpt.map(i=>`<li>${i.heading?esc(i.heading)+' · ':''}${esc(i.text)}</li>`).join('')}</ul>
          <div class="actions"><button class="outline" type="button">${tr('返回简报','Back to brief')}</button></div>`;
        popup.append(detail);
        detail.addEventListener('close',()=>detail.remove(),{once:true});
        detail.querySelector('button')!.onclick=()=>detail.close();
        detail.showModal();
      };
    });
  }

  async function update(focused:boolean, subset?:Agenda) {
    const step=++generation;
    const linked=only.checked;
    const focusId=focused&&!linked?meeting.value:undefined;
    selected=undefined;
    apply.disabled=true;
    whole.disabled=linked;
    follow.disabled=linked||!eligible.length;
    whole.setAttribute('aria-pressed',String(!focused&&!linked&&!subset));
    if(chosen) {
      chosen.disabled=linked;
      chosen.setAttribute('aria-pressed',String(!!subset&&!linked));
    }
    follow.setAttribute('aria-pressed',String(focused&&!linked));
    meeting.hidden=!focused||linked;
    panel.scrollTop=0;
    panel.textContent=tr('正在读取简报…','Loading brief…');
    let brief=linked?null:full;
    if(focusId || subset) {
      try {
        const scoped=await seriesApi.evidence(id,focusId,subset?.keys);
        if(step!==generation||!root.isConnected)return;
        if(!scoped.approved||scoped.revision!==data?.revision)throw new Error('stale');
        brief=scoped.approved;
      } catch {
        if(step===generation)panel.textContent=tr('会议或简报已更新，请重新选择。','The meeting or brief changed. Select it again.');
        return;
      }
    }
    if(brief)draw(brief,focusId,subset);
    else panel.innerHTML=`<p>${full?tr('保存并结束后归入系列，不带入任何历史简报。','Save and end to link this meeting without prior context.'):
      tr('尚无可用的已确认简报。本场只关联，稍后可在系列中整理。','No approved brief. Link now and organize the series later.')}</p>`;
    selected={id,name:book.series[id],title:'',brief,focusId,agenda:subset};
    apply.disabled=false;
  }
  whole.onclick=()=>void update(false);
  follow.onclick=meeting.onchange=()=>void update(true);
  if(chosen)chosen.onclick=()=>void update(false,agenda);
  only.onchange=()=>void update(false,only.checked?undefined:agenda);
  if(focus&&!eligible.includes(focus))throw new Error('stale');
  await update(!!focus,agenda);
  return () => selected ? {...selected,title:title.value.trim(),vocabularyVersion:correct?.checked?glossary.version:undefined} : undefined;
}
