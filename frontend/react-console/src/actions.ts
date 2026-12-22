import {consoleFetch} from './console-session.ts'
import {loadStatus,record,validId,type Snapshot,type Action} from './status.ts'
export const validToken=(s:string)=>/^[A-Za-z0-9_-]{40,60}$/.test(s)
export const nativeCameraControl=(id:string,mode:unknown)=>id==='obs-camera'&&mode==='zte-native'
export function actionAllowed(s:Snapshot,id:string,action:Action,now=Date.now()):boolean {
 if (!validId(id)||!['start','stop','restart'].includes(action)||s.degraded||s.operation?.state==='working'||now-s.at>=20000||s.at-now>=5000) return false
 const row=s.services.find(v=>v.id===id)
 if(!row)return false
 const native=nativeCameraControl(id,row.mode)
 if((!native&&!s.controls.includes(id))||row.controlPending)return false
 const running=row.status==='healthy'||row.status==='running'
 const stopped=['stopped','disabled','inactive'].includes(row.status)
 if(action==='start'?!stopped:!running)return false
 const parent=id==='relay'?'obs-camera':row.parentId
 return action==='stop'||!parent||(id==='obs-notifier'&&action==='start')||s.services.some(p=>p.id===parent&&p.status==='healthy')
}
export async function submitAction(id:string,action:Action,token:string,signal:AbortSignal,request:typeof fetch=consoleFetch):Promise<number> {
 if(!validToken(token)||!validId(id)||!['start','stop','restart'].includes(action))throw new Error('此入口未启用服务操作')
 const state=await loadStatus(AbortSignal.any([signal,AbortSignal.timeout(6000)]),request)
 if(nativeCameraControl(id,state.services.find(s=>s.id===id)?.mode)||!actionAllowed(state,id,action))throw new Error('服务暂不可操作，请刷新后再试')
 const r=await request('/api/services/'+encodeURIComponent(id)+'/action',{method:'POST',credentials:'same-origin',body:new URLSearchParams({action,form_token:token}),signal:AbortSignal.any([signal,AbortSignal.timeout(8000)])})
 if(!r.ok)throw new Error('服务未确认操作（HTTP '+r.status+'）；未自动重试')
 const ticket:unknown=await r.json()
 if(!record(ticket)||ticket.id!==id||ticket.action!==action||typeof ticket.at!=='number'||!Number.isFinite(ticket.at))throw new Error('操作回执不匹配；未自动重试')
 return ticket.at
}
