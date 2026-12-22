import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {record} from './status.ts'
export type DeviceId='flip'|'tv'|'zte'
const roots={Download:'下载',Documents:'文档',Pictures:'图片'} as const
export type Root=keyof typeof roots
export function names(data:unknown){
 if(!record(data)||data.online!==true||!record(data.roots))throw Error('设备未连接，或共享目录不可用')
 const available=data.roots
 return (Object.keys(roots) as Root[]).filter(k=>Object.hasOwn(available,k)).map(k=>({key:k,label:roots[k]}))
}
export function segment(name:unknown):name is string{
 return typeof name==='string'&&name.length>0&&name.length<=180&&!name.startsWith('.')&&name.trim()===name&&!/[\\/\x00-\x1f\x7f]/u.test(name)
}
export function listUrl(id:DeviceId, root:Root, path:readonly string[]){
 if(!['flip','tv','zte'].includes(id)||!Object.hasOwn(roots,root)||path.length>8||path.some(s=>!segment(s)))throw Error('不支持此目录')
 return '/api/device-files/'+id+'/list?'+new URLSearchParams({root,path:path.join('/')})
}
export function folder(data:unknown){
 if(!record(data)||!Array.isArray(data.entries)||data.entries.length>200)throw Error('目录格式无效')
 return {clipped:data.truncated===true,entries:data.entries.flatMap(e=>record(e)&&segment(e.name)&&typeof e.directory==='boolean'?[{name:e.name,directory:e.directory}]:[])}
}
export async function fetchDeviceFile(id:DeviceId,root:Root,path:readonly string[],name:string,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!segment(name)||/[<>:"|?*]/u.test(name))throw Error('此文件名不适合下载')
 const listing=listUrl(id,root,path)
 const url=listing.replace('/list?','/download?')+'&'+new URLSearchParams({name})
 const r=await request(url,{credentials:'same-origin',cache:'no-store',redirect:'error',signal})
 if(!r.ok)throw Error('下载未完成（HTTP '+r.status+'）')
 const limit=16*1024*1024, raw=r.headers.get('content-length'),size=raw===null?null:Number(raw)
 if(r.headers.get('content-type')?.toLowerCase()!=='application/octet-stream'||!r.body||(size!==null&&(!/^\d+$/u.test(raw!)||!Number.isSafeInteger(size)||size>limit)))throw Error('文件格式或大小超出限制')
 const reader=r.body.getReader(),chunks:ArrayBuffer[]=[]
 let total=0
 try{
   while(true){
    const {value,done}=await reader.read()
    if(done)break
    total+=value.byteLength
    if(total>(size??limit))throw Error('下载大小不符')
    chunks.push(Uint8Array.from(value).buffer)
   }
 }finally{await reader.cancel().catch(()=>{});reader.releaseLock()}
 if((size!==null&&size!==total)||signal.aborted)throw Error('下载不完整')
 return new Blob(chunks,{type:'application/octet-stream'})
}

export async function uploadDeviceFile(id:DeviceId,root:Root,path:readonly string[],file:File,csrf:string,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!validToken(csrf)||!segment(file.name)||file.size>16*1024*1024)throw Error('文件名、大小或访问权限不符合要求')
 const url=listUrl(id,root,path).replace('/list?','/upload?')+'&'+new URLSearchParams({name:file.name,overwrite:'0'})
 const r=await request(url,{method:'POST',credentials:'same-origin',cache:'no-store',redirect:'error',signal,headers:{'Content-Type':'application/octet-stream','X-Console-Form':csrf},body:file})
 if(r.status===409)throw Error('上传未确认：可能已有同名文件，或设备暂时不可用。未重试。')
 if(!r.ok)throw Error('上传未确认（HTTP '+r.status+'）')
 const x:unknown=await r.json()
 if(!record(x)||x.ok!==true||x.name!==file.name)throw Error('上传回执不匹配')
 return x.name
}
