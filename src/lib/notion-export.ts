import { api } from './api';

function destination(value:string) {
  try {
    const url=new URL(value.trim());
    if (url.protocol!=='https:' || !['www.notion.so','notion.so'].includes(url.hostname)) return;
    const page=url.pathname.match(/([a-f0-9]{32})\/?$/i)?.[1];
    const block=url.hash.slice(1);
    if(page && /^[a-f0-9]{32}$/i.test(block)) return {page,block};
  } catch { return; }
}

export async function exportRecap(sessionId:string, fingerprint:string, revision:string, zh:boolean) {
  if (document.querySelector('.notion-export')) return;
  const tr = (cn:string,en:string) => zh ? cn : en;
  const request = {sessionId,fingerprint,revision};
  const modal=document.createElement('dialog');
  modal.className='notion-export';
  modal.setAttribute('aria-labelledby','notion-title');
  modal.innerHTML=`<h2 id="notion-title">${tr('导出纪要到 Notion','Export notes to Notion')}</h2>
    <p>${tr('在目标页放一个仅含 OpenGlance 的普通段落。首次写入后，此段落专用于本场纪要，后续更新会替换其全部内容。','Add a plain paragraph containing only OpenGlance to the destination page. This meeting will use that paragraph exclusively. Updates replace its entire contents.')}</p>
    <label>${tr('目标段落链接 · 从段落菜单复制链接','Destination · Copy link from the paragraph menu')}<input class="input" id="export-page" autocomplete="off" spellcheck="false" placeholder="https://www.notion.so/…#…"></label>
    <label>${tr('单次写入令牌 · 需读取和更新内容权限，不保存','One-time token · Read and update content access, never saved')}
      <input class="input" id="export-token" type="password" autocomplete="off" spellcheck="false" maxlength="512"></label>
    <strong>${tr('将发送的完整正文','Exact text to send')}</strong>
    <pre></pre>
    <small>${tr('请检查敏感信息。仅发送以上文字，不附带录音、原始转写或追问。需要修改时请先返回编辑纪要。','Check for private information. Only this text is sent, without audio, transcripts or follow-up Q&A. Close to edit the saved notes first.')}</small>
    <label class="grant"><input type="checkbox" disabled><span></span></label>
    <p role="status" aria-live="polite"></p>
    <div class="review-tools"><button class="btn" id="export-cancel">${tr('关闭','Close')}</button>
      <button class="btn btn-primary" disabled id="export-send">${tr('导出到 Notion','Export to Notion')}</button></div>`;
  const page=modal.querySelector<HTMLInputElement>('#export-page')!;
  const token=modal.querySelector<HTMLInputElement>('#export-token')!;
  const confirm=modal.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  const status=modal.querySelector<HTMLElement>('[role=status]')!;
  const close=modal.querySelector<HTMLButtonElement>('#export-cancel')!;
  const send=modal.querySelector<HTMLButtonElement>('#export-send')!;
  const label=modal.querySelector<HTMLElement>('.grant span')!;
  const errors:Record<string,string>={
    stale:tr('纪要已变更，请重新打开。','Notes changed. Reopen the meeting.'),
    disabled:tr('已关闭纪要保存，无法导出。','Saving notes is disabled.'),
    target:tr('请检查原段落，必须是页面下的独立普通段落。','Check the original link. Use a dedicated plain paragraph directly on the page.'),
    permission:tr('请核对页面 ID 和令牌的读取、更新权限。','Check the page ID and read/update access.'),
    network:tr('未确认写入结果。请核对原页面，再重试此段落。','Write unconfirmed. Check the page before retrying this paragraph.'),
  };
  let text='', busy=false, done=false;
  function sync(){
    const dest=destination(page.value);
    confirm.disabled=busy || done || !text || !dest || token.value.trim().length<10;
    label.textContent=tr('我已核对正文，仅本次允许更新页面及段落 ','I reviewed this text. Allow one update to page and paragraph ')+(dest?dest.page+' #'+dest.block:'…');
    send.disabled=confirm.disabled || !confirm.checked;
    page.disabled=token.disabled=busy || done;
    close.disabled=busy;
  }
  page.oninput=token.oninput=()=>{confirm.checked=false;sync();};
  confirm.onchange=sync;
  modal.oncancel=e=>{if(busy)e.preventDefault();};
  close.onclick=()=>modal.close();
  modal.onclose=()=>{token.value='';modal.remove();};
  send.onclick=async()=>{
    if(send.disabled || busy || !confirm.checked)return;
    const dest=destination(page.value);
    if(!dest)return;
    const write={...dest,token:token.value.trim(),confirmed:true,text};
    token.value='';confirm.checked=false;busy=true;sync();
    status.textContent=tr('正在核对并更新指定段落…','Checking and updating the paragraph…');
    try {
      await api.notionExport({...request,write});
      done=true;
      send.textContent=tr('已导出','Exported');
      status.textContent=tr('已核对，目标段落与预览一致。','Verified. The paragraph matches the preview.');
    } catch(error) {
      status.textContent=errors[String(error)] ?? errors.network;
      send.textContent=tr('重试本次更新','Retry this update');
    } finally {write.token='';busy=false;sync();}
  };
  document.body.append(modal);
  sync();
  modal.showModal();
  status.textContent=tr('正在本机整理预览…','Preparing a local preview…');
  try {
    text=await api.notionExport({...request,write:null});
    modal.querySelector('pre')!.textContent=text;
    status.textContent='';
    sync();
  } catch(error) {
    status.textContent=errors[String(error)] ?? tr('无法加载纪要，请重新打开。','Could not load the saved notes. Reopen the meeting.');
  }
}
