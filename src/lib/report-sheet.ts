import { localDay, projectReport, weekStart } from './project-report';
import type { ActionBoard } from './series-actions';
import type { Evidence } from './series-api';

export function reportSheet(pop: HTMLDialogElement, sheet: (name:string, body:string)=>void,
  title: string, data: Evidence, board: ActionBoard, tr: (cn:string,en:string)=>string) {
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
  footer.insertAdjacentHTML('afterbegin', `<span class="report-private">${tr('仅在本机编辑，不会发送','Local draft · Never sent')}</span>`);
  const copy = footer.appendChild(document.createElement('button'));
  copy.className = 'btn btn-primary';
  copy.textContent = tr('复制','Copy');
  copy.onclick = async () => {
    try { await navigator.clipboard.writeText(draft.value); summary.textContent = tr('已复制','Copied'); }
    catch { draft.select(); summary.textContent = tr('请按 ⌘C 复制','Press ⌘C to copy'); }
  };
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
