import {consoleFetch} from './console-session.ts'
import {record} from './status.ts'
import {validToken} from './actions.ts'
const root='/api/wd/v1/admin'
const key=(s:unknown):s is string=>typeof s==='string'&&/^[A-Za-z0-9_.-]{1,80}$/.exec(s)?.[0]===s&&s!=='.'&&s!=='..'
const device=(s:unknown):s is string=>key(s)&&s!=='big'
const integer=(s:unknown):s is number=>typeof s==='number'&&Number.isSafeInteger(s)&&s>=0
export type Peer={id:string;label:string;paired:boolean}
export type Capture={state:'posted'|'updated'|'removed';key:string;version:number;rgba32?:string;appLabel?:string}
export function readCapture(c:unknown):Capture|undefined{
 if(!record(c)||typeof c.key!=='string'||!/^[0-9a-f]{64}$/.test(c.key)||!integer(c.version)||c.version<1||!(c.state==='posted'||c.state==='updated'||c.state==='removed'))return
 const rgba32=typeof c.rgba32==='string'&&c.rgba32.length===5464&&/^[A-Za-z0-9+/]+==$/.test(c.rgba32)?c.rgba32:undefined
 const appLabel=typeof c.appLabel==="string"&&c.appLabel.trim()&&c.appLabel.length<=256?c.appLabel.trim():undefined
 return {key:c.key,version:c.version,state:c.state,rgba32,appLabel}
}
export type Entry={id?:string;seq:number;peer:string;out:boolean;at:number;kind:'text'|'notification'|'attachment';app:string;body:string;title?:string;publishedAt?:number;notificationType?:string;appLabel?:string;capture?:Capture;attachment?:Attachment}
export const sendable=(s:string)=>!!s.trim()&&new TextEncoder().encode(s.trim()).length<=16384&&!s.includes('\u0000')
async function req(path:string,signal:AbortSignal,request:typeof fetch,change?:{csrf:string;payload:unknown}):Promise<unknown>{
 if(change&&!validToken(change.csrf))throw Error('当前页面没有操作授权')
 const r=await request(root+path,{credentials:'same-origin',cache:'no-store',redirect:'error',signal,method:change?'POST':'GET',headers:change?{'Content-Type':'application/json','X-WD-CSRF':change.csrf}:{Accept:'application/json'},body:change?JSON.stringify(change.payload):undefined})
 if(!r.ok)throw Error('HTTP '+r.status)
 return r.json()
}
export async function readConversations(after:number,signal:AbortSignal,request:typeof fetch=consoleFetch,history?:{before:number;view:"chat"|"notices"}){
 if(!integer(after))throw Error('invalid cursor')
 if(history&&!integer(history.before))throw Error("invalid before")
 const query=history?"before="+history.before+"&view="+history.view:"after="+after
 const [d,p,e]=await Promise.all([req('/devices',signal,request),req('/display-policy',signal,request),req('/events?'+query+'&limit=50',signal,request)])
 if(!record(d)||!Array.isArray(d.devices)||!record(p)||!Array.isArray(p.hidden)||!p.hidden.every(x=>typeof x==='string')||!record(e)||!Array.isArray(e.events)||e.events.length>50||!integer(e.nextAfter)||e.nextAfter<after)throw Error('invalid response')
 if(history&&typeof e.hasOlder!=="boolean")throw Error("missing page metadata")
 const hidden=new Set<string>(p.hidden)
 const peers:Peer[]=d.devices.flatMap(x=>record(x)&&device(x.id)&&typeof x.status==='string'?[{id:x.id,label:typeof x.label==='string'&&x.label.trim()&&x.label.length<=128&&!/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/u.test(x.label)?x.label.trim():'',paired:x.status==='paired'}]:[])
 let previous=after
 const entries:Entry[]=e.events.map(x=>{
  if(!record(x)||!integer(x.seq)||x.seq<=previous||(history&&history.before>0&&x.seq>=history.before)||!integer(x.at)||x.at>8.64e12||!((x.source==='big'&&device(x.target))||(x.target==='big'&&device(x.source)))||typeof x.body!=='string'||!(x.kind==='text'||x.kind==='notification'||x.kind==='attachment'))throw Error('invalid entry')
  previous=x.seq
  const out=x.source==='big'
  return {id:typeof x.id==='string'?x.id:undefined,seq:x.seq,peer:(out?x.target:x.source) as string,out,at:x.at,kind:x.kind,app:typeof x.app==='string'?x.app:'',title:x.kind==='notification'&&typeof x.title==='string'?x.title.slice(0,1024):undefined,publishedAt:x.kind==='notification'&&integer(x.publishedAt)&&x.publishedAt>0&&x.publishedAt<=8.64e12?x.publishedAt:undefined,body:x.kind==='attachment'?(record(x.attachment)&&typeof x.attachment.name==='string'?x.attachment.name:'附件'):x.body,appLabel:x.kind==="notification"&&typeof x.appLabel==="string"&&x.appLabel.trim()&&x.appLabel.length<=256&&x.appLabel!==x.app?x.appLabel.trim():undefined,capture:x.kind==="notification"?readCapture(x.capture):undefined,notificationType:x.kind==='notification'&&typeof x.notificationType==='string'?x.notificationType.slice(0,128):undefined,attachment:x.kind==='attachment'?attachment(x.attachment):undefined}
 })
 if((entries.length||!history)&&previous!==e.nextAfter)throw Error('invalid cursor')
 return {peers,entries,hidden,next:previous,full:!history&&e.events.length===50,hasOlder:e.hasOlder===true}
}
export async function sendText(peer:string,id:string,body:string,csrf:string,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!device(peer)||!key(id)||!sendable(body))throw Error('invalid input')
 const x=await req('/devices/'+encodeURIComponent(peer)+'/events',signal,request,{csrf,payload:{id,kind:'text',body:body.trim()}})
 if(!record(x)||x.id!==id||x.source!=='big'||x.target!==peer||x.kind!=='text'||x.body!==body.trim()||!integer(x.seq)||x.seq===0)throw Error('invalid receipt')
 return x.seq
}
export const fileLimit=8*1024*1024
export type Attachment={file_id:string;name:string;size:number;sha256:string}
export function validName(name:string){
 return !!name&&name.trim()===name&&new TextEncoder().encode(name).length<=180&&!name.startsWith('.')&&!name.endsWith('.')&&
 !/[/\\:*?"<>|\x00-\x1f\x7f-\x9f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(name)&&
 !/^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|COM[0-9]|LPT[0-9])$/u.test(name.split('.')[0].trimEnd().toUpperCase())
}
export function attachment(x:unknown):Attachment|undefined{
 if(!record(x)||typeof x.file_id!=='string'||!/^[a-f0-9]{64}$/u.test(x.file_id)||x.file_id.length!==64||typeof x.name!=='string'||!validName(x.name)||!integer(x.size)||x.size<1||x.size>fileLimit||typeof x.sha256!=='string'||x.sha256.length!==64||!/^[a-f0-9]{64}$/u.test(x.sha256))return
 return {file_id:x.file_id,name:x.name,size:x.size,sha256:x.sha256}
}
const sha=async (b:ArrayBuffer)=>Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',b)),x=>x.toString(16).padStart(2,'0')).join('')
function metaHeader(x:unknown){
 return btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(x)))).replace(/\+/g,'-').replace(/\//g,'_').replace(/=+$/u,'')
}
export async function uploadFile(peer:string,id:string,file:File,csrf:string,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!device(peer)||!key(id)||!validToken(csrf)||!validName(file.name)||file.size<1||file.size>fileLimit)throw Error('invalid upload')
 const bytes=await file.arrayBuffer(),sum=await sha(bytes)
 const r=await request(root+'/devices/'+encodeURIComponent(peer)+'/files',{method:'POST',credentials:'same-origin',cache:'no-store',redirect:'error',signal,headers:{'Content-Type':'application/octet-stream','X-WD-CSRF':csrf,'X-WD-File-Meta':metaHeader({id,name:file.name,size:bytes.byteLength,sha256:sum})},body:bytes})
 if(!r.ok)throw Error('HTTP '+r.status)
 const x:unknown=await r.json()
 if(!record(x)||x.id!==id||x.source!=='big'||x.target!==peer||x.kind!=='attachment'||!integer(x.seq)||x.seq===0)throw Error('invalid receipt')
 const m=attachment(x.attachment)
 if(!m||m.name!==file.name||m.size!==bytes.byteLength||m.sha256!==sum)throw Error('invalid attachment receipt')
 return m
}
export async function fetchFile(meta:Attachment,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!attachment(meta))throw Error('invalid attachment')
 const r=await request(root+'/files/'+meta.file_id,{credentials:'same-origin',cache:'no-store',redirect:'error',signal})
 if(!r.ok||r.headers.get('content-type')?.split(';')[0].trim().toLowerCase()!=='application/octet-stream'||!r.body)throw Error('invalid download')
 const reader=r.body.getReader(),bytes=new Uint8Array(meta.size)
 let length=0
 try{
  while(true){
   const {value,done}=await reader.read()
   if(done)break
   if(value.byteLength>meta.size-length)throw Error('size mismatch')
   bytes.set(value,length);length+=value.byteLength
  }
 }finally{await reader.cancel().catch(()=>{});reader.releaseLock()}
 if(length!==meta.size||await sha(bytes.buffer)!==meta.sha256)throw Error('integrity check failed')
 return new Blob([bytes],{type:'application/octet-stream'})
}

/** One physical Flip 2 can have a current and a retired WD registration.
 * Only the pinned current registration can receive outbound traffic. */
export function flip2Conversation(peers:readonly Peer[], entries:readonly Entry[], hidden:ReadonlySet<string>, current:unknown, legacy?:unknown){
 const target=device(current)&&peers.some(p=>p.id===current&&p.paired)?current:''
 const ids=new Set([current,legacy].filter(device))
 return {target,shown:entries.filter(e=>ids.has(e.peer)&&(e.kind!=='notification'||!hidden.has(e.app)))}
}
