/// <reference types="vite/client" />
import {Textarea} from './components/ui/textarea'
import {Button,Input,Modal} from './shadcn-controls'
import React,{useEffect,useRef,useState} from 'react'
import {readConversations,flip2Conversation,sendText,sendable,fetchFile,uploadFile,fileLimit,validName,type Entry,type Peer,type Attachment} from './conversation'
import {validToken} from './actions'
import {emptyNoticeFilters,noticeAt,noticeRange,noticeType,selectNotices,noticeGroups,type NoticeGroup} from './notice-filters'
import {emptyMessageSearch,isMessageSearch,latestMessage,matchingMessages,messageRange} from './message-navigation'
const csrf=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
export default function Conversation({notificationsOnly=false}:{notificationsOnly?:boolean}){
 const [entries,setEntries]=useState<Entry[]>([]),[peers,setPeers]=useState<Peer[]>([]),[hidden,setHidden]=useState(new Set<string>())
 const [body,setBody]=useState(''),[notice,setNotice]=useState(''),[readError,setReadError]=useState(false),[loading,setLoading]=useState(true),[busy,setBusy]=useState(false),[full,setFull]=useState(false),[tick,refresh]=useState(0)
 const [file,setFile]=useState<File>(),[downloading,setDownloading]=useState(false)
 const fileInput=useRef<HTMLInputElement|null>(null),fileRetry=useRef<{peer:string;file:File;id:string}|null>(null),downloadAbort=useRef<AbortController|null>(null)
 const cursor=useRef(0), write=useRef<AbortController|null>(null), retry=useRef<{peer:string;body:string;id:string}|null>(null)
 useEffect(()=>{
  const c=new AbortController();let running=false
  async function load(){
   if(document.hidden||running||c.signal.aborted)return
   running=true
   try{
    const p=await readConversations(cursor.current,AbortSignal.any([c.signal,AbortSignal.timeout(8000)]))
    if(c.signal.aborted)return
    cursor.current=p.next;setPeers(p.peers);setHidden(p.hidden);setFull(p.full);setReadError(false)
    setEntries(old=>[...old,...p.entries].slice(-500))
   }catch{if(!c.signal.aborted){cursor.current=0;setEntries([]);setPeers([]);setReadError(true)}}
   finally{running=false;if(!c.signal.aborted)setLoading(false)}
  }
  void load()
  const timer=window.setInterval(load,15000)
  document.addEventListener('visibilitychange',load)
  return()=>{c.abort();window.clearInterval(timer);document.removeEventListener('visibilitychange',load)}
 },[tick])
 useEffect(()=>()=>{write.current?.abort();downloadAbort.current?.abort()},[])
 const locked=import.meta.env.VITE_WD_FLIP2_PEER_ID
 const legacy=import.meta.env.VITE_WD_FLIP2_LEGACY_PEER_ID
 const [selected,setSelected]=useState('')
 const [switchTo,setSwitchTo]=useState<string>()
 const available=peers.filter(p=>p.paired&&p.id!==legacy)
 const flip=flip2Conversation(peers,entries,hidden,locked||selected,locked?legacy:undefined)
 function changePeer(id:string){
  if(locked||write.current||downloadAbort.current||id===selected)return
  if(id&&!available.some(p=>p.id===id))return
  retry.current=null;fileRetry.current=null
  setBody('');setFile(undefined)
  if(fileInput.current)fileInput.current.value=''
  setSelected(id);setNotice('');setSwitchTo(undefined);setMessageSearch(emptyMessageSearch);setFocusedMessage(undefined)
 }
 useEffect(()=>{
  if(!locked&&selected&&!loading&&!readError&&!available.some(p=>p.id===selected)){
   setSelected('');setSwitchTo(undefined);setBody('');setFile(undefined)
   retry.current=null;fileRetry.current=null
   setNotice('原设备已取消配对，草稿和待发附件已清除。请重新选择。')
  }
 },[peers,selected,locked,loading,readError])
 const target=flip.target
 const peerName=(id:string)=>{const i=peers.findIndex(p=>p.id===id);return i<0?'历史设备':peers[i].label||'设备 '+(i+1)}
 const [filters,setFilters]=useState(emptyNoticeFilters)
 const [groupMode,setGroupMode]=useState<NoticeGroup>("date"),[showNoticeBody,setShowNoticeBody]=useState(true)
 const received=notificationsOnly?selectNotices(entries,hidden,emptyNoticeFilters):[]
 const noticeApps=[...new Set(received.map(e=>e.app).filter(Boolean))].sort((a,b)=>a.localeCompare(b,'zh-CN'))
 const noticeTypes=[...new Set(received.map(noticeType))].sort((a,b)=>a.localeCompare(b,'zh-CN'))
 const noticePeers=[...new Set(received.map(e=>e.peer).filter(Boolean))]
 const shown=notificationsOnly?selectNotices(entries,hidden,filters):flip.shown
 const [messageSearch,setMessageSearch]=useState(emptyMessageSearch)
 const [searchOpen,setSearchOpen]=useState(false)
 const [focusedMessage,setFocusedMessage]=useState<number>()
 const messageList=useRef<HTMLOListElement|null>(null)
 const matches=searchOpen&&isMessageSearch(messageSearch)?matchingMessages(flip.shown,messageSearch):[]
 function jumpTo(seq:number|undefined){
  if(seq===undefined)return
  const list=messageList.current, row=list?.querySelector<HTMLElement>('[data-seq="'+seq+'"]')
  if(!list||!row)return
  setFocusedMessage(seq)
  list.scrollTo({top:Math.max(0,row.offsetTop-(list.clientHeight-row.offsetHeight)/2),behavior:window.matchMedia('(prefers-reduced-motion: reduce)').matches?'auto':'smooth'})
  row.focus({preventScroll:true})
 }
 async function submit(e:React.FormEvent){
  e.preventDefault()
  if(!target||!sendable(body)||!validToken(csrf())||write.current)return
  const value=body.trim()
  const id=retry.current?.peer===target&&retry.current.body===value?retry.current.id:crypto.randomUUID()
  retry.current={peer:target,body:value,id}
  const c=new AbortController();write.current=c;setBusy(true);setNotice('')
  try{
   await sendText(target,id,value,csrf(),AbortSignal.any([c.signal,AbortSignal.timeout(8000)]))
   if(!c.signal.aborted){retry.current=null;setBody('');setNotice('Big 已保存并排队，未确认手机已收到。');refresh(x=>x+1)}
  }catch{if(!c.signal.aborted){setNotice('发送结果未确认，已保留原文。手动重试同一条不会重复入队。');refresh(x=>x+1)}}
  finally{if(write.current===c){write.current=null;if(!c.signal.aborted)setBusy(false)}}
 }
 async function sendAttachment(){
  if(!file||!target||!validToken(csrf())||write.current)return
  if(!validName(file.name)||file.size<1||file.size>fileLimit){setNotice('请选择文件名有效且不超过 8 MiB 的非空附件。');return}
  const id=fileRetry.current?.peer===target&&fileRetry.current.file===file?fileRetry.current.id:crypto.randomUUID()
  fileRetry.current={peer:target,file,id}
  const c=new AbortController();write.current=c;setBusy(true);setNotice('')
  try{
   await uploadFile(target,id,file,csrf(),AbortSignal.any([c.signal,AbortSignal.timeout(12000)]))
   if(!c.signal.aborted){fileRetry.current=null;setFile(undefined);if(fileInput.current)fileInput.current.value='';setNotice('附件已排队，未确认手机已收到。');refresh(x=>x+1)}
  }catch{if(!c.signal.aborted){setNotice('附件发送结果未确认，已保留选择，可手动重试。');refresh(x=>x+1)}}
  finally{if(write.current===c){write.current=null;if(!c.signal.aborted)setBusy(false)}}
 }
 async function download(meta:Attachment){
  if(downloadAbort.current)return
  const c=new AbortController();downloadAbort.current=c;setDownloading(true);setNotice('')
  try{
   const blob=await fetchFile(meta,AbortSignal.any([c.signal,AbortSignal.timeout(12000)]))
   if(!c.signal.aborted){
    const href=URL.createObjectURL(blob),a=document.createElement('a')
    a.href=href;a.download=meta.name;document.body.append(a);a.click();a.remove()
    window.setTimeout(()=>URL.revokeObjectURL(href),30000)
    setNotice('附件校验通过，已交给浏览器保存。')
   }
  }catch{if(!c.signal.aborted)setNotice('附件未保存：无法下载或文件校验不一致。')}
  finally{if(downloadAbort.current===c){downloadAbort.current=null;if(!c.signal.aborted)setDownloading(false)}}
 }

 const title=notificationsOnly?'收到的通知':locked?'Flip 2 对话':'设备对话'
 const recipient=locked?'Flip 2':peerName(target)
 return <article aria-label={notificationsOnly?"历史通知列表":title} className="mt-4 max-w-2xl rounded-2xl border border-wd-line bg-wd-card p-4">
  <div className="mb-3 flex items-center justify-between gap-3"><h2 className="text-lg font-semibold">{title}</h2><Button htmlType="button" className="min-h-11 shrink-0 underline" onClick={()=>refresh(x=>x+1)}>{notificationsOnly?"刷新通知":"刷新对话"}</Button></div>
  {loading&&<p role="status">正在读取对话</p>}
  {readError&&<p role="alert">暂时无法读取对话，已清除页面上的旧记录。</p>}
  {notificationsOnly&&<fieldset className="mb-3 grid gap-2 rounded-xl border border-wd-line p-3 sm:grid-cols-2">
    <legend className="px-1 text-sm font-semibold">筛选已加载的通知</legend>
    <label className="grid gap-1">应用<select aria-label="应用" className="min-h-11 rounded-lg border bg-card px-2" value={filters.app} onChange={e=>setFilters({...filters,app:e.target.value})}><option value="">全部应用</option>{noticeApps.map(a=><option key={a} value={a}>{a}</option>)}</select></label>
    <label className="grid gap-1">设备<select aria-label="设备" className="min-h-11 rounded-lg border bg-card px-2" value={filters.peer} onChange={e=>setFilters({...filters,peer:e.target.value})}><option value="">全部设备</option>{noticePeers.map(p=><option key={p} value={p}>{peerName(p)}</option>)}</select></label>
    <label className="grid gap-1">分组<select aria-label="通知分组" className="min-h-11 rounded-lg border bg-card px-2" value={groupMode} onChange={e=>{const g=e.target.value;if(g==="none"||g==="date"||g==="app"||g==="type")setGroupMode(g)}}><option value="date">按日期</option><option value="app">按应用</option><option value="type">按类型</option><option value="none">不分组</option></select></label>
    <label className="flex min-h-11 items-center gap-2"><input type="checkbox" checked={showNoticeBody} onChange={e=>setShowNoticeBody(e.target.checked)}/> 在列表显示正文</label>
    <label className="grid gap-1">通知类型<select aria-label="通知类型" className="min-h-11 rounded-lg border bg-card px-2" value={filters.type} onChange={e=>setFilters({...filters,type:e.target.value})}><option value="">全部类型</option>{noticeTypes.map(t=><option key={t} value={t}>{t}</option>)}</select></label>
    <label className="grid gap-1">通知状态<select aria-label="通知状态" className="min-h-11 rounded-lg border bg-card px-2" value={filters.state} onChange={e=>setFilters({...filters,state:e.target.value})}><option value="">全部状态</option><option>实时</option><option>常驻</option><option>前台服务</option></select></label>

    <label className="grid gap-1">开始日期<Input type="date" value={filters.from} onChange={e=>setFilters({...filters,from:e.target.value})}/></label>
    <label className="grid gap-1">结束日期（含当天）<Input type="date" value={filters.to} onChange={e=>setFilters({...filters,to:e.target.value})}/></label>
    <label className="grid gap-1">关键词<Input maxLength={80} type="search" placeholder="搜索应用、标题、正文" value={filters.q} onChange={e=>setFilters({...filters,q:e.target.value})}/></label>
    <label className="grid gap-1">排序<select className="min-h-11 rounded-lg border bg-card px-2" value={filters.order} onChange={e=>setFilters({...filters,order:e.target.value==='oldest'?'oldest':'newest'})}><option value="newest">最新在前</option><option value="oldest">最早在前</option></select></label>
    <p role="status" className="self-center text-sm">{noticeRange(filters)?`${shown.length} 条匹配`:'结束日期不能早于开始日期'}</p>
    <Button htmlType="button" className="min-h-11 justify-self-start" onClick={()=>setFilters(emptyNoticeFilters)}>重置筛选</Button>
  </fieldset>}

  {!notificationsOnly&&!loading&&!readError&&!locked&&<label className="mb-4 grid min-w-0 gap-2">
    选择已配对设备
    <select className="min-h-11 w-full min-w-0 rounded-lg border bg-card px-2" aria-label="选择已配对设备"
      value={selected} disabled={busy||downloading||!available.length}
      onChange={e=>body||file?setSwitchTo(e.target.value):changePeer(e.target.value)}>
      <option value="">{available.length?'请选择接收设备':'暂无可用的已配对设备'}</option>
      {available.map(p=><option key={p.id} value={p.id}>{peerName(p.id)} · {p.id}</option>)}
    </select>
  </label>}
  {switchTo!==undefined&&<Modal open title="切换接收设备？" onCancel={()=>setSwitchTo(undefined)}
    footer={<><Button onClick={()=>setSwitchTo(undefined)}>保留草稿</Button><Button danger onClick={()=>changePeer(switchTo)}>清除并切换</Button></>}>
    <p>当前草稿、待发附件和重试记录将被清除，不会发送给其他设备。</p>
  </Modal>}
  {!notificationsOnly&&!loading&&!readError&&locked&&!target&&<p role="status">Flip 2 尚未配对，暂时无法发送。</p>}
  {!notificationsOnly&&!loading&&!readError&&<div className="mb-3 rounded-xl border border-wd-line p-3">
   <div className="flex flex-wrap items-center gap-2">
    <Button htmlType="button" className="min-h-11" aria-expanded={searchOpen} onClick={()=>setSearchOpen(v=>!v)}>{searchOpen?'收起消息搜索':'搜索消息'}</Button>
    <Button htmlType="button" className="min-h-11" disabled={latestMessage(flip.shown)===undefined} onClick={()=>jumpTo(latestMessage(flip.shown))}>回到最新消息</Button>
   </div>
   {searchOpen&&<div className="mt-2 grid gap-2">
    <label className="grid gap-1">关键词<Input type="search" value={messageSearch.q} maxLength={100} placeholder="搜索正文或文件名" onChange={e=>setMessageSearch({...messageSearch,q:e.target.value})}/></label>
    <div className="grid gap-2 sm:grid-cols-3">
     <label className="grid gap-1">消息类型<select className="min-h-11 rounded-lg border bg-card px-2" value={messageSearch.kind} onChange={e=>{const kind=e.target.value;if(kind==='all'||kind==='images'||kind==='files'||kind==='text')setMessageSearch({...messageSearch,kind})}}><option value="all">全部消息</option><option value="images">图片</option><option value="files">文件</option><option value="text">文字</option></select></label>
     <label className="grid gap-1">开始日期<Input type="date" value={messageSearch.from} onChange={e=>setMessageSearch({...messageSearch,from:e.target.value})}/></label>
     <label className="grid gap-1">结束日期<Input type="date" value={messageSearch.to} onChange={e=>setMessageSearch({...messageSearch,to:e.target.value})}/></label>
    </div>
    {isMessageSearch(messageSearch)&&<p role="status" className="text-sm">{messageRange(messageSearch)?`已加载记录：${matches.length} 条匹配`:'日期范围无效'}</p>}
    {matches.length>0&&<ol aria-label="搜索结果" className="grid max-h-56 gap-2 overflow-y-auto">
     {matches.map(e=><li key={e.seq} className="flex min-w-0 items-center justify-between gap-2 border-b border-wd-line py-1">
      <div className="min-w-0"><p className="truncate">{e.attachment?.name??e.body}</p><time className="text-xs">{new Date(e.at*1000).toLocaleString('zh-CN')}</time></div>
      <Button htmlType="button" className="min-h-11 shrink-0" onClick={()=>jumpTo(e.seq)}>定位原消息</Button>
     </li>)}
    </ol>}
   </div>}
  </div>}

  {!notificationsOnly&&target&&<form className="grid gap-2" onSubmit={submit}>
   <label className="grid gap-1">消息<Textarea rows={2} className="min-w-0 rounded-lg border border-wd-line bg-wd-card p-2" value={body} disabled={busy} onChange={e=>setBody(e.target.value)} /></label>
   <Button htmlType="submit" className="wd-native-action min-h-11 justify-self-start rounded-lg border border-wd-line px-4 disabled:opacity-50" disabled={busy||!target||!sendable(body)||!validToken(csrf())}>{busy?'发送中':'发送消息'}</Button>
   <div className="grid gap-2 border-t border-wd-line pt-2">
    <label className="grid gap-1">选择附件（最多 8 MiB）<Input ref={fileInput} className="min-w-0 max-w-full py-2" type="file" disabled={busy} onChange={e=>{setFile(e.target.files?.[0]);fileRetry.current=null}} /></label>
    <Button htmlType="button" className="wd-native-action min-h-11 justify-self-start rounded-lg border border-wd-line px-4 disabled:opacity-50" disabled={busy||!target||!file||!validToken(csrf())} onClick={()=>void sendAttachment()}>发送附件</Button>
   </div>

  </form>}
  {notice&&<p role="status" className="my-2">{notice}</p>}
  {full&&<p className="my-2">还有记录，可刷新继续读取。</p>}
  {!loading&&!readError&&(notificationsOnly||locked||target)&&!shown.length&&<p className="mt-3">暂无可见记录</p>}
  <ol ref={messageList} className="relative mt-3 grid max-h-[32rem] gap-2 overflow-y-auto" aria-label={notificationsOnly?"通知记录":"对话记录"}>
   {(notificationsOnly?noticeGroups(shown,groupMode):[{label:"",rows:shown}]).map(group=><React.Fragment key={group.label}>{group.label&&<li className="sticky top-0 rounded-md bg-wd-card px-2 py-1 text-sm font-semibold">{group.label} · {group.rows.length} 条</li>}{group.rows.map(e=><li key={e.seq} data-seq={e.seq} tabIndex={notificationsOnly?undefined:-1} className={`min-w-0 rounded-lg border border-wd-line p-2 ${focusedMessage===e.seq&&!notificationsOnly?"ring-2 ring-wd-line":""}`}>
    {notificationsOnly?<><p className="break-words text-sm font-semibold"><span aria-hidden="true">🔔 </span>{e.app||'未知应用'} · {peerName(e.peer)}</p>
    <dl className="grid gap-1 text-sm">
      <div><dt className="inline font-medium">类型：</dt><dd className="inline">{e.notificationType||"未提供"}</dd></div>
      <div><dt className="inline font-medium">时间：</dt><dd className="inline"><time dateTime={new Date(noticeAt(e)*1000).toISOString()}>{new Date(noticeAt(e)*1000).toLocaleString('zh-CN')}</time>{e.publishedAt===undefined?'（Big 接收）':''}</dd></div>
      <div><dt className="inline font-medium">标题：</dt><dd className="inline break-words">{e.title||'未提供'}</dd></div>
      {showNoticeBody||focusedMessage===e.seq?<div><dt className="inline font-medium">正文：</dt><dd className="inline whitespace-pre-wrap break-words">{e.body||'无正文'}</dd></div>:<div><dt className="inline font-medium">正文：</dt><dd className="inline"><Button htmlType="button" className="min-h-11" onClick={()=>setFocusedMessage(e.seq)}>查看正文</Button></dd></div>}
    </dl></>:<><p className="break-words text-sm">{e.out?'Big → '+recipient:recipient+' → Big'} · {e.kind==='notification'?(e.app||'通知'):e.kind==='attachment'?'附件':'消息'} · <time>{new Date(e.at*1000).toLocaleString('zh-CN')}</time></p><p className="whitespace-pre-wrap break-words">{e.body}</p></>}

    {e.attachment&&<Button htmlType="button" className="min-h-11 underline disabled:opacity-50" disabled={downloading} onClick={()=>void download(e.attachment!)}>下载附件</Button>}
   </li>)}</React.Fragment>)}
  </ol>
 </article>
}