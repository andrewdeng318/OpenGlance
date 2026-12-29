import { esc } from './dom';
import { briefChanges, briefItems, seriesApi, type Agenda, type Evidence } from './series-api';
import { seriesActions, type ActionBoard } from './series-actions';

// Only referenced, approved items can travel into the next meeting.
export function mountAgenda(host: HTMLElement, id: string, data: Evidence, board: ActionBoard,
  title: string, blocked: boolean, tr: (zh: string, en: string) => string) {
  const edition = data.approved!;
  const changes = data.previous && briefChanges(data.items, edition, data.previous, tr);
  const actions = Object.values(board.actions);
  const numbers = new Map(edition.sourceIds.map((id, i) => [id, i + 1]));
  const labels = {
    current: tr('上次结论与变更', 'Decisions and changes'),
    open: tr('待跟进', 'Open work'),
    conflicting: tr('存在分歧', 'Unresolved conflicts'),
  };
  const groups = (['current','open','conflicting'] as const).map(label => {
    const rows = briefItems(data.items, edition.comparisons).filter(item => {
      if (edition.labels[item.key] !== label) return false;
      if (label !== 'open') return true;
      return item.sources.some(source => numbers.has(source) && !actions.some(a =>
        a.status === 'closed' && !a.needsRelink && a.coveredSources[item.key]?.includes(source)));
    });
    return {label, rows};
  });
  const items = groups.flatMap(g => g.rows);
  const refs = (item: Evidence['items'][number]) => item.sources.filter(id => numbers.has(id));
  host.insertAdjacentHTML('beforeend', `<div class="actions agenda-tools">
    <span class="quiet" role="status"></span>
    <button class="btn" id="copy-agenda">${tr('复制议程','Copy agenda')}</button>
    <button class="btn btn-primary" data-do="prepare">${tr('准备会议','Prepare meeting')}</button></div>
    <p class="quiet">${tr('仅勾选本次要带入的内容。议程保留在本机，不自动发送。','Choose what to carry forward. The draft stays here until you copy or use it.')}</p>
    ${groups.map(({label, rows}) => rows.length ? `<section class="agenda">
      <h3>${labels[label]} · ${rows.length}</h3>
      ${rows.map(item => `<div class="entry"><label><input type="checkbox" name="agenda" value="${esc(item.key)}" checked>
        <span>${changes?.has(item.key) ? `<span class="badge badge-accent">${changes.get(item.key)}</span>` : ''}
        ${esc(item.text)}</span></label><span class="agenda-refs">${refs(item).map(id =>
          `<button class="badge badge-accent" data-do="cite:${esc(id)}" aria-label="${tr('查看来源','Source')} M${numbers.get(id)}">M${numbers.get(id)}</button>`).join('')}</span></div>`).join('')}
    </section>` : '').join('')}
    <h3>${tr('议程草案预览','Draft agenda')}</h3><div class="note" id="agenda-preview"></div>`);
  const status = host.querySelector<HTMLElement>('.agenda-tools [role=status]')!;
  const copy = host.querySelector<HTMLButtonElement>('#copy-agenda')!;
  const prepare = host.querySelector<HTMLButtonElement>('[data-do="prepare"]')!;
  const preview = host.querySelector<HTMLElement>('#agenda-preview')!;
  const checks = [...host.querySelectorAll<HTMLInputElement>('[name=agenda]')];
  async function selection(): Promise<Agenda> {
    const keys = checks.filter(c => c.checked).map(c => c.value);
    const fresh = await seriesApi.evidence(id);
    if (!keys.length || fresh.approved?.version !== edition.version || fresh.revision !== data.revision ||
        (await seriesActions(id, fresh.revision)).revision !== board.revision || !host.isConnected ||
        keys.join() !== checks.filter(c => c.checked).map(c => c.value).join()) throw new Error('stale');
    return {version: edition.version, keys};
  }
  function refresh() {
    const rows = items.filter((_, i) => checks[i].checked);
    status.textContent = tr(`已选 ${rows.length} 项`, `${rows.length} selected`);
    prepare.disabled = blocked || !rows.length;
    copy.disabled = !rows.length;
    preview.textContent = rows.length ? [title + tr(' · 会议议程', ' · Agenda'), ...rows.map((row, i) =>
      `${i+1}. ${row.text} ${refs(row).map(id => `[M${numbers.get(id)}]`).join(' ')}`)].join('\n')
      : tr('请至少选择一项已确认的内容。','Select at least one approved item.');
  }
  for (const check of checks) check.onchange = refresh;
  copy.onclick = async () => {
    const draft = preview.textContent!;
    try {
      // WebKit requires a direct user gesture. Resolve the data only after validating the revision.
      const item = new ClipboardItem({'text/plain': selection().then(() => new Blob([draft], {type:'text/plain'}))});
      await navigator.clipboard.write([item]);
      if (draft === preview.textContent) status.textContent = tr('已复制议程','Copied');
    } catch { status.textContent = tr('未复制。请重新打开议程核对来源及剪贴板权限。','Not copied. Reopen the agenda and check sources and clipboard access.'); }
  };
  refresh();
  return selection;
}
