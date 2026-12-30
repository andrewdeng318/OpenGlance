/// <reference types="vite/client" />
import styles from '../styles/meeting.css?inline';
import { api } from './api';
import { esc } from './dom';
import { ICON } from './icons';
import { seriesApi } from './series-api';
import { materialSize } from './material-selection';
import { prepareBrief, type SeriesChoice } from './meeting-brief';
import { projectMatch } from './project-match';
import type { Agenda } from './series-api';
import type { MeetingTemplate, MeetingStart, ContextPack } from './types';

type Rule = Pick<MeetingTemplate,'id'|'name'|'source'|'trigger'|'sections'> & { instruction: string };
type Tab = 'models' | 'context' | 'permissions' | 'archive';
const STORE = 'openglance.meetingRules.v1';
const sources = ['all','system_audio','microphone'] as const;
const triggers = ['manual','question','response','client'] as const;
const button = (action:string, label:string, css='', disabled=false) =>
  `<button type="button" data-do="${action}" class="${css}" ${disabled?'disabled':''}>${label}</button>`;

function readRules(): Rule[] {
  const rows: unknown = JSON.parse(localStorage.getItem(STORE) ?? '[]');
  if (!Array.isArray(rows)) throw new Error('Invalid template library');
  return rows.filter(r => r?.id === 'custom' && typeof r.name === 'string' && typeof r.instruction === 'string'
    && sources.includes(r.source) && triggers.includes(r.trigger) && Array.isArray(r.sections) && r.sections.every((s:unknown)=>typeof s==='string'));
}

export async function chooseMeeting(settingsTab: (tab: Tab) => void, reuse?: MeetingTemplate, initialSeries?: string, initialFocus?: string | Agenda) {
  const snap = await api.getSnapshot();
  if (!['idle','ended'].includes(snap.sessionPhase) || document.querySelector('.meeting-picker')) return;
  const s = snap.settings;
  const tr = (zh:string, en:string) => s.language === 'zh' ? zh : en;
  const builtins: Rule[] = [
    {id:'team',name:tr('内部会议','Internal meeting'),source:'all',trigger:'manual',
      instruction:tr('区分结论、分歧和未决事项','Separate decisions, disagreements and unresolved issues'),
      sections:tr('决策,负责人,截止日期,风险','Decisions,Owners,Due dates,Risks').split(',')},
    {id:'interview',name:tr('面试 · 我应聘','Interview · Candidate'),source:'system_audio',trigger:'question',
      instruction:tr('用第一人称回答，只引用已选资料，不编造个人经历','Use first person, selected facts only. Never invent experience.'),
      sections:tr('问题,回答要点,待补充','Questions,Talking points,Gaps').split(',')},
    {id:'interviewer',name:tr('面试 · 我面试别人','Interview · Interviewer'),source:'system_audio',trigger:'response',
      instruction:tr('基于候选人陈述建议追问，不做录用判断','Suggest follow-ups based on evidence. No hiring verdicts.'),
      sections:tr('观察维度,事实依据,待核实','Observations,Evidence,To verify').split(',')},
    {id:'client',name:tr('客户沟通','Client meeting'),source:'system_audio',trigger:'client',
      instruction:tr('标出待确认条件，不替你做承诺','Clarify scope without making commitments'),
      sections:tr('需求,待确认承诺,下一步','Requirements,Pending commitments,Next steps').split(',')},
    {id:'review',name:tr('技术评审','Technical review'),source:'all',trigger:'manual',
      instruction:tr('对比方案，分清事实、假设和验证计划','Compare options, facts, assumptions and validation plans'),
      sections:tr('备选方案,风险,验证计划','Alternatives,Risks,Validation plan').split(',')},
  ];
  const descriptions = {
    team:tr('专心讨论，按需获取建议。会后把决策和待办分开整理。','Focus on the discussion. Ask for advice when needed.'),
    interview:tr('等面试官问完，自动给出一段你可以用自己的话表达的回答。','Get a draft in your own voice after the interviewer finishes a question.'),
    interviewer:tr('听完候选人的回答再提示追问，保留事实和待核实项。','Get follow-up questions based on the candidate’s response.'),
    client:tr('捕捉客户的问题和承诺风险，只给你提示。','Flag client questions and potential commitments for your review.'),
    review:tr('记录不同方案的取舍，需要深入讨论时再主动提问。','Capture trade-offs and ask for a deeper analysis when needed.'),
    custom:tr('按自定义的规则协助本场会议。','Use your own instructions and recap format.'),
  };
  const outputs = {team:tr('提炼讨论要点','Discussion highlights'),interview:tr('第一人称回答草稿','First-person draft'),
    interviewer:tr('建议深入追问','Suggested follow-ups'),client:tr('沟通提醒','Scope reminders'),
    review:tr('对比方案与风险','Options and risks'),custom:tr('自定义建议','Custom guidance')};
  const sourceNames = {all:tr('双方语音','Both sides'),system_audio:tr('只听对方','System only'),microphone:tr('只听我说','Microphone only')};
  const triggerNames = {manual:tr('手动提问','On demand'),question:tr('自动识别提问','Detect questions'),response:tr('对方回答结束后','After responses'),client:tr('问题或承诺风险','Questions or commitments')};
  const custom = readRules();
  const all = () => [...builtins,...custom];
  const initial = all().find(r => r.id === reuse?.id && (r.id !== 'custom' || r.name === reuse.name));
  if (reuse && !initial) throw new Error(tr('此自定义模板已移除，请从新建会议中选择其他模板。','This template was removed. Choose another from New meeting.'));
  let rule = initial ?? builtins[0];
  let docs: ContextPack[] = [];
  let series: SeriesChoice | undefined;
  let pending: (() => SeriesChoice | undefined) | undefined;
  let suggested: ReturnType<typeof projectMatch>;
  let draftTitle = '';
  const linkOnly = tr('仅关联，不带入内容','Link only, no context');
  const seriesLabel = tr('会议系列','Meeting series');
  const tokens = () => series?.brief?.estimatedTokens ?? 0;
  // Select the saved answer route only. Starting with a remote model still
  // requires the separate per-meeting confirmation below.
  const savedCloud = (s.modelMode === 'hybrid' || s.modelMode === 'cloud') &&
    s.cloudDisclosureAccepted && snap.llmDestination.isCloud && snap.llmDestination.configured;
  let keepAudio = false;
  let manual = false, cloud = savedCloud, enableSystem = false, ephemeral = !s.saveAnswers && !s.saveTranscripts;
  let busy = false;
  const dialog = document.createElement('dialog');
  dialog.className = 'meeting-picker';
  dialog.setAttribute('aria-label', tr('新建会议','New meeting'));
  const host = dialog.appendChild(document.createElement('div'));
  host.classList.toggle('dark',document.documentElement.dataset.theme==='dark');
  const root = host.attachShadow({mode:'open'});
  root.innerHTML = `<style>${styles}</style><div id="app"></div><dialog id="popup" aria-labelledby="popup-title"></dialog>`;
  const app = root.querySelector<HTMLElement>('#app')!;
  const pop = root.querySelector<HTMLDialogElement>('#popup')!;
  document.body.append(dialog);
  dialog.addEventListener('close',()=>dialog.remove(),{once:true});
  dialog.addEventListener('cancel',e=>{if(busy)e.preventDefault()});
  pop.addEventListener('cancel',e=>{if(busy)e.preventDefault()});
  const audioAllowed = () => !manual && !ephemeral && s.saveTranscripts && s.exportJson;
  const sourceBlocked = () => !manual && rule.source !== 'microphone' && !enableSystem &&
    (s.systemAudioMode==='disabled' || (s.systemAudioMode==='loopback' && !s.loopbackDevice));
  const destination = () => cloud ? snap.llmDestination : snap.localDestination;
  const modelBlocked = () => !destination()?.configured || (cloud && (!snap.llmDestination.isCloud || !s.cloudDisclosureAccepted));
  const automatic = () => !manual && rule.trigger !== 'manual';
  const name = (r:Rule) => ['interview','interviewer'].includes(r.id) ? tr('面试','Interview') : r.name;
  function choose(r:Rule) {
    rule = r; manual = enableSystem = keepAudio = false;
    render();
  }
  function group(label:string, items:[string,string][], selected:string) {
    return `<div role="group" class="group" aria-label="${esc(label)}">${items.map(([action,text])=>
      `<button type="button" data-do="${action}" aria-pressed="${action===selected}">${text}</button>`).join('')}</div>`;
  }
  function card(icon:string, title:string, value:string, sub:string) {
    return `<div class="rule"><div class="rtitle">${icon}${title}</div><strong>${esc(value)}</strong><p>${esc(sub)}</p></div>`;
  }
  function primaryAction() {
    if (sourceBlocked()) {
      return s.systemAudioMode === 'disabled'
        ? button('enable',tr('仅本次开启系统音频','Enable audio for this meeting'),'solid')
        : button('models',tr('选择音频设备','Choose audio device'),'solid');
    }
    if (modelBlocked()) {
      if (!cloud && savedCloud) return button('cloud',tr('切换到云端回答','Use cloud answers'),'solid');
      if (cloud && snap.localDestination.configured) return button('local',tr('切换到本地回答','Use local answers'),'solid');
      return button('models',tr('设置回答模型','Set up answers'),'solid');
    }
    if (!ephemeral && !s.saveAnswers && !s.saveTranscripts) {
      return button('private',tr('改为仅会中','Use live only'),'solid');
    }
    return button('start',tr('开始会议','Start meeting')+' →','solid');
  }
  function render(){
    if (!audioAllowed()) keepAudio = false;
    const interview = rule.id === 'interview' || rule.id === 'interviewer';
    const title = tr('新建会议','New meeting');
    const listen = tr('听谁','Audio source'), trigger = tr('何时触发','When to help'), mode = tr('处理方式','Processing'), storage=tr('会后处理','After meeting');
    const legacy = tr('按原设置开始','Use current settings');
    const icons = [ICON.mic,ICON.fileText,ICON.fileText,ICON.sparkles,ICON.cpu];
    const hint = cloud ? tr('语音本地转写，发送前确认','Local speech recognition. Confirm before sending.') : tr('语音与回答均在本地处理','Local transcription and answers');
    const archiveNote = !s.saveAnswers ? tr('已关闭保存回答，无法生成纪要','Notes need saved answers')
      : cloud ? tr('本机保存，云端纪要需另行确认','Saved locally. Confirm cloud notes separately.')
      : s.autoLocalSummary ? tr('本机保存并自动整理','Local archive and automatic notes') : tr('自动总结已关闭，可手动生成','Automatic notes off. Generate manually.');
    app.innerHTML=`<aside>
      <div class="cap">${tr('会议模板','MEETING TEMPLATES')}</div>
      <div id="templates">${all().map((r,i)=>r.id==='interviewer'?'':`<button class="template" data-do="pick-${i}" aria-pressed="${r===rule || (r.id==='interview'&&interview)}">${(icons[i]??ICON.fileText)(17)}<span>${esc(name(r))}</span></button>`).join('')}</div>
      ${button('create','＋ '+tr('新建自定义模板','New template'),'create')}
      ${button('legacy',legacy,'create',!!series)}
    </aside><section class="pane">
      <div class="bar"><strong>${title}</strong><div class="actions">${rule.id==='custom'?button('remove',tr('删除','Delete'),'link'):''}
        ${button('calendar',calendarTitle,'outline')}
        ${button('copy',ICON.copy(14)+tr('另存为模板','Save as template'),'link') + button('exit',tr('返回','Back'),'outline')}</div></div>
      <div class="content">
        <div class="top"><h1>${esc(name(rule))}</h1>${interview?group(tr('面试角色','Role'),[['interview',tr('我应聘','Candidate')],['interviewer',tr('我面试别人','Interviewer')]],rule.id):''}</div>
        <p class="intro">${manual?tr('仅手动输入问题，不采集任何声音。','Text input only. No audio capture.'):descriptions[rule.id]}</p>
        <div class="grid">
          ${card(ICON.mic(),listen,manual?tr('不采集语音','No audio'):sourceNames[rule.source],manual?tr('仅输入文字','Text only'):rule.source==='system_audio'?tr('系统播放的声音，可能包含其他应用。麦克风关闭','System playback may include other apps. Microphone off.'):rule.source==='all'?tr('麦克风与系统音频','Microphone and system audio'):tr('仅使用麦克风','No system audio'))}
          ${card(ICON.sparkles(),trigger,automatic()?triggerNames[rule.trigger]:triggerNames.manual,automatic()?tr('等说完再生成建议','Wait for the speaker to finish'):tr('只有主动提问才会回答','Only when you ask'))}
          ${card(ICON.cpu(),tr('怎么回答','Assistance'),outputs[rule.id],rule.instruction)}
          ${card(ICON.fileText(),tr('会后留什么','Recap'),ephemeral?tr('仅会中使用','Live only'):series?.format?tr('项目纪要','Project recap'):tr('本场纪要','Meeting notes'),ephemeral?tr('不保存本场内容','No local record'):(series?.format?.headings ?? rule.sections).join(' · '))}
        </div>
        <div class="options">
          ${sourceBlocked()?`<div class="flag">${ICON.alert()}${s.systemAudioMode==='disabled'?tr('应用内已关闭系统音频，目前只能听到麦克风。','System audio is off in OpenGlance. Only the microphone is enabled.'):tr('已选回环模式，请先选择音频设备。','Select a device for loopback audio.')}
          ${s.systemAudioMode==='disabled'?button('enable',tr('仅本次开启','Enable for this meeting'),'link'):button('models',tr('选择设备','Select device'),'link')}
          ${button('manual',tr('改手动输入','Switch to typing'),'link')}</div>`:manual||enableSystem?`<div class="flag">${manual?tr('仅手动输入','Text only'):tr('本次开启系统音频，开始时可能需要 macOS 授权。','System audio for this session. macOS may ask for permission.') }${button('reset',tr('恢复原规则','Reset'),'link')}</div>`:''}
          <div class="row"><span>${mode}</span>${group(mode,[['local',tr('本地','Local')],['cloud',tr('云端','Cloud')]],cloud?'cloud':'local')}
          <span class="sub">${modelBlocked()?'':esc(destination().model)+' · '}${hint}</span></div>
          ${modelBlocked()?`<div class="flag">${cloud?tr('需先配置云端模型并确认数据去向。','Configure cloud access first.'):tr('请先选择本地回答模型，或切换到云端。','Select a local model or switch to cloud.') }${button('models',tr('模型与音频','Audio & AI'),'link')}</div>`:''}
          <div class="row"><span>${tr('本次资料','Materials')}</span><div class="pick">${snap.mountedContext?`<span class="sub">${tr('仅使用本次勾选的资料。','Only checked materials apply.')}</span>`:''}
          ${docs.map(d=>`<span class="chip"><span>${esc(d.title)}</span></span>`).join('')||`<span class="sub">${tr('未选择，不沿用上一场资料','None selected. No carry-over.')}</span>`}</div>
          ${button('materials',tr('选择资料','Select materials'),'link')}</div>
          <div class="row"><span>${seriesLabel}</span><span class="sub">${ephemeral?tr('仅会中模式不关联系列','Unavailable in live-only mode'):
            series?esc(series.name)+' · '+(series.brief?(series.agenda?tr('会前议程','Agenda'):series.focusId?tr('跟进单场','Follow-up'):tr('已确认的简报','Approved brief'))+' · '+tokens()+' tokens':series.linkOnly?linkOnly:tr('暂无简报','No brief'))+(series.vocabularyVersion?tr(' · 术语纠错',' · Glossary'):''):tr('独立会议','Standalone meeting')}</span>
            ${button('series',series?tr('查看或更改','Review or change'):tr('选择系列','Choose series'),'link',ephemeral)}</div>
          <div class="row"><span>${storage}</span>${group(storage,[['private',tr('仅会中','Live only')],['notes',s.saveAnswers?tr('生成纪要','Notes'):tr('仅留档','Archive')]],ephemeral?'private':'notes')}
          <span class="sub">${ephemeral?tr('结束后清空，不写入本地归档','Cleared on end. No local archive.'):archiveNote}</span></div>
          <div class="row"><span>${tr('录音','Recording')}</span>
            <label class="chip"><input type="checkbox" id="keep-audio" ${keepAudio?'checked':''} ${audioAllowed()?'':'disabled'}>${tr('仅本场保留录音','Keep audio for this meeting')}</label>
            <span class="sub">${audioAllowed()?tr('仅存本机，可单独删除。请先征得参会者同意。','Local only. Delete separately. Get consent before recording.'):
              manual||ephemeral?tr('仅会中或手动输入时不可用。','Unavailable in live-only or typing mode.'):tr('需开启保存转写和 JSON 归档。','Requires saved transcripts and JSON archives.')}</span></div>
          ${!ephemeral && (!s.saveAnswers||!s.saveTranscripts)?`<div class="flag">${tr('按隐私设置保存，部分内容不会留档。','Some content is excluded by your privacy settings.') }${button('archive',tr('查看设置','Review'),'link')}</div>`:''}
        </div>
      </div>
      <div class="bottom"><span class="line">${ICON.shield()}${manual?tr('无录音','No recording'):s.sttLanguage==='auto'?tr('中英自动识别 · 按语音片段','Auto language per utterance'):esc(s.sttLanguage)}</span>
      <div class="actions">${button('try',ICON.play(13)+tr('浮窗试用','Try overlay'),'outline') + primaryAction()}</div></div>
    </section>`;
  }
  function sheet(title:string, body:string, action='', ok='') {
    pop.innerHTML=`<h2 id="popup-title">${title}</h2>${body}<div id="error" class="sub" role="alert"></div>
      <div class="actions">${button('close',action?tr('取消','Cancel'):tr('关闭','Close'),'outline')}${action?button(action,ok,'solid'):''}</div>`;
    if (!pop.open) pop.showModal();
  }
  type Invitation = Awaited<ReturnType<typeof api.calendarEvents>>[number];
  let invitations: Invitation[] = [];
  let selected: Invitation | undefined;
  const calendarTitle = tr('日历会议','Calendar');
  function renderInvitations(projects: Record<string,string>) {
    const time = (seconds:number) => new Date(seconds*1000).toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'});
    const matches = selected && projectMatch(selected.title,projects);
    const source = (item:Invitation) => esc((item.calendar || calendarTitle) + ' · #' + item.id.slice(0,6));
    const label = (item:Invitation) => item.title || tr('无标题','Untitled');
    const visible = (item:Invitation) => [item.calendar || calendarTitle, label(item), item.host,
      time(item.start), time(item.end)].join('\n').normalize('NFKC').replace(/\s+/g,' ').trim();
    const ambiguous = selected && invitations.some(item => item.id !== selected!.id && visible(item) === visible(selected!));
    const overlap = selected && invitations.some(item=>item!==selected && item.start<selected!.end && item.end>selected!.start);
    sheet(calendarTitle, `<p>${tr('进行中及未来两小时 · 仅本次读取，不自动录音','In progress and next two hours · One read, no auto-recording')}</p>
      <div class="invites">${invitations.map((item,i)=>`<button data-do="event-${i}" aria-pressed="${item===selected}">
        <strong>${esc(label(item))}<small>${source(item)}</small></strong>
        <span>${time(item.start)} – ${time(item.end)}</span></button>`).join('') || tr('暂无日程。','No upcoming events.')}</div>
      ${selected?`${overlap?`<p class="flag">${tr('日程重叠，仅处理所选的一场。','Events overlap. Only the selected meeting will be used.')}</p>`:''}
        <div class="row">${tr('来源日历','Calendar source')}<strong>${source(selected)}</strong></div>
        ${ambiguous?`<p class="flag">${tr('同一日历内有无法区分的邀请。请在日历中核对组织者后从原邀请加入。','These invitations look identical. Check the organizer and join from the original invitation in Calendar.')}</p>`:''}
        <div class="row">${tr('会议链接','Meeting link')}<strong>${selected.host?esc(selected.host):tr('无支持的链接','No supported link')}</strong></div>
        <div class="row">${tr('建议项目','Suggested project')}<strong>${matches?esc(matches.name):tr('请手动选择','Choose manually')}</strong></div>
        <p>${ephemeral?tr('仅会中模式不挂载项目。','Live-only mode cannot attach a project.'):
        tr('准备会议会带入标题，选定项目前可修改。录音需另行开始。','Prepare copies the title for review. Select a project and start recording separately.')}</p>
        <div class="actions">${button('join-event',tr('打开会议链接','Open meeting link'),'outline',!selected.host || !!ambiguous)}
          ${button('prepare-event',tr('准备会议','Prepare meeting'),'solid',ephemeral)}</div>`:
        invitations.length?`<p>${tr('请选择一场会议。','Select one meeting.')}</p>`:''}
      ${button('load-events',tr('刷新日程','Refresh events'),'link')}`);
    pop.querySelectorAll<HTMLButtonElement>('[data-do^="event-"]').forEach((el,i)=>{
      el.onclick=e=>{
        e.stopPropagation();
        selected=invitations[i];
        renderInvitations(projects);
        pop.querySelector<HTMLButtonElement>('[aria-pressed=true]')?.focus();
      };
    });
  }
  async function calendarAction(openId?: string) {
    busy=true;
    pop.inert=true;
    try {
      const events = await api.calendarEvents(openId ?? null);
      if (openId) {
        pop.querySelector('#error')!.textContent=tr('已请求打开链接，未开始录音。','Link sent to the system. Recording is off.');
        return;
      }
      invitations=events;
      selected=events.length===1 ? events[0] : undefined;
      const book=await seriesApi.book().catch(()=>null);
      renderInvitations(book?.series ?? {});
    } catch (error) {
      selected=undefined; invitations=[];
      sheet(calendarTitle,`<p role="alert">${String(error)==='access'?
        tr('日历不可用。请在系统设置的“隐私与安全性 → 日历”中检查权限，或手动输入标题。','Check Privacy & Security → Calendars in System Settings or enter a title manually.'):
        tr('日程可能已变更，或链接无法打开。请刷新后重选。','The event changed or the link could not open. Refresh and select again.')}</p>
        ${button('load-events', tr('重试','Try again'),'outline')}
        ${button('series',tr('手动输入标题','Enter title manually'),'link',ephemeral)}`);
    } finally { busy=false; pop.inert=false; }
  }
  pop.addEventListener('close',()=>{invitations=[];selected=undefined;});
  async function pickSeries(id?: string, focusId?: string | Agenda, matchName?: string) {
    if(busy)return;
    busy=true;
    app.inert=pop.inert=true;
    try { await showSeries(id,focusId,matchName); }
    finally { app.inert=pop.inert=busy=false; }
  }
  async function showSeries(id?: string, focusId?: string | Agenda, matchName?: string) {
    const book = await seriesApi.book();
    if (!dialog.open) return;
    if (!id) {
      draftTitle=series?.title ?? '';
      suggested=undefined;
      sheet(seriesLabel, `<p>${tr('只关联一个系列。切换系列会清空已选资料。','Choose one series. Switching clears selected materials.')}</p>
        <label class="field">${tr('本场标题（可选）','Meeting title (optional)')}
          <input id="match-title" type="text" maxlength="120" autocomplete="off" value="${esc(draftTitle)}"
            placeholder="${tr('输入标题，在本机匹配项目','Type a title to match a project on this Mac')}"></label>
        <div id="match" role="status"></div>
        ${button('standalone',tr('独立会议','Standalone meeting'),'outline')}
        ${Object.entries(book.series).map(([key,name])=>`<div class="row">${button('link-'+key,esc(name),'link')}<span class="sub">${Object.values(book.members).filter(v=>v===key).length} ${tr('场','meetings')}</span></div>`).join('') ||
          `<p>${tr('请先在侧栏「会议系列」中新建系列。','Create a series in the Meeting series sidebar first.')}</p>`}`);
      const input=pop.querySelector<HTMLInputElement>('#match-title')!;
      const hint=pop.querySelector<HTMLElement>('#match')!;
      input.oninput=()=>{
        draftTitle=input.value;
        suggested=projectMatch(draftTitle,book.series);
        hint.innerHTML=suggested?`<strong>${esc(suggested.name)}</strong>
          <p>${tr('标题包含此项目名。选择后可预览，确认前不会挂载资料。','The title contains this project name. Review the brief before attaching anything.')}</p>
          <div class="actions">${button('dismiss-match',tr('忽略','Dismiss'),'link')}
            ${button('use-match',tr('采用此项目','Use project'),'solid')}</div>`:'';
      };
      return;
    }
    if (!book.series[id] || (matchName && (book.series[id]!==matchName ||
      projectMatch(draftTitle,book.series)?.id!==id))) throw new Error('stale');
    const data = s.saveAnswers ? await seriesApi.preparation(id) : null;
    if ((await seriesApi.book()).revision !== book.revision) throw new Error('stale');
    if (!dialog.open) return;
    sheet(esc(book.series[id]), '<div id="meeting-brief"></div>',
      'use-series',tr('确认选择','Apply'));
    const title=series && series.id!==id && series.title===draftTitle ? '' : draftTitle;
    pending=await prepareBrief(pop,book,data,id,series && {...series,materials:docs},focusId,tr,title);
  }
  function edit(copy:boolean) {
    const r=copy ? rule : builtins[0];
    sheet(copy?tr('另存为模板','Save as template'):tr('新建自定义模板','New template'),`
      <label class="field">${tr('模板名称','Name')}<input id="name" type="text" maxlength="36" value="${copy?esc(r.name+tr(' 副本',' copy')):''}"></label>
      <div class="fields"><label class="field">${tr('听谁','Source')}<select id="source">${sources.map(k=>`<option value="${k}" ${k===r.source?'selected':''}>${sourceNames[k]}</option>`).join('')}</select></label>
      <label class="field">${tr('触发方式','Trigger')}<select id="trigger">${triggers.map(k=>`<option value="${k}" ${k===r.trigger?'selected':''}>${triggerNames[k]}</option>`).join('')}</select></label></div>
      <label class="field">${tr('回答要求','Instructions')}<textarea id="instructions" rows="3" maxlength="480">${esc(r.instruction)}</textarea></label>
      <label class="field">${tr('纪要章节，用逗号隔开','Recap headings, comma separated')}<input id="sections" type="text" maxlength="180" value="${esc(r.sections.join(', '))}"></label>
      <p class="sub">${tr('只在本机保存规则，不带入会议资料和云端授权。','Only the rules are stored locally. No materials or cloud permissions.')}</p>`,
      'save',tr('保存模板','Save template'));
    pop.querySelector<HTMLInputElement>('#name')?.focus();
  }
  function save() {
    const get=(id:string)=>pop.querySelector<HTMLInputElement>('#'+id)!.value.trim();
    const name=get('name'),instruction=get('instructions'),sections=get('sections').split(/[,，、]/).map(v=>v.trim()).filter(Boolean);
    if (!name || !instruction || all().some(t=>t.name===name) || !sections.length || sections.length>6 || sections.some(v=>v.length>64)) {
      pop.querySelector('#error')!.textContent=tr('请填写不同的名称、回答要求及 1 至 6 个章节。','Use a unique name, instructions and one to six headings.');
      return;
    }
    const item:Rule={id:'custom',name,instruction,sections,source:get('source') as Rule['source'],trigger:get('trigger') as Rule['trigger']};
    localStorage.setItem(STORE, JSON.stringify([...custom,item]));
    custom.push(item); pop.close(); choose(item);
    root.querySelector('[aria-pressed="true"].template')?.scrollIntoView({block:'nearest'});
  }
  let packs:ContextPack[]=[];
  async function materials() {
    packs=series ? (await seriesApi.materials(series.id)).map(r=>r.current) : await api.listContextPacks();
    if(!dialog.open) return;
    sheet(tr('本次资料','Meeting materials'),`<p>${tr('仅限已勾选的上下文包，合计不超过 4,000 个 token。所选资料也用于自动建议。','Selected packs also inform automatic suggestions. Limit 4,000 tokens total.')}</p>
      ${packs.map((p,i)=>`<div class="row"><label class="chip"><input type="checkbox" data-doc="${i}" ${docs.some(d=>d.id===p.id&&d.updatedAt===p.updatedAt)?'checked':''} ${p.overBudget?'disabled':''}><span>${esc(p.title)}</span></label>
      <span class="sub">${p.estimatedTokens} tokens</span></div><details><summary>${tr('查看内容','Review contents')}</summary><pre>${esc(p.content)}</pre></details>`).join('')}
      ${button('context',tr('管理上下文包','Manage context packs'),'link')}`,'select',tr('确定','Done'));
  }
  function trial(show=false) {
    const samples={
      team:[tr('我们周五先内部试用，下周一复盘。','We will test this on Friday and review on Monday.'),tr('已确认内部试用时间，还需确认谁来收集反馈。','Confirm who will collect feedback before Monday.')],
      interview:['Could you describe a time you improved performance?',tr('我会先说明原来的瓶颈，再讲如何定位和验证改动，最后补充真实的前后对比。','I would describe the bottleneck, explain how I isolated it, then show my measured results.')],
      interviewer:[tr('我们改了订单缓存，响应时间缩短了。','Our team improved latency with a new cache.'),tr('你负责哪部分？前后使用什么指标、如何排除流量变化？','Which part did you own? How did you account for traffic changes?')],
      review:[tr('先加缓存还是先做读写分离？','Caching or read replicas?'),tr('先确认热点命中率、数据一致性要求和回退成本。','Check the hit rate, consistency requirements and rollback cost.')],
      client:[tr('周五能保证全部交付吗？','Can you guarantee Friday delivery?'),tr('先确认首批交付范围，核对排期后再回复。','Confirm scope and schedule before committing.')],
      custom:[tr('下一步需要确认什么？','What is next?'),tr('实际回答将根据你的自定义规则生成。','Live replies will follow your custom instructions.')],
    };
    const [text,reply]=samples[rule.id];
    const label=show?tr('再次试用','Again'):tr('模拟提问','Simulate question');
    sheet(tr('浮窗试用','Try overlay'),`<p>${tr('示例内容 · 无录音，不调用模型。','Sample only. No audio or AI requests.')}</p>
      <div class="preview"><strong>${esc(rule.name)} · ${automatic()?triggerNames[rule.trigger]:triggerNames.manual}</strong>
      <p>${show?text:tr('等待提问…','Waiting for a question…')}</p><hr><p id="response" aria-live="polite">${show&&automatic()?tr('正在生成建议…','Preparing a suggestion…'):tr('按需提问','Ask when ready')}</p></div>`,
      show&&!automatic()?'suggest':'simulate',show&&!automatic()?tr('手动提问','Ask now'):label);
    const node=pop.querySelector('#response')!;
    if(show&&automatic()) window.setTimeout(()=>{node.textContent=reply},650);
    if(show&&!automatic()) pop.querySelector<HTMLButtonElement>('[data-do="suggest"]')!.onclick=e=>{
      e.stopPropagation(); node.textContent=reply;
    };
  }
  function request(confirmed=false):MeetingStart {
    const {instruction,...fields}=rule;
    return {template:{...fields,manual,cloud,ephemeral},instruction:rule.id==='custom'?instruction:'',
      series: series && !ephemeral ? {id:series.id,title:series.title,version:series.brief?.version??null,
        focusId:series.focusId,agendaKeys:series.agenda?.keys,vocabularyVersion:series.vocabularyVersion,
        formatVersion:series.format?.version,cloudConfirmed:cloud&&confirmed} : undefined,
      packs:docs.map(({id,updatedAt})=>({id,updatedAt})),destinationKey:destination().key,
      recurringIds:docs.filter(p=>series?.recurringIds.includes(p.id)).map(p=>p.id),
      keepAudio:keepAudio && audioAllowed(),enableSystem,expectedSystemMode:enableSystem?'screen_capture_kit':s.systemAudioMode};
  }
  async function begin(input:MeetingStart|null){
    busy=true;
    app.inert=true;
    pop.inert=true;
    try {
      await api.startSession(input);
      pop.close(); dialog.close();
    } finally {busy=false;app.inert=false;pop.inert=false}
  }
  async function run(key:string) {
    if (busy) return;
    if (key.startsWith('pick-')) { choose(all()[Number(key.slice(5))]);return; }
    switch(key) {
      case 'calendar':
        sheet(calendarTitle,`<p>${tr('macOS 会请求完全访问日历。仅按需在本机查找进行中及未来两小时的会议和链接，不修改日历，不自动参会或录音。','macOS requests full calendar access. OpenGlance only looks up current and upcoming events and links on this Mac for the next two hours. It never edits, joins or records automatically.')}</p>`,
          'load-events',tr('读取本次日程','Read events now'));return;
      case 'load-events': await calendarAction();return;
      case 'join-event': if(selected?.host) await calendarAction(selected.id);return;
      case 'prepare-event': {
        if(!selected || ephemeral)return;
        const title=selected.title;
        selected=undefined; invitations=[];
        await pickSeries();
        const input=pop.querySelector<HTMLInputElement>('#match-title');
        if(input){input.value=title;input.dispatchEvent(new Event('input'));input.focus();}
        return;
      }
      case 'exit': dialog.close();return;
      case 'close': pop.close();return;
      case 'models': case 'context': case 'archive': dialog.close();settingsTab(key);return;
      case 'interview': case 'interviewer':choose(builtins.find(r=>r.id===key)!);return;
      case 'create':case 'copy': edit(key==='copy');return;
      case 'save':save();return;
      case 'remove':sheet(tr('删除此模板？','Delete template?'),`<p>${esc(rule.name)}</p>`,'delete',tr('删除','Delete'));return;
      case 'delete':{
        const i=custom.indexOf(rule); if(i<0)return;
        localStorage.setItem(STORE,JSON.stringify(custom.filter(r=>r!==rule)));
        custom.splice(i,1);pop.close();choose(builtins[0]);return;
      }
      case 'local': case 'cloud': cloud=key==='cloud';break;
      case 'manual':case 'enable':case 'reset': manual=key==='manual';enableSystem=key==='enable';break;
      case 'private':case 'notes':ephemeral=key==='private';if(ephemeral && series){series=undefined;docs=[];}break;
      case 'series':await pickSeries();return;
      case 'use-match':
        if(suggested)await pickSeries(suggested.id,undefined,suggested.name);
        return;
      case 'dismiss-match':
        suggested=undefined;
        pop.querySelector('#match')?.replaceChildren();
        pop.querySelector<HTMLInputElement>('#match-title')?.focus();
        return;
      case 'standalone':if(series)docs=[];series=undefined;pop.close();break;
      case 'use-series':{
        const choice=pending?.();
        if(!choice || ephemeral)return;
        docs=choice.materials;
        series=choice;
        pending=undefined;pop.close();break;
      }
      case 'materials':await materials();return;
      case 'select':{
        const selection=[...pop.querySelectorAll<HTMLInputElement>('input:checked')].map(el=>packs[Number(el.dataset.doc)]);
        if(materialSize(selection,series?.brief?.text).over) {
          pop.querySelector('#error')!.textContent=tr('最多 12 份，合计不超过 4,000 个 token。','Limit 12 materials and 4,000 tokens.');return;
        }
        docs=selection;pop.close();break;
      }
      case 'try':case 'simulate': trial(key==='simulate');return;
      case 'legacy':
        sheet(tr('使用原设置','Current settings'),`<p>${tr('按已保存的设备、模型、归档和挂载设置开始，不应用本页模板。','Use saved devices, models, archive settings and mounted context without a template.')}</p>
          <p>${esc(snap.llmDestination.label)} · ${s.autoAnswer?triggerNames.question:triggerNames.manual}</p>
          <p>${esc(snap.mountedContext?.title??'')}</p>`,'quick',tr('开始会议','Start meeting'));return;
      case 'quick':await begin(null);return;
      case 'start':
        if(sourceBlocked()||modelBlocked()||(!ephemeral&&!s.saveAnswers&&!s.saveTranscripts))return;
        if(materialSize(docs,series?.brief?.text).over)throw new Error('materials');
        if(cloud) {
          sheet(tr('确认本次云端回答','Confirm cloud processing'),`<p>${esc(destination().label)}</p><p>${esc(destination().endpoint)}</p>
            <p>${automatic()?tr('自动发送匹配的发言，以及手动问题和所选上下文。','Send matching utterances automatically, manual questions and chosen context.'):tr('只在提问时发送问题和所选上下文。','Send questions and selected context on demand.')}</p>
            <p>${tr('本次资料','Materials')} · ${esc(docs.map(d=>d.title).join(' · ')||tr('无','None'))}</p>
            ${docs.map(d=>`<details><summary>${esc(d.title)} · ${d.estimatedTokens} tokens</summary><pre>${esc(d.content)}</pre></details>`).join('')}
            ${series?.brief?`<p>${tr('以下系列简报将随问题发送','This brief will accompany questions')} · ${esc(series.name)} · ${tokens()} tokens</p><pre>${esc(series.brief.text)}</pre>`:''}
            ${series?.format?`<p>${tr('生成纪要时使用的项目标题','Headings for recap generation')} · ${esc(series.format.headings.join(' · '))}</p>`:''}
            ${series?.vocabularyVersion?`<p>${tr('已启用术语纠错。发送的转写可能包含纠正后的术语。','Glossary enabled. Shared transcripts may include corrected terms.')}</p>`:''}
            ${rule.id==='custom'?`<p>${esc(rule.instruction)}</p>`:''}
            <p>${tr('手动提问默认不附带转写。勾选「附带转写」后，普通问题会附上最近 18 条转写。','Manual questions exclude transcripts by default. Enabling Transcript attaches up to 18 recent turns to ordinary questions.')}</p>
            <p>${tr('语音在本地转写。系统音频可能包含其他应用。会后云端总结另行确认。','Speech is transcribed locally. System audio may include other apps. Confirm cloud recaps separately.')}</p>`,
            'confirm',tr('同意并开始','Confirm and start'));return;
        }
        await begin(request());return;
      case 'confirm':await begin(request(true));return;
      default:if(key.startsWith('link-'))await pickSeries(key.slice(5));return;
    }
    render();
  }
  root.addEventListener('change',e=>{
    if (e.target instanceof HTMLInputElement && e.target.id === 'keep-audio') {
      keepAudio = audioAllowed() && e.target.checked;
    }
  });
  root.addEventListener('click',e=>{
    const el=(e.target as HTMLElement).closest('button');
    if(!el?.dataset.do || el.disabled)return;
    void run(el.dataset.do).catch(err=>{
      const messages:Record<string,string>={
        recording:tr('无法创建本地录音，请检查磁盘和归档设置。','Cannot create a local recording. Check storage and archive settings.'),
        stale:tr('系列已更新，请重新选择。','Series changed. Select it again.'),
        materials:tr('请重新核对资料及总长度。','Check the materials and total length.'),
        destination:tr('模型已变更，请重新打开本页。','Model changed. Reopen this page.'),
        busy:tr('请等待当前回答结束。','Wait for the current answer.'),
        system:tr('请检查系统音频设置。','Check system audio settings.'),
        stt:tr('请检查本地转写服务地址。','Check the local speech endpoint.'),
        key:tr('请先在模型与音频中检查云端密钥。','Check the cloud key in Audio & AI.'),
      };
      sheet(tr('操作未完成','Unable to continue'),`<p>${esc(messages[String(err)]??tr('请检查已保存的设置，再试一次。','Check your saved settings and try again.'))}</p>`);
    });
  });
  render();
  dialog.showModal();
  if(initialSeries) {
    try { await pickSeries(initialSeries,initialFocus); }
    catch(e) { dialog.close(); throw e; }
  }
}
