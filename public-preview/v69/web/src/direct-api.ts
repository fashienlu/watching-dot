import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {record} from './status.ts'
export type Ticket={id:string;device:string;expires:number;approved:boolean;intent:{
  bytes:number;entries:number;upload:boolean;manifest:string;certificate:string
}}
function ticket(t:unknown):t is Ticket{
 if(!record(t)||!record(t.intent))return false
 const m=t.intent
 return typeof t.id==='string'&&/^[a-f0-9]{64}$/.test(t.id)&&typeof t.device==='string'&&/^[a-f0-9]{32}$/.test(t.device)&&
 typeof t.expires==='number'&&Number.isSafeInteger(t.expires)&&typeof t.approved==='boolean'&&
 typeof m.bytes==='number'&&Number.isSafeInteger(m.bytes)&&m.bytes>=0&&m.bytes<=64*2**30&&
 typeof m.entries==='number'&&Number.isInteger(m.entries)&&m.entries>0&&m.entries<=4096&&
 typeof m.upload==='boolean'&&[m.manifest,m.certificate].every(v=>typeof v==='string'&&/^[A-F0-9]{64}$/.test(v))
}
export async function directRequests(signal:AbortSignal,change?:{t:Ticket;csrf:string;allow:boolean},request:typeof fetch=consoleFetch){
 const path='/api/wd/v1/admin/direct'
 const opts:RequestInit={cache:'no-store',credentials:'same-origin',redirect:'error',signal}
 if(change){
  const {csrf,allow,t}=change
  if(!validToken(csrf)||!ticket(t)||t.expires*1000<=Date.now())throw Error('申请无效或过期')
  const {id,device,intent}=t
  const result=await request(path,{...opts,method:'POST',headers:{'Content-Type':'application/json','X-WD-CSRF':csrf},body:JSON.stringify({id,device,intent,allow})})
  if(!result.ok)throw Error('操作未确认')
 }
 const res=await request(path,opts)
 if(res.status===404)return null
 if(!res.ok)throw Error('服务未就绪')
 const x:unknown=await res.json()
 if(!record(x)||!Array.isArray(x.tickets)||x.tickets.length>16||!x.tickets.every(ticket)||
    new Set(x.tickets.map(t=>t.id)).size!==x.tickets.length)throw Error('无效的申请列表')
 return x.tickets as Ticket[]
}
