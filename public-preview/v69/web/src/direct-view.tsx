import React,{useEffect,useRef,useState} from 'react'
import {directRequests,type Ticket} from './direct-api.ts'
import {Button} from './shadcn-controls'
export default function DirectView(){
 const [rows,setRows]=useState<Ticket[]>([]),[busy,setBusy]=useState(false),[note,status]=useState('')
 const active=useRef<AbortController|null>(null)
 useEffect(()=>()=>active.current?.abort(),[])
 async function run(t?:Ticket,allow=false){
  if(active.current)return
  const c=new AbortController(); active.current=c;setBusy(true);status('')
  try{
   const csrf=t?document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'':''
   const rows=await directRequests(AbortSignal.any([c.signal,AbortSignal.timeout(10000)]),t?{t,csrf,allow}:undefined)
   setRows(rows??[]);status(!rows?'当前服务尚未启用直传':rows.length?'':'暂无申请')
  }catch{if(!c.signal.aborted){setRows([]);status('未确认当前状态，请重新查看')}}
  finally{active.current=null;if(!c.signal.aborted)setBusy(false)}
 }
 return <section className="wd-tool-group" aria-label="文件直传">
 <Button disabled={busy} onClick={()=>void run()}>查看直传申请</Button>
 <span role="status">{note}</span>
 {rows.map(t=><article key={t.id} className="my-3 space-y-2 [overflow-wrap:anywhere]">
 <strong>{t.device} · {t.intent.upload?'发往 Big':'从 Big 接收'}</strong>
 <p>{t.intent.entries} 项 · {t.intent.bytes.toLocaleString()} B · {t.approved?'已授权':'等待确认'}</p>
 <details><summary>核对设备和清单</summary><p>证书 {t.intent.certificate}</p><p>清单 {t.intent.manifest}</p>
 {!t.approved&&<Button disabled={busy} onClick={()=>void run(t,true)}>允许本次</Button>}</details>
 <Button disabled={busy} onClick={()=>void run(t,false)}>{t.approved?'撤销':'拒绝'}</Button>
 </article>)}</section>
}