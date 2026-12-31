import { api, type SpeakerEditResult } from './api';
import { esc } from './dom';
import type { TranscriptSegment } from './types';

export function formatSpeakerLabel(name: string, zh: boolean): string {
  return zh ? name.replace(/^Speaker /, '发言人 ') : name;
}

export function suggestSplitIndex(text: string): number {
  const chars = Array.from(text);
  if (chars.length < 2) return 0;
  const mid = Math.floor(chars.length / 2);
  let best = -1;
  let bestDist = chars.length;
  for (let i = 0; i < chars.length - 1; i++) {
    if ('。！？!?.'.includes(chars[i])) {
      const after = i + 1;
      if (chars.slice(0, after).join('').trim() && chars.slice(after).join('').trim()) {
        const dist = Math.abs(after - mid);
        if (dist < bestDist) {
          best = after;
          bestDist = dist;
        }
      }
    }
  }
  return best > 0 ? best : mid;
}

export interface SpeakerDialogOptions {
  sessionId: string;
  saved: boolean;
  segments: TranscriptSegment[];
  segmentId: string;
  time: string;
  speakerNames: Record<string, string>;
  speakerHints?: Record<string, number>;
  speakerOverlaps?: string[];
  zh: boolean;
  onDone: (message: string, result: SpeakerEditResult) => void;
  onError: (message: string) => void;
  isStillCurrent: () => boolean;
}

export function openSpeakerDialog(opts: SpeakerDialogOptions): HTMLDialogElement | null {
  const idx = opts.segments.findIndex((s) => s.segmentId === opts.segmentId);
  if (idx < 0) return null;
  const seg = opts.segments[idx];
  const prev = idx > 0 ? opts.segments[idx - 1] : null;
  const zh = opts.zh;
  const currentName = opts.speakerNames[seg.segmentId] ?? '';
  const hintNum = opts.speakerHints?.[seg.segmentId];
  const overlaps = new Set(opts.speakerOverlaps ?? []);
  const isOverlap = overlaps.has(seg.segmentId);
  const canMergePrev =
    !!prev &&
    prev.channel === seg.channel &&
    !isOverlap &&
    !overlaps.has(prev.segmentId);
  const chars = Array.from(seg.text);
  const canSplit = !isOverlap && chars.length >= 2;

  const counts = new Map<string, number>();
  for (const val of Object.values(opts.speakerNames)) {
    if (val) counts.set(val, (counts.get(val) ?? 0) + 1);
  }
  const currentCount = currentName ? counts.get(currentName) ?? 1 : 0;
  const defaultSplit = suggestSplitIndex(seg.text);

  const channelLabel =
    seg.channel === 'system_audio'
      ? zh ? '系统音频' : 'System audio'
      : seg.channel === 'imported'
        ? zh ? '导入转写' : 'Imported transcript'
        : zh ? '麦克风' : 'Microphone';

  document.querySelectorAll<HTMLDialogElement>('dialog.speaker-menu').forEach((el) => el.close());
  const menu = document.createElement('dialog');
  menu.className = 'caption-menu speaker-menu';
  menu.setAttribute('aria-labelledby', 'speaker-title');

  const sourceNote = `<div class="speaker-meta"><span class="badge">${esc(channelLabel)}</span><span class="badge">${zh ? '仅作用于本场会议' : 'This meeting only'}</span></div>`;

  if (isOverlap) {
    menu.innerHTML = `<form method="dialog">
      <strong id="speaker-title">${zh ? '重叠未知 · 锁定' : 'Overlap · locked'} · ${esc(opts.time)}</strong>
      ${sourceNote}
      <small>${zh ? '本段检测到多人重叠或低置信度发言，无法可靠区分，保持未知。普通转写和保存不受影响。' : 'Overlapping or ambiguous speech detected. Kept unknown instead of forcing a match. Transcript saving is unaffected.'}</small>
      <div class="speaker-choices"><button value="cancel">${zh ? '关闭' : 'Close'}</button></div>
    </form>`;
    menu.onclose = () => menu.remove();
    document.body.appendChild(menu);
    menu.showModal();
    return menu;
  }

  const presets = [1, 2, 3, 0];
  const defaultInput = currentName || (hintNum ? `Speaker ${hintNum}` : '');
  const splitOptions = canSplit
    ? `
      <details class="speaker-extra" data-section="split">
        <summary>${zh ? '拆分本段发言' : 'Split this turn'}</summary>
        <label class="speaker-field">
          <span>${zh ? '拆分位置（字符数）' : 'Split at character'}</span>
          <input type="range" name="splitAt" min="1" max="${chars.length - 1}" value="${defaultSplit}">
        </label>
        <div class="speaker-split-preview" data-preview="split"></div>
        <button type="button" class="btn btn-sm" data-op="split">${zh ? '执行拆分' : 'Split turn'}</button>
      </details>`
    : '';
  const mergeSection = canMergePrev
    ? `<button type="button" class="btn btn-sm" data-op="merge">${zh ? '合并上条' : 'Merge previous'}</button>`
    : '';
  const scopeSection =
    currentName && currentCount > 1
      ? `<label class="speaker-scope">
          <input type="checkbox" name="applyGroup">
          <span>${zh ? `同时重命名本场全部 ${currentCount} 条「${esc(formatSpeakerLabel(currentName, zh))}」` : `Rename all ${currentCount} "${esc(currentName)}" turns in this meeting`}</span>
        </label>`
      : '';

  menu.innerHTML = `<form method="dialog">
    <strong id="speaker-title">${zh ? '管理本段发言人' : 'Manage speaker'} · ${esc(opts.time)}</strong>
    ${sourceNote}
    ${
      hintNum && !currentName
        ? `<div class="speaker-suggestion">
            <span>${zh ? `建议：发言人 ${hintNum}?（待确认）` : `Suggestion: Speaker ${hintNum}? (provisional)`}</span>
            <button type="button" class="btn btn-xs btn-primary" data-op="confirm">${zh ? '确认' : 'Confirm'}</button>
          </div>`
        : ''
    }
    <div class="speaker-choices">${presets
      .map(
        (n) => `<button type="button" data-preset="${n ? `Speaker ${n}` : ''}">
          ${n ? (zh ? '发言人 ' : 'Speaker ') + n : zh ? '不标注' : 'Unlabeled'}
        </button>`
      )
      .join('')}</div>
    <label class="speaker-field">
      <span>${zh ? '自定义名称（仅本场）' : 'Name (this meeting only)'}</span>
      <input type="text" name="speakerName" maxlength="64" placeholder="${zh ? '例如：林哲 / Alice' : 'e.g. Alice'}" value="${esc(defaultInput)}">
    </label>
    ${scopeSection}
    <small class="speaker-merge-hint" data-hint="merge-group" hidden></small>
    <small>${zh ? '仅确认后的标签会写入回放与已保存记录，不跨会议识别声纹。' : 'Only confirmed labels reach playback and saved transcripts. No cross-meeting voice profiles.'}</small>
    ${splitOptions}
    <div class="speaker-actions">
      ${mergeSection}
      <button type="button" data-op="cancel">${zh ? '取消' : 'Cancel'}</button>
      <button type="submit" class="apply" value="apply">${zh ? '应用' : 'Apply'}</button>
    </div>
  </form>`;

  const form = menu.querySelector('form')!;
  const nameInput = menu.querySelector<HTMLInputElement>('input[name="speakerName"]')!;
  const groupCheck = menu.querySelector<HTMLInputElement>('input[name="applyGroup"]');
  const mergeHint = menu.querySelector<HTMLElement>('[data-hint="merge-group"]')!;
  const presetButtons = menu.querySelectorAll<HTMLButtonElement>('[data-preset]');
  const splitRange = menu.querySelector<HTMLInputElement>('input[name="splitAt"]');
  const splitPreview = menu.querySelector<HTMLElement>('[data-preview="split"]');

  function syncSelection() {
    const val = nameInput.value.trim();
    presetButtons.forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.preset === val)));
    const targetCount = val ? counts.get(val) ?? 0 : 0;
    if (groupCheck?.checked && currentName && val && val !== currentName && targetCount > 0) {
      mergeHint.hidden = false;
      mergeHint.textContent = zh
        ? `将合并「${formatSpeakerLabel(currentName, zh)}」（${currentCount} 条）与「${formatSpeakerLabel(val, zh)}」（${targetCount} 条）。`
        : `Will merge "${currentName}" (${currentCount}) into "${val}" (${targetCount}).`;
    } else {
      mergeHint.hidden = true;
    }
  }

  function syncSplit() {
    if (!splitRange || !splitPreview) return;
    const at = Number(splitRange.value);
    const left = chars.slice(0, at).join('').trim();
    const right = chars.slice(at).join('').trim();
    splitPreview.innerHTML = `<span>1: ${esc(left || '—')}</span><span>2: ${esc(right || '—')}</span>`;
  }

  presetButtons.forEach((b) => {
    b.onclick = () => {
      nameInput.value = b.dataset.preset ?? '';
      syncSelection();
    };
  });
  nameInput.oninput = syncSelection;
  groupCheck?.addEventListener('change', syncSelection);
  splitRange?.addEventListener('input', syncSplit);
  syncSelection();
  syncSplit();

  async function run(fn: () => Promise<SpeakerEditResult>, message: string) {
    if (!opts.isStillCurrent()) return;
    form.inert = true;
    try {
      const res = await fn();
      menu.close('done');
      opts.onDone(message, res);
    } catch {
      form.inert = false;
      opts.onError(zh ? '未能更新发言人标记，请重试。' : 'Could not update speaker label. Try again.');
    }
  }

  menu.querySelector('[data-op="cancel"]')?.addEventListener('click', () => menu.close('cancel'));
  menu.querySelector('[data-op="confirm"]')?.addEventListener('click', () => {
    void run(
      () => api.editSpeaker(opts.sessionId, opts.saved, { op: 'confirm', segmentId: seg.segmentId }),
      zh ? `已确认「发言人 ${hintNum}」（仅本场会议）。` : `Confirmed Speaker ${hintNum} for this meeting.`
    );
  });
  menu.querySelector('[data-op="split"]')?.addEventListener('click', () => {
    if (!splitRange) return;
    const at = Number(splitRange.value);
    void run(
      () => api.editSpeaker(opts.sessionId, opts.saved, { op: 'split', segmentId: seg.segmentId, splitAt: at }),
      zh ? `已拆分 ${opts.time}，后半句待重新标注。` : `Split ${opts.time}; second turn is unlabeled.`
    );
  });
  menu.querySelector('[data-op="merge"]')?.addEventListener('click', () => {
    const prevLabel = prev ? (opts.speakerNames[prev.segmentId] || channelLabel) : channelLabel;
    void run(
      () => api.editSpeaker(opts.sessionId, opts.saved, { op: 'mergePrevious', segmentId: seg.segmentId }),
      zh ? `已合并至上一条「${formatSpeakerLabel(prevLabel, zh)}」。` : `Merged into previous "${prevLabel}".`
    );
  });
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const val = nameInput.value.trim();
    if (groupCheck?.checked && currentName && val) {
      void run(
        () => api.editSpeaker(opts.sessionId, opts.saved, { op: 'renameGroup', from: currentName, to: val }),
        zh
          ? `已将本场 ${currentCount} 条「${formatSpeakerLabel(currentName, zh)}」改为「${formatSpeakerLabel(val, zh)}」。`
          : `Updated ${currentCount} "${currentName}" turns to "${val}".`
      );
      return;
    }
    void run(
      () => api.editSpeaker(opts.sessionId, opts.saved, { op: 'setLabel', segmentId: seg.segmentId, name: val || null }),
      val
        ? (zh ? `已标记本段为「${formatSpeakerLabel(val, zh)}」。` : `Labeled turn as "${val}".`)
        : (zh ? '已清除本段发言人标记。' : 'Cleared speaker label.')
    );
  });
  menu.onclose = () => menu.remove();
  document.body.appendChild(menu);
  menu.showModal();
  return menu;
}

export function openGroupRenameDialog(opts: {
  sessionId: string;
  saved: boolean;
  fromName: string;
  speakerNames: Record<string, string>;
  zh: boolean;
  onDone: (message: string, result: SpeakerEditResult) => void;
  onError: (message: string) => void;
}): HTMLDialogElement {
  const zh = opts.zh;
  const counts = new Map<string, number>();
  for (const val of Object.values(opts.speakerNames)) {
    if (val) counts.set(val, (counts.get(val) ?? 0) + 1);
  }
  const fromCount = counts.get(opts.fromName) ?? 0;
  const others = Array.from(counts.keys()).filter((k) => k !== opts.fromName);
  document.querySelectorAll<HTMLDialogElement>('dialog.speaker-menu').forEach((el) => el.close());
  const menu = document.createElement('dialog');
  menu.className = 'caption-menu speaker-menu';
  menu.setAttribute('aria-labelledby', 'speaker-group-title');
  menu.innerHTML = `<form method="dialog">
    <strong id="speaker-group-title">${zh ? '重命名或合并发言人' : 'Rename or merge speaker'}</strong>
    <div class="speaker-meta"><span class="badge">${zh ? `当前 ${fromCount} 条` : `${fromCount} turns`}</span><span class="badge">${zh ? '仅本场会议' : 'This meeting only'}</span></div>
    <label class="speaker-field">
      <span>${zh ? `将「${esc(formatSpeakerLabel(opts.fromName, zh))}」改为` : `Rename "${esc(opts.fromName)}" to`}</span>
      <input type="text" name="toName" maxlength="64" value="${esc(opts.fromName)}">
    </label>
    ${others.length ? `<div class="speaker-choices">${others.map((o) => `<button type="button" data-merge-to="${esc(o)}">${zh ? '合并至 ' : 'Merge → '}${esc(formatSpeakerLabel(o, zh))} (${counts.get(o)})</button>`).join('')}</div>` : ''}
    <small class="speaker-merge-hint" data-hint="scope"></small>
    <div class="speaker-actions">
      <button type="button" data-op="cancel">${zh ? '取消' : 'Cancel'}</button>
      <button type="submit" class="apply">${zh ? '应用' : 'Apply'}</button>
    </div>
  </form>`;
  const form = menu.querySelector('form')!;
  const input = menu.querySelector<HTMLInputElement>('input[name="toName"]')!;
  const hint = menu.querySelector<HTMLElement>('[data-hint="scope"]')!;
  function sync() {
    const to = input.value.trim();
    const existing = to && to !== opts.fromName ? counts.get(to) ?? 0 : 0;
    hint.textContent = existing
      ? (zh ? `合并后共 ${fromCount + existing} 条标记为「${formatSpeakerLabel(to, zh)}」。` : `Merges into ${fromCount + existing} turns labeled "${to}".`)
      : (zh ? `将更新本场 ${fromCount} 条已确认发言。` : `Updates ${fromCount} confirmed turns in this meeting.`);
  }
  menu.querySelectorAll<HTMLButtonElement>('[data-merge-to]').forEach((b) => {
    b.onclick = () => {
      input.value = b.dataset.mergeTo ?? '';
      sync();
    };
  });
  input.oninput = sync;
  sync();
  menu.querySelector('[data-op="cancel"]')?.addEventListener('click', () => menu.close());
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const to = input.value.trim();
    if (!to) return;
    form.inert = true;
    try {
      const res = await api.editSpeaker(opts.sessionId, opts.saved, { op: 'renameGroup', from: opts.fromName, to });
      menu.close();
      opts.onDone(
        zh
          ? `已更新 ${res.changed} 条为「${formatSpeakerLabel(to, zh)}」。`
          : `Updated ${res.changed} turns to "${to}".`,
        res
      );
    } catch {
      form.inert = false;
      opts.onError(zh ? '未能重命名或合并，请重试。' : 'Could not rename or merge speaker.');
    }
  });
  menu.onclose = () => menu.remove();
  document.body.appendChild(menu);
  menu.showModal();
  return menu;
}
