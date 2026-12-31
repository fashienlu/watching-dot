import {record,validId} from './status.ts'
export async function readLog(id:string,page:number,signal:AbortSignal,request:typeof fetch){
 if(!validId(id)||!Number.isSafeInteger(page)||page<1)throw Error()
 const r=await request('/api/history?paged=1&id='+id+'&page='+page+'&size=10',{signal:AbortSignal.any([signal,AbortSignal.timeout(8000)]),cache:'no-store',credentials:'same-origin'})
 if(!r.ok)throw Error()
 const data:unknown=await r.json()
 if(!record(data)||data.page!==page||typeof data.total!=='number'||!Number.isSafeInteger(data.total)||data.total<0||!Array.isArray(data.records)||data.records.length>10)throw Error()
 const records=data.records.map((row:unknown)=>{
  if(!record(row)||row.id!==id||typeof row.label!=='string'||typeof row.at!=='number'||!Number.isFinite(new Date(row.at).getTime()))throw Error()
  return {at:row.at,label:row.label}
 })
 return {records,total:data.total}
}
