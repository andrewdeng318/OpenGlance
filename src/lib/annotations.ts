import { invoke } from '@tauri-apps/api/core';
import { esc } from './dom';
import type { TranscriptSegment } from './types';

interface Note {
  id: string;
  at: string;
  segmentId: string | null;
  text: string;
  star: boolean;
  included: boolean;
}

export const annotate = (sessionId: string, text: string, star: boolean, anchor: string | null) =>
  invoke<number>('annotate_meeting', {sessionId, text, star, anchor});

// Keep the local preview out of the editable AI recap, exports and model requests.
export async function savedNotes(host: HTMLElement, sessionId: string, turns: TranscriptSegment[], zh: boolean, active: boolean) {
  const tr = (cn:string,en:string) => zh ? cn : en;
  const request = (edit: Pick<Note,'id'|'text'|'included'> & {remove:boolean} | null) =>
    invoke<Note[]>('meeting_annotations', {sessionId, edit});
  const failure = tr('无法读取私人笔记，请重新打开这场会议。','Could not load private notes. Reopen this meeting.');
  let notes: Note[];
  try { notes = await request(null); }
  catch { host.textContent = failure; return; }
  if (!host.isConnected || !notes.length) return;
  const stamp = (n: Note) => new Date(n.at).toLocaleTimeString('en-GB');
  const row = (n: Note) => {
    const line = turns.findIndex(t => t.segmentId === n.segmentId) + 1;
    const time = esc((n.star ? '★ ' : '') + stamp(n));
    return `<form data-note="${esc(n.id)}">
      ${line ? `<button type="button" class="btn btn-xs" data-action="jump-speech" data-line="${line}" title="${tr('跳到对应发言','Jump to turn')}">${time} ↗</button>` : `<time>${time}</time>`}
      <input class="input" aria-label="${tr('私人笔记','Private note')} ${time}" autocomplete="off" maxlength="1000" value="${esc(n.text)}" placeholder="${tr('已标记发言','Highlight')}" ${active ? 'readonly' : ''}>
      ${active ? '' : `<label><input type="checkbox" ${n.included?'checked':''}> ${tr('加入本地预览','Include in preview')}</label>
        <button class="btn btn-xs" type="submit">${tr('保存','Save')}</button>
        <button class="btn btn-xs btn-ghost" type="button" data-remove>${tr('删除','Delete')}</button>`}
    </form>`;
  };
  host.innerHTML = `<section class="card private-notes">
    <h3 class="card-title">${tr('私人笔记与星标','Private notes and highlights')}</h3>
    <p class="muted-small">${active ? tr('结束会议后可编辑。','Editable after the meeting.') :
      tr('勾选并保存后，仅在本机纪要旁展示。不会发给 AI 或写入分享内容。','Check and save to include alongside the local recap. Never sent to AI or shared.')}</p>
    <div data-rows>${notes.map(row).join('')}</div><div role="status"></div><div data-personal></div>
  </section>`;
  function preview() {
    const items = notes.filter(n => n.included);
    host.querySelector<HTMLElement>('[data-personal]')!.innerHTML = !items.length ? '' :
      `<h4>${tr('本地纪要补充 · 个人记录，未经核实','Local recap additions · personal, unverified')}</h4>
      ${items.map(n => `<p>${esc(stamp(n))} · ${esc(n.text || tr('星标发言','Highlighted turn'))}</p>`).join('')}`;
  }
  preview();
  if (active) return;
  let busy = false;
  const status = host.querySelector<HTMLElement>('[role=status]')!;
  const rows = host.querySelector<HTMLElement>('[data-rows]')!;
  async function update(form: HTMLFormElement, remove: boolean) {
    if (busy) return;
    const id = form.dataset.note!;
    const text = form.querySelector('input')!.value;
    const included = form.querySelector<HTMLInputElement>('[type=checkbox]')!.checked;
    if (!remove && !text.trim() && !notes.find(n => n.id === id)?.star) {
      status.textContent = tr('请输入笔记内容。','Enter a note.'); return;
    }
    busy = rows.inert = true;
    try {
      notes = await request({id, text, included, remove});
      if (!notes.length) { host.replaceChildren(); return; }
      if (remove) form.remove();
      preview();
      status.textContent = remove ? tr('已删除。','Deleted.') : tr('已保存在本机。','Saved locally.');
    } catch { status.textContent = tr('未能保存，请重试。','Could not save. Try again.'); }
    finally { busy = rows.inert = false; }
  }
  for (const form of host.querySelectorAll<HTMLFormElement>('form')) {
    form.onsubmit = e => { e.preventDefault(); void update(form,false); };
    const remove = form.querySelector<HTMLButtonElement>('[data-remove]')!;
    remove.onclick = () => {
      if (remove.dataset.confirm) void update(form,true);
      else { remove.dataset.confirm = '1'; remove.textContent = tr('确认删除','Confirm delete'); }
    };
    remove.onblur = () => { delete remove.dataset.confirm; remove.textContent = tr('删除','Delete'); };
  }
}
