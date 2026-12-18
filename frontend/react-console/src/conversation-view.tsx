import {NativeSelect,NativeSelectOption} from './components/ui/native-select';import {Textarea} from './components/ui/textarea'
import {Button,Input} from './shadcn-controls'
import React,{useEffect,useRef,useState} from 'react'
import {readConversations,sendText,sendable,fetchFile,uploadFile,fileLimit,validName,type Entry,type Peer,type Attachment} from './conversation'
import {validToken} from './actions'
const csrf=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
export default function Conversation({notificationsOnly=false}:{notificationsOnly?:boolean}){
 const [entries,setEntries]=useState<Entry[]>([]),[peers,setPeers]=useState<Peer[]>([]),[hidden,setHidden]=useState(new Set<string>())
 const [selected,select]=useState(''),[body,setBody]=useState(''),[notice,setNotice]=useState(''),[readError,setReadError]=useState(false),[loading,setLoading]=useState(true),[busy,setBusy]=useState(false),[full,setFull]=useState(false),[tick,refresh]=useState(0)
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
 const paired=peers.filter(p=>p.paired)
 const target=paired.some(p=>p.id===selected)?selected:paired.length===1?paired[0].id:''
 const peerName=(id:string)=>{const i=peers.findIndex(p=>p.id===id);return i<0?'历史设备':peers[i].label||'设备 '+(i+1)}
 const shown=entries.filter(e=>(notificationsOnly?!e.out&&e.kind==="notification":!target||e.peer===target)&&(e.kind!=='notification'||!hidden.has(e.app)))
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
  if(!validName(file.name)||file.size<1||file.size>fileLimit){setNotice('请选择文件名有效且不超过 2 MiB 的非空附件。');return}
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

 return <article aria-label={notificationsOnly?"历史通知列表":"设备对话"} className="mt-4 max-w-2xl rounded-2xl border border-wd-line bg-wd-card p-4">
  <div className="mb-3 flex items-center justify-between gap-3"><h2 className="text-lg font-semibold">{notificationsOnly?"收到的通知":"设备对话"}</h2><Button htmlType="button" className="min-h-11 shrink-0 underline" onClick={()=>refresh(x=>x+1)}>{notificationsOnly?"刷新通知":"刷新对话"}</Button></div>
  {loading&&<p role="status">正在读取对话</p>}
  {readError&&<p role="alert">暂时无法读取对话，已清除页面上的旧记录。</p>}
  {!notificationsOnly&&paired.length>0&&<form className="grid gap-2" onSubmit={submit}>
   <label className="grid gap-1">发送到<NativeSelect className="wd-native-action min-h-11 rounded-lg border border-wd-line bg-wd-card px-2" value={target} disabled={busy} onChange={e=>select(e.target.value)}><NativeSelectOption value="">选择设备</NativeSelectOption>{paired.map(p=><NativeSelectOption key={p.id} value={p.id}>{peerName(p.id)}</NativeSelectOption>)}</NativeSelect></label>
   <label className="grid gap-1">消息<Textarea rows={2} className="min-w-0 rounded-lg border border-wd-line bg-wd-card p-2" value={body} disabled={busy} onChange={e=>setBody(e.target.value)} /></label>
   <Button htmlType="submit" className="wd-native-action min-h-11 justify-self-start rounded-lg border border-wd-line px-4 disabled:opacity-50" disabled={busy||!target||!sendable(body)||!validToken(csrf())}>{busy?'发送中':'发送消息'}</Button>
   <div className="grid gap-2 border-t border-wd-line pt-2">
    <label className="grid gap-1">选择附件（最多 2 MiB）<Input ref={fileInput} className="min-w-0 max-w-full py-2" type="file" disabled={busy} onChange={e=>{setFile(e.target.files?.[0]);fileRetry.current=null}} /></label>
    <Button htmlType="button" className="wd-native-action min-h-11 justify-self-start rounded-lg border border-wd-line px-4 disabled:opacity-50" disabled={busy||!target||!file||!validToken(csrf())} onClick={()=>void sendAttachment()}>发送附件</Button>
   </div>

  </form>}
  {notice&&<p role="status" className="my-2">{notice}</p>}
  {full&&<p className="my-2">还有记录，可刷新继续读取。</p>}
  {!loading&&!readError&&!shown.length&&<p className="mt-3">暂无可见记录</p>}
  <ol className="mt-3 grid max-h-[32rem] gap-2 overflow-y-auto" aria-label={notificationsOnly?"通知记录":"对话记录"}>
   {[...shown].reverse().map(e=><li key={e.seq} className="min-w-0 rounded-lg border border-wd-line p-2">
    <p className="break-words text-sm">{e.out?'Big → '+peerName(e.peer):peerName(e.peer)+' → Big'} · {e.kind==='notification'?(e.app||'通知'):e.kind==='attachment'?'附件':'消息'} · <time>{new Date(e.at*1000).toLocaleString('zh-CN')}</time></p>
    <p className="whitespace-pre-wrap break-words">{e.body}</p>
    {e.attachment&&<Button htmlType="button" className="min-h-11 underline disabled:opacity-50" disabled={downloading} onClick={()=>void download(e.attachment!)}>下载附件</Button>}
   </li>)}
  </ol>
 </article>
}