import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {record} from './status.ts'

const base='/api/webdav/mounts'
const registryId=(s:unknown):s is string=>typeof s==='string'&&/^[0-9a-f]{24}$/.test(s)
export type Mount={id:string;path:string;sharing:boolean;workerReady?:boolean;enabled?:boolean;state?:"running"|"stopped"|"fault"|"unverified";authMode?:"windows"|"override"|"unknown";url?:string}
export type MountOp='register'|'unregister'|'start'|'pause'|'restart'
export type MountSnapshot={mounts:Mount[];transportReady:boolean;controlsReady?:boolean;directoryPolicyReady?:boolean}
export function parseMounts(raw:unknown):MountSnapshot{
 if(!record(raw)||typeof raw.transportReady!=='boolean'||!Array.isArray(raw.mounts)||raw.mounts.length>16)throw Error('目录列表格式不正确。')
 const seen=new Set<string>()
 const mounts=raw.mounts.map((x:unknown)=>{
  if(!record(x)||!registryId(x.id)||seen.has(x.id)||typeof x.path!=='string'||!x.path||x.path.length>2048||typeof x.sharing!=='boolean')throw Error('目录登记格式不正确。')
  seen.add(x.id)
  const state=typeof x.state==='string'&&['running','stopped','fault','unverified'].includes(x.state)?x.state as Mount['state']:undefined
  const authMode=typeof x.authMode==='string'&&['windows','override','unknown'].includes(x.authMode)?x.authMode as Mount['authMode']:undefined
  // A server-supplied endpoint is only actionable for this exact mount on the current private HTTPS authority.
  const url=raw.transportReady===true&&x.sharing===true&&state==='running'&&typeof x.url==='string'&&validMountUrl(x.url,x.id)?x.url:undefined
  return {id:x.id,path:x.path,sharing:raw.transportReady===true&&x.sharing,...(raw.controlsReady===true&&typeof x.workerReady==='boolean'?{workerReady:x.workerReady}:{}),...(typeof x.enabled==='boolean'?{enabled:x.enabled}:{}),...(state?{state}:{}),...(authMode?{authMode}:{}),...(url?{url}:{})}
 })
 return {mounts,transportReady:raw.transportReady,directoryPolicyReady:raw.directoryPolicyReady!==false,...(raw.controlsReady===true?{controlsReady:true}:{})}
}
export function validMountUrl(value:string,id:string,origin=typeof location==='undefined'?'':location.origin){
 if(!registryId(id)||!origin)return false
 try{const u=new URL(value);return u.protocol==='https:'&&u.origin===origin&&!u.username&&!u.password&&!u.search&&!u.hash&&u.pathname==='/dav/'+id+'/'}catch{return false}
}
export async function changeMountAuth(op:'override'|'inherit',id:string,token:string,credentials?:{username:string;password:string},request:typeof fetch=consoleFetch){
 if(!registryId(id)||!validToken(token))throw Error('当前页面缺少有效操作校验，请刷新。')
 if(op==='override'&&(!credentials||!credentials.username.trim()||credentials.username.length>256||credentials.password.length<12||credentials.password.length>256))throw Error('请输入用户名和至少12位的新密码。')
 if(op==='inherit'&&credentials)throw Error('恢复 Windows 账号不需要提交密码。')
 const body=new URLSearchParams({form_token:token,id})
 if(op==='override'&&credentials){body.set('username',credentials.username.trim());body.set('password',credentials.password)}
 try{
  const r=await request(base+'/'+op,{method:'POST',credentials:'same-origin',cache:'no-store',body,redirect:'error'})
  if(!r.ok)throw Error('认证方式修改未确认（HTTP '+r.status+'）。请刷新核对。')
  const v:unknown=await r.json()
  if(!record(v)||v.id!==id||v.workerReady!==false||v.sharing!==false)throw Error('认证方式回执不一致，请刷新核对。')
  return id
 }finally{body.delete('password');body.delete('username')}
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
 if(r.status===401)throw Error('目录还需要 WebDAV 账户认证。可在新标签页使用浏览器的正常登录提示。')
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
