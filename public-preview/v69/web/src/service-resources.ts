import {consoleFetch} from './console-session.ts'
import {useEffect,useState} from 'react'
import {record} from './status.ts'
import {resourceFields,type Metric} from './resource-data.ts'
type Metrics=Partial<Record<Metric,number>>
type Current={at:number;processes:Record<string,Metrics>}
export function parseCurrent(raw:unknown):Current|undefined{
 if(!record(raw)||!record(raw.processes)||typeof raw.at!=='number'||!Number.isSafeInteger(raw.at))return
 const processes:Current['processes']={}
 for(const [k,v] of Object.entries(raw.processes)){
  if(!/^[a-z][a-z0-9-]{0,30}:(?:main|mux[1-4])$/.test(k)||!record(v))continue
  processes[k]=Object.fromEntries(resourceFields.flatMap(key=>{const n=v[key];return typeof n==='number'&&Number.isFinite(n)&&n>=0?[[key,n]]:[]}))
 }
 return {at:raw.at,processes}
}
export function serviceMetric(current:Current|undefined,metric:Metric,id:string,now=Date.now()){
 if(!current||now-current.at>30000||current.at-now>5000)return undefined
 const {processes}=current
 let keys=id==='webdav'?['webdav-c:main','webdav-d:main']:id==='receiver'?['wd-shared:main']:id==='obs-camera'?['relay:main','obs-camera:main']:[id+':main']
 if(id==='obs-desktop')keys=keys.concat(Object.keys(processes).filter(k=>/^obs-desktop:mux[1-4]$/.test(k)))
 const values=keys.map(k=>processes[k]?.[metric])
 if(values.some(v=>v===undefined))return undefined
 const n=values as number[]
 return metric==='gpu'||metric==='vramMiB'?Math.max(...n):n.reduce((a,b)=>a+b,0)
}
export function useServiceResources(enabled:boolean){
 const [data,setData]=useState<Current>()
 useEffect(()=>{
  if(!enabled)return
  const stop=new AbortController();let busy=false
  async function refresh(){
   if(busy||document.hidden)return;busy=true
   try{
    const res=await consoleFetch('/api/resources/current',{credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([stop.signal,AbortSignal.timeout(6500)])})
    if(!res.ok)throw Error()
    const next=parseCurrent(await res.json());if(!stop.signal.aborted)setData(next)
   }catch{if(!stop.signal.aborted)setData(undefined)}finally{busy=false}
  }
  void refresh();const timer=setInterval(refresh,10000)
  document.addEventListener('visibilitychange',refresh)
  return()=>{stop.abort();clearInterval(timer);document.removeEventListener('visibilitychange',refresh)}
 },[enabled])
 return data
}
