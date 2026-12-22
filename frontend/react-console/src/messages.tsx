import React,{useEffect,useRef,useState} from 'react'
import {banners} from './banners'
import {Alert,Button,Space,Switch} from './shadcn-controls'
import Conversation from './conversation-view'
import {validToken} from './actions'
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
export function WindowsBannerSetting({compact=false}:{compact?:boolean}){
 const [enabled,setEnabled]=useState<boolean>(),[busy,setBusy]=useState(false),[msg,setMsg]=useState(''),[epoch,reload]=useState(0)
 const pending=useRef<AbortController|null>(null)
 useEffect(()=>()=>{
  pending.current?.abort();pending.current=null
 },[])
 useEffect(()=>{
  const c=new AbortController();setMsg('');setEnabled(undefined)
  banners(AbortSignal.any([c.signal,AbortSignal.timeout(6500)]))
  .then(v=>{if(!c.signal.aborted)setEnabled(v)},()=>{if(!c.signal.aborted)setMsg('暂时无法读取 Windows 弹窗设置')})
  return()=>c.abort()
 },[epoch])
 async function change(v:boolean){
  if(pending.current||enabled===undefined)return
  const c=new AbortController();pending.current=c;setBusy(true);setMsg('')
  try{
   const result=await banners(AbortSignal.any([c.signal,AbortSignal.timeout(6500)]),fetch,{enabled:v,csrf:token()})
   if(!c.signal.aborted){setEnabled(result);setMsg(result?'已开启 Windows 通知弹窗。':'已关闭弹窗；手机通知仍会接收并保存。')}
  }catch{
   if(!c.signal.aborted){setEnabled(undefined);setMsg('操作未确认。请刷新设置查看，未自动重试。')}
  }finally{if(pending.current===c){pending.current=null;if(!c.signal.aborted)setBusy(false)}}
 }
 return (<section className={compact?"mt-3 border-t border-wd-line pt-3":"max-w-2xl rounded-2xl border border-wd-line bg-wd-card p-4"} aria-busy={busy} aria-label="Windows 通知弹窗设置">
 {!compact&&<h2 className="mb-2 text-lg font-semibold">Big 的 Windows 通知弹窗</h2>}
 <p className="mb-3">只控制是否弹出 Windows 系统通知。关闭后，手机通知仍会接收并保存。</p>
 {enabled!==undefined&&<Space size="small"><Switch aria-label="显示 Windows 弹窗" checked={enabled} loading={busy} disabled={!validToken(token())} onChange={v=>void change(v)}/><span>显示 Windows 弹窗</span></Space>}
 <Button type="link" disabled={busy} onClick={()=>reload(i=>i+1)}>刷新设置</Button>
 {msg&&<Alert className="mt-2" message={msg} type="info"/>}
 </section>)
}

export default function Messages({history=false,embedded=false}:{history?:boolean;embedded?:boolean}){
 return <section><h1 className="mb-3 text-3xl font-semibold">{history?'历史通知':embedded?'互通对话':'消息中心'}</h1>
 {!history&&!embedded&&<WindowsBannerSetting/>}<Conversation notificationsOnly={history}/></section>
}