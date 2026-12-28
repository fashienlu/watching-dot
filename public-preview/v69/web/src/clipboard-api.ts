import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {record} from './status.ts'

const peerId=/^[a-f0-9]{32}$/, eventId=/^[a-f0-9]{64}$/
const root='/api/wd/v1/admin/devices'
const options:RequestInit={credentials:'same-origin',cache:'no-store',redirect:'error'}
function check(ok:unknown):asserts ok {if(!ok)throw Error('剪贴板请求未确认')}
export type Clip={kind:'text'|'image';mime:string;bytes:string;receivedId?:string;sendId?:string}
export async function peers(signal:AbortSignal,request=consoleFetch){
 const r=await request(root,{...options,signal})
 check(r.ok)
 const data:unknown=await r.json()
 check(record(data)&&Array.isArray(data.devices))
 return data.devices.flatMap(d=>record(d)&&d.status==='paired'&&typeof d.id==='string'&&peerId.test(d.id)?[d.id]:[])
}
export async function packet(blob:Blob):Promise<Clip>{
 check(blob.size>0&&blob.size<=10_000_000)
 const b=new Uint8Array(await blob.arrayBuffer())
 if(blob.type==='text/plain'){
  check(!b.includes(0))
  new TextDecoder('utf-8',{fatal:true}).decode(b)
 }else{
  check(blob.type==='image/png'&&b.length>=24&&[137,80,78,71,13,10,26,10].every((v,i)=>v===b[i]))
  const v=new DataView(b.buffer),w=v.getUint32(16),h=v.getUint32(20)
  check(v.getUint32(12)===0x49484452&&w>0&&h>0&&w*h<=16000000)
 }
 let bytes=''
 for(let i=0;i<b.length;i+=24576)bytes+=btoa(String.fromCharCode(...b.subarray(i,i+24576)))
 return {kind:blob.type==='text/plain'?'text':'image',mime:blob.type,bytes}
}
export function clipboardLink(device:string,csrf:string,request=consoleFetch){
 check(peerId.test(device)&&validToken(csrf))
 let session='',after='',previous:Clip|undefined,epoch=0,enabled=false,idempotent=false
 function reset(){session='';after='';previous=undefined;epoch++}
 async function call(signal:AbortSignal,content:boolean,body?:unknown){
  const headers:Record<string,string>={}
  if(content){check(enabled&&session);headers['X-WD-Clip-Session']=session}
  if(body){headers['X-WD-CSRF']=csrf;headers['Content-Type']='application/json'}
  const route=content?'content'+(!body&&after?'?after='+after:''):'sync'
  const r=await request(root+'/'+device+'/clipboard-'+route,{...options,signal,headers,
   method:body?'POST':'GET',body:body?JSON.stringify(body):undefined})
  check(r.status===(content&&body?204:200))
  if(content&&record(body)&&typeof body.sendId==='string')check(eventId.test(r.headers.get('X-WD-Clip-Receipt')??''))
  return r.status===204?null:await r.json() as unknown
 }
 return {
  async sync(signal:AbortSignal,on?:boolean){
   if(on!==undefined){enabled=false;reset()}
   const generation=epoch
   const x=await call(signal,false,on===undefined?undefined:{enabled:on})
   check(generation===epoch&&record(x)&&x.device===device&&x.enabled===(on??enabled)&&typeof x.ready==='boolean')
   check(x.ready?x.enabled&&typeof x.session==='string'&&eventId.test(x.session):x.session===null)
   enabled=Boolean(x.enabled);idempotent=x.idempotentSend===true
   if((x.session??'')!==session){reset();session=String(x.session??'')}
   return x.ready
  },
  async send(signal:AbortSignal,blob:Blob){
   const generation=epoch
   const data=await packet(blob)
   check(epoch===generation)
   if(previous?.mime===data.mime&&previous.bytes===data.bytes)data.receivedId=after
   if(idempotent&&!data.receivedId)data.sendId=crypto.randomUUID().replaceAll('-','')
   try{await call(signal,true,data)}
   catch(e){if(!data.sendId||!(e instanceof TypeError)||signal.aborted||epoch!==generation)throw e
    await call(signal,true,data)
   }
   return !data.receivedId
  },
  async receive(signal:AbortSignal,apply:(blob:Blob)=>Promise<void>){
   const generation=epoch
   const x=await call(signal,true)
   check(record(x))
   const c=x.clipboard
   if(c===null)return false
   check(record(c)&&c.origin===device&&typeof c.id==='string'&&eventId.test(c.id))
   if(c.id===after)return false
   check(typeof c.expiresAt==='number'&&c.expiresAt*1000>Date.now()&&typeof c.bytes==='string'&&c.bytes.length<=13333336)
   check((c.kind==='text'&&c.mime==='text/plain')||(c.kind==='image'&&c.mime==='image/png'))
   const blob=new Blob([Uint8Array.from(atob(c.bytes),ch=>ch.charCodeAt(0))],{type:c.mime})
   const item=await packet(blob)
   signal.throwIfAborted()
   check(generation===epoch&&item.bytes===c.bytes&&c.expiresAt*1000>Date.now())
   await apply(blob)
   check(generation===epoch)
   after=c.id;previous=item
   return true
  }
 }
}
