import { invoke } from '@tauri-apps/api/core';
import { esc } from './dom';
import type { TranscriptSegment } from './types';

export interface Chapter {
  id: string;
  title: string;
  summary: string;
  startSegmentId: string;
  endSegmentId: string;
}

type ChapterEdit =
  | { kind: 'generate' }
  | { kind: 'add'; title: string; summary: string; startSegmentId: string; endSegmentId: string }
  | { kind: 'update'; id: string; title: string; summary: string; startSegmentId: string; endSegmentId: string }
  | { kind: 'remove'; id: string };

export function resolveChapterRange(chapter: Chapter, turns: TranscriptSegment[]): { startLine: number; endLine: number } {
  const startIdx = turns.findIndex(t => t.segmentId === chapter.startSegmentId);
  const endIdx = turns.findIndex(t => t.segmentId === chapter.endSegmentId);
  return {
    startLine: startIdx >= 0 ? startIdx + 1 : 0,
    endLine: endIdx >= 0 ? endIdx + 1 : 0,
  };
}

export function chapterMatches(chapters: readonly Chapter[], turns: TranscriptSegment[], topic: string) {
  const fold = (text: string) => text.normalize('NFKC').toLowerCase();
  const words = fold(topic).split(/\s+/).filter(Boolean);
  const matches = (text: string) => {
    const value = fold(text);
    return words.every(word => value.includes(word));
  };
  return chapters.flatMap(chapter => {
    const { startLine, endLine } = resolveChapterRange(chapter, turns);
    if (!startLine || endLine < startLine) return [];
    const { title, summary } = chapter;
    if (words.length) {
      for (let line = startLine; line <= endLine; line++) {
        const text = turns[line - 1].text.trim();
        if (!matches(text)) continue;
        const start = Math.max(0, fold(text).indexOf(words[0]) - 55);
        const excerpt = (start ? '…' : '') + text.slice(start, start + 180) + (text.length > start + 180 ? '…' : '');
        return [{ title, line, excerpt }];
      }
      if (!matches(title + ' ' + summary)) return [];
    }
    return [{ title, line: startLine, excerpt: summary }];
  });
}

export function formatTurnStamp(turn: TranscriptSegment | undefined): string {
  if (!turn?.timestamp) return '--:--:--';
  const date = new Date(turn.timestamp);
  if (Number.isNaN(date.getTime())) return '--:--:--';
  // A Markdown archive displays the UTC clock printed by the exporter.
  return turn.segmentId.startsWith('md:') ? date.toISOString().slice(11, 19) : date.toLocaleTimeString('en-GB');
}

export function validateChapterDraft(title: string, summary: string, startIdx: number, endIdx: number): string | null {
  const cleanTitle = title.trim();
  const cleanSummary = summary.trim();
  if (!cleanTitle || cleanTitle.length > 120 || /[\r\n]/.test(cleanTitle)) return 'title';
  if (cleanSummary.length > 400 || /[\r\n]/.test(cleanSummary)) return 'summary';
  if (startIdx < 0 || endIdx < 0 || startIdx > endIdx) return 'bounds';
  return null;
}

// Chapters never alter the original transcript, audio, review fingerprints, or exports.
export async function savedChapters(
  host: HTMLElement,
  sessionId: string,
  turns: TranscriptSegment[],
  zh: boolean,
  active: boolean,
  onChapters?: (chapters: readonly Chapter[] | null) => void,
) {
  if (!turns.length) {
    host.replaceChildren();
    return;
  }
  const tr = (cn: string, en: string) => zh ? cn : en;
  const request = (edit: ChapterEdit | null) =>
    invoke<Chapter[]>('meeting_chapters', { sessionId, edit });
  let chapters: Chapter[] = [];
  let editingId: string | 'new' | null = null;
  let busy = false;
  let message = '';

  try {
    chapters = await request(null);
  } catch {
    if (host.isConnected) onChapters?.(null);
    host.textContent = tr('无法读取章节目录，请重新打开这场会议。', 'Could not load chapters. Reopen this meeting.');
    return;
  }
  if (!host.isConnected) return;
  onChapters?.(chapters);

  function turnOptions(selectedId: string): string {
    return turns.map((turn, idx) => {
      const stamp = formatTurnStamp(turn);
      const preview = turn.text.trim().slice(0, 26);
      const label = `${idx + 1}. ${stamp} ${preview}${turn.text.trim().length > 26 ? '…' : ''}`;
      return `<option value="${esc(turn.segmentId)}" ${turn.segmentId === selectedId ? 'selected' : ''}>${esc(label)}</option>`;
    }).join('');
  }

  function editorHtml(item: Chapter | null): string {
    const startId = item?.startSegmentId ?? turns[0].segmentId;
    const endId = item?.endSegmentId ?? turns[turns.length - 1].segmentId;
    return `<form class="chapter-editor" data-chapter-form="${esc(item?.id ?? 'new')}">
      <div class="chapter-editor-row">
        <input class="input" name="title" maxlength="120" required value="${esc(item?.title ?? '')}" placeholder="${tr('章节标题（例如：预算确认）', 'Chapter title (e.g. Budget review)')}" aria-label="${tr('章节标题', 'Chapter title')}">
      </div>
      <div class="chapter-editor-row">
        <input class="input" name="summary" maxlength="400" value="${esc(item?.summary ?? '')}" placeholder="${tr('简短摘要（可选）', 'Short summary (optional)')}" aria-label="${tr('章节摘要', 'Chapter summary')}">
      </div>
      <div class="chapter-editor-bounds">
        <label>${tr('起始发言', 'Start turn')} <select class="select" name="start">${turnOptions(startId)}</select></label>
        <label>${tr('结束发言', 'End turn')} <select class="select" name="end">${turnOptions(endId)}</select></label>
      </div>
      <div class="chapter-editor-actions">
        <button class="btn btn-xs btn-primary" type="submit">${tr('保存章节', 'Save chapter')}</button>
        <button class="btn btn-xs btn-ghost" type="button" data-chapter-cancel>${tr('取消', 'Cancel')}</button>
      </div>
    </form>`;
  }

  function draw() {
    const listHtml = chapters.length
      ? `<div class="chapter-list">${chapters.map(chapter => {
          const { startLine, endLine } = resolveChapterRange(chapter, turns);
          const stamp = startLine ? formatTurnStamp(turns[startLine - 1]) : '--:--:--';
          const rangeLabel = startLine && endLine ? `#${startLine}–#${endLine}` : tr('引用失效', 'Stale range');
          if (!active && editingId === chapter.id) {
            return editorHtml(chapter);
          }
          return `<div class="chapter-item">
            <div class="chapter-main">
              ${startLine
                ? `<button type="button" class="btn btn-xs chapter-jump" data-action="jump-speech" data-line="${startLine}" title="${tr('跳到该章节对应转写与录音', 'Jump to transcript and audio')}">${esc(stamp)} ↗</button>`
                : `<span class="muted-small">${esc(stamp)}</span>`}
              <div class="chapter-copy">
                <div class="chapter-title-row">
                  <strong>${esc(chapter.title)}</strong>
                  <span class="muted-small chapter-range">${esc(rangeLabel)}</span>
                </div>
                ${chapter.summary ? `<p class="muted-small">${esc(chapter.summary)}</p>` : ''}
              </div>
            </div>
            ${active ? '' : `<div class="chapter-item-actions">
              <button type="button" class="btn btn-xs btn-ghost" data-chapter-edit="${esc(chapter.id)}">${tr('编辑', 'Edit')}</button>
              <button type="button" class="btn btn-xs btn-ghost" data-chapter-remove="${esc(chapter.id)}">${tr('删除', 'Delete')}</button>
            </div>`}
          </div>`;
        }).join('')}</div>`
      : `<p class="muted-small">${tr('尚未生成章节。根据话题变化和停顿在本机分段，不调用模型，不修改原转写。', 'No chapters yet. Topic changes and pauses are detected locally without a model or changes to the transcript.')}</p>`;

    host.innerHTML = `<section class="card meeting-chapters">
      <div class="card-header">
        <h3 class="card-title">${tr('主题章节', 'Topic chapters')} · ${chapters.length}</h3>
        ${active ? '' : `<div class="chapter-head-actions">
          <button type="button" class="btn btn-xs" data-chapter-generate>${chapters.length ? tr('重新生成', 'Regenerate') : tr('生成章节', 'Generate chapters')}</button>
          <button type="button" class="btn btn-xs btn-ghost" data-chapter-add>${tr('＋ 添加章节', '+ Add chapter')}</button>
        </div>`}
      </div>
      ${listHtml}
      ${!active && editingId === 'new' ? editorHtml(null) : ''}
      <div class="muted-small" role="status">${esc(message)}</div>
    </section>`;

    if (active) return;

    const genBtn = host.querySelector<HTMLButtonElement>('[data-chapter-generate]');
    if (genBtn) genBtn.onclick = () => {
      if (chapters.length && !genBtn.dataset.confirm) {
        genBtn.dataset.confirm = '1';
        genBtn.textContent = tr('确认覆盖全部章节和编辑', 'Replace all chapters and edits?');
        genBtn.onblur = () => {
          delete genBtn.dataset.confirm;
          genBtn.textContent = tr('重新生成', 'Regenerate');
        };
        return;
      }
      void runEdit({ kind: 'generate' }, tr('已在本机生成主题章节。', 'Generated topic chapters locally.'));
    };

    const addBtn = host.querySelector<HTMLButtonElement>('[data-chapter-add]');
    if (addBtn) addBtn.onclick = () => {
      editingId = 'new';
      message = '';
      draw();
      host.querySelector<HTMLInputElement>('form input[name="title"]')?.focus();
    };

    for (const btn of host.querySelectorAll<HTMLButtonElement>('[data-chapter-edit]')) {
      btn.onclick = () => {
        editingId = btn.dataset.chapterEdit ?? null;
        message = '';
        draw();
        host.querySelector<HTMLInputElement>('form input[name="title"]')?.focus();
      };
    }

    for (const btn of host.querySelectorAll<HTMLButtonElement>('[data-chapter-remove]')) {
      btn.onclick = () => {
        if (btn.dataset.confirm) {
          void runEdit({ kind: 'remove', id: btn.dataset.chapterRemove! }, tr('已删除章节。', 'Chapter deleted.'));
        } else {
          btn.dataset.confirm = '1';
          btn.textContent = tr('确认删除', 'Confirm');
        }
      };
    }

    const cancelBtn = host.querySelector<HTMLButtonElement>('[data-chapter-cancel]');
    if (cancelBtn) cancelBtn.onclick = () => {
      editingId = null;
      message = '';
      draw();
    };

    const form = host.querySelector<HTMLFormElement>('[data-chapter-form]');
    if (form) form.onsubmit = event => {
      event.preventDefault();
      const title = form.querySelector<HTMLInputElement>('input[name="title"]')!.value;
      const summary = form.querySelector<HTMLInputElement>('input[name="summary"]')!.value;
      const startSegmentId = form.querySelector<HTMLSelectElement>('select[name="start"]')!.value;
      const endSegmentId = form.querySelector<HTMLSelectElement>('select[name="end"]')!.value;
      const startIdx = turns.findIndex(t => t.segmentId === startSegmentId);
      const endIdx = turns.findIndex(t => t.segmentId === endSegmentId);
      const err = validateChapterDraft(title, summary, startIdx, endIdx);
      if (err === 'title') {
        message = tr('请填写 1–120 字的单行章节标题。', 'Enter a single-line title (1–120 chars).');
        draw();
        return;
      }
      if (err === 'summary') {
        message = tr('摘要需为 400 字以内的单行文字。', 'Summary must be a single line up to 400 chars.');
        draw();
        return;
      }
      if (err === 'bounds') {
        message = tr('结束发言不能早于起始发言。', 'End turn cannot precede start turn.');
        draw();
        return;
      }
      const target = form.dataset.chapterForm!;
      const edit: ChapterEdit = target === 'new'
        ? { kind: 'add', title, summary, startSegmentId, endSegmentId }
        : { kind: 'update', id: target, title, summary, startSegmentId, endSegmentId };
      void runEdit(edit, tr('章节已保存在本机。', 'Chapter saved locally.'));
    };
  }

  async function runEdit(edit: ChapterEdit, successText: string) {
    if (busy) return;
    busy = true;
    host.inert = true;
    try {
      chapters = await request(edit);
      if (host.isConnected) onChapters?.(chapters);
      editingId = null;
      message = successText;
    } catch (error) {
      message = String(error) === 'disabled'
        ? tr('请先开启保存转写和保存回答。', 'Enable Save transcripts and Save answers first.')
        : tr('未能保存章节，请重试。', 'Could not save chapter. Try again.');
    } finally {
      busy = false;
      host.inert = false;
      if (host.isConnected) draw();
    }
  }

  draw();
}
