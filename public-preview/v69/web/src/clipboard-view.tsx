import React,{useEffect,useRef,useState} from 'react'
import {clipboardLink,peers} from './clipboard-api.ts'
import {Button} from './shadcn-controls'

export default function ClipboardView(){
 const [ids,list]=useState<string[]>([]),[id,select]=useState(''),[note,status]=useState('')
 const [on,enable]=useState(false),[ready,setReady]=useState(false),[busy,working]=useState(false)
 const link=useRef<ReturnType<typeof clipboardLink>|null>(null)
 const active=useRef<AbortController|null>(null)
 function clear(){
  active.current?.abort();active.current=null
  const old=link.current;link.current=null
  enable(false);setReady(false);working(false)
  if(old)void old.sync(AbortSignal.timeout(5000),false).then(()=>{
   if(!link.current)status('已关闭')
  }).catch(()=>{if(!link.current)status('本页已停止，远端关闭未确认')})
 }
 async function run(action:(signal:AbortSignal)=>Promise<void>){
  if(active.current)return
  const c=new AbortController();active.current=c;working(true)
  try{await action(AbortSignal.any([c.signal,AbortSignal.timeout(15000)]))}
  catch{if(!c.signal.aborted){clear();status('未完成，请检查设备授权和浏览器剪贴板权限')}}
  finally{if(active.current===c){active.current=null;working(false)}}
 }
 async function refresh(signal:AbortSignal,start?:boolean){
  const current=link.current!
  const ok=await current.sync(signal,start)
  if(current!==link.current)return
  enable(true);setReady(ok)
  if(!ok||start)status(ok?'双方已开启':'等待所选设备开启')
 }
 useEffect(()=>{
  const hide=()=>{if(document.hidden)clear()}
  document.addEventListener('visibilitychange',hide)
  return ()=>{document.removeEventListener('visibilitychange',hide);clear()}
 },[])
 useEffect(()=>{
  if(!on)return
  const timer=setInterval(()=>void run(s=>refresh(s)),5000)
  return ()=>clearInterval(timer)
 },[on])
 const local=['127.0.0.1','localhost','[::1]'].includes(window.location.hostname)
 if(!local)return <section className="wd-tool-group space-y-3" aria-label="剪贴板"><h3>剪贴板</h3><p className="text-sm text-muted-foreground">为保护系统剪贴板，请在 Big 本机打开控制台操作；远程网页无法开启同步。</p></section>
 return <section className="wd-tool-group space-y-3" aria-label="剪贴板">
  <h3>剪贴板</h3>
  <p className="text-sm text-muted-foreground">选择配对设备，双方开启后按需发送或接收文本、PNG 图片。切到后台即停止。</p>
  <div className="flex flex-wrap items-center gap-2">
   <Button disabled={busy||on} onClick={()=>void run(async s=>{select('');const p=await peers(s);list(p);status(p.length?'请选择设备':'暂无已配对设备')})}>查看设备</Button>
   <select className="min-h-11 max-w-full rounded-md border bg-background px-2" aria-label="剪贴板目标设备" disabled={on||busy} value={id} onChange={e=>select(e.target.value)}>
    <option value="">选择设备</option>{ids.map(x=><option key={x}>{x}</option>)}
   </select>
   {on?<Button onClick={clear}>关闭同步</Button>:<Button disabled={!id||busy} onClick={()=>void run(async s=>{
    link.current=clipboardLink(id,document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'')
    await refresh(s,true)
   })}>开启同步</Button>}
  </div>
  {ready&&<div className="flex flex-wrap gap-2">
   <Button disabled={busy} onClick={()=>void run(async s=>{
    const current=link.current!
    const [item]=await navigator.clipboard.read()
    const blob=await item.getType(item.types.includes('image/png')?'image/png':'text/plain')
    s.throwIfAborted()
    status(await current.send(s,blob)?'已发送':'已跳过回传')
   })}>发送当前剪贴板</Button>
   <Button disabled={busy} onClick={()=>void run(async s=>{
    const copied=await link.current!.receive(s,blob=>navigator.clipboard.write([new ClipboardItem({[blob.type]:blob})]))
    status(copied?'已复制到本机':'没有新内容')
   })}>接收并复制</Button>
  </div>}
  <p role="status">{note}</p>
 </section>
}
