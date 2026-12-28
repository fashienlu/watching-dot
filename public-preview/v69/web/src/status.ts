import {consoleFetch} from './console-session.ts'
export type Action = 'start' | 'stop' | 'restart'
export interface Service { id: string; name: string; status: string; label: string; detail?: string; parentId?: string; mode?: 'zte-native'; controlPending?: boolean }
export interface Operation {id:string; action:Action; at:number; state:string; startedAt?:number; message?:string}
export interface Snapshot { at: number; services: Service[]; controls:string[]; operation?:Operation; operations?:Operation[]; degraded:boolean }
export const validId = (s:string) => /^[a-z0-9][a-z0-9-]{0,60}$/.test(s)
export const record = (x: unknown): x is Record<string, unknown> => x !== null && typeof x === 'object' && !Array.isArray(x)
export function operation(x:unknown):Operation|undefined {
 if(!record(x)||typeof x.id!=='string'||(x.action!=='start'&&x.action!=='stop'&&x.action!=='restart')||typeof x.at!=='number'||!Number.isFinite(x.at)||typeof x.state!=='string') return
 return {id:x.id,action:x.action,at:x.at,state:x.state,startedAt:typeof x.startedAt==="number"&&Number.isFinite(x.startedAt)?x.startedAt:undefined,message:typeof x.message==="string"?x.message:undefined}
}
export function parseSnapshot(x: unknown): Snapshot {
 if (!record(x) || !Array.isArray(x.services)) throw new Error('状态接口返回格式不正确')
 const at=typeof x.at==='number'?x.at:typeof x.at==='string'?Date.parse(x.at):NaN
 if(!Number.isFinite(at)||at<=0||at>8640000000000000) throw new Error('状态接口时间无效')
 const ids = new Set<string>()
 const services = x.services.map((s: unknown): Service => {
  if (!record(s) || typeof s.id !== 'string' || !validId(s.id) || typeof s.name !== 'string' || typeof s.status !== 'string' || ids.has(s.id)) throw new Error('服务列表格式不正确')
  ids.add(s.id)
  return {id:s.id,name:s.name,status:s.status,label:typeof s.label==='string'?s.label:s.status,detail:typeof s.detail==='string'?s.detail:undefined,parentId:typeof s.parentId==='string'?s.parentId:undefined,mode:s.mode==='zte-native'?'zte-native':undefined,controlPending:s.controlPending===true}
 })
 const controls=Array.isArray(x.controls)?x.controls.filter((id):id is string=>typeof id==='string'&&ids.has(id)):[]
 const operations=Array.isArray(x.operations)?x.operations.map(operation):undefined
 if(x.operations!==undefined&&(!operations||operations.some(o=>!o||!validId(o.id)||o.startedAt===undefined||o.startedAt<=0||o.startedAt>o.at||!["working","done","error"].includes(o.state))||new Set(operations.map(o=>o?.id)).size!==operations.length))throw new Error("服务操作列表格式不正确")
 return {at,services,controls,operation:operation(x.operation),operations:operations?.filter((o):o is Operation=>!!o),degraded:x.error!=null}
}
export async function loadStatus(signal: AbortSignal, request: typeof fetch=consoleFetch): Promise<Snapshot> {
 const r=await request('/api/status',{signal,credentials:'same-origin',cache:'no-store',headers:{Accept:'application/json'}})
 if (r.status===401||r.status===403) throw new Error('当前入口未获授权，请从受信入口打开')
 if (!r.ok) throw new Error('暂时无法读取服务状态（HTTP '+r.status+'）')
 return parseSnapshot(await r.json())
}
