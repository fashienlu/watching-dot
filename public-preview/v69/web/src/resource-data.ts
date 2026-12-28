import {record} from './status.ts'
export const resourceFields=['cpu','memMiB','gpu','vramMiB','diskReadKiBps','diskWriteKiBps','netRxKiBps','netTxKiBps'] as const
export type Metric=typeof resourceFields[number]
export type Point={t:number;v:Record<string,number>}
export type History={labels:Record<string,string>;points:Point[]}
export function parseHistory(x:unknown):History{
 if(!record(x)||!record(x.labels)||!Array.isArray(x.points)||x.points.length>380)throw new Error('资源历史格式无效')
 const labels=Object.fromEntries(Object.entries(x.labels).filter(([k,v])=>/^[A-Za-z0-9][A-Za-z0-9_:-]{0,120}$/.test(k)&&typeof v==='string')) as History['labels']
 if(Object.hasOwn(labels,'system:main'))labels['system:main']='系统总用量'
 const known=new Set(Object.keys(labels)), times=new Set<number>()
 const points=x.points.map((p:unknown):Point=>{
  if(!record(p)||typeof p.t!=='number'||!Number.isFinite(p.t)||p.t<=0||!record(p.v)||times.has(p.t))throw new Error('资源采样格式无效')
  times.add(p.t)
  const v=Object.fromEntries(Object.entries(p.v).filter(([k,val])=>known.has(k)&&typeof val==='number'&&Number.isFinite(val)&&val>=0)) as Point['v']
  return {t:p.t,v}
 }).sort((a,b)=>a.t-b.t)
 return {labels,points}
}
export function splitCpu(history:History,threshold:number){
 const peaks=new Map<string,number>()
 for(const p of history.points)for(const [key,v] of Object.entries(p.v))peaks.set(key,Math.max(peaks.get(key)??0,v))
 const major=[...peaks.keys()].filter(k=>k==='system:main'||peaks.get(k)!>=threshold),other=[...peaks.keys()].filter(k=>k!=='system:main'&&peaks.get(k)!<threshold)
 function value(p:Point,key:string):number|null{
  if(key!=='__other__')return p.v[key]??null
  let found=false,sum=0
  for(const k of other)if(p.v[k]!==undefined){sum+=p.v[k];found=true}
  return found?sum:null
 }
 return {major,other,value}
}

export function latestServiceResource(point:Point|undefined,metric:Metric,id:string,now=Date.now()){
 if(!point||now-point.t>30000||point.t-now>5000)return undefined
 if(id==='webdav'){
  if(metric==='gpu')return undefined
  const c=point.v['webdav-c:main'],d=point.v['webdav-d:main']
  return c===undefined||d===undefined?undefined:c+d
 }
 return point.v[id+':main']
}

export function formatResourceValue(value:unknown,unit:string){
 const n=Array.isArray(value)?value[1]:value
 return typeof n==='number'&&Number.isFinite(n)?n.toFixed(1)+unit:'未采到'
}