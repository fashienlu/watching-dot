import {useEffect,useState} from 'react'
import {consoleFetch} from './console-session'
import {parseHistory} from './resource-data'
import {readMounts} from './dav-mounts'
import {readConversations} from './conversation'
import {selectNotices,emptyNoticeFilters} from './notice-filters'
import {directRequests} from './direct-api'
import {useServiceResources} from './service-resources'
import {record} from './status'

function useRead<T>(enabled:boolean,reload:number,load:(signal:AbortSignal)=>Promise<T>){
 const [value,set]=useState<{data?:T,error?:string}>({})
 useEffect(()=>{
  set({})
  if(!enabled)return
  const c=new AbortController()
  load(AbortSignal.any([c.signal,AbortSignal.timeout(12000)])).then(data=>{
   if(!c.signal.aborted)set({data})
  }).catch(()=>{if(!c.signal.aborted)set({error:'读取失败，请刷新重试'})})
  return ()=>c.abort()
 },[enabled,reload,load])
 return value
}
async function trends(signal:AbortSignal){
 const results=await Promise.all(['cpu','gpu'].map(async metric=>{
  try{
   const r=await consoleFetch('/api/resources/history?metric='+metric+'&minutes=15',{signal,cache:'no-store'})
   if(!r.ok)throw Error()
   const points=parseHistory(await r.json()).points
   return {times:points.map(p=>p.t),values:points.map(p=>p.v['system:main']),at:points.at(-1)?.t}
  }catch{return null}
 }))
 return results
}
async function notices(signal:AbortSignal){
 const r=await readConversations(0,signal,consoleFetch,{before:0,view:'notices'})
 return selectNotices(r.entries,r.hidden,emptyNoticeFilters)
}
async function statistics(signal:AbortSignal){
 const {proxyRequest}=await import('./proxy-request')
 const to=Date.now()
 const result:unknown=await proxyRequest('/statistics',{config:JSON.stringify({from:to-86400000,to,keys:[],models:[],interval:'auto'})},signal)
 if(!record(result)||!Array.isArray(result.groups))throw Error()
 const q=record(result.liveQuota)?result.liveQuota:null
 const totals={model:new Map<string,number>(),key:new Map<string,number>()}
 for(const row of result.groups){
  if(!record(row)||typeof row.requests!=='number'||!Number.isSafeInteger(row.requests)||row.requests<0)throw Error()
  for(const key of ['model','key'] as const){
   const label=typeof row[key]==='string'?String(row[key]):'未归类'
   totals[key].set(label,(totals[key].get(label)??0)+row.requests)
  }
 }
 return {totals,at:typeof q?.checkedAt==='string'?q.checkedAt:null,quota:[q?.fiveHour,q?.weekly].map(w=>q?.status!=='unknown'&&record(w)&&typeof w.remainingPercent==='number'&&w.remainingPercent>=0&&w.remainingPercent<=100?{n:w.remainingPercent,reset:typeof w.resetsAt==='number'?w.resetsAt:0}:null)}
}
export function useSources(ids:number[],reload:number,proxy:boolean,receiver:boolean,dav:boolean){
 const has=(...keys:number[])=>keys.some(k=>ids.includes(k))
 const current=useServiceResources(has(7,9,11,18,36),reload)
 const [traffic,update]=useState<{at:number,rx?:number,tx?:number}[]>([])
 const network=has(18)
 useEffect(()=>{
  if(!network){update([]);return}
  if(!current)return
  const m=current.processes['system:main']
  update(old=>[...old.filter(v=>v.at<current.at&&v.at>=current.at-60000),{at:current.at,rx:m?.netRxKiBps,tx:m?.netTxKiBps}])
 },[network,current])
 return {
 traffic, current:current&&Date.now()-current.at<30000&&Date.now()-current.at>=-5000?current:undefined,
 history:useRead(has(7,8),reload,trends),
 dav:useRead(dav&&has(19,22),reload,readMounts),
 events:useRead(receiver&&has(32,33),reload,notices),
 meter:useRead(proxy&&has(25,26),reload,statistics),
 direct:useRead(has(17),reload,directRequests)
 }
}
export type Sources=ReturnType<typeof useSources>
