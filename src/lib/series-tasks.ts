import { esc } from './dom';
import type { Evidence } from './series-api';
import { actionDraft, actionRows, seriesActions, type ActionBoard, type ActionFields, type SeriesAction } from './series-actions';

import { githubSheet } from './github-sheet';
import { suggestAction } from './action-suggestions';

interface Options {
  id: string; title: string; zh: boolean; data: Evidence;
  tr: (zh: string, en: string) => string;
  heading: (sessionId: string) => string;
  pop: HTMLDialogElement;
  sheet: (title: string, body: string) => void;
  updated: (next: ActionBoard) => void;
}

export function mountActions(root: HTMLElement, board: ActionBoard, opts: Options) {
  const { tr, id, zh, title, data, heading, updated, pop, sheet } = opts;
  const now = new Date();
  const today = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0,10);
  const labels = { blocked:tr('受阻','Blocked'), open:tr('待跟进','Open'), closed:tr('已完成','Done') };
  const filters = [tr('全部','All'),tr('待确认','No owner'),labels.blocked,tr('逾期','Overdue'),tr('跨会','Recurring')];
  let filter = 0, rows = actionRows(data, board, today);
  let selected: SeriesAction | undefined = rows.find(r=>r.status==='blocked') ?? rows[0];
  const button = (key:string, text:string, style='btn compact') => `<button type="button" class="${style}" data-task="${key}">${text}</button>`;
  const cite = (sid:string) => `<button type="button" class="es-tag" data-do="cite:${esc(sid)}">M${data.sources.findIndex(s=>s.sessionId===sid)+1}</button>`;
  root.classList.add('task-board');
  root.innerHTML = `<div class="task-toolbar"><div class="task-filters"></div>
    <input type="search" class="text-input" aria-label="${tr('筛选待办','Filter actions')}" placeholder="${tr('标题、负责人或 M#','Title, owner, M#')}">
    ${button('add',tr('从笔记新建','From notes'))}${button('draft',tr('跟进草稿','Draft follow-up'))}</div>
    <div class="task-columns"><div class="task-list"></div><aside class="task-detail"></aside></div>`;
  const list = root.querySelector<HTMLElement>('.task-list')!;
  const detail = root.querySelector<HTMLElement>('.task-detail')!;
  const query = root.querySelector<HTMLInputElement>('[type=search]')!;
  const matches = (r: SeriesAction, i:number) => !i || (r.status !== 'closed' &&
    [true,!r.owner,r.status==='blocked',r.overdue,r.refs.length>1][i]);
  function draw() {
    root.querySelector('.task-filters')!.innerHTML = filters.map((label,i) => button('filter-'+i,
      label+' '+rows.filter(r=>matches(r,i)).length, i===filter?'es-tag':'es-link')).join('');
    const term = query.value.trim().toLowerCase();
    const visible = rows.filter(r=>matches(r,filter) &&
      [r.title,r.owner,...r.refs.map(ref=>'M'+ref.number)].some(v=>v?.toLowerCase().includes(term)));
    list.innerHTML = Object.entries(labels).map(([key,label])=>{
      const group = visible.filter(r=>r.status===key);
      if (!group.length) return '';
      return `<h3 data-state="${key}">${label} · ${group.length}</h3>`+group.map(r=>`<article aria-current="${selected?.id===r.id}">
        ${button('pick-'+r.id,esc(r.title),'task-title')}
        <div class="task-meta"><span>${esc(r.owner ?? tr('负责人待确认','No owner'))}</span>
        <span class="${r.overdue?'warn':''}">${r.due??''} ${r.overdue?tr('逾期','Overdue'):''}</span>
        ${r.refs.length>1?`<span>${tr('跨','Across ')}${r.refs.length}${tr(' 场',' meetings')}</span>`:''}
        ${r.refs.map(ref=>cite(ref.sessionId)).join('')}</div>
        ${r.reason?`<div class="warn">${esc(r.reason)}</div>`:''}
        ${r.needsRelink?`<div class="warn">${tr('请核对来源','Verify sources')}</div>`:''}</article>`).join('');
    }).join('') || `<p class="quiet">${rows.length?tr('没有匹配项。','No matches.'):tr('从纪要中选出待办。多次提及的同一件事只需跟进一次。','Pick related notes to track one commitment across meetings.')}</p>`;
  }
  const linkCount = (count:number) =>
    tr('关联证据','Link evidence')+' · '+count+' '+tr('场',count===1?'meeting':'meetings');
  function edit(row?:SeriesAction) {
    selected = row;
    draw();
    const items = data.items.map((item,i)=>({ ...item, number:i+1 })).sort((a,b)=>
      Number(row?.keys.includes(b.key)??false)-Number(row?.keys.includes(a.key)??false));
    detail.innerHTML=`<form><div class="es-row"><strong>${row?tr('待办详情','Action'):tr('从笔记新建','New action')}</strong>
      ${row?button('complete',row.status==='closed'?tr('重新打开','Reopen'):tr('标记完成','Mark done')):''}</div>
      <label>${tr('标题','Title')}<input class="text-input" required maxlength="240" name="title" value="${esc(row?.title??'')}"></label>
      <div class="task-pair"><label>${tr('状态','Status')}<select class="text-input" name="status">${Object.entries(labels).map(([k,s])=>`<option value="${k}" ${k===(row?.status??'open')?'selected':''}>${s}</option>`).join('')}</select></label>
      <label>${tr('截止日期','Due')}<input class="text-input" type="date" name="due" value="${row?.due??''}"></label></div>
      <label>${tr('负责人','Owner')}<input class="text-input" name="owner" maxlength="100" value="${esc(row?.owner??'')}"></label>
      <label><input type="checkbox" name="confirmed" ${row?.owner?'checked':''}> ${tr('已明确确认负责人','Owner confirmed')}</label>
      <label class="task-reason">${tr('受阻原因','Blocker')}<textarea class="text-input" name="reason" rows="2" maxlength="500">${esc(row?.reason??'')}</textarea></label>
      <details ${!row||row.needsRelink?'open':''}><summary>${linkCount(row?.refs.length??0)}</summary>
        ${items.map(item=>`<div class="task-proof"><label><input type="checkbox" name="keys" value="${esc(item.key)}" ${row?.keys.includes(item.key)?'checked':''}>
          E${item.number} · ${esc(item.text)}</label><div>${item.sources.map(cite).join(' ')}</div></div>`).join('')}
      </details>${row?.needsRelink?`<label><input name="repair" type="checkbox" required> ${tr('已核对来源变更','Source changes reviewed')}</label>`:''}
      ${row?.refs.map(ref=>`<button type="button" class="es-link" data-do="cite:${esc(ref.sessionId)}">M${ref.number} · ${heading(ref.sessionId)}</button>`).join('')??''}
      <footer>${row && !row.needsRelink ? button('github',row.github?.number ? 'GitHub #'+row.github.number : 'GitHub'):''}<div role="status"></div><button class="btn btn-primary compact">${tr('保存待办','Save action')}</button></footer>
      </form>`;
    detail.scrollTop=0;
    const form = detail.querySelector('form')!;
    const status = form.querySelector<HTMLSelectElement>('select')!;
    const notice = form.querySelector<HTMLElement>('[role=status]')!;
    const owner = form.querySelector<HTMLInputElement>('[name=owner]')!;
    const confirmed = form.querySelector<HTMLInputElement>('[name=confirmed]')!;
    owner.oninput=()=>{confirmed.checked=false;};
    const reflect = () => {form.querySelector<HTMLElement>('.task-reason')!.hidden=status.value!=='blocked';};
    status.onchange=reflect;
    reflect();
    const fields = { title: form.querySelector<HTMLInputElement>('[name=title]')!,
      owner, due: form.querySelector<HTMLInputElement>('[name=due]')! };
    const edited = new Set<string>();
    const selectedNotes = new Map(items.filter(i=>row?.keys.includes(i.key)).map(i=>[i.key,i] as const));
    const refreshEmptyDate = () => {
      // WebKit can keep a stale invalid state after a suggested date is cleared.
      if (!fields.due.value && fields.due.validity.valid) fields.due.setCustomValidity('');
    };
    fields.due.addEventListener('input',refreshEmptyDate);
    if (!row) {
      for (const input of Object.values(fields)) {
        input.addEventListener('input', () => edited.add(input.name));
      }
    }
    form.onchange=e=>{
      const box = e.target as HTMLInputElement;
      if (box.name!=='keys') return;
      const item = items.find(i=>i.key===box.value);
      if (box.checked && item) selectedNotes.set(box.value,item);
      else selectedNotes.delete(box.value);
      const picked = [...selectedNotes.values()];
      form.querySelector('summary')!.textContent=linkCount(new Set(picked.flatMap(i=>i.sources)).size);
      if (row) return;
      const draft = suggestAction(picked.map(i=>i.text));
      for (const key of ['title','owner','due'] as const) {
        if (!edited.has(key)) fields[key].value=draft[key];
      }
      refreshEmptyDate();
      confirmed.checked=false;
      notice.textContent='';
    };
    form.onsubmit=async e=>{
      e.preventDefault();
      const values=new FormData(form);
      const value = (key:string) => String(values.get(key)??'').trim();
      const keys=values.getAll('keys').map(String);
      if (!keys.length) {notice.textContent=tr('请选纪要来源','Select evidence');return;}
      if (owner.value.trim()&&!confirmed.checked) {notice.textContent=tr('请确认负责人或留空','Confirm or clear owner');return;}
      const fields:ActionFields={title:value('title'),owner:value('owner')||null,due:value('due')||null,
        status:status.value as ActionFields['status'],reason:status.value==='blocked'?value('reason')||null:null};
      root.inert=true;
      try {
        const next=await seriesActions(id,data.revision,board.revision,{kind:'put',id:row?.id??null,fields,keys,repairSources:values.has('repair')});
        if (!root.isConnected) return;
        const target=row?.id??Object.keys(next.actions).find(k=>!board.actions[k]);
        board=next;updated(next);
        rows=actionRows(data,board,today);
        edit(rows.find(r=>r.id===target));
        detail.querySelector('[role=status]')!.textContent=tr('已保存','Saved');
      } catch (err) {
        notice.textContent=String(err)==='duplicate'?tr('来源已关联其他待办','Evidence already tracked'):tr('未保存，请检查来源或刷新','Check sources and reload');
      } finally {root.inert=false;}
    };
    const github=form.querySelector<HTMLButtonElement>('[data-task=github]');
    if (github && row) {
      form.addEventListener('input',()=>{github.disabled=true;notice.textContent=tr('请先保存','Save changes first');});
      github.onclick=()=>githubSheet(pop,sheet,tr,id,board,row,next=>{
        if (!root.isConnected) return;
        board=next;
        updated(next);
        rows=actionRows(data,board,today);
        edit(rows.find(r=>r.id===row.id));
      });
    }
    const complete = form.querySelector<HTMLButtonElement>('[data-task=complete]');
    if (complete) complete.onclick=()=>{status.value=row?.status==='closed'?'open':'closed';reflect();form.requestSubmit();};
  }

  async function draft() {
    root.inert=true;
    try {
      const fresh=await seriesActions(id,data.revision);
      if (!root.isConnected) return;
      if (fresh.revision!==board.revision) throw new Error('stale');
      rows=actionRows(data,fresh,today);
    } catch {
      if (root.isConnected) sheet(tr('请刷新待办','Refresh actions'),
        tr('无法核实最新来源，请重新打开系列。','Could not verify current sources. Reopen the series.'));
      return;
    } finally {root.inert=false;}
    sheet(tr('跟进草稿 · 仅本地，不发送','Follow-up draft · Local only'),`<div class="task-meta">
      ${[tr('包含受阻','Blocked'),tr('包含待跟进','Open'),tr('提示待确认负责人','Flag missing owners'),tr('仅逾期','Overdue only')].map((name,i)=>
        `<label><input type="checkbox" ${i<3?'checked':''}>${name}</label>`).join('')}</div>
      <textarea class="text-input" readonly rows="12" aria-label="${tr('跟进草稿','Draft')}"></textarea>
      ${button('select',tr('选中全文','Select all'))}`);
    const text=pop.querySelector('textarea')!;
    const checks=Array.from(pop.querySelectorAll<HTMLInputElement>('input'));
    const refresh=()=>{
      const [blocked,open,flagMissingOwners,overdueOnly]=checks.map(c=>c.checked);
      text.value=actionDraft(title,rows,{blocked,open,flagMissingOwners,overdueOnly},zh)||tr('暂无可跟进的待办。','No matching open actions.');
    };
    checks.forEach(c=>c.onchange=refresh);
    pop.querySelector<HTMLButtonElement>('[data-task=select]')!.onclick=()=>text.select();
    refresh();
  }
  root.onclick=e=>{
    const key=(e.target as HTMLElement).closest<HTMLButtonElement>('[data-task]')?.dataset.task;
    if (key==='add') edit();
    if (key==='draft') void draft();
    if (key?.startsWith('filter-')) { filter=Number(key.slice(7)); draw(); }
    if (key?.startsWith('pick-')) edit(rows.find(r=>r.id===key.slice(5)));
  };
  query.oninput=draw;
  edit(selected);
}
