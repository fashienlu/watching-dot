import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {record} from './status.ts'

const base='/api/webdav/mounts'
const registryId=(s:unknown):s is string=>typeof s==='string'&&/^[0-9a-f]{24}$/.test(s)
export type Mount={id:string;path:string;sharing:boolean;workerReady?:boolean}
export type MountOp='register'|'unregister'|'start'|'pause'|'restart'
export type MountSnapshot={mounts:Mount[];transportReady:boolean;controlsReady?:boolean;directoryPolicyReady?:boolean}
export function parseMounts(raw:unknown):MountSnapshot{
 if(!record(raw)||typeof raw.transportReady!=='boolean'||!Array.isArray(raw.mounts)||raw.mounts.length>16)throw Error('目录列表格式不正确。')
 const seen=new Set<string>()
 const mounts=raw.mounts.map((x:unknown)=>{
  if(!record(x)||!registryId(x.id)||seen.has(x.id)||typeof x.path!=='string'||!x.path||x.path.length>2048||typeof x.sharing!=='boolean')throw Error('目录登记格式不正确。')
  seen.add(x.id);return {id:x.id,path:x.path,sharing:raw.transportReady===true&&x.sharing,...(raw.controlsReady===true&&typeof x.workerReady==='boolean'?{workerReady:x.workerReady}:{})}
 })
 return {mounts,transportReady:raw.transportReady,directoryPolicyReady:raw.directoryPolicyReady!==false,...(raw.controlsReady===true?{controlsReady:true}:{})}
}
export async function readMounts(signal?:AbortSignal,request:typeof fetch=consoleFetch){
 const r=await request(base,{credentials:'same-origin',cache:'no-store',signal})
 if(r.status===404)return undefined
 if(!r.ok)throw Error('无法读取额外目录（HTTP '+r.status+'）。')
 return parseMounts(await r.json())
}
export async function changeMount(op:MountOp,input:string,token:string,request:typeof fetch=consoleFetch){
 if(!validToken(token))throw Error('当前页面缺少操作校验，请刷新。')
 const val=input.trim()
 if(op==='register'&&(!val||val.length>2048))throw Error('请输入 Big 上的目录。')
 if(op!=='register'&&!registryId(val))throw Error('目录编号无效。')
 const body=new URLSearchParams({form_token:token,[op==='register'?'path':'id']:val})
 const r=await request(base+'/'+op,{method:'POST',credentials:'same-origin',cache:'no-store',body})
 if(r.status===403)throw Error('目录不在允许共享的范围内，或页面操作校验已过期。')
 if(r.status===409)throw Error('目录已登记，或已达到数量上限。')
 if(!r.ok)throw Error('目录操作未确认（HTTP '+r.status+'）。请先刷新列表。')
 const result:unknown=await r.json()
 if(!record(result)||!registryId(result.id)||(op==='register'?result.sharing!==false:result.id!==val||(op==='unregister'?result.removed!==true:result.workerReady!==(op!=='pause'))))throw Error('目录操作回执不一致，请刷新后核对。')
 return result.id
}
export type Directory={entries:{name:string;directory:boolean;bytes:number|null}[];truncated:boolean}
export async function openMount(id:string,signal:AbortSignal,request:typeof fetch=consoleFetch,parts:string[]=[]):Promise<Directory>{
 if(!registryId(id))throw Error('目录编号无效。')
 const relative=parts.join('/')
 const query=parts.length?'?'+new URLSearchParams({relative}).toString():''
 const r=await request(base+'/'+id+'/contents'+query,{credentials:'same-origin',cache:'no-store',signal})
 if(r.status===409)throw Error('目录已暂停，请先启动。')
 if(!r.ok)throw Error('无法读取目录（HTTP '+r.status+'）。')
 const v:unknown=await r.json()
 if(!record(v)||v.id!==id||(v.relative??"")!==relative||typeof v.truncated!=='boolean'||!Array.isArray(v.entries)||v.entries.length>512)throw Error('目录返回格式不正确。')
 const entries=v.entries.map((e:unknown)=>{
  if(!record(e)||typeof e.name!=='string'||!e.name||e.name.length>512||typeof e.directory!=='boolean'||!(e.directory?e.bytes===null:typeof e.bytes==='number'&&Number.isSafeInteger(e.bytes)&&e.bytes>=0))throw Error('目录项目格式不正确。')
  return {name:e.name,directory:e.directory,bytes:e.bytes as number|null}
 })
 return {entries,truncated:v.truncated}
}

export function mountDownload(id:string,parts:string[],name:string):string{
 if(!registryId(id))throw Error('目录编号无效。')
 return base+'/'+id+'/download?'+new URLSearchParams({relative:[...parts,name].join('/')}).toString()
}
