import { api } from './api';
import { exportRecap } from './notion-export';
import { esc } from './dom';
import { getDict, isMeetingHelp, meetingHelp } from './i18n';
import type { AppSnapshot, Language, ReviewAction, ReviewScope, SavedDetail } from './types';

const messages = {
  zh: {
    title: 'AI 会议纪要', make: '生成纪要', redo: '重新生成', edit: '编辑', save: '保存修改',
    draft: '纪要转为上下文草稿', edited: '已编辑', follow: '追问这场会议', question: '例如，周五前需要确认哪些事？输入 /帮助 查本机指令。',
    scope: '依据', summary: '仅纪要', transcript: '仅转写', all: '转写、问答与截图观察', local: '本机', cloud: '云端',
    info: '纪要与追问仅保存在本机，不写入镜像目录。', send: '本次发送', confirm: '确认发送', replace: '将替换当前纪要，保留原始记录和追问。',
    privacy: '只发送以下文字和本次问题，不包含图片、音频或其他会议。服务商可能计费。', overwrite: '确认重新生成',
    noAuto: '云端不会自动生成纪要。每次发送前都需要确认。', wait: '正在生成纪要…', asking: '正在查阅本场会议…', saving: '正在保存修改…',
    errors: {
      lookup: '请开启转写保存，选择包含转写的范围，再用 /发言人、/查发言、/查问题、/查问答、/查漏答、/查请求、/查承诺、/查决定、/查风险 或 /收尾 检索本场会议。/查资料 仅在会中可用。',
      config: '请先到「模型与音频」配置可用的模型并保存。', key: '请检查当前模型的 API 密钥与访问权限。',
      network: '模型连接失败，请检查服务后重试。原记录已保留。', incomplete: '模型未返回完整内容，原记录已保留。请重试。',
      stale: '会议或设置已更新，请返回列表再打开这场会议。', storage: '无法读写本地纪要。原会议仍可查看。',
      busy: '请求正在处理或模型繁忙，请稍后重试。', consent: '发送未获确认，请重新选择并确认。',
      empty: '所选范围没有可用文字，请更换范围或检查归档设置。', disabled: '已关闭「AI 问题与回答」保存，无法新增纪要或追问。',
      interval: '请输入 1 到 30 分钟，例如 /收尾 最近5分钟。',
      invalid: '请填写内容，并检查文字长度。', large: '内容超过限制，未截断发送。请缩小范围再试。',
      cancelled: '已取消。原记录已保留。', failed: '操作未完成，原记录已保留。',
    },
  },
  en: {
    title: 'AI meeting notes', make: 'Generate notes', redo: 'Regenerate', edit: 'Edit', save: 'Save edits',
    draft: 'Draft context from notes', edited: 'Edited', follow: 'Ask about this meeting', question: 'What needs attention by Friday? Type /help for local searches.',
    scope: 'Use', summary: 'Notes only', transcript: 'Transcript only', all: 'Transcript, Q&A and observations', local: 'Local', cloud: 'Cloud',
    info: 'Notes and follow-ups stay in the local archive, outside the mirror folder.', send: 'Send once', confirm: 'Confirm and send', replace: 'This replaces the notes and keeps the original record and follow-ups.',
    privacy: 'Only the selected text and current question will be sent. No images, audio or other meetings. Provider charges may apply.', overwrite: 'Confirm regeneration',
    noAuto: 'Cloud generation is manual. Confirm each request before sending.', wait: 'Generating notes…', asking: 'Reviewing this meeting…', saving: 'Saving edits…',
    errors: {
      lookup: 'Enable transcript saving and select a transcript scope to use /speakers, /recall, /questions, /replies, /unanswered, /requests, /promises, /decisions, /risks or /wrapup. Use /find during a live meeting.',
      config: 'Configure and save a model in Audio & AI first.', key: 'Check your API key and model access.',
      network: 'Model unavailable. Check the connection and retry. Your record is safe.', incomplete: 'Incomplete response. Try again. Original record retained.',
      stale: 'Meeting or settings changed. Reopen this meeting from the list.', storage: 'Cannot access local notes. The original record is still available.',
      busy: 'Request in progress or model busy. Try again later.', consent: 'Sending was not confirmed. Review your selection again.',
      empty: 'No saved text in this scope. Change the scope or check archive settings.', disabled: 'Enable saving AI questions and answers to create notes or ask follow-ups.',
      interval: 'Use 1 to 30 minutes, for example /wrapup last:5m.',
      invalid: 'Check the text and its length.', large: 'Content exceeds the limit. Select less text. Nothing was truncated.',
      cancelled: 'Cancelled. Original record retained.', failed: 'Operation failed. Original record retained.',
    },
  },
};

export class ReviewPanel {
  // Retain only unsaved inputs or a running request. Never restore a pending cloud confirmation.
  private static readonly drafts = new Map<string, {
    fingerprint: string; revision: string; question: string; edit: string | null; scope: ReviewScope;
  }>();
  private static readonly running = new Map<string, ReviewPanel>();

  static forget(id: string): void {
    this.drafts.delete(id);
    this.running.delete(id);
  }

  leave(): void {
    this.pending = null;
    if (this.job) return;
    if (!this.question && this.edit === null) { ReviewPanel.drafts.delete(this.id); return; }
    ReviewPanel.drafts.set(this.id, {
      fingerprint: this.detail.fingerprint, revision: this.detail.review?.revision ?? '',
      question: this.question, edit: this.edit, scope: this.scope,
    });
  }

  static open(id: string, detail: SavedDetail, snapshot: () => AppSnapshot, refresh: () => void): ReviewPanel {
    const running = this.running.get(id);
    if (running && running.detail.fingerprint === detail.fingerprint && running.detail.review?.revision === detail.review?.revision) {
      running.refresh = refresh;
      return running;
    }
    return new ReviewPanel(id, detail, snapshot, refresh);
  }

  question = '';
  edit: string | null = null;
  scope: ReviewScope;
  private error = '';
  private showHelp = false;
  private pending: { key: string; action: ReviewAction } | null = null;
  private job: { id: string; kind: ReviewAction['kind'] } | null = null;

  private constructor(readonly id: string, readonly detail: SavedDetail, private snapshot: () => AppSnapshot, private refresh: () => void) {
    this.scope = detail.review?.summary ? 'summary' : detail.format === 'markdown' ? 'transcript' : 'all';
    const saved = ReviewPanel.drafts.get(id);
    if (saved && saved.fingerprint === detail.fingerprint && saved.revision === detail.review?.revision) {
      this.question = saved.question;
      this.edit = saved.edit;
      this.scope = saved.scope;
    }
    ReviewPanel.drafts.delete(id);
  }

  auto(): void {
    const { llmDestination: dest, settings: s } = this.snapshot();
    const { review, format, data } = this.detail;
    if (!review || review.revision || !dest.configured || dest.isCloud || !s.autoLocalSummary || !s.saveAnswers) return;
    if (format === 'json' && (!data.endedAt || !(data.segments.length || data.answers.length || data.snapshots.length))) return;
    void this.run({kind: 'summarize', automatic: true}, false);
  }

  private async run(action: ReviewAction, confirmed: boolean): Promise<void> {
    const review = this.detail.review;
    if (!review || this.job) return;
    const dest = this.snapshot().llmDestination;
    this.error = '';
    // The native review handler reserves these local commands before model selection.
    const lookup = action.kind === 'ask' && /^[／/](?:发言人|查发言|查资料|查问题|查问答|查漏答|查请求|查承诺|查决定|查决策|查风险|收尾|(?:speakers|recall|find|questions|replies|unanswered|requests|promises|decisions|risks|wrapup)(?![a-z0-9]))/i.test(action.question.trim());
    if (action.kind !== 'edit' && !lookup && !confirmed && (dest.isCloud || (action.kind === 'summarize' && review.summary))) {
      if (action.kind === 'summarize' && action.automatic) return;
      this.pending = { action, key: dest.key };
      this.refresh();
      document.getElementById('review-confirm')?.focus();
      return;
    }
    const id = crypto.randomUUID();
    this.job = { id, kind: action.kind };
    ReviewPanel.running.set(this.id, this);
    this.refresh();
    try {
      const result = await api.updateReview({
        sessionId: this.id, requestId: id, fingerprint: this.detail.fingerprint, revision: review.revision,
        destinationKey: dest.key, cloudConfirmed: !lookup && dest.isCloud && confirmed, action,
      });
      if (result.sessionId !== this.id) throw 'stale';
      this.detail.review = result;
      if (action.kind === 'ask') this.question = '';
      else { this.edit = null; this.scope = 'summary'; }
    } catch (err) {
      this.error = String(err);
    } finally {
      this.job = null;
      if (ReviewPanel.running.get(this.id) === this) {
        ReviewPanel.running.delete(this.id);
        this.leave();
      }
      this.refresh();
    }
  }

  async click(action: string): Promise<void> {
    if (this.job) {
      if (action === 'review-cancel') await api.cancelReview(this.id, this.job.id).catch(() => {});
      return;
    }
    this.error = '';
    this.showHelp = action === 'review-ask' && isMeetingHelp(this.question);
    if (this.showHelp) {
      this.question = '';
      this.refresh();
      document.getElementById('review-question')?.focus();
      return;
    }
    if (action === 'review-notion' && this.detail.review?.summary && !this.pending && this.edit === null) {
      return exportRecap(this.id,this.detail.fingerprint,this.detail.review.revision,this.snapshot().settings.language==='zh');
    }
    if (action === 'review-confirm' && this.pending) {
      const pending = this.pending;
      this.pending = null;
      if (pending.key !== this.snapshot().llmDestination.key) this.error = 'stale';
      else return this.run(pending.action, true);
    } else if (action === 'review-cancel') {
      this.pending = null;
      this.edit = null;
    } else if (action === 'review-edit') {
      this.edit = this.detail.review?.summary ?? '';
    } else if (action === 'review-save' && this.edit?.trim()) {
      return this.run({ kind: 'edit', text: this.edit }, false);
    } else if (action === 'review-make') {
      return this.run({ kind: 'summarize', automatic: false }, false);
    } else if (action === 'review-ask') {
      if (!this.question.trim()) { document.getElementById('review-question')?.focus(); return; }
      return this.run({ kind: 'ask', scope: this.scope, question: this.question.trim() }, false);
    }
    this.refresh();
    if (this.edit !== null) document.getElementById('review-editor')?.focus();
  }

  html(lang: Language): string {
    const m = messages[lang], d = getDict(lang);
    const { settings, llmDestination: dest } = this.snapshot();
    const review = this.detail.review;
    if (!review) return `<p class="notice notice-rose">${esc(m.errors.storage)}</p>`;
    const { summary, edited, model, followups } = review;
    const { job, pending } = this;
    const locked = !!job || !!pending;
    const blocked = locked || this.edit !== null || !settings.saveAnswers;
    const err = this.error || (!settings.saveAnswers ? 'disabled' : '');
    const error = Object.hasOwn(m.errors,err) ? m.errors[err as keyof typeof m.errors] : m.errors.failed;
    const scope = pending?.action.kind === 'ask' ? pending.action.scope : this.detail.format === 'markdown' ? 'transcript' : 'all';
    const button = (id: string, label: string, primary = false, disabled = false) =>
      `<button type="button" class="btn btn-sm ${primary ? 'btn-primary' : ''}" id="review-${id}" data-action="review-${id}" ${disabled ? 'disabled' : ''}>${esc(label)}</button>`;
    const notice = pending ? `<div class="notice notice-amber review-notice" role="alert">
        ${pending.action.kind === 'summarize' && summary ? `<strong>${esc(m.replace)}</strong>` : ''}
        ${dest.isCloud ? `<strong>${esc(m.send)} · ${esc(dest.model)} · ${esc(dest.endpoint)}</strong>
          <div>${esc(m.scope)} · ${esc(m[scope])}</div><div>${esc(m.privacy)}</div>` : ''}
        <div class="review-tools">${button('cancel',d.ovCancel)}${button('confirm',dest.isCloud ? m.confirm : m.overwrite,true)}</div></div>`
      : job ? `<div role="status"><div class="card-header">${esc(job.kind === 'ask' ? m.asking : job.kind === 'edit' ? m.saving : m.wait)}
        ${job.kind !== 'edit' ? button('cancel',d.ovCancel) : ''}</div><div class="shimmer-bar"></div></div>`
      : err ? `<div class="notice notice-rose" role="alert">${esc(error)}</div>` : '';
    const asking = pending?.action.kind === 'ask' || job?.kind === 'ask' || (err && this.question && !this.edit);
    const scopes: ReviewScope[] = this.detail.format === 'markdown' ? ['summary','transcript'] : ['summary','transcript','all'];
    const segments = this.detail.format === 'json' && settings.saveTranscripts ? this.detail.data.segments : [];
    const cited = (text: string, source?: string | null) => {
      const safe = esc(text);
      if (!source || source !== this.detail.fingerprint) return safe;
      return safe.replace(/\[T([1-9]\d{0,5})\]/g, (marker, n) => {
        const segment = segments[Number(n) - 1];
        if (!segment?.text.trim()) return marker;
        const time = new Date(segment.timestamp).toLocaleTimeString('en-GB');
        const label = lang === 'zh' ? '查看原话' : 'View transcript';
        return `<button type="button" data-action="jump-speech" data-line="${n}" class="speech-link" aria-label="${label} ${n} · ${esc(time)}">${marker} ${esc(time)}</button>`;
      });
    };
    const body = summary.split('\n').map(line => /^#{1,4}\s/.test(line)
      ? `<strong class="review-heading">${esc(line.replace(/^#+\s*/,''))}</strong>` : cited(line.replace(/^[-*] /,'• '), review.sourceFingerprint)).join('\n');
    return `<section class="card review-card">
      <div class="card-header"><h3 class="card-title">${esc(m.title)}</h3>
        <span class="muted-small">${esc(summary ? model : dest.model)}${edited ? ' · ' + esc(m.edited) : ''}</span></div>
      ${this.edit !== null ? `<textarea id="review-editor" class="textarea" aria-label="${esc(m.edit)}" maxlength="32000" rows="7" ${locked ? 'disabled' : ''}>${esc(this.edit)}</textarea>
        <div class="review-tools">${button('cancel',d.ovCancel,false,locked)}${button('save',m.save,true,locked)}</div>` :
      `${summary ? `<div class="meeting-text review-body">${body}</div>`
        : dest.isCloud ? `<div class="muted-small">${esc(m.noAuto)}</div>` : ''}
        <div class="card-header">${button('make',summary ? m.redo : m.make,!summary,blocked)}
        ${summary ? `<div class="review-tools">${button('edit',m.edit,false,blocked)}${button('notion',lang==='zh'?'导出到 Notion':'Export to Notion',false,blocked)}${button('draft',m.draft,true,locked)}</div>` : ''}</div>`}
      ${!asking ? notice : ''}<div class="muted-small">${esc(m.info)}</div>
    </section>
    <section class="card review-card">
      <div class="card-header"><h3 class="card-title">${esc(m.follow)}</h3>
        <select id="review-scope" class="input" aria-label="${esc(m.scope)}" ${blocked ? 'disabled' : ''}>
          ${scopes.map(s => `<option value="${s}" ${this.scope === s ? 'selected' : ''} ${s === 'summary' && !summary ? 'disabled' : ''}>${esc(m[s])}</option>`).join('')}
        </select></div>
      ${followups.length ? `<div class="review-log">${followups.map(a => `<article class="meeting-entry">
        <strong>${esc(a.question)}</strong><span class="muted-small">${esc(m[a.scope])} · ${esc(a.model)}</span>
        <div class="meeting-text">${cited(a.answer, a.sourceFingerprint)}</div></article>`).join('')}</div>` : ''}
      <textarea id="review-question" class="textarea" maxlength="1500" rows="2" aria-label="${esc(m.follow)}" placeholder="${esc(m.question)}" ${blocked ? 'disabled' : ''}>${esc(this.question)}</textarea>
      <div class="card-header"><span class="muted-small">${esc(dest.isCloud ? m.cloud : m.local)} · ${esc(dest.model)}</span>
        ${button('ask',d.ovSend,true,blocked)}</div>
      ${this.showHelp && !blocked ? `<div class="meeting-text" role="status">${esc(meetingHelp(lang, false))}</div>` : ''}
      ${asking ? notice : ''}
    </section>`;
  }
}
