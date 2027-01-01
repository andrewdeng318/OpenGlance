/// <reference types="vite/client" />
import styles from '../styles/meeting.css?inline';
import { api } from './api';
import { esc } from './dom';
import { ICON } from './icons';
import { seriesApi } from './series-api';
import { materialSize } from './material-selection';
import { prepareBrief, type SeriesChoice } from './meeting-brief';
import {
  addAgendaDraftItem,
  calendarBrief,
  createAgendaDraft,
  matchReason,
  MAX_AGENDA_ITEMS,
  MAX_AGENDA_TEXT,
  remainingAgenda,
  removeAgendaDraftItem,
  updateAgendaDraftItem,
  type AgendaDraftItem,
  type CalendarBriefData,
} from './calendar-brief';
import { projectCandidates } from './project-match';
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
  let suggested: ReturnType<typeof projectCandidates> = [];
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
    (s.systemAudioMode==='disabled' || (!snap.wasapi && s.systemAudioMode==='loopback' && !s.loopbackDevice));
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
          ${button('manual',tr('改手动输入','Switch to typing'),'link')}</div>`:manual||enableSystem?`<div class="flag">${manual?tr('仅手动输入','Text only'):snap.wasapi?tr('本次录制默认播放设备的所有声音。','Capture all playback on the default Windows output for this meeting.'):tr('本次开启系统音频，开始时可能需要 macOS 授权。','System audio for this session. macOS may ask for permission.') }${button('reset',tr('恢复原规则','Reset'),'link')}</div>`:''}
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
  let calendarProjects: Record<string, string> = {};
  const dismissedEvents = new Set<string>();
  let briefEvent: Invitation | undefined;
  let briefProjectId: string | null = null;
  let briefRevision: string | null = null;
  let briefData: CalendarBriefData | null = null;
  let briefAgenda: AgendaDraftItem[] = [];
  let briefAgendaSeq = 0;
  let briefDraftInput = '';
  let briefLoading = false;
  let briefError = '';
  let briefGen = 0;
  const calendarTitle = tr('日历会议','Calendar');
  const chooseInvitation = tr('选择 .ics 文件','Choose .ics file');
  const formatEventTime = (seconds:number) => new Date(seconds*1000).toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'});
  const formatSourceDate = (iso:string) => new Date(iso).toLocaleDateString(tr('zh-CN','en'), {year:'numeric',month:'2-digit',day:'2-digit'});
  function initials(name: string) {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    if (parts.length >= 2) return (parts[0][0] + parts[1][0]).toUpperCase();
    return Array.from(name.trim()).slice(0, 2).join('').toUpperCase();
  }
  function attendeeChips(event: Invitation) {
    if (!event.attendees.length && !event.attendeeCount) return '';
    const extra = Math.max(0, event.attendeeCount - event.attendees.length);
    return `<div class="cb-attendees" title="${esc(tr('仅本机显示，不会发送给模型','Local display only, never sent to models'))}">
      <span class="cb-att-label">${tr('受邀人','Attendees')}</span>
      ${event.attendees.map(name=>`<span class="cb-att"><span class="cb-av" aria-hidden="true">${esc(initials(name))}</span>${esc(name)}</span>`).join('')}
      ${extra>0?`<span class="cb-att cb-att-more">+${extra}</span>`:''}
      <span class="cb-local-note">${tr('仅本机','Local only')}</span>
    </div>`;
  }
  function renderInvitations(projects: Record<string,string>) {
    const time = formatEventTime;
    const matches = selected ? projectCandidates(selected.title,projects) : [];
    const source = (item:Invitation) => esc((item.calendar || calendarTitle) + ' · #' + item.id.slice(0,6));
    const label = (item:Invitation) => item.title || tr('无标题','Untitled');
    const visible = (item:Invitation) => [item.calendar || calendarTitle, label(item), item.host,
      time(item.start), time(item.end)].join('\n').normalize('NFKC').replace(/\s+/g,' ').trim();
    const ambiguous = selected && invitations.some(item => item.id !== selected!.id && visible(item) === visible(selected!));
    const overlap = selected && invitations.some(item=>item!==selected && item.start<selected!.end && item.end>selected!.start);
    const dismissed = selected ? dismissedEvents.has(selected.id) : false;
    const matchSummary = matches.length === 1
      ? `${esc(matches[0].name)} <span class="prep-tag">${esc(matchReason(matches[0].exact, tr))}</span>`
      : matches.length > 1
      ? `<span class="cb-warn">${tr(`匹配到 ${matches.length} 个项目，请明确选择`,`${matches.length} matching projects — choose one`)}</span>`
      : tr('请手动选择','Choose manually');
    sheet(calendarTitle, `<p>${tr('进行中及未来两小时 · 仅本次读取，不自动录音','In progress and next two hours · One read, no auto-recording')}</p>
      <div class="invites">${invitations.map((item,i)=>`<button data-do="event-${i}" aria-pressed="${item===selected}">
        <strong>${esc(label(item))}<small>${source(item)}</small></strong>
        <span>${time(item.start)} – ${time(item.end)}</span></button>`).join('') || tr('暂无日程。','No upcoming events.')}</div>
      ${selected?`${overlap?`<p class="flag">${tr('日程重叠，仅处理所选的一场。','Events overlap. Only the selected meeting will be used.')}</p>`:''}
        ${dismissed?`<p class="flag">${tr('已忽略本次简报建议，未关联项目或附加内容。','Brief dismissed for this event. No project attached.')}</p>`:''}
        <div class="row">${tr('来源日历','Calendar source')}<strong>${source(selected)}</strong></div>
        ${attendeeChips(selected)}
        ${ambiguous?`<p class="flag">${tr('同一日历内有无法区分的邀请。请在日历中核对组织者后从原邀请加入。','These invitations look identical. Check the organizer and join from the original invitation in Calendar.')}</p>`:''}
        <div class="row">${tr('会议链接','Meeting link')}<strong>${selected.host?esc(selected.host):snap.wasapi ? tr('请从原邀请加入','Join from the original invitation') : tr('无支持的链接','No supported link')}</strong></div>
        <div class="row">${tr('建议项目','Suggested project')}<strong>${matchSummary}</strong></div>
        <p>${ephemeral?tr('仅会中模式不挂载项目。','Live-only mode cannot attach a project.'):
        tr('准备会议会打开会前简报预览，未选定项目前不会自动关联。录音需另行开始。','Prepare opens a brief preview. No project is attached until you choose one, and recording starts separately.')}</p>
        <div class="actions">${button('join-event',tr('打开会议链接','Open meeting link'),'outline',!selected.host || !!ambiguous)}
          ${button('prepare-event',tr('准备会议','Prepare meeting'),'solid',ephemeral)}</div>`:
        invitations.length?`<p>${tr('请选择一场会议。','Select one meeting.')}</p>`:''}
      ${button('load-events',snap.wasapi ? chooseInvitation : tr('刷新日程','Refresh events'),'link')}`);
    pop.querySelectorAll<HTMLButtonElement>('[data-do^="event-"]').forEach((el,i)=>{
      el.onclick=e=>{
        e.stopPropagation();
        selected=invitations[i];
        renderInvitations(projects);
        pop.querySelector<HTMLButtonElement>('[aria-pressed=true]')?.focus();
      };
    });
  }
  function resetBriefState() {
    briefEvent = undefined;
    briefProjectId = null;
    briefRevision = null;
    briefData = null;
    briefAgenda = [];
    briefDraftInput = '';
    briefLoading = false;
    briefError = '';
    briefGen++;
  }
  async function inspectBriefSource(projectId: string, sessionId: string, expectedRevision: string | null, expectedVersion: string) {
    const step = briefGen;
    const detail = document.createElement('dialog');
    detail.setAttribute('aria-label', tr('来源纪要','Source notes'));
    detail.innerHTML = `<h2>${esc(tr('来源纪要','Source notes'))}</h2>
      <p>${tr('原纪要 · 仅供核对，不会额外带入','Source notes for review only. No additional context.')}</p>
      <div role="status">${tr('正在核对…','Checking…')}</div>
      <div class="actions"><button class="outline" type="button">${tr('返回简报','Back to brief')}</button></div>`;
    pop.append(detail);
    detail.addEventListener('close', () => detail.remove(), { once: true });
    detail.querySelector('button')!.onclick = () => detail.close();
    detail.showModal();
    const result = detail.querySelector<HTMLElement>('[role=status]')!;
    try {
      const checked = await seriesApi.preparation(projectId, undefined, undefined, sessionId);
      if (!detail.open || step !== briefGen) return;
      const excerpt = checked.items.filter(item => item.sources.includes(sessionId));
      if ((expectedRevision && checked.revision !== expectedRevision) ||
          checked.approved?.version !== expectedVersion || !excerpt.length) {
        throw new Error('stale');
      }
      result.innerHTML = `<ul>${excerpt.map(item => `<li>${item.heading ? esc(item.heading) + ' · ' : ''}${esc(item.text)}</li>`).join('')}</ul>`;
    } catch {
      result.textContent = tr('无法核对当前版本，请重新选择项目。','Cannot verify this version. Select the project again.');
    }
  }
  async function selectBriefProject(projectId: string) {
    if (!briefEvent || briefProjectId === projectId) return;
    const step = ++briefGen;
    briefProjectId = projectId;
    briefRevision = null;
    briefData = null;
    briefAgenda = [];
    briefDraftInput = '';
    briefError = '';
    briefLoading = s.saveAnswers;
    renderCalendarBrief();
    if (!s.saveAnswers) return;
    try {
      const data = await seriesApi.preparation(projectId);
      if (step !== briefGen || !pop.open || !briefEvent) return;
      briefRevision = data.revision;
      briefData = calendarBrief(data, tr);
      briefAgenda = createAgendaDraft(briefData);
    } catch {
      if (step !== briefGen) return;
      briefError = tr('无法读取该项目的简报依据，请稍后重试或选择其他项目。','Unable to load approved evidence for this project. Try again or choose another project.');
    } finally {
      if (step === briefGen) {
        briefLoading = false;
        if (pop.open && briefEvent) renderCalendarBrief();
      }
    }
  }
  function renderCalendarBrief() {
    if (!briefEvent) return;
    const event = briefEvent;
    const candidates = projectCandidates(event.title, calendarProjects);
    const ambiguous = candidates.length > 1;
    const selectedCandidate = candidates.find(item => item.id === briefProjectId);
    const pillText = selectedCandidate
      ? tr('预览中 · 未关联日程','Preview · not attached')
      : tr('未自动关联','Not auto-attached');
    const matchHeader = ambiguous
      ? tr(`匹配到 ${candidates.length} 个项目，请明确选择`,`${candidates.length} matching projects — choose one`)
      : candidates.length === 1
      ? tr('匹配到 1 个候选项目（未自动关联）','1 matching project (not attached)')
      : tr('未找到匹配项目','No matching project found');
    const rowHtml = (row: CalendarBriefData['rows'][number]) => {
      const badge = row.label === 'conflicting'
        ? `<span class="prep-tag cb-tag-warn">${tr('待澄清分歧','Disagreement')}</span>`
        : row.label === 'retired'
        ? `<span class="prep-tag cb-tag-muted">${tr('较上版已关闭','Closed')}</span>`
        : '';
      const change = row.change ? `<span class="prep-tag">${esc(row.change)}</span>` : '';
      const citeBtn = (src: { sessionId: string; startedAt: string }) =>
        `<button type="button" data-src-session="${esc(src.sessionId)}">${esc(formatSourceDate(src.startedAt))}</button>`;
      return `<li class="cb-item">
        <div class="cb-item-text"><span class="cb-dot cb-dot-${row.label}" aria-hidden="true"></span><span>${badge}${change}${esc(row.text)}</span></div>
        <div class="prep-links">${row.sources.slice(0, 2).map(citeBtn).join('')}
          ${row.sources.length > 2 ? `<details><summary>${tr('更早依据','Earlier')} · ${row.sources.length - 2}</summary><span class="prep-links">${row.sources.slice(2).map(citeBtn).join('')}</span></details>` : ''}
        </div>
      </li>`;
    };
    const decisions = briefData ? briefData.rows.filter(row => row.label === 'current' || row.label === 'retired') : [];
    const commitments = briefData ? briefData.rows.filter(row => row.label === 'conflicting' || row.label === 'open') : [];
    const leftHtml = briefLoading
      ? `<div class="cb-empty">${tr('正在读取已确认的会议依据…','Loading approved evidence…')}</div>`
      : briefError
      ? `<div class="cb-empty" role="alert">${esc(briefError)}</div>`
      : !briefData
      ? `<div class="cb-empty"><strong>${!s.saveAnswers ? tr('保存回答已关闭','Saving answers is off') : tr('暂无带日期的已确认决策或承诺','No dated approved decisions or commitments')}</strong>
          <p>${!s.saveAnswers ? tr('当前设置不会读取历史简报，你仍可在右侧起草私人议程。','Historical briefs are unavailable under current settings. You can still draft a private agenda.')
            : tr('未找到该项目的带日期已确认纪要。你仍可在右侧起草仅自己可见的私人议程。','No dated approved notes were found for this project. You can still draft a private agenda.')}</p></div>`
      : `<div class="cb-col">
          ${decisions.length ? `<section class="prep-card"><h3>${tr('决定与变化','Decisions & changes')} · ${decisions.length}</h3><ul class="cb-list">${decisions.map(rowHtml).join('')}</ul></section>` : ''}
          ${commitments.length ? `<section class="prep-card"><h3>${tr('待完成承诺与分歧','Commitments & disagreements')} · ${commitments.length}</h3><ul class="cb-list">${commitments.map(rowHtml).join('')}</ul></section>` : ''}
        </div>`;
    const agendaHtml = `<section class="prep-card cb-agenda">
      <div class="cb-panel-head"><h3>${tr('建议议程','Suggested agenda')} · ${briefAgenda.length}</h3>
        <span class="cb-private">${tr('私密 · 不附加','Private · not attached')}</span></div>
      ${briefAgenda.length
        ? `<ul class="cb-agenda-list" aria-label="${esc(tr('可编辑建议议程','Editable suggested agenda'))}">
            ${briefAgenda.map((item, idx) => `<li class="cb-agenda-row">
              <span class="cb-idx">${idx + 1}</span>
              <input type="text" data-agenda-id="${esc(item.id)}" maxlength="${MAX_AGENDA_TEXT}" value="${esc(item.text)}" aria-label="${esc(tr(`第 ${idx + 1} 条议程`,`Agenda item ${idx + 1}`))}">
              <button type="button" class="cb-del" data-agenda-del="${esc(item.id)}" aria-label="${esc(tr(`移除第 ${idx + 1} 条议程`,`Dismiss agenda item ${idx + 1}`))}">×</button>
            </li>`).join('')}
          </ul>`
        : `<p class="sub">${tr('暂无建议议程，可在下方添加仅自己可见的私人议程。','No suggested agenda items. Add a private line below if needed.')}</p>`}
      <div class="cb-agenda-add">
        <input type="text" id="cb-new-agenda" maxlength="${MAX_AGENDA_TEXT}" value="${esc(briefDraftInput)}" placeholder="${esc(tr('添加新的私人议程…','Add a private agenda item…'))}" aria-label="${esc(tr('新增议程内容','New agenda item'))}" ${briefAgenda.length >= MAX_AGENDA_ITEMS ? 'disabled' : ''}>
        <button type="button" class="outline" id="cb-add-btn" ${briefAgenda.length >= MAX_AGENDA_ITEMS ? 'disabled' : ''}>${tr('添加','Add')}</button>
      </div>
      <p class="cb-note">${tr('编辑仅保留在当前预览会话，不附加至日程、不修改原简报、不发送给模型。','Edits stay in this preview session only. Never attached, saved to the brief, or sent to models.')}</p>
    </section>`;
    const matchHtml = `<div class="cb-match">
      <div class="cb-match-head"><strong>${esc(matchHeader)}</strong>
        <span class="sub">${tr('仅本机标题匹配，不自动挂载','Local title match only, never auto-attached')}</span></div>
      ${candidates.length
        ? `<div class="cb-cards ${ambiguous ? 'is-multi' : ''}" role="radiogroup" aria-label="${esc(matchHeader)}">
            ${candidates.map(item => `<button type="button" class="cb-card" role="radio" aria-checked="${briefProjectId === item.id}" data-brief-project="${esc(item.id)}">
              <strong>${esc(item.name)}</strong>
              <span class="prep-tag">${esc(matchReason(item.exact, tr))}</span>
            </button>`).join('')}
          </div>`
        : `<p class="sub">${tr('可点击下方“其他项目”手动关联，或直接返回日历。','Use Other project below to choose manually, or return to Calendar.')}</p>`}
    </div>`;
    const bodyHtml = `<div id="calendar-brief">
      <div class="cb-meta">
        <span>${esc(formatEventTime(event.start))} – ${esc(formatEventTime(event.end))} · ${esc(event.calendar || calendarTitle)}</span>
        <span class="cb-pill ${selectedCandidate ? 'is-preview' : ''}">${esc(pillText)}</span>
      </div>
      ${attendeeChips(event)}
      ${matchHtml}
      ${selectedCandidate
        ? `<div class="cb-grid">${leftHtml}${agendaHtml}</div>`
        : `<div class="cb-empty"><strong>${ambiguous ? tr('请先明确选择一个项目以预览简报','Choose one project to preview its brief') : tr('尚未选择预览项目','No project selected')}</strong>
            <p>${ambiguous
              ? tr('多个项目匹配此日程标题。为避免混淆，系统不会自动关联或预览任何项目。','Multiple projects match this event title. Nothing is attached or previewed until you pick one.')
              : tr('点击上方候选项目后，可查看带日期的已确认决策、待办承诺与可编辑的私人议程。','Select a candidate above to inspect dated decisions, open commitments, and an editable private agenda.')}</p></div>`}
      <div class="cb-footer">
        <span class="sub">${tr('不会自动加入、上传或录制 · 议程私密不附加','Never auto-joins, uploads or records · Private agenda')}</span>
        <div class="actions">
          ${button('dismiss-brief',tr('忽略','Dismiss'),'link')}
          ${button('back-calendar',tr('返回日历','Back to calendar'),'outline')}
          ${button('brief-other',tr('其他项目','Other project'),'outline')}
          ${button('brief-prepare',tr('准备会议','Prepare meeting'),'solid',!selectedCandidate || briefLoading || ephemeral)}
        </div>
      </div>
    </div>`;
    sheet(esc(event.title || tr('无标题','Untitled')), bodyHtml);
    const container = pop.querySelector<HTMLElement>('#calendar-brief')!;
    container.querySelectorAll<HTMLButtonElement>('[data-brief-project]').forEach(el => {
      el.onclick = e => {
        e.stopPropagation();
        void selectBriefProject(el.dataset.briefProject!);
      };
    });
    container.querySelectorAll<HTMLButtonElement>('[data-src-session]').forEach(el => {
      el.onclick = e => {
        e.stopPropagation();
        if (!briefProjectId || !briefData) return;
        void inspectBriefSource(briefProjectId, el.dataset.srcSession!, briefRevision, briefData.version);
      };
    });
    container.querySelectorAll<HTMLInputElement>('[data-agenda-id]').forEach(input => {
      input.oninput = () => {
        briefAgenda = updateAgendaDraftItem(briefAgenda, input.dataset.agendaId!, input.value);
      };
    });
    container.querySelectorAll<HTMLButtonElement>('[data-agenda-del]').forEach(btn => {
      btn.onclick = e => {
        e.stopPropagation();
        briefAgenda = removeAgendaDraftItem(briefAgenda, btn.dataset.agendaDel!);
        renderCalendarBrief();
      };
    });
    const newInput = container.querySelector<HTMLInputElement>('#cb-new-agenda');
    const addBtn = container.querySelector<HTMLButtonElement>('#cb-add-btn');
    const addLine = () => {
      if (!newInput) return;
      const next = addAgendaDraftItem(briefAgenda, newInput.value, `custom-${++briefAgendaSeq}`);
      if (next === briefAgenda) return;
      briefAgenda = next;
      briefDraftInput = '';
      renderCalendarBrief();
      pop.querySelector<HTMLInputElement>('#cb-new-agenda')?.focus();
    };
    if (newInput) {
      newInput.oninput = () => { briefDraftInput = newInput.value; };
      newInput.onkeydown = e => {
        if (e.key === 'Enter') { e.preventDefault(); addLine(); }
      };
    }
    if (addBtn) {
      addBtn.onclick = e => { e.stopPropagation(); addLine(); };
    }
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
      calendarProjects = book?.series ?? {};
      renderInvitations(calendarProjects);
    } catch (error) {
      if (String(error) === 'cancelled') return;
      selected=undefined; invitations=[];
      sheet(calendarTitle,`<p role="alert">${snap.wasapi ?
        tr('请选用本机 UTF-8 .ics 文件，限 1 MB。需包含有起止时间的单次会议，支持 UTC、本地时间和常用命名时区。','Choose a local UTF-8 .ics file up to 1 MB with a one-time meeting. Use UTC, local times or a supported time zone.') : String(error)==='access'?
        tr('日历不可用。请在系统设置的“隐私与安全性 → 日历”中检查权限，或手动输入标题。','Check Privacy & Security → Calendars in System Settings or enter a title manually.'):
        tr('日程可能已变更，或链接无法打开。请刷新后重选。','The event changed or the link could not open. Refresh and select again.')}</p>
        ${button('load-events', tr('重试','Try again'),'outline')}
        ${button('series',tr('手动输入标题','Enter title manually'),'link',ephemeral)}`);
    } finally { busy=false; pop.inert=false; }
  }
  pop.addEventListener('close',()=>{invitations=[];selected=undefined;calendarProjects={};resetBriefState();});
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
      suggested=[];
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
        suggested=projectCandidates(draftTitle,book.series);
        if (!suggested.length) { hint.replaceChildren(); return; }
        if (suggested.length === 1) {
          const hit = suggested[0];
          hint.innerHTML=`<strong>${esc(hit.name)}</strong> <span class="prep-tag">${esc(matchReason(hit.exact, tr))}</span>
            <p>${tr('选择后可预览，确认前不会挂载资料。','Review the brief before attaching anything.')}</p>
            <div class="actions">${button('dismiss-match',tr('忽略','Dismiss'),'link')}
              ${button('use-match-0',tr('采用此项目','Use project'),'solid')}</div>`;
          return;
        }
        hint.innerHTML=`<strong>${esc(tr(`匹配到 ${suggested.length} 个项目，请明确选择`,`${suggested.length} matching projects — choose one`))}</strong>
          <p>${tr('为避免误关联，不会自动选择。请核对后选择要预览的项目。','Nothing is auto-selected. Choose one project to preview.')}</p>
          <div class="match-list">${suggested.map((hit, idx)=>`<div class="row">
            <span><strong>${esc(hit.name)}</strong> <span class="prep-tag">${esc(matchReason(hit.exact, tr))}</span></span>
            ${button('use-match-'+idx,tr('选择','Select'),'outline')}</div>`).join('')}</div>
          <div class="actions">${button('dismiss-match',tr('忽略','Dismiss'),'link')}</div>`;
      };
      return;
    }
    if (!book.series[id] || (matchName && (book.series[id]!==matchName ||
      !projectCandidates(draftTitle,book.series).some(c=>c.id===id)))) throw new Error('stale');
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
      keepAudio:keepAudio && audioAllowed(),enableSystem,expectedSystemMode:enableSystem?(snap.wasapi?'loopback':'screen_capture_kit'):s.systemAudioMode};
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
        if (snap.wasapi) {
          sheet(calendarTitle,`<p>${tr('从本机 .ics 文件读取进行中和未来两小时的单次会议，显示标题、时间和受邀人姓名。支持 UTC、本地时间和常用命名时区。请从原邀请加入，录音需另行开始。','Choose a local .ics file to see titles, times and attendee names for one-time meetings in progress or starting within two hours. Use UTC, local times or a supported time zone. Join from the original invitation and start recording separately.')}</p>`,
            'load-events',chooseInvitation);
          return;
        }
        sheet(calendarTitle,`<p>${tr('macOS 会请求完全访问日历。仅按需在本机查找进行中及未来两小时的会议和链接，不修改日历，不自动参会或录音。','macOS requests full calendar access. OpenGlance only looks up current and upcoming events and links on this Mac for the next two hours. It never edits, joins or records automatically.')}</p>`,
          'load-events',tr('读取本次日程','Read events now'));return;
      case 'load-events': await calendarAction();return;
      case 'join-event': if(selected?.host) await calendarAction(selected.id);return;
      case 'prepare-event': {
        if(!selected || ephemeral)return;
        resetBriefState();
        briefEvent=selected;
        renderCalendarBrief();
        return;
      }
      case 'back-calendar': {
        resetBriefState();
        renderInvitations(calendarProjects);
        return;
      }
      case 'dismiss-brief': {
        if (briefEvent) dismissedEvents.add(briefEvent.id);
        resetBriefState();
        renderInvitations(calendarProjects);
        return;
      }
      case 'brief-other': {
        const title = briefEvent?.title ?? '';
        resetBriefState();
        selected=undefined; invitations=[];
        await pickSeries();
        const input=pop.querySelector<HTMLInputElement>('#match-title');
        if(input){input.value=title;input.dispatchEvent(new Event('input'));input.focus();}
        return;
      }
      case 'brief-prepare': {
        if (!briefEvent || !briefProjectId || briefLoading || ephemeral) return;
        const chosenId = briefProjectId;
        const chosenName = calendarProjects[chosenId];
        const scoped = remainingAgenda(briefData, briefAgenda);
        const title = briefEvent.title;
        resetBriefState();
        selected = undefined;
        invitations = [];
        draftTitle = title;
        await pickSeries(chosenId, scoped, chosenName);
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
      case 'dismiss-match':
        suggested=[];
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
      default:
        if(key.startsWith('use-match-')) {
          const choice = suggested[Number(key.slice(10))];
          if(choice) await pickSeries(choice.id,undefined,choice.name);
          return;
        }
        if(key.startsWith('link-')) await pickSeries(key.slice(5));
        return;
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
