/// <reference types="vite/client" />
import React,{useEffect,useRef,useState,lazy,Suspense} from 'react'
import {createRoot} from 'react-dom/client'
import {loadStatus,type Action,type Snapshot} from './status'
import {actionAllowed,submitAction,validToken} from './actions'
import './theme.css'
import MediaPane from './media'
import Devices from './devices'
import Messages,{WindowsBannerSetting} from './messages'
const Resources=lazy(()=>import('./resources'))

const labels:Record<Action,string>={start:'启动',stop:'停止',restart:'重启'}
const actions=Object.keys(labels) as Action[]
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
const pause=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms))

function App(){
 const [page,setPage]=useState<"services"|"media"|"resources"|"devices"|"messages"|"history">("services")
 const [data,setData]=useState<Snapshot>()
 const [error,setError]=useState('')
 const [refresh,setRefresh]=useState(0)
 const [pending,setPending]=useState<string>()
 const [receipt,setReceipt]=useState('')
 const [confirm,setConfirm]=useState<{id:string;name:string;action:Action}>()
 const actionRun=useRef<AbortController|null>(null)
 useEffect(()=>()=>actionRun.current?.abort(),[])
 useEffect(()=>{
  const stop=new AbortController(); let busy=false
  async function update(){
   if(busy||document.hidden||page!=="services")return
   busy=true
   try{const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)])); if(!stop.signal.aborted){setData(s);setError('')}}catch(e){if(!stop.signal.aborted){setData(undefined);setError(e instanceof Error?e.message:'无法读取服务状态')}}finally{busy=false}
  }
  void update(); const tick=setInterval(update,5000); document.addEventListener('visibilitychange',update)
  return()=>{stop.abort(); clearInterval(tick);document.removeEventListener('visibilitychange',update)}
 },[refresh,page])
 async function run(id:string,action:Action){
  if(actionRun.current)return
  const stop=new AbortController()
  actionRun.current=stop;setPending(id);setReceipt('');setConfirm(undefined)
  try{
   const at=await submitAction(id,action,token(),stop.signal)
   const deadline=Date.now()+150000
   while(Date.now()<deadline&&!stop.signal.aborted){
    await pause(1100)
    const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)]));setData(s)
    const o=s.operation
    if(!o||o.state==='working')continue
    if(o.id!==id||o.action!==action||o.at<at)throw new Error('未能确认本次操作；未自动重试')
    if(o.state==='done'){setReceipt(labels[action]+'已确认');return}
    if(o.state==='error')throw new Error(labels[action]+'未成功；请检查服务状态')
   }
   if(!stop.signal.aborted)throw new Error('等待确认超时；未自动重试')
  }catch(e){if(!stop.signal.aborted)setReceipt(e instanceof Error?e.message:'未能确认操作；未自动重试')}finally{
   if(actionRun.current===stop){actionRun.current=null;if(!stop.signal.aborted){setPending(undefined);setRefresh(i=>i+1)}}
  }
 }
 const canControl=validToken(token())
 return <><header className="flex items-center gap-4 border-b border-wd-line px-4 py-4 max-w-6xl mx-auto"><span>Watching Dot</span><small>React 迁移预览</small></header><main className="mx-auto max-w-6xl px-4 py-8"><nav aria-label="主导航" className="mb-5 flex flex-wrap gap-3 border-b border-wd-line"><button className="min-h-11 px-2" aria-current={page==="services"?"page":undefined} onClick={()=>setPage("services")}>服务</button><button className="min-h-11 px-2" aria-current={page==="media"?"page":undefined} disabled={!!pending} onClick={()=>setPage("media")}>录像与监控</button><button className="min-h-11 px-2" aria-current={page==="resources"?"page":undefined} disabled={!!pending} onClick={()=>setPage("resources")}>资源曲线</button><button className="min-h-11 px-2" aria-current={page==="devices"?"page":undefined} disabled={!!pending} onClick={()=>setPage("devices")}>设备管理</button><button className="min-h-11 px-2" aria-current={page==="messages"||page==="history"?"page":undefined} disabled={!!pending} onClick={()=>setPage("messages")}>消息中心</button></nav>{page==="messages"||page==="history"?<Messages key={page} history={page==="history"}/>:page==="media"?<MediaPane/>:page==="devices"?<Devices/>:page==="resources"?<Suspense fallback={<p role="status">Loading chart...</p>}><Resources/></Suspense>:<>
 <div className="flex items-center justify-between gap-4"><div><p>控制台</p><h1 className="mb-3 text-3xl font-semibold">服务总览</h1></div><button className="min-h-11 rounded-2xl border border-wd-line bg-wd-card px-4 py-2 focus-visible:outline-2 focus-visible:outline-offset-2" onClick={()=>setRefresh(v=>v+1)}>刷新状态</button></div>
 {receipt&&<p className="my-2" role="status">{receipt}</p>}
 {confirm&&<section className="my-3 rounded-2xl border border-wd-line bg-wd-card p-4" aria-label="确认服务操作"><p>确认{labels[confirm.action]}「{confirm.name}」？</p><button className="me-4 min-h-11 underline" onClick={()=>setConfirm(undefined)}>取消</button><button className="min-h-11 underline" onClick={()=>void run(confirm.id,confirm.action)}>确认{labels[confirm.action]}</button></section>}
 {error?<p role="alert">{error}</p>:!data?<p role="status">正在读取服务状态…</p>:<><p role="status">{data.services.length} 个服务 · 更新于 {new Date(data.at).toLocaleTimeString('zh-CN')}</p>
 <section className="mt-4 grid grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-3" aria-label="服务列表">{data.services.map(s=><article aria-busy={pending===s.id} className="rounded-2xl border border-wd-line bg-wd-card p-4" key={s.id}>
 <h2 className="mb-2 text-lg font-semibold">{s.id==="receiver"?"Big 通知接收":s.name}</h2><p className="font-semibold data-[state=healthy]:text-wd-ok" data-state={s.status}>{pending===s.id?'正在等待服务确认…':s.label}</p>{s.detail&&<p>{s.detail}</p>}
 {s.id==="receiver"&&<><WindowsBannerSetting compact/><button type="button" className="min-h-11 underline" disabled={!!pending} onClick={()=>setPage("history")}>查看历史通知</button></>}{canControl&&data.controls.includes(s.id)&&<div className="mt-2 flex flex-wrap gap-1" aria-label={s.name+'操作'}>{actions.map(a=><button key={a} className="min-h-11 rounded-lg px-3 underline focus-visible:outline-2 disabled:opacity-50" disabled={!!pending||!actionAllowed(data,s.id,a)} onClick={()=>a==='start'?void run(s.id,a):setConfirm({id:s.id,name:s.name,action:a})}>{labels[a]}</button>)}</div>}
 </article>)}</section></>}</>}</main></>
}
createRoot(document.getElementById('root')!).render(<App/>)
