/// <reference types="vite/client" />
import voiceStyles from '../styles/dictation.css?inline';
import styles from '../styles/series.css?inline';
import { api } from './api';
import { carryItems, briefItems, seriesApi, followUpIds, type Comparisons, type Evidence, type Label } from './series-api';
import { addedCitations, briefUpdates, reviewedUpdate } from './brief-updates';
import { decisionPairs, reviewDraft } from './series-comparison';
import type { SeriesQuote } from './series-speech';
import { mountSearch } from './series-search';
import { mountMaterials } from './material-qa';
import { seriesActions, type ActionBoard } from './series-actions';
import { mountActions } from './series-tasks';
import { mountAgenda } from './series-agenda';
import { contacts, mentions, type Directory, type ContactLink } from './series-contacts';
import { projectEvidence, upToDate, type Agenda, type Reference } from './series-api';
import type { ContextPack } from './types';
import { esc } from './dom';
import { ICON, logoSvg } from './icons';

interface Options {
  sessionId?: string;
  open: (id: string, quote?: SeriesQuote) => void;
  continue: (id: string, scope?: string | Agenda) => void;
}

const button = (action: string, text: string, css = '', disabled = false) =>
  `<button class="btn ${css}" data-do="${action}" ${disabled?'disabled':''}>${text}</button>`;

export async function openSeries(options: Options) {
  const [snap, sessions, library] = await Promise.all([api.getSnapshot(), api.listSavedSessions(), seriesApi.book()]);
  if (document.querySelector('.meeting-picker')) return;
  const zh = snap.settings.language === 'zh';
  const tr = (cn: string, en: string) => zh ? cn : en;
  const names = {
    current: tr('当前结论','Decisions'), open: tr('待跟进','Follow-ups'),
    conflicting: tr('存在分歧','Disputed'), check: tr('需核对','To verify'), retired: tr('已完成或替代','Closed or superseded')
  };
  const categories = Object.keys(names) as Label[];
  const statuses = {ready:tr('已有纪要','Notes ready'), pending:tr('缺少纪要','Needs notes'),
    stale:tr('纪要待更新','Refresh notes'), unavailable:tr('无法读取','Unavailable')};
  const count = (n:number) => tr(`${n} 场`, `${n} meeting${n===1?'':'s'}`);
  const date = (s?:string|null) => s ? new Date(s).toLocaleString(zh?'zh-CN':'en',{dateStyle:'medium',timeStyle:'short'}) : statuses.unavailable;
  const local = snap.localDestination;
  const complete = sessions.filter(s=>s.endedAt).sort((a,b)=>Date.parse(b.startedAt)-Date.parse(a.startedAt));
  const focusId = options.sessionId;
  let book = library;
  const seriesIds = () => [...new Set([...complete.map(s=>book.members[s.sessionId]).filter(Boolean),...Object.keys(book.series)])];
  let id = (focusId && book.members[focusId]) || seriesIds()[0] || '';
  const members = (key:string) => Object.keys(book.members).filter(s=>book.members[s]===key);
  const available = () => complete.filter(s=>!book.members[s.sessionId]);
  const heading = (sid:string) => esc(book.titles[sid] || date(complete.find(s=>s.sessionId===sid)?.startedAt));
  let data: Evidence | undefined;
  let labels: Record<string,Label> = {};
  let draftItems: Evidence['items'] = [];
  let comparisons: Comparisons = {};
  let pairs: ReturnType<typeof decisionPairs> = [];
  let page: 'brief' | 'records' | 'search' | 'tasks' | 'agenda' | 'materials' | 'sources' = 'brief';
  let references: Reference[] = [];
  let directory: Directory;
  let proposal: ContactLink | undefined;
  let agenda: ReturnType<typeof mountAgenda> | undefined;
  let vocabulary: Awaited<ReturnType<typeof seriesApi.vocabulary>>;
  let tasks: ActionBoard | undefined;
  let disposePanel: (() => void) | undefined;
  let busy = false, message = '', requestId = '';
  const dialog = document.createElement('dialog');
  dialog.className='meeting-picker series-picker';
  dialog.setAttribute('aria-label',tr('会议系列工作台','Meeting series'));
  const host = dialog.appendChild(document.createElement('div'));
  host.classList.toggle('dark',document.documentElement.dataset.theme==='dark');
  const root = host.attachShadow({mode:'open'});
  root.innerHTML = `<style>${styles}
${voiceStyles}</style><div id="board"></div><dialog id="popup" aria-labelledby="dialog-title"></dialog>`;
  const board = root.querySelector<HTMLElement>('#board')!;
  const pop = root.querySelector<HTMLDialogElement>('#popup')!;
  const close = () => { pop.close(); dialog.close(); dialog.remove(); };
  const cancel = () => { if(requestId) void api.cancelReview('series:'+id,requestId).catch(()=>{}); };
  dialog.addEventListener('close',()=>{ disposePanel?.(); cancel(); dialog.remove(); },{once:true});
  pop.addEventListener('cancel',e=>{if(busy){e.preventDefault();cancel();}});
  dialog.addEventListener('cancel',e=>{if(busy)e.preventDefault();});
  function sheet(title:string,body:string,action='',ok='',drawer=false) {
    pop.classList.toggle('drawer',drawer);
    pop.innerHTML=`<div class="modal-head"><h2 id="dialog-title" class="modal-title">${esc(title)}</h2></div>
      <div class="modal-body">${body}</div><div role="alert"></div><div class="modal-foot">
      ${button('dismiss',action?tr('取消','Cancel'):tr('关闭','Close'))}${action?button(action,ok,'btn-primary'):''}</div>`;
    if(!pop.open)pop.showModal();
  }
  async function load(key:string) {
    const loaded = key && snap.settings.saveAnswers ? await seriesApi.evidence(key) : undefined;
    id=key;
    references=[];
    data=loaded;
    ({ labels, items: draftItems } = data ? reviewDraft(data) : { labels: {}, items: [] });
    comparisons = {...data?.approved?.comparisons};
    pruneComparisons();
    pairs = data ? decisionPairs(data, labels, comparisons) : [];
    page='brief';
    tasks=undefined;
  }
  function navigation() {
    return `<aside class="sidebar"><div class="brand">
      <button class="brand-name" data-do="exit">‹ ${logoSvg(18)} OpenGlance</button>
      <div class="brand-sub">${tr('会议系列工作台','Series workspace')}</div></div>
      <nav class="nav-group"><div class="nav-label">${tr('会议系列','MEETING SERIES')}</div>
      ${seriesIds().map(key=>{
        const latest=complete.find(s=>book.members[s.sessionId]===key);
        return `<button class="series-btn" aria-selected="${id===key}" data-do="series:${esc(key)}">
          <span class="series-row-top"><span class="series-title">${esc(book.series[key])}</span>
          <span class="series-count">${count(members(key).length)}</span></span>
          <span class="series-meta">${latest?date(latest.startedAt):tr('暂无会议','No meetings')}</span></button>`;
      }).join('')}</nav><div class="sidebar-footer">${button('create','＋ '+tr('新建系列','New series'))}
      ${button('exit',tr('返回设置','Back to settings'))}</div></aside>`;
  }
  function classify(key:string,label:Label) {
    return `<select data-item="${esc(key)}" aria-label="${tr('调整分类','Change category')}">
      ${categories.map(k=>`<option value="${k}" ${k===label?'selected':''}>${names[k]}</option>`).join('')}</select>`;
  }
  function brief(e:Evidence) {
    const nums = new Map(e.sources.map((s,i)=>[s.sessionId,i+1]));
    const projected = briefItems(draftItems, comparisons);
    const confirmed = new Map(e.approved ? carryItems(e.items,e.approved).map(item=>[item.key,item.sources]) : []);
    const citations = (item:Evidence['items'][number], merged=false) => {
      const accepted = merged ? confirmed.get(item.key) : item.sources.filter(s =>
        e.approved?.sourceIds.includes(s) && !e.approved.deferred?.[item.key]?.includes(s));
      return [...item.sources].sort((a,b)=>nums.get(a)!-nums.get(b)!).map(s=>{
        const pending = accepted?.includes(s) ? '' : tr('待确认 ','Pending ');
        return `<button class="cite-btn" data-do="cite:${esc(s)}" title="${heading(s)}">${pending}#${String(nums.get(s)).padStart(2,'0')}</button>`;
      }).join('');
    };
    const similar = pairs.length ? `<section class="brief-section">
      <div class="section-head"><h2 class="section-title">${ICON.alert(15)} ${tr('相似表述建议','Similar decisions')}</h2>
      <span class="quiet">${tr('合并保留左侧原文和两边来源','Merge keeps the first wording and both sources')}</span></div>
      ${pairs.map(([a,b], index) => {
        const mode = comparisons[b.key]?.mode;
        const merge = labels[a.key]==='current' && labels[b.key]==='current';
        const status = mode==='merged'?tr('已合并','Merged'):mode==='disputed'?tr('保留为分歧','Disputed'):
          mode==='separate'?tr('保持独立','Separate'):tr('待处理','Pending');
        return `<div class="claim-pair"><div class="claim-cards">${[a,b].map(row=>
          `<div class="claim-card">${esc(row.text)}<div class="item-meta">${tr('来源','Sources')} ${citations(row)}</div></div>`).join('')}</div>
          <div class="item-meta"><span class="badge ${mode==='merged'?'badge-ok':mode==='disputed'?'badge-warn':'badge-accent'}">${status}</span>
            ${merge?'':tr('两项均为当前结论才可合并','Both must be current decisions to merge')}
            ${button('merged:'+index,tr('合并要点','Merge'),mode==='merged'?'compact btn-primary':'compact',!merge)}
            ${button('separate:'+index,tr('保持独立','Keep separate'),'compact')}
            ${button('disputed:'+index,tr('保留为分歧','Mark disputed'),'compact')}</div></div>`;
      }).join('')}</section>` : '';
    const groups=categories.map(label=>{
      const items=projected.filter(item=>labels[item.key]===label);
      if(!items.length)return '';
      const icon=label==='current'?ICON.check:label==='conflicting'?ICON.alert:ICON.info;
      return `<section class="brief-section"><div class="section-head">
        <h2 class="section-title">${icon(15)} ${names[label]}</h2><span class="section-count">${items.length}</span>
        ${['check','retired'].includes(label)?`<span class="quiet">${tr('不会带入下次会议','Excluded from next meeting')}</span>`:''}</div>
        <ul class="brief-list">${items.map(item=>`<li class="brief-item"><div class="item-row"><div class="item-main">
          <div class="item-title">${esc(item.text)}</div><div class="item-meta">
          ${item.heading?`<span class="badge">${esc(item.heading)}</span>`:''}${tr('来源','Sources')}
          ${citations(item,true)}
          </div></div>${classify(item.key,label)}</div></li>`).join('')}</ul></section>`;
    }).join('');
    return `<div class="actions">${button('suggest',ICON.sparkles(13)+tr('本地 AI 整理','Organize locally'),'',!local.configured||local.isCloud)}
      ${e.previous?button('previous',tr('上一版','Previous')):''}
      <span class="quiet">${local.configured?esc(local.model):tr('未配置本地模型，可手动调整','Manual mode. No local model.')}</span>
      ${button('preview',tr('预览更新','Review changes'),'btn-primary')}</div>
      <p class="quiet">${tr('按原纪要合并相同要点。核对分类并确认后，才能在下次会议带入。','Identical notes are combined. Review and approve before using the brief in a meeting.')}</p>${similar}${groups}`;
  }
  function list() {
    const eligible = new Set(followUpIds(data));
    const rows = data?.sources ?? members(id).map(sessionId=>({sessionId,status:null,startedAt:complete.find(s=>s.sessionId===sessionId)?.startedAt}));
    return [...rows].reverse().map(({sessionId:s,status,startedAt},i)=>`<div class="entry">
      <span class="badge">#${String(rows.length-i).padStart(2,'0')}</span>
      <button class="record" data-do="open:${esc(s)}" ${startedAt?'':'disabled'}>${heading(s)}
      ${book.titles[s]?`<div class="quiet">${date(startedAt)}</div>`:''}</button>
      ${status?`<span class="badge ${status==='ready'?'badge-ok':'badge-warn'}">${statuses[status]}</span>`:''}
      ${eligible.has(s)&&['idle','ended'].includes(snap.sessionPhase)?button('follow:'+esc(s),tr('跟进这场','Follow up'),'compact'):''}
      ${button('move:'+esc(s),tr('移出或转移','Unlink or move'),'compact')}</div>`).join('');
  }
  function empty(title:string,copy:string,action:string,label:string) {
    return `<div class="empty">${ICON.folder(26)}<h2>${title}</h2><p>${copy}</p>${button(action,label,'btn-primary')}</div>`;
  }
  function materials() {
    const pinned = references.map(({approved},i)=>{
      if(!approved)return '';
      const fresh = upToDate(references[i]);
      const linked = ['obsidian','notion','synced'].includes(approved.sourceKind);
      const voice = approved.sourceKind === 'voice-note';
      const labeled = linked || voice;
      const unavailable = references[i].unavailable;
      return `<div class="entry"><div><strong>${esc(approved.title)}</strong>
        <div class="item-meta">${labeled?esc(approved.sourceLabel)+' · ':''}${date(approved.updatedAt)} · ${approved.estimatedTokens} tokens
        <span class="badge ${fresh?'':'warn'}">${unavailable?tr('文件不可用，暂不带入','Unavailable · excluded'):fresh?tr('已确认','Approved'):tr('新版待核对，暂不带入','Changed · excluded')}</span>
        ${voice?`<span class="quiet">${tr('下次开会需手动勾选','Check it to include next time')}</span>`:''}</div></div>
        ${unavailable?'':button('inspect:'+i,fresh?tr('查看原文','Read'):tr('核对新版','Compare'),fresh?'compact':'btn-primary compact')}
        ${linked ? button('check-note:'+i,tr('检查更新','Check for updates'),'compact')+
          button('revoke-note:'+i,tr('撤销','Revoke'),'compact') : button('unpin:'+i,tr('移除引用','Unlink'),'compact')}</div>`;
    }).join('');
    return `<section class="brief-section"><div class="section-head"><h2 class="section-title">${tr('常用资料','Recurring materials')}</h2>
      <div class="header-actions">${button('library','＋ '+tr('引用资料库','Link from library'),'compact')}
      ${button('new-note','＋ '+tr('添加来源','Add source'),'compact')}
      ${button('sources',tr('资料问答','Ask materials'),'btn-primary compact',!references.some(upToDate))}</div></div>
      <p class="quiet">${tr('下次开会默认勾选，可逐项取消。移除引用不会删除原文。','Preselected next time. Uncheck items for one meeting. Unlinking keeps the original.')}</p>
      ${pinned||`<p>${tr('暂未引用资料。','No linked materials yet.')}</p>`}</section>`;
  }
  const version=(p:ContextPack,label:string)=>`<section><strong>${label} · ${esc(p.title)}</strong>
    <p class="quiet">${date(p.updatedAt)}<br>${p.estimatedTokens} tokens · ${tr('已脱敏','Redactions')} ${p.redactedCount}</p><div class="note">${esc(p.content)}</div></section>`;
  function notionForm(index?:string) {
    const previous=index ? references[Number(index)].current : undefined;
    sheet(tr('关联单个 Notion 页面','Link one Notion page'),
      `<div class="notion-fields">
        <label><span class="field-label">${tr('页面链接或 ID','Page link or ID')}</span>
          <input id="notion-page" class="text-input" spellcheck="false" autocomplete="off" maxlength="2048"
            ${previous?'readonly value="'+esc(previous.sourceLabel.replace('Notion · ',''))+'"':''}></label>
        <label><span class="field-label">${tr('只读连接令牌 · 仅本次','Read-only token · once')}</span>
          <input id="notion-key" type="password" class="text-input" autocomplete="off" maxlength="1024"></label>
      </div>
      <p class="notice-bar">${tr('只向 Notion 读取这一页的顶层文字，不保存令牌。','Read only top-level text from this page on Notion. The token is never saved.')}</p>
      <p class="quiet">${tr('跳过子页面、表格、附件和嵌套内容。请使用只授予所选页面读取权限的连接。','Skips child pages, tables, attachments and nested content. Use a read-only connection limited to this page.')}</p>
      ${previous?`<p class="quiet">${tr('如果令牌无效或页面访问被拒绝，现有快照将移除。','An invalid token or denied access will remove the existing snapshot.')}</p>`:''}`,
      'read-page:'+(index??''),tr('读取预览','Load preview'));
    const field=pop.querySelector<HTMLInputElement>('#notion-key')!;
    pop.addEventListener('close',()=>{field.value='';},{once:true});
    pop.querySelector<HTMLInputElement>(previous?'#notion-key':'#notion-page')!.focus();
  }
  async function readPage(previous?: ContextPack) {
    const page=pop.querySelector<HTMLInputElement>('#notion-page')!.value.trim();
    const key=pop.querySelector<HTMLInputElement>('#notion-key')!;
    const secret=key.value.trim();
    key.value='';
    if(!page)throw new Error('notion_id');
    if(!secret)throw new Error('notion_key');
    pop.querySelector('[role=alert]')!.textContent=tr('正在读取所选页面…','Reading selected page…');
    try {
      return await seriesApi.previewPage(id,page,secret,previous?.id);
    } catch(error) {
      if(String(error)!=='notion_revoked')throw error;
      references=references.filter(r=>r.current.id!==previous?.id);
      message=tr('连接或页面访问已失效，已移除本项目的快照。','Access denied. The snapshot was removed from this project.');
      pop.close();
      render();
      return null;
    }
  }
  async function previewNote(previous?: ContextPack, notion=false, provider?:string) {
    const result=notion ? await readPage(previous) : await seriesApi.previewNote(id,previous?.id,provider);
    if(!result || !dialog.open)return;
    const {note,token}=result;
    const same=previous?.content===note.content && previous.title===note.title;
    const description = same ? tr('已确认的内容没有变化。','The approved text is unchanged.') :
      previous ? tr('只在确认后替换本项目的快照。取消会保留已确认版本。','Replace this project’s snapshot only after approval. Cancel to keep the approved revision.') :
      notion ? tr('只保存项目内的页面 ID 和已核对的顶层文字，令牌不保存。','Save the page ID and reviewed top-level text for this project only. No token is saved.') :
      tr('仅在本机保存所选文件路径和下方脱敏快照。只在本项目使用，下次开会可取消勾选。','Save the file path and this redacted snapshot locally for this project only. You can uncheck it before a meeting.');
    sheet(previous ? tr('核对更新','Review changes') : tr('预览资料','Preview source'),
      `<p>${esc(note.sourceLabel)} · ${tr('只读','Read only')} · ${esc(book.series[id])}</p>
      <p class="quiet">${description}</p>
      <div class="reference-diff">${previous && !same ? version(previous,tr('已确认','Approved')) : ''}
        ${version(note,same ? tr('已核对','Checked') : tr('待确认','Proposed'))}</div>
      ${note.overBudget ? tr('超出 4,000 token，请精简原文。','Over 4,000 tokens. Shorten the original first.') : ''}`,
      same || note.overBudget ? '' : 'approve-note:'+token,previous ? tr('确认使用新版','Approve revision') : tr('确认添加','Approve and add'));
  }
  function inspect(i:number) {
    const ref=references[i];
    const revised=ref.approved&&!upToDate(ref);
    if(['obsidian','notion','synced'].includes(ref.current.sourceKind)){
      sheet(tr('已确认快照','Approved snapshot'),`<div class="reference-diff">${version(ref.current,esc(ref.current.sourceLabel))}</div>`);
      return;
    }
    const save=!upToDate(ref)&&!ref.current.overBudget;
    sheet(revised?tr('核对版本差异','Compare revisions'):tr('查看资料','Review material'),
      `<p class="quiet">${tr('仅为当前系列保存引用。资料库保留被引用的已脱敏版本，供下次核对。','Only this series changes. The library retains linked redacted versions for comparison.')}</p>
      <div class="reference-diff">${revised?version(ref.approved!,tr('已确认','Approved')):''}
      ${version(ref.current,tr('资料库当前版本','Current library version'))}</div>
      ${ref.current.overBudget?tr('超出容量，请先精简。','Over limit. Shorten this pack first.'):''}`,
      save?'pin:'+i:'',revised?tr('确认使用新版','Approve revision'):tr('设为常用资料','Link material'));
  }
  function render() {
    disposePanel?.();
    disposePanel = undefined;
    agenda = undefined;
    if(page==='sources') {
      disposePanel = mountMaterials(board, {
        id, series: book.series, packs: references.filter(upToDate).map(r=>r.current),
        local: snap.settings.saveAnswers ? local : undefined, tr, date,
        switchTo: key=>void execute('sources',key)
      });
      return;
    }
    if(!id) {
      board.innerHTML=navigation()+`<main class="workspace">${empty(tr('把相关会议整理到一起','Bring related meetings together'),
        tr('为一个项目、客户或主题建立系列。加入已有会议后，下次只需选择一个系列。','Group a project, customer or topic, then choose one series for your next meeting.'),
        'create',tr('新建系列','New series'))}</main>`;
      return;
    }
    const total=members(id).length;
    const ready=data?.sources.filter(s=>s.status==='ready').length??0;
    const needsNotes=data?.sources.filter(s=>s.startedAt && (s.status==='pending'||s.status==='stale'))??[];
    const single=needsNotes.length===1 ? needsNotes[0] : undefined;
    const notesAction=single
      ? button('open:'+esc(single.sessionId),tr('打开会议补纪要','Open meeting to prepare notes'),'compact')
      : page!=='records'&&total ? button('records',tr('查看记录','View meetings'),'compact') : '';
    const newCount=data?.sources.filter(s=>s.status==='ready'&&!data?.approved?.sourceIds.includes(s.sessionId)).length??0;
    const focus=focusId && available().some(s=>s.sessionId===focusId);
    const status=data?.approved?tr(`简报已确认 · 已覆盖 ${data.approved.sourceIds.length}/${total} 场`,`Approved · ${data.approved.sourceIds.length}/${total} meetings`):
      tr('未确认简报','No approved brief')+' · '+count(total);
    const hint = !data ? tr('“保存回答”已关闭，简报和纪要搜索不可用。仍可在系列资料中查原文。','Save answers is off. Briefs and note search are unavailable. You can still search linked materials.') :
      ready<total?tr(`${total-ready} 场缺少有效纪要，暂未纳入。`,`${total-ready} excluded without current notes. `)+
        (needsNotes.length>1?tr('打开标记的会议，生成或更新纪要。','Open flagged meetings to create or refresh notes.'):''):'';
    const startBlocked=!['idle','ended'].includes(snap.sessionPhase)||(!snap.settings.saveAnswers&&!snap.settings.saveTranscripts);
    board.innerHTML = navigation()+`<main class="workspace"><header class="ws-header">
      <div class="header-top"><div class="title-block"><h1 class="ws-title">${esc(book.series[id])}</h1>
      <div class="ws-status">${status} ${newCount?`<span class="scope-pill">${tr(`${newCount} 场待整理`,`${newCount} new`)}</span>`:''}</div></div>
      <div class="header-actions">${button('add','＋ '+tr('归入历史会议','Add meetings')+`<span class="btn-count">${available().length}</span>`)}
      ${page==='agenda'?'':button('continue',ICON.play(13)+tr('接续系列','Continue series'),'btn-primary',startBlocked)}</div></div>
      <div class="tabs"><button class="tab-btn" aria-selected="${page==='brief'}" data-do="brief">${tr('系列简报','Brief')}</button>
      <button class="tab-btn" aria-selected="${page==='materials'}" data-do="materials">${tr('系列资料','Materials')}</button>
      <button class="tab-btn" aria-selected="${page==='records'}" data-do="records">${tr('会议记录','Meetings')} (${total})</button>
      <button class="tab-btn" aria-selected="${page==='search'}" data-do="search" ${data?'':'disabled'}>${tr('搜索与提问','Search & ask')}</button>
      <button class="tab-btn" aria-selected="${page==='tasks'}" data-do="tasks" ${data?'':'disabled'}>${tr('待办','Actions')}</button>
      <button class="tab-btn" aria-selected="${page==='agenda'}" data-do="agenda" ${data?.approved?.text?'':'disabled'}>${tr('会前议程','Agenda')}</button>
      <button class="tab-btn" data-do="vocabulary">${tr('术语与纪要','Glossary & recap')}</button>
      <button class="tab-btn" data-do="contacts">${tr('联系人','Contacts')}</button>
      <button class="tab-btn" data-do="manage">${tr('管理系列','Manage')}</button></div></header>
      <div class="ws-body"><div role="status">${message?`<p class="notice-bar">${esc(message)}</p>`:''}</div>
      ${focus?`<div class="notice-bar">${heading(focusId)}${button('add',tr('将这场会议归入本系列','Add this meeting'),'compact')}</div>`:''}
      ${hint?`<p class="quiet warn">${hint} ${notesAction}</p>`:''}
      ${page==='materials'?materials():!total?empty(tr('先加入相关会议','Add related meetings'),tr('可一次选择多场。原始记录保留在归档中。','Select several at once. Original records stay in your archive.'),'add',tr('归入历史会议','Add meetings')):
        page==='records'?list():page!=='brief'?'':data?.items.length?brief(data):empty(tr('还没有可整理的纪要','No notes to consolidate'),
          tr('打开已有会议生成纪要，再返回这里更新简报。','Prepare notes for a saved meeting, then return to update this brief.'),'records',tr('查看会议记录','View meetings'))}
      </div></main>`;
    if (page === 'search' && data) {
      disposePanel = mountSearch(board.querySelector<HTMLElement>('.ws-body')!, {
        id, data: projectEvidence(data, references), local, tr, names, heading, date, glossary: vocabulary.terms,
      });
    }
    if (page === 'agenda' && data?.approved && tasks) {
      agenda = mountAgenda(board.querySelector<HTMLElement>('.ws-body')!, id, data, tasks, book.series[id], startBlocked, tr);
    }
    if (page === 'tasks' && data && tasks) {
      mountActions(board.querySelector<HTMLElement>('.ws-body')!, tasks, {
        id, data, tr, zh, heading, title:book.series[id], pop, sheet,
        updated: next => {
          tasks = next;
          book.revision = next.revision;
          if (data) {
            data.approved = next.approved;
            data.revision = next.evidenceRevision;
            data.closedSources = next.closedSources;
          }
          board.querySelector<HTMLButtonElement>('[data-do="agenda"]')!.disabled = !next.approved?.text;
        },
      });
    }
  }
  async function change(update:NonNullable<Parameters<typeof seriesApi.book>[1]>) {
    const next=await seriesApi.book(book.revision,update);
    const created=Object.keys(next.series).find(k=>!book.series[k]);
    book=next;
    await load(created??(book.series[id]?id:seriesIds()[0]??''));
    pop.close();
    message=update.kind==='assign'?tr('已更新归属，原始记录保留。','Membership updated. Original records kept.'):'';
    render();
  }
  function add() {
    const rows=available();
    sheet(tr('归入历史会议','Add saved meetings'),`<p>${tr('仅列出已结束且未归组的会议。','Only completed, unassigned meetings are shown.')} → <strong>${esc(book.series[id])}</strong></p>
      ${rows.length?`<label class="entry"><input id="all" type="checkbox">${tr('全选','Select all')} · ${count(rows.length)}</label>`:`<p>${tr('暂无可添加的会议。','No eligible meetings.')}</p>`}
      ${rows.map(s=>`<label class="entry"><input type="checkbox" name="saved" value="${esc(s.sessionId)}" ${s.sessionId===focusId?'checked':''}>
      <span>${heading(s.sessionId)}</span><span class="quiet">${s.segmentCount} ${tr('段转写','segments')} · ${s.answerCount} ${tr('条回答','answers')}</span></label>`).join('')}`,
      rows.length?'assign':'',tr('确认归入','Add selected'));
    const all=pop.querySelector<HTMLInputElement>('#all');
    if(all)all.onchange=()=>{for(const el of pop.querySelectorAll<HTMLInputElement>('[name=saved]'))el.checked=all.checked;};
  }
  function preview() {
    if(!data)return;
    const { approved, sources } = data;
    const updates = briefUpdates(data, labels, comparisons);
    const rows = updates.map((items, index) => {
      const disputed = items.some(i => labels[i.key] === 'conflicting');
      const content = items.map(item => {
        const { key, text, sources: ids } = item;
        const added = addedCitations(data!, item);
        const old = approved?.labels[key];
        const before = old ? names[old] : tr('新增','New');
        const refs = ids.map(s => {
          const source = sources.find(item => item.sessionId === s);
          return `${added.includes(s)?tr('新增来源 · ','New source · '):''}${heading(s)} · ${date(source?.startedAt)}`;
        });
        const choice = comparisons[key]?.mode;
        const action = choice === 'merged' ? tr('合并来源','Merge sources') :
          choice === 'separate' ? tr('保持独立','Keep separate') : '';
        return `<span class="quiet">${before} → ${names[labels[key]]} ${action}</span>
          <strong>${esc(text)}</strong><small>${refs.join(' · ')}</small>`;
      }).join('');
      return `<section class="update-row ${disputed?'disputed':''}">
        <label><input type="checkbox" name="proposal" value="${index}" ${disputed?'':'checked'}>
        <span>${content}</span></label>
        <details><summary>${tr('核对原文','Check source')}</summary>
        ${items.map(i=>`<p>${esc(i.heading)} · ${esc(i.text)}</p>${i.sources.map(s=>button('verify:'+esc(s),heading(s),'compact')).join(' ')}`).join('')}
        <div class="note" hidden></div></details>
      </section>`;
    }).join('');
    sheet(tr('更新项目简报','Update project brief'),`<p>${esc(book.series[id])} · ${tr(`${updates.length} 项变更`,`${updates.length} changes`)}</p>
      <p class="quiet">${updates.length ? tr('只应用勾选项。冲突默认不勾选。已完成和需核对的内容不带入会议。','Only checked updates apply. Disputes start unchecked. Closed and unverified items stay out of meetings.') :
      tr('没有需要更新的决定、待办或分歧。','No changes to decisions, actions or conflicts.')}</p>
      ${rows}${approved?`<details><summary>${tr('当前已确认版本','Current approved version')}</summary><div class="note">${esc(approved.text)}</div></details>`:''}`,
      updates.length?'approve':'',tr('确认更新','Approve brief'));
    const confirm = pop.querySelector<HTMLButtonElement>('[data-do="approve"]');
    if (confirm) {
      const toggle = () => { confirm.disabled = !pop.querySelector('[name=proposal]:checked'); };
      for (const box of pop.querySelectorAll('input')) box.addEventListener('change', toggle);
      toggle();
    }
  }
  function showContacts() {
    const kind = (link:ContactLink) => link.organization ? tr('组织','Organization') : tr('联系人','Contact');
    const excerpts = (link:ContactLink) => {
      const rows=mentions(directory.items,link);
      if (!rows.length) return `<p class="quiet">${tr('当前已确认简报没有相关引用。','No matching approved references yet.')}</p>`;
      return rows.map(item=>`<div class="note">${esc(item.text)}
        <div class="actions">${item.sources.map(s=>button('open:'+esc(s),heading(s),'compact')).join('')}</div></div>`).join('');
    };
    const list=directory.links.map((link,i)=>`<div class="entry">
      <div><strong>${esc(link.name)}</strong> · ${kind(link)}
        <div class="quiet">${tr('别名','Alias')} · ${esc(link.alias)}</div>
        <details><summary>${tr('查看项目引用','Review references')} (${mentions(directory.items,link).length})</summary>
          ${excerpts(link)}</details></div>
      ${button('remove-contact:'+i,tr('解除关联','Unlink'),'compact')}
    </div>`).join('');
    const fields = snap.settings.saveAnswers ? `<label class="field-label" for="contact-name">${tr('姓名或组织名称','Person or organization')}</label>
      <input class="text-input" id="contact-name" maxlength="80">
      <label class="field-label" for="contact-alias">${tr('会议中的别名','Alias in meeting notes')}</label>
      <input class="text-input" id="contact-alias" maxlength="80">
      <label class="entry"><input type="checkbox" id="contact-org">${tr('这是组织','This is an organization')}</label>` :
      `<p class="quiet">${tr('保存回答已关闭，仅可解除关联。','Answer saving is off. You can still unlink contacts.')}</p>`;
    const pending = proposal ? `<div class="notice-bar">${kind(proposal)} · ${esc(proposal.alias)} → <strong>${esc(proposal.name)}</strong></div>
      <p>${tr('请核对相关引用，确认后才会关联。','Check these references before confirming the match.')}</p>
      ${excerpts(proposal)}${button('contacts',tr('忽略','Dismiss'),'compact')}` : '';
    sheet(tr('项目联系人与组织','Project contacts')+' · '+book.series[id],`
      <p class="quiet">${tr('仅在此项目中查找已确认的引用。不会合并不同客户、修改原文或分配待办。','Only approved references in this project. No cross-project matching, edits to notes or task assignment.')}</p>
      ${pending || fields}
      ${!proposal && list ? `<strong>${tr('已关联','Linked')} · ${directory.links.length}</strong>${list}` : ''}`,
      proposal?'confirm-contact':snap.settings.saveAnswers?'review-alias':'',
      proposal?tr('确认匹配','Confirm match'):tr('预览匹配','Preview match'));
  }
  function showVocabulary() {
    const terms = vocabulary.terms;
    sheet(tr('术语与纪要','Glossary & recap')+' · '+book.series[id],`
      <label class="field-label" for="headings">${tr('项目纪要标题 · 每行一个，最多 6 个','Project headings · up to six, one per line')}</label>
      <textarea id="headings" class="text-input" rows="3" maxlength="390" placeholder="${tr('沿用会议模板','Use meeting template')}">${esc(vocabulary.headings.join('\n'))}</textarea>
      <div class="entry">
        <div><strong>${tr('下次会议预览','Next meeting preview')}</strong><p class="quiet" role="status" id="heading-preview"></p></div>
        ${button('reset-format',tr('恢复模板','Reset to template'),'compact',!vocabulary.headings.length)}
        ${button('save-format',tr('保存格式','Save format'),'btn-primary compact')}
      </div>
      <p class="quiet">${tr('只影响此项目以后的会议，可在会前取消。术语纠错仅用于会中，存档保留原始转写。','Only for future meetings in this project. Opt out before starting. Glossary corrections are live only. Archives retain the original speech.')}</p>
      <strong>${tr('系列术语表','Series glossary')} · ${terms.length} / 100</strong>
      <label class="field-label" for="canonical">${tr('标准写法','Preferred spelling')}</label>
      <input class="text-input" id="canonical" maxlength="80" placeholder="OpenGlance">
      <label class="field-label" for="aliases">${tr('常见误写（用逗号分隔）','Variants (comma-separated)')}</label>
      <input class="text-input" id="aliases" placeholder="Open Glance, OpenGlans">
      ${terms.map((term,i)=>`<div class="entry"><div><strong>${esc(term.name)}</strong><div class="quiet">${esc(term.aliases.join(', '))}</div></div>
        ${button('remove-term:'+i,tr('移除','Remove'),'compact')}</div>`).join('')}`,
      'add-term',tr('添加术语','Add term'));
    const input=pop.querySelector<HTMLTextAreaElement>('#headings')!;
    const preview=() => {
      const headings=readHeadings();
      pop.querySelector('#heading-preview')!.textContent=headings.length
        ? headings.map((h,i)=>`${i+1}. ${h}`).join(' · ') : tr('沿用本场会议模板','Use the meeting template');
      pop.querySelector<HTMLButtonElement>('[data-do=save-format]')!.disabled=
        !headings.length || headings.join('\n')===vocabulary.headings.join('\n');
    };
    input.oninput=preview;
    preview();
  }
  async function agentAccess(action: 'inspect'|'grant'|'revoke'|'notify'|'disable') {
    const label=pop.querySelector<HTMLInputElement>('#agent-label');
    const input=pop.querySelector<HTMLInputElement>('#review-port');
    if(action==='notify' && !input?.reportValidity())return;
    const access=await seriesApi.access(id,action,label?.value,label?.dataset.version,action==='notify'?input!.valueAsNumber:undefined);
    const {version,text,token,port,signingKey}=access;
    const secret=signingKey||token;
    const status=access.label?tr('已授权','Authorized'):action==='revoke'?tr('已撤销','Revoked'):tr('未授权','Off');
    sheet(tr('本地代理只读授权','Local agent access'),`
      <div class="entry"><div><strong>${esc(book.series[id])}</strong>
        <div class="quiet">MCP · stdio ${version?' · '+esc(version.slice(0,8)):''}</div></div>
        <span role="status" class="badge">${status}</span></div>
      ${text&&version?`
        <label class="field-label" for="agent-label">${tr('代理标签','Agent label')}</label>
        <input id="agent-label" class="text-input" maxlength="80" data-version="${esc(version)}" value="${esc(access.label??'')}" placeholder="${tr('本地助手','Local assistant')}">
        <p>${tr('仅共享以下已确认内容和来源编号。请先检查是否含敏感信息。','Only this approved text and its citations are shared. Check for sensitive details first.')}</p>
        <div class="note">${esc(text)}</div>
        <p class="quiet">${tr('不含录音、逐字稿、草稿或已保存的凭据。任何持有密钥的进程均可读取此版本。重新签发会撤销原密钥，退出应用后失效。','No recordings, transcripts, drafts or saved credentials. Anyone with the key can read this revision. Reissuing invalidates the old key. Quitting ends access.')}</p>
      `:`<p>${tr('请先确认有内容的项目简报并开启保存回答。','Approve a nonempty brief and enable saving answers first.')}</p>`}
      ${secret?`<div class="entry"><div><strong>${signingKey?tr('回调签名密钥','Webhook signing key'):'OPENGLANCE_GRANT'}</strong>
          <div class="quiet">••••••••${esc(secret.slice(-4))} · ${tr('仅本次可复制','Copy before closing')}</div></div>
          ${button('copy-agent',tr('复制密钥','Copy key'))}</div>
        <p>${signingKey?tr('交给本地接收端校验签名。此密钥不能读取简报。','Give this to your local receiver to verify signatures. It cannot read the brief.'):tr('为受信任的本地客户端设置此环境变量，使用应用可执行文件和参数 --mcp。','Set this environment variable for a trusted client. Run the app executable with --mcp.')}</p>`:''}
      ${access.label&&!token?`<div class="entry"><div><strong>${tr('本地工具与通知','Local tools and notifications')}</strong>
        <p class="quiet">--brief · --brief-api · ${tr('默认仅返回项目编号和版本，不监听网络端口。','Project ID and revision by default. No network listener.')}</p>
        <p class="quiet">${tr('仅下一次确认不同版本时，向本机端口发送一次签名通知。无会议正文，撤销或换密钥后取消。','Send one signed event for the next changed approval. No meeting text. Revoking or rotating cancels it.')}</p>
        ${port?`<div role="status">127.0.0.1:${port}/openglance/review</div>
          ${button('disable-hook',tr('停用回调','Disable webhook'),'compact')}`:`
          <label class="field-label" for="review-port">${tr('本机回调端口 · 默认关闭','Loopback port · off by default')}</label>
          <div class="entry"><input class="text-input" id="review-port" type="number" min="1024" max="65535" required placeholder="1024 – 65535">
          ${button('enable-hook',tr('启用一次通知','Enable one notification'),'compact')}</div>`}
        </div></div>`:''}
      ${access.label?button('revoke-agent',tr('撤销连接','Revoke access'),'warn'):''}`,
      version&&!secret?'grant-agent':'',access.label?tr('重新签发','Reissue key'):tr('授权','Authorize'));
    if(secret){
      const copy=pop.querySelector<HTMLButtonElement>('[data-do="copy-agent"]')!;
      copy.onclick=async e=>{
        e.stopPropagation();
        try {await navigator.clipboard.writeText(secret);copy.textContent=tr('已复制','Copied');}
        catch {pop.querySelector('[role=alert]')!.textContent=tr('无法复制，请检查剪贴板权限。','Clipboard unavailable. Check permissions.');}
      };
      pop.addEventListener('close',()=>{copy.onclick=null;},{once:true});
    }
  }
  function readHeadings() {
    return pop.querySelector<HTMLTextAreaElement>('#headings')!.value.split('\n').map(s=>s.trim()).filter(Boolean);
  }
  function reclassify(key:string, label:Label) {
    labels[key]=label;
    pruneComparisons();
  }
  function pruneComparisons() {
    for (const [other, choice] of Object.entries(comparisons)) {
      if(choice.mode==='separate')continue;
      const needed=choice.mode==='merged'?'current':'conflicting';
      if(labels[other]!==needed || labels[choice.primary]!==needed) delete comparisons[other];
    }
  }
  async function run(action:string, key:string, control?: HTMLButtonElement) {
    message='';
    switch(action) {
      case 'exit':close();return;
      case 'dismiss':pop.close();return;
      case 'contacts':
        directory=await contacts(id);
        proposal=undefined;
        showContacts();return;
      case 'review-alias': {
        const input=(key:string)=>pop.querySelector<HTMLInputElement>('#contact-'+key)!;
        const link={name:input('name').value.trim(),alias:input('alias').value.trim(),organization:input('org').checked};
        directory=await contacts(id,{kind:'match',link,proof:null});
        if (!directory.proof || !mentions(directory.items,{...link,name:link.alias}).some(item=>item.sources.length)) {
          throw new Error('noMention');
        }
        proposal=link;
        showContacts();return;
      }
      case 'confirm-contact':case 'remove-contact': {
        if (action==='confirm-contact') {
          if (!proposal || !directory.proof) throw new Error('stale');
          directory=await contacts(id,{kind:'match',link:proposal,proof:directory.proof});
        } else directory=await contacts(id,{kind:'remove',index:Number(key),revision:directory.revision});
        book.revision=directory.revision;
        proposal=undefined;
        showContacts();
        pop.querySelector('[role=alert]')!.textContent=action==='confirm-contact'?tr('已关联到本项目。','Linked in this project.'):tr('已解除关联，原文保留。','Unlinked. Original notes preserved.');
        return;
      }
      case 'continue':close();options.continue(id);return;
      case 'prepare':{
        const selection=await agenda?.();
        if(!selection?.keys.length)return;
        close();options.continue(id,selection);return;
      }
      case 'sources':case 'materials':{
        const next=key || id;
        const refs=await seriesApi.materials(next);
        if(next!==id) await load(next);
        references=refs;
        page=action;break;
      }
      case 'library':
        sheet(tr('引用资料库','Link from library'),references.map(({current:p,approved},i)=>approved?'':`<div class="entry">
          <span>${esc(p.title)} · ${p.estimatedTokens} tokens</span>${button('inspect:'+i,tr('查看并引用','Review and link'))}</div>`).join('')||
          tr('没有其他资料可引用，请先在「上下文包」中添加。','No other materials available. Add a context pack first.'));
        return;
      case 'inspect':inspect(Number(key));return;
      case 'new-note':
        sheet(tr('添加只读来源','Add a read-only source'),
          `<div class="entry"><div><strong>Obsidian / Markdown</strong>
            <p class="quiet">${tr('一次选一篇笔记，不扫描文件夹，不跟随文内链接，不回写原文。','Choose one note at a time. No folder scan, link traversal or writes to your notes.')}</p></div>
            ${button('pick-note',tr('选择笔记','Choose note'),'btn-primary compact')}</div>
          <div class="entry"><div><strong>Notion</strong>
            <p class="quiet">${tr('选取单页，只读顶层文字，不搜索工作区。','Read one page’s top-level text without searching the workspace.')}</p></div>
            ${button('notion',tr('选择页面','Choose page'),'compact')}</div>
          <div class="entry"><div><strong>${tr('云盘 · 已同步文件','Cloud drive · synced file')}</strong>
            <p class="quiet">${tr('只读取一个本机 Markdown 或文本文件，无需登录或授权整个云盘。','Choose one local Markdown or text file. No sign-in or drive-wide grant.')}</p>
            <fieldset class="drive-options"><legend class="quiet">${tr('来源标记','Source label')}</legend>
            ${['Google Drive','OneDrive','SharePoint'].map((name,i)=>`<label><input type="radio" name="drive" value="${name.replace(' ','')}" ${i?'':'checked'}> ${name}</label>`).join('')}</fieldset>
            ${button('pick-file',tr('选择已同步文件','Choose synced file'),'compact')}</div></div>`);
        return;
      case 'pick-note':return previewNote();
      case 'pick-file':return previewNote(undefined,false,pop.querySelector<HTMLInputElement>('[name=drive]:checked')!.value);
      case 'notion':return notionForm();
      case 'read-page':return previewNote(key?references[Number(key)].current:undefined,true);
      case 'check-note':{
        const source=references[Number(key)].current;
        if(source.sourceKind==='notion')return notionForm(key);
        return previewNote(source);
      }
      case 'revoke-note':
        sheet(tr('撤销来源？','Revoke source?'),
          `<strong>${esc(references[Number(key)].current.title)}</strong>
          <p>${tr('移除本项目的本地快照和读取权限，并从当前会议卸载。原文件和已有会议记录不变。','Remove the local snapshot and access for this project, including from the current meeting. Keep the original and existing meeting records.')}</p>`,
          'remove-note:'+key,tr('确认撤销','Revoke source'));
        return;
      case 'approve-note':case 'remove-note': {
        const remove=action==='remove-note';
        references=await seriesApi.updateNote(id,remove ? null : key,remove ? references[Number(key)].current.id : null);
        message=remove ? tr('已撤销，原文保留。','Revoked. The original is unchanged.') :
          tr('已保存本项目的快照，后续变更需重新核对。','Snapshot saved for this project. Later changes require review.');
        pop.close();break;
      }
      case 'pin':case 'unpin':
        references=await seriesApi.materials(id,references[Number(key)],action==='unpin');
        message=action==='unpin'?tr('已移除引用，原文保留。','Unlinked. The original remains in your library.'):
          tr('已更新，下次接续时默认勾选。','Updated. Preselected next time.');
        pop.close();break;
      case 'vocabulary':
        vocabulary=await seriesApi.vocabulary(id);
        showVocabulary();return;
      case 'save-format':case 'reset-format': {
        const labels=action==='reset-format'?[]:readHeadings();
        const fields=Array.from(pop.querySelectorAll('input'),field=>field.value);
        vocabulary=await seriesApi.vocabulary(id,vocabulary.version,null,labels);
        book.revision=vocabulary.revision;
        showVocabulary();
        pop.querySelectorAll('input').forEach((field,i)=>{field.value=fields[i]});
        pop.querySelector('[role=alert]')!.textContent=tr('格式已保存。','Format saved.');
        return;
      }
      case 'add-term':case 'remove-term':{
        const draft=pop.querySelector<HTMLTextAreaElement>('#headings')!.value;
        const terms = vocabulary.terms.slice();
        if(action==='add-term') {
          const name=pop.querySelector<HTMLInputElement>('#canonical')!.value.trim();
          const aliases=pop.querySelector<HTMLInputElement>('#aliases')!.value.split(/[,，]/).map(s=>s.trim()).filter(Boolean);
          if(!name || aliases.length>10 || terms.length>=100 || terms.some(t=>t.name===name)) throw new Error('terms');
          terms.push({name,aliases});
        } else terms.splice(Number(key),1);
        try { vocabulary=await seriesApi.vocabulary(id,vocabulary.version,terms); }
        catch (e) { if(['invalid','large','duplicate'].includes(String(e))) throw new Error('terms'); throw e; }
        book.revision=vocabulary.revision;
        showVocabulary();
        const input=pop.querySelector<HTMLTextAreaElement>('#headings')!;
        input.value=draft;
        input.dispatchEvent(new Event('input'));
        return;
      }
      case 'follow':close();options.continue(id,key);return;
      case 'speech':
        if (control?.dataset.digest) {
          close();
          options.open(key, {seriesId:id, line:Number(control.dataset.line), digest:control.dataset.digest});
        }
        return;
      case 'open':close();options.open(key);return;
      case 'series':if(id===key)return;await load(key);break;
      case 'search':
        [references, vocabulary] = await Promise.all([seriesApi.materials(id), seriesApi.vocabulary(id)]);
        page = action;
        break;
      case 'brief':case 'records':page=action;break;
      case 'merged':case 'separate':case 'disputed':{
        const [a,b]=pairs[Number(key)];
        if(action==='merged' && (labels[a.key]!=='current'||labels[b.key]!=='current'))return;
        if(action==='disputed') {
          reclassify(a.key,'conflicting');
          reclassify(b.key,'conflicting');
        }
        comparisons[b.key]={primary:a.key,mode:action};
        message=tr('仅修改草稿，确认更新后生效。','Draft only. Review and approve to apply.');
        break;
      }
      case 'agenda':case 'tasks':
        if (!data) return;
        tasks = await seriesActions(id, data.revision);
        data.approved = tasks.approved;
        page=action;
        break;
      case 'enable-hook':return agentAccess('notify');
      case 'disable-hook':return agentAccess('disable');
      case 'agent':return agentAccess('inspect');
      case 'grant-agent':return agentAccess('grant');
      case 'revoke-agent':return agentAccess('revoke');
      case 'create':case 'manage':{
        const edit=action==='manage';
        sheet(edit?tr('管理系列','Manage series'):tr('新建系列','New series'),`<label class="field-label" for="name">${tr('系列名称','Series name')}</label>
          <input class="text-input" id="name" autofocus maxlength="120" value="${edit?esc(book.series[id]):''}" placeholder="${tr('客户、项目或主题','Customer, project or topic')}">
          ${edit?`<p>${button('agent',tr('本地代理只读授权','Local agent access'))}</p>${button('delete',tr('删除系列','Delete series'),'warn')}`:''}`,
          edit?'rename':'new',edit?tr('保存名称','Save name'):tr('创建','Create'));
        return;
      }
      case 'new':case 'rename':{
        const name=pop.querySelector<HTMLInputElement>('#name')!.value.trim();
        if(!name)throw new Error('name');
        return change(action==='new'?{kind:'create',name}:{kind:'rename',name,id});
      }
      case 'delete':
        sheet(tr('删除系列？','Delete series?'),`<p>${esc(book.series[id])} · ${count(members(id).length)}</p>
          <p>${tr('将移除系列简报、待办、术语、标题和关联，保留原始会议及纪要。','Removes the brief, actions, glossary, titles and links. Original meetings and notes are kept.')}</p>`,'remove',tr('删除系列','Delete series'));
        return;
      case 'remove':return change({kind:'delete',id});
      case 'add':add();return;
      case 'assign':{
        const selected=[...pop.querySelectorAll<HTMLInputElement>('[name=saved]:checked')].map(el=>el.value);
        if(!selected.length)throw new Error('selection');
        return change({kind:'assign',from:null,to:id,sessions:selected});
      }
      case 'move':
        sheet(tr('移出或转移会议','Unlink or move meeting'),`<p>${heading(key)} · ${esc(book.series[id])}</p>
          <label>${tr('移至','Move to')} <select id="to"><option value="">${tr('仅移出，保留本机记录','Unlink and keep local record')}</option>
          ${seriesIds().filter(s=>s!==id).map(s=>`<option value="${esc(s)}">${esc(book.series[s])}</option>`).join('')}</select></label>
          <p class="quiet">${tr('原始记录和纪要保留。原系列简报需重新确认。只关联本场的待办会移除，其余待办请核对来源。转入新系列后，需确认简报才会带入新内容。','The recording archive and notes stay on this device. Reapprove the original brief. Actions with no remaining sources are removed. Check partial links. A destination series needs approval before using the new notes.')}</p>`,
          'transfer:'+esc(key),tr('确认更改','Confirm change'));return;
      case 'transfer':return change({kind:'assign',from:id,to:pop.querySelector<HTMLSelectElement>('#to')!.value||null,sessions:[key]});
      case 'verify':case 'cite':{
        const source=await api.readSavedSession(key);
        const text=source.review?.summary;
        if(!text||(source.review?.summaryFingerprint??source.review?.sourceFingerprint)!==source.fingerprint)throw new Error('stale');
        if (action==='verify') {
          const output = control?.closest('details')?.querySelector<HTMLElement>('.note');
          if (output) { output.hidden=false; output.textContent=text; }
          return;
        }
        sheet(tr('来源会议','Source meeting'),`<p>${heading(key)}</p><div class="note">${esc(text)}</div>`,
          'open:'+esc(key),tr('打开完整记录','Open meeting'),true);return;
      }
      case 'suggest':
        sheet(tr('用本地模型整理？','Organize with the local model?'),`<p>${esc(local.label)} · ${esc(local.endpoint)}</p>
          <p>${tr('仅将本系列已保存的有效纪要要点发送到此端点。建议将替换当前草稿的分类，已确认的简报保持不变。','Send only current note items from this series to this endpoint. Suggestions replace draft labels, leaving your approved brief intact.')}</p>`,'draft',tr('开始整理','Organize'));return;
      case 'draft':{
        if(!data)return;
        requestId=crypto.randomUUID();
        sheet(tr('正在整理系列…','Organizing series…'),`<p>${esc(book.series[id])} · ${esc(local.model)}</p>`);
        const stop=pop.querySelector<HTMLButtonElement>('button')!;
        stop.textContent=tr('停止','Stop');stop.dataset.do='stop';
        const result=await seriesApi.suggest(id,data.revision,requestId,local.key);
        if(result.labels.length!==data.items.length)throw new Error('stale');
        ({ labels, items: draftItems } = reviewDraft(data, result.labels));
        pruneComparisons();
        pairs=decisionPairs(data, labels, comparisons, result.similar);
        message=tr('已生成分类建议。请核对后预览更新。','Suggestions ready. Review them before approval.');
        pop.close();break;
      }
      case 'previous':
        sheet(tr('上一版简报','Previous brief'),`<div class="note">${esc(data!.previous!.text)}</div><p>${tr('恢复为草稿后可重新核对，新要点标为需核对。','Restore as a draft. New items will need verification.')}</p>`,'restore',tr('恢复为草稿','Restore draft'));return;
      case 'restore':
        for(const item of data!.items)labels[item.key]=data!.previous!.labels[item.key]??'check';
        comparisons={...data!.previous!.comparisons};
        pairs=decisionPairs(data!,labels,comparisons);
        pop.close();break;
      case 'preview':preview();return;
      case 'approve': {
        if (!data || !pop.querySelector('[name=proposal]:checked')) return;
        const updates = briefUpdates(data, labels, comparisons);
        const rejected = new Set<string>();
        for (const box of pop.querySelectorAll<HTMLInputElement>('[name=proposal]:not(:checked)')) {
          for (const item of updates[Number(box.value)]) rejected.add(item.key);
        }
        const next = reviewedUpdate(data, labels, comparisons, rejected);
        await seriesApi.approve(id,data,next.labels,next.comparisons,next.deferred);
        book=await seriesApi.book();
        await load(id);
        message=data?.approved?.text?tr('已确认。下次会议只需选择这个系列。','Approved. Choose this series at your next meeting.'):
          tr('已保存分类，暂时没有可带入的要点。','Saved. No items selected for carry-over.');
        pop.close();break;
      }
      default:return;
    }
    render();
  }
  root.addEventListener('change',event=>{
    const el=event.target;
    if(busy||!(el instanceof HTMLSelectElement)||!el.dataset.item)return;
    const key=el.dataset.item;
    reclassify(key,el.value as Label);
    message=tr('分类已调整，预览并确认后生效。','Draft changed. Review and approve to apply.');
    render();
    board.querySelector<HTMLSelectElement>(`[data-item="${CSS.escape(key)}"]`)?.focus();
  });
  root.addEventListener('click', event=>{
    const control=(event.target as HTMLElement).closest<HTMLButtonElement>('button[data-do]');
    if(!control || control.disabled)return;
    const [action,key]=control.dataset.do!.split(':');
    void execute(action,key,control);
  });
  async function execute(action:string,key:string,control?: HTMLButtonElement) {
    if(action==='stop'){cancel();return;}
    if(busy)return;
    busy=true;
    board.inert=true;
    board.setAttribute('aria-busy','true');
    try{ await run(action,key,control); }
    catch(e) {
      const errors:Record<string,string>={
        notion_id:tr('请输入 Notion 页面链接或页面 ID。','Enter a Notion page link or ID.'),
        notion_key:tr('请输入本次使用的只读令牌。','Enter a read-only token for this request.'),
        notion_denied:tr('无法访问，请检查令牌和页面授权。','Access denied. Check the token and page permissions.'),
        notion_failed:tr('未能读取 Notion，请稍后再试。','Could not read Notion. Try again later.'),
        notion_empty:tr('未找到可读取的顶层文字。','No supported top-level text found.'),
        notion_size:tr('页面过大，请选择较短的页面。','Page too large. Choose a shorter page.'),
        note:tr('请确认文件已下载且可读取。仅支持非空 UTF-8 Markdown，云盘还可选择 .txt，最大 200 KB。','Check local availability and access. Choose nonempty UTF-8 Markdown or a synced .txt file up to 200 KB.'),
        linked:tr('此来源已添加。请用“检查更新”。','Already linked. Use Check for updates.'),
        stale:tr('资料已变化，请重新打开系列再试。','Records changed. Reopen this series.'),
        duplicate:tr('系列名称已存在。','Series name already exists.'),
        noMention:tr('已确认的项目简报中没有该别名。请核对写法或先确认相关引用。','No approved reference contains this alias. Check the spelling or approve the source first.'),
        contact:tr('请填写两个不同的名称，每项 2–80 字，避免敏感信息或重复别名。每个项目最多 100 条。','Use two distinct names, 2–80 characters each. Avoid sensitive text and conflicting aliases. Limit 100 per project.'),
        name:tr('请输入系列名称。','Enter a series name.'),
        headings:tr('请填写 1 至 6 个不重复的标题，每个最多 64 字，不含敏感信息。','Use 1–6 distinct headings of up to 64 characters each. Leave out sensitive information.'),
        terms:tr('请核对写法，避免重复或敏感内容。每条最多 10 个误写，每种写法最多 80 个字符。','Check for duplicate or sensitive terms. Use up to 10 variants and 80 characters per spelling.'),
        selection:tr('请至少选择一场会议。','Select at least one meeting.'),
        large:tr('超出 4,000 个 token。请将无需带入的条目标为已完成或需核对。','Over 4,000 tokens. Mark less relevant items as closed or to verify.'),
        cancelled:tr('整理已停止，原草稿保留。','Stopped. Your draft was kept.'),
        destination:tr('请核对本地模型设置。','Check local model settings.'),
        agent:tr('请输入不含敏感信息的代理标签。','Enter an agent label without sensitive information.'),
        busy:tr('请等待当前任务结束。','Wait for the active task to finish.'),
      };
      const error=errors[e instanceof Error?e.message:String(e)]??tr('操作未完成，请检查资料与设置后重试。','Unable to finish. Check saved notes and settings.');
      if(pop.open&&!requestId)pop.querySelector('[role=alert]')!.textContent=error;
      else sheet(tr('会议系列','Meeting series'),`<p>${esc(error)}</p>`);
    } finally { busy=false;requestId='';board.inert=false;board.removeAttribute('aria-busy'); }
  }
  try {
    document.body.append(dialog);
    await load(id);
    render();
    dialog.showModal();
    if (focusId && book.members[focusId] === id && data?.items.length) preview();
  } catch(e) { dialog.remove();throw e; }
}
