import React,{useEffect,useRef,useState} from 'react'
import {record} from './status'
import DeviceFiles from './device-files-view'
const devices=[['flip','Flip 2'],['tv','雷鸟电视'],['zte','中兴手机']] as const
type Id=typeof devices[number][0]
type Result={online:boolean;android?:string;virtualAvailable?:boolean}
function parse(x:unknown):Result{
 if(!record(x)||typeof x.online!=='boolean')throw new Error('设备状态格式无效')
 return {online:x.online,android:typeof x.android==='string'?x.android.slice(0,24):undefined,virtualAvailable:typeof x.virtualAvailable==='boolean'?x.virtualAvailable:undefined}
}
export default function Devices(){
 const active=useRef(new Map<Id,AbortController>())
 const [states,setStates]=useState<Partial<Record<Id,{loading?:boolean;result?:Result;error?:string}>>>({})
 useEffect(()=>{const cls=active.current;return()=>{for(const c of cls.values())c.abort();cls.clear()}},[])
 async function refresh(id:Id){
  if(active.current.has(id))return
  const c=new AbortController();active.current.set(id,c);setStates(s=>({...s,[id]:{loading:true}}))
  try{
   const r=await fetch('/api/'+id+'/status',{credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([c.signal,AbortSignal.timeout(7000)])})
   if(!r.ok)throw Error('设备状态未确认（HTTP '+r.status+'）')
   const result=parse(await r.json());if(!c.signal.aborted)setStates(s=>({...s,[id]:{result}}))
  }catch(e){if(!c.signal.aborted)setStates(s=>({...s,[id]:{error:e instanceof Error?e.message:'设备状态未确认'}}))}
  finally{if(active.current.get(id)===c)active.current.delete(id)}
 }
 return <section><h1 className="mb-3 text-3xl font-semibold">设备管理</h1><p className="mb-4">点击检查才读取设备状态，不自动取画面，也不接管主屏。</p>
 <div className="grid gap-3 md:grid-cols-3">{devices.map(([id,label])=>{
  const state=states[id],r=state?.result
  return <article key={id} className="rounded-2xl border border-wd-line bg-wd-card p-4"><h2 className="mb-2 text-lg font-semibold">{label}</h2>
   <p role="status">{state?.loading?'正在检查…':state?.error??(r?r.online?'ADB 已连接':'ADB 未连接':'尚未检查')}</p>
   {r?.android&&<p>Android {r.android}</p>}{id==='flip'&&r?.virtualAvailable!==undefined&&<p>{r.virtualAvailable?'已配置 Agent-VScreen':'未检测到 Agent-VScreen 配置'}</p>}
   <button className="mt-2 min-h-11 rounded-lg border border-wd-line px-3 disabled:opacity-50" disabled={state?.loading} onClick={()=>void refresh(id)}>检查 {label}</button><DeviceFiles id={id} label={label}/>
  </article>})}</div></section>
}
