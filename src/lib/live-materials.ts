import { invoke } from '@tauri-apps/api/core';
import { esc } from './dom';
import type { AppSnapshot, ContextPack, LlmDestination } from './types';
import '../styles/live-materials.css';

interface Materials {
  revision: [string, string] | null;
  brief: ContextPack | null;
  selected: string[];
  packs: ContextPack[];
  allowAuto: boolean;
  needsConsent: boolean;
  destination: LlmDestination;
}

// Keep the sheet outside the rerendered transcript. Never carry a draft into another meeting.
let sheet: HTMLDialogElement | undefined;
function current(s: AppSnapshot | null, id: string) {
  return s?.sessionId === id && s.overlayVisible && s.overlayMode !== 'pill' &&
    !s.clickThrough && !s.pendingSnapshotId && ['active', 'paused'].includes(s.sessionPhase);
}
export function syncMaterials(s: AppSnapshot) {
  if (sheet && !current(s, sheet.dataset.session!)) sheet.close();
}

// Match the native estimate, including separators. Native assembly enforces the actual limit.
function tokens(parts: ContextPack[]) {
  const text = parts.map(p => p.content).join('\n\n---\n\n').replace(/\s/gu, '');
  const other = text.replace(/[\u2e80-\u9fff\uf900-\ufaff\uff00-\uffef\uac00-\ud7af]/gu, '');
  return text.length - other.length + Math.ceil(Array.from(other).length / 4);
}

export async function editMaterials(start: AppSnapshot, latest: () => AppSnapshot | null) {
  const sessionId = start.sessionId;
  if (!sessionId || sheet || !current(start, sessionId)) return false;
  const tr = (zh: string, en: string) => start.settings.language === 'zh' ? zh : en;
  const stale = tr('资料或会话已变更，请重新打开「＋资料」核对。', 'Materials or meeting changed. Reopen Materials to review.');
  const data = await invoke<Materials>('meeting_materials', {sessionId, update:null})
    .catch(() => { throw stale; });
  if (sheet || !current(latest(), sessionId)) return false;
  const {brief, destination: dest, packs, selected} = data;
  const dlg = document.createElement('dialog');
  sheet = dlg;
  dlg.dataset.session = sessionId;
  dlg.className = 'live-materials';
  dlg.setAttribute('aria-labelledby', 'lm-title');
  const card = (p: ContextPack, i?: number) => `<div class="lm-card">
    <label>${i === undefined ? '' : `<input type="checkbox" data-index="${i}" ${selected.includes(p.id) ? 'checked' : ''} ${p.overBudget ? 'disabled' : ''}>`}
      <strong>${esc(p.title)}</strong><small>${p.estimatedTokens} t</small></label>
    ${p.overBudget ? tr('超出上限，请先精简','Over limit. Shorten this pack first.') : ''}
    <details><summary>${tr('查看原文','Review text')}</summary><pre>${esc(p.content)}</pre></details>
  </div>`;
  const scope = data.allowAuto ? tr('后续回答（含自动回答）','Future answers including auto-answers') : tr('后续手动提问','Future manual questions');
  dlg.innerHTML = `<header><div><strong id="lm-title">${tr('本场上下文','Meeting context')}</strong>
    <div>${tr('仅本场生效，不改变系列默认资料。','This meeting only. Series defaults stay unchanged.')}</div></div>
    <button class="btn-icon" data-cancel aria-label="${tr('关闭','Close')}">×</button></header>
    <div class="lm-budget"><label>${tr('已选合并容量','Combined size')}<output></output></label><progress max="4000" aria-label="${tr('资料容量','Material size')}"></progress></div>
    <div class="lm-list">
      ${brief ? `<h3>${tr('已确认系列简报','Approved series brief')}</h3>${card(brief)}` : ''}
      <h3>${tr('可选临时资料','Optional materials')}</h3>
      ${packs.map(card).join('') || tr('暂无资料，请先在主窗口的「上下文包」中添加。','Add a context pack in Preferences first.')}
      ${dest.isCloud ? `<section class="lm-cloud"><strong>${esc(dest.label)}</strong><div>${esc(dest.endpoint)}</div>
        <label><input type="checkbox" id="lm-consent">${tr('同意将以上所选内容发送至此模型，用于','Send this selection to this model for ')}${scope}</label></section>` : ''}
    </div>
    <footer><span role="status"></span><button class="btn btn-xs" data-cancel>${tr('取消','Cancel')}</button>
    <button class="btn btn-xs btn-primary" id="lm-apply">${tr('确认更新','Apply')}</button></footer>`;
  const choices = Array.from(dlg.querySelectorAll<HTMLInputElement>('[data-index]'));
  const consent = dlg.querySelector<HTMLInputElement>('#lm-consent');
  const apply = dlg.querySelector<HTMLButtonElement>('#lm-apply')!;
  const status = dlg.querySelector<HTMLElement>('[role="status"]')!;
  const picked = () => choices.flatMap((input, i) => input.checked ? [packs[i]] : []);
  function refresh() {
    const docs = picked();
    const parts = brief ? [...docs, brief] : docs;
    const size = tokens(parts);
    const over = size > 4000 || parts.length > 12;
    const changed = data.needsConsent || docs.length !== selected.length || docs.some(p => !selected.includes(p.id));
    const required = dest.isCloud && parts.length > 0;
    dlg.querySelector('output')!.textContent = `${size} / 4000 tokens`;
    dlg.querySelector('progress')!.value = size;
    dlg.classList.toggle('over', over);
    if (consent) consent.disabled = !required;
    status.textContent = over ? tr('最多 12 份，合计 4,000 tokens。','Up to 12 items and 4,000 tokens.')
      : changed && required && !consent?.checked ? tr('请在列表底部确认云端授权 ↓','Confirm cloud access at the end of the list ↓') : scope;
    apply.disabled = !changed || over || (required && !consent?.checked);
  }
  dlg.onchange = e => {
    if (consent && e.target !== consent) consent.checked = false;
    refresh();
  };
  for (const btn of dlg.querySelectorAll<HTMLButtonElement>('[data-cancel]')) btn.onclick = () => dlg.close();
  let saved = false;
  let saving = false;
  dlg.oncancel = e => { if (saving) e.preventDefault(); };
  apply.onclick = async () => {
    if (saving || apply.disabled || !current(latest(), sessionId)) return;
    saving = true;
    const selected = picked().map(({id, updatedAt}) => ({id, updatedAt}));
    const update = {revision:data.revision, selected, destinationKey:dest.key, confirmCloud:!!consent?.checked};
    dlg.inert = true;
    try {
      await invoke('meeting_materials', {sessionId, update});
      saved = true;
      dlg.close();
    } catch (e) {
      saving = false;
      dlg.inert = false;
      if (String(e) === 'busy') {
        status.textContent = tr('请等待当前回答结束再确认。','Retry after this answer finishes.');
      } else {
        dlg.querySelectorAll('input,#lm-apply').forEach(el => el.setAttribute('disabled',''));
        status.textContent = String(e) === 'consent' ? tr('请检查云端模型和授权。','Check cloud settings and consent.') : stale;
      }
    }
  };
  refresh();
  document.body.append(dlg);
  dlg.showModal();
  return new Promise<boolean>(resolve => {
    dlg.onclose = () => {
      sheet = undefined;
      dlg.remove();
      document.querySelector<HTMLButtonElement>('[data-action="materials"]')?.focus();
      resolve(saved);
    };
  });
}
