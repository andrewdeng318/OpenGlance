import { invoke } from '@tauri-apps/api/core';
import { esc } from './dom';
import { githubActionStatus, githubDestination, seriesActions, type ActionBoard, type ActionFields, type SeriesAction } from './series-actions';

type Translate = (cn:string,en:string)=>string;

export function githubSheet(pop: HTMLDialogElement, sheet: (title:string,body:string)=>void, tr:Translate,
  seriesId:string, board:ActionBoard, row:SeriesAction, update:(board:ActionBoard)=>void, destination = '', verified = false) {
  const link = row.github;
  const reference = link?.reference ?? crypto.randomUUID();
  const body = `Owner: ${row.owner ?? '—'}\nDue: ${row.due ?? '—'}\nOpenGlance: ${reference}`;
  const conflict = link?.closed != null && link.closed !== (row.status === 'closed');
  const adoptStatus = githubActionStatus(link, verified);
  const cached = tr('GitHub 上次记录', 'GitHub last known');
  const remote = link?.closed === false ? tr('进行中','Open')
    : !link?.closed ? tr('状态未知','Unknown')
    : link.closeReason === 'completed' ? tr('已完成','Completed')
    : link.closeReason === 'not_planned' ? tr('已关闭 · 不再计划','Closed · Not planned')
    : link.closeReason === 'duplicate' ? tr('已关闭 · 重复','Closed · Duplicate')
    : tr('已关闭 · 原因未知','Closed · Reason unknown');
  const url = link?.number ? `https://github.com/${link.repo}/issues/${link.number}` : '';
  const status = row.status === 'closed' ? tr('已完成','Done') : row.status === 'blocked' ? tr('受阻','Blocked') : tr('待跟进','Open');
  const errors:Record<string,string> = {
    repo:tr('请填写 owner/repo 或完整的 GitHub Issue 链接。','Enter owner/repo or a full GitHub issue URL.'),
    publicRead:tr('未能读取公开 Issue。请检查链接或稍后重试。私有仓库需要读取令牌。','Could not read this public issue. Check the URL or try later. Private issues need a read token.'),
    rejected:tr('GitHub 拒绝请求，请检查仓库及授权。','GitHub rejected the request. Check the repository and permissions.'),
    permission:tr('请输入精细授权令牌。','Enter a fine-grained personal access token.'),
    sensitive:tr('标题或负责人可能包含密钥，请先修改待办。','Remove possible credentials from the action before sharing.'),
    mismatch:tr('无法核对 Issue 链接或待办标记。','Could not verify the issue URL or saved reference.'),
    disconnected:tr('未能连接 GitHub。请检查网络后重试。','Could not connect to GitHub. Check the connection and try again.'),
    network:tr('无法确认结果，请核实 GitHub 记录。','Result unknown. Check the issue on GitHub.'),
    unresolved:tr('暂未找到唯一匹配。稍后刷新，或输入已核实的 Issue 编号。','No unique match yet. Refresh later or enter a verified issue number.'),
    busy:tr('请等待其他导出完成。','Wait for the other export to finish.'),
  };
  const publicRead = tr('Read · 公开 Issue 可留空','Read · Optional for public issues');
  const createInfo = tr('正文预览 · 仅发送标题、负责人、日期和随机标记，不包含转写或笔记。','Body preview · Only the title, owner, date and random reference are shared. No transcript or notes.');
  sheet('GitHub Issue', `<div class="github-sheet">
    <label>${link ? tr('目标仓库','Destination') : tr('目标仓库或已有 Issue 链接','Destination or existing issue URL')}
      <input class="text-input" id="gh-repo" placeholder="owner/repo" value="${esc(link?.repo ?? destination)}" ${link?'readonly':''}></label>
    <label>${tr('已保存标题','Saved title')}<strong>${esc(row.title)}</strong></label>
    ${!link ? `<span id="gh-info" aria-live="polite">${createInfo}</span>
      <pre id="gh-preview">${esc(body)}</pre>` : url ? `
      <label>${tr('已关联 Issue','Linked issue')}<input class="text-input" readonly value="${esc(url)}" id="gh-url"></label>
      <div class="task-pair"><strong>${tr('本地','Local')} · ${status}</strong><strong><span data-gh-source>GitHub</span> · ${remote}</strong></div>
      ${conflict?`<div class="notice-bar">${!verified
        ? tr('请先刷新以核对最新状态。本地待办不会自动改变。','Refresh to check the current status. Local work stays unchanged.')
        : adoptStatus
        ? tr('状态冲突。刷新不会覆盖本地待办。','Status conflict. Refresh never overwrites this action.')
        : tr('此 Issue 已关闭，但未确认完成。请核对后手动更新待办。','Completion unconfirmed. Review the issue and update the action manually.')}
        <button class="btn compact" data-do="dismiss">${tr('保留本地','Keep local')}</button>
        ${adoptStatus ? `<button class="btn compact" id="gh-adopt">${tr('采纳远端状态','Adopt GitHub status')}</button>` : ''}</div>`:''}`
      : `<div class="notice-bar">${tr('创建结果待核实。刷新时仅在此仓库查找以下标记，不会重复创建。','Creation unconfirmed. Refresh to find this reference in the selected repository. No second issue will be created.')}<strong>${esc(reference)}</strong></div>
        <label>${tr('手动核对 Issue 编号（选填）','Verify issue number (optional)')}<input class="text-input" id="gh-number" type="number" min="1"></label>`}
    <label>${tr('一次性精细授权令牌','One-time fine-grained token')} · Issues <span id="gh-scope">${link?.number ? publicRead : link ? 'Read' : 'Read & Write'}</span>
      <input class="text-input" type="password" id="gh-token" autocomplete="off" spellcheck="false"></label>
    </div>`);
  const repo = pop.querySelector<HTMLInputElement>('#gh-repo')!;
  const token = pop.querySelector<HTMLInputElement>('#gh-token')!;
  const notice = pop.querySelector<HTMLElement>('[role=alert]')!;
  const submit = pop.querySelector('.modal-foot')!.appendChild(document.createElement('button'));
  submit.className='btn btn-primary';
  let target = githubDestination(repo.value);
  function preview() {
    target = githubDestination(repo.value);
    const existing = target?.number != null;
    const invalid = !target && !!repo.value.trim();
    notice.textContent = invalid ? errors.repo : '';
    submit.disabled = invalid;
    submit.textContent = existing ? tr('确认关联已有 Issue','Confirm and link existing issue')
      : tr('确认创建 GitHub Issue','Confirm and create GitHub issue');
    pop.querySelector<HTMLElement>('#gh-scope')!.textContent = existing ? publicRead : 'Read & Write';
    pop.querySelector<HTMLElement>('#gh-info')!.textContent = existing
      ? tr('仅核对并关联已有 Issue。不创建或修改 Issue，不发送待办内容。','Verify and link only. No issue is created or edited. No action details are sent.')
      : createInfo;
    pop.querySelector<HTMLElement>('#gh-preview')!.textContent = existing ? repo.value.trim() : body;
  }
  if (link) submit.textContent=tr('刷新状态','Refresh status');
  else {
    repo.oninput = preview;
    preview();
  }
  pop.addEventListener('close',()=>{token.value='';},{once:true});
  const address = pop.querySelector<HTMLInputElement>('#gh-url');
  if (address) address.onclick=()=>address.select();
  const adopt = pop.querySelector<HTMLButtonElement>('#gh-adopt');
  function invalidate() {
    const source = pop.querySelector<HTMLElement>('[data-gh-source]');
    if (source) source.textContent = cached;
    if (adopt) adopt.disabled = true;
  }
  if (!verified) invalidate();
  if (adopt && adoptStatus) adopt.onclick=async()=>{
    if (adopt.disabled || !adopt.isConnected || !pop.open) return;
    pop.inert=true;
    try {
      const fields: ActionFields = {title:row.title,owner:row.owner,due:row.due,reason:null,status:adoptStatus};
      const next=await seriesActions(seriesId,board.evidenceRevision,board.revision,{kind:'put',id:row.id,fields,keys:row.keys});
      update(next);
      if (adopt.isConnected) pop.close();
    } catch {
      invalidate();
      notice.textContent=tr('请刷新后重试。','Reload the series and try again.');
    }
    finally {pop.inert=false;}
  };
  submit.onclick=async()=>{
    // A failed retry must not leave the previous completion available for adoption.
    invalidate();
    const input=pop.querySelector<HTMLInputElement>('#gh-number');
    const number=link?.number ?? (input?.value ? input.valueAsNumber : null);
    if (input?.validity.badInput || (number!==null && (!Number.isSafeInteger(number) || number<1))) {
      notice.textContent=errors.mismatch;
      return;
    }
    const destination = repo.value.trim();
    const currentTarget = githubDestination(destination);
    if (!target || currentTarget?.repo !== target.repo || currentTarget.number !== target.number) {
      if (!link) preview();
      notice.textContent=errors.repo;
      return;
    }
    const operation = link ? (number === null ? {kind:'find'} : {kind:'refresh',number})
      : target.number !== null ? {kind:'link',number:target.number,confirmed:true}
      : {kind:'create',title:row.title,body,reference,confirmed:true};
    const request={seriesId,actionId:row.id,revision:board.revision,evidenceRevision:board.evidenceRevision,
      repo:target.repo,token:token.value.trim(),operation};
    token.value='';
    const canReadPublic = link ? link.number != null : target.number != null;
    if (!request.token && !canReadPublic) {notice.textContent=errors.permission;return;}
    pop.inert=true;
    notice.textContent=tr('正在联系 GitHub…','Contacting GitHub…');
    try {
      const result=await invoke<{board:ActionBoard;error:string|null}>('github_issue',{request});
      update(result.board);
      if (!submit.isConnected || !pop.open) return;
      const current=result.board.actions[row.id];
      // A rejected create also advances the revision when its pending link is removed.
      if (current) githubSheet(pop,sheet,tr,seriesId,result.board,{...row,...current},update,destination,
        result.error === null && !current.needsRelink && !!current.github?.number);
      pop.querySelector<HTMLElement>('[role=alert]')!.textContent=result.error ? errors[result.error] ?? errors.network : '';
    } catch (error) {
      notice.textContent=errors[String(error)] ?? tr('待办或关联可能已变化，请重新打开系列。','Action or link may have changed. Reopen this series.');
    } finally {pop.inert=false;}
  };
}
