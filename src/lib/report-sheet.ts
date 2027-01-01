import { invoke } from '@tauri-apps/api/core';
import { localDay, projectReport, weekStart } from './project-report';
import type { ActionBoard } from './series-actions';
import type { Evidence } from './series-api';

export function reportSheet(pop: HTMLDialogElement, sheet: (name:string, body:string)=>void,
  seriesId: string, title: string, data: Evidence, board: ActionBoard, tr: (cn:string,en:string)=>string) {
  sheet(tr('项目报告','Project report') + ' · ' + title, `<div class="report-range task-meta">
    <div class="task-meta">${[tr('今天','Today'), tr('本周','This week'), tr('自定义','Custom')].map((label,i) =>
      `<button class="btn compact" data-range="${i}">${label}</button>`).join('')}</div>
    <input class="text-input" type="date" aria-label="${tr('起始日期','Start date')}"> –
    <input class="text-input" type="date" aria-label="${tr('结束日期（含）','End date (inclusive)')}">
    </div><div class="report-summary task-meta"><span role="status"></span>
    <button class="btn compact" data-generate>${tr('重新生成','Regenerate')}</button></div>
    <textarea class="text-input" id="report-text" aria-label="${tr('报告草稿','Report draft')}"></textarea>`);
  const [start,end] = pop.querySelectorAll<HTMLInputElement>('input');
  const draft = pop.querySelector<HTMLTextAreaElement>('textarea')!;
  const summary = pop.querySelector<HTMLElement>('[role=status]')!;
  const footer = pop.querySelector<HTMLElement>('.modal-foot')!;
  const shortcut = /Mac/.test(navigator.platform) ? '⌘S' : 'Ctrl+S';
  footer.insertAdjacentHTML('afterbegin', `<span class="report-private">${tr('仅本机 · '+shortcut+' 另存为 TXT','Local draft · '+shortcut+' Save as TXT')}</span>`);
  const copy = footer.appendChild(document.createElement('button'));
  copy.className = 'btn btn-primary';
  copy.textContent = tr('复制','Copy');
  copy.onclick = async () => {
    try { await navigator.clipboard.writeText(draft.value); summary.textContent = tr('已复制','Copied'); }
    catch { draft.select(); summary.textContent = tr('请按 ⌘C 复制','Press ⌘C to copy'); }
  };
  let saving = false;
  async function save(event: KeyboardEvent) {
    if (!draft.isConnected || event.isComposing || event.altKey || event.shiftKey
      || !(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 's') return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat || saving || copy.disabled || !board.approved || !board.revision) return;
    const text = draft.value;
    if (!text.trim()) {
      summary.textContent = tr('请先填写报告','Enter report text first');
      return;
    }
    saving = true;
    draft.readOnly = true;
    try {
      const saved = await invoke<boolean>('save_project_report', {draft:{
        seriesId, revision:board.revision, evidenceRevision:data.revision, version:board.approved.version, text,
      }});
      summary.textContent = saved ? tr('已另存为 TXT','Saved as TXT') : tr('已取消，草稿保留','Canceled. Draft kept.');
    } catch (error) {
      const messages: Record<string,string> = {
        stale:tr('项目或来源已更新，请重新打开报告','Project or sources changed. Reopen the report.'),
        exists:tr('文件已存在，请使用新文件名','File exists. Choose a new name.'),
        extension:tr('请选择 .txt 文件','Choose a .txt file.'),
        invalid:tr('请检查报告内容，最大 1 MB','Check the text and keep it under 1 MB.'),
      };
      summary.textContent = messages[String(error)] ?? tr('未能保存，请检查设置和目标文件','Check settings and the destination file.');
    } finally {
      draft.readOnly = saving = false;
    }
  }
  pop.addEventListener('keydown',save);
  pop.addEventListener('close',()=>pop.removeEventListener('keydown',save),{once:true});
  const refresh = pop.querySelector<HTMLButtonElement>('[data-generate]')!;
  const presets = pop.querySelectorAll<HTMLButtonElement>('[data-range]');
  let dirty = false;
  function generate() {
    const includeUpcoming = presets[2].getAttribute('aria-pressed') !== 'true';
    const result = projectReport(title, data, board, start.value, end.value, tr, localDay(new Date()), includeUpcoming);
    summary.textContent = result ? tr(`已汇总 ${result.count} 场会议`, `${result.count} source meetings`)
      : tr('所选日期内没有已批准的记录','No approved evidence in this range');
    draft.value = result?.text ?? '';
    draft.disabled = copy.disabled = !result;
    dirty = false;
    refresh.textContent = tr('重新生成','Regenerate');
  }
  function changed() {
    if (!dirty) { generate(); return; }
    copy.disabled = true;
    summary.textContent = tr('日期已变，重新生成会覆盖编辑','Dates changed. Regenerating replaces edits.');
  }
  presets.forEach((btn,i) => btn.onclick = () => {
    presets.forEach(b => {
      b.classList.toggle('btn-primary',b === btn);
      b.setAttribute('aria-pressed',String(b === btn));
    });
    start.disabled = end.disabled = i !== 2;
    if (i === 2) { changed(); start.focus(); return; }
    const now = new Date();
    end.value = localDay(now);
    start.value = i === 0 ? end.value : weekStart(now);
    changed();
  });
  start.onchange = end.onchange = changed;
  draft.oninput = () => { dirty = true; refresh.textContent = tr('覆盖编辑并重新生成','Replace edits and regenerate'); };
  refresh.onclick = generate;
  presets[1].click();
}
