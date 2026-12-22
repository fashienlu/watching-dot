import test from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {validName,uploadFile,fetchFile,fileLimit,flip2Conversation,type Entry} from './conversation.ts'
const bytes=Buffer.from('synthetic fixture'),sum=createHash('sha256').update(bytes).digest('hex')
const meta={file_id:'a'.repeat(64),name:'测试.txt',size:bytes.length,sha256:sum}
const signal=new AbortController().signal,token='Z'.repeat(48)
test('checks portable filename and upload scope',async()=>{
 for(const name of ['../x','CON.txt','x\\y','a\u202e.exe','a.',' a',''])assert.equal(validName(name),false)
 assert.equal(validName(meta.name),true)
 const blocked=async()=>{throw Error('network called')}
 await assert.rejects(uploadFile('..','id',new File([bytes],meta.name),token,signal,blocked),/invalid upload/)
 await assert.rejects(uploadFile('test','id',new File([new Uint8Array(fileLimit+1)],meta.name),token,signal,blocked),/invalid upload/)
})
test('same-origin upload encodes metadata and validates receipt',async()=>{
 const f=new File([bytes],meta.name)
 let calls=0
 const m=await uploadFile('preview','id',f,token,signal,async(path,init)=>{
  calls++;assert.equal(path,'/api/wd/v1/admin/devices/preview/files')
  assert.equal(init?.redirect,'error')
  const headers=new Headers(init?.headers)
  assert.equal(headers.get('X-WD-CSRF'),token)
  assert.deepEqual(JSON.parse(Buffer.from(headers.get('X-WD-File-Meta')!,'base64url').toString()),{id:'id',name:meta.name,size:bytes.length,sha256:sum})
  assert.deepEqual(Buffer.from(init?.body as ArrayBuffer),bytes)
  return Response.json({id:'id',source:'big',target:'preview',kind:'attachment',seq:5,attachment:meta})
 })
 assert.deepEqual(m,meta);assert.equal(calls,1)
 await assert.rejects(uploadFile('preview','id',f,token,signal,async()=>Response.json({id:'id',source:'big',target:'different',kind:'attachment',seq:5,attachment:meta})),/invalid receipt/)
})
test('no download result for tampered, oversized, or unexpected media',async()=>{
 const binary=(b:Buffer,mime='application/octet-stream')=>new Response(b,{headers:{'Content-Type':mime}})
 const result=await fetchFile(meta,signal,async(path,init)=>{
  assert.equal(path,'/api/wd/v1/admin/files/'+meta.file_id);assert.equal(init?.redirect,'error')
  return binary(bytes)
 })
 assert.deepEqual(Buffer.from(await result.arrayBuffer()),bytes)
 await assert.rejects(fetchFile(meta,signal,async()=>binary(Buffer.alloc(bytes.length))),/integrity/)
 await assert.rejects(fetchFile(meta,signal,async()=>binary(Buffer.alloc(bytes.length+1))),/size/)
 await assert.rejects(fetchFile(meta,signal,async()=>binary(bytes,'text/html')),/invalid download/)
})

test('Flip 2-only messaging routes to its pinned current registration',()=>{
 const p=(id:string,paired=true)=>({id,label:'MIX Flip 2',paired})
 const e=(peer:string,seq:number,kind:Entry['kind']='text'):Entry=>({peer,seq,kind,out:false,at:10,app:'test',body:'fixture'})
 const records=[e('other',1),e('legacy',2,'notification'),e('current',3),e('current',4,'notification')]
 const active=flip2Conversation([p('other'),p('legacy'),p('current')],records,new Set(['test']),'current','legacy')
 assert.equal(active.target,'current')
 assert.deepEqual(active.shown.map(x=>x.seq),[3])
 const offline=flip2Conversation([p('legacy'),p('other'),p('current',false)],records,new Set(),'current','legacy')
 assert.equal(offline.target,'')
 assert.deepEqual(offline.shown.map(x=>x.seq),[2,3,4])
 assert.deepEqual(flip2Conversation([p('other')],records,new Set(),undefined),{target:'',shown:[]})
})
test('exact eight MiB uploads and downloads without changing validation',async()=>{
 assert.equal(fileLimit,8_388_608)
 const data=Buffer.alloc(fileLimit,42)
 const sum=createHash('sha256').update(data).digest('hex')
 const attachment={...meta,size:fileLimit,sha256:sum}
 const blob=new File([data],attachment.name)
 const sent=await uploadFile('preview','large',blob,token,signal,async(_path,init)=>{
  assert.equal((init?.body as ArrayBuffer).byteLength,fileLimit)
  return Response.json({id:'large',source:'big',target:'preview',kind:'attachment',seq:6,attachment})
 })
 assert.deepEqual(sent,attachment)
 const file=await fetchFile(attachment,signal,async()=>new Response(data,{headers:{'Content-Type':'application/octet-stream'}}))
 assert.equal(file.size,fileLimit)
 await assert.rejects(fetchFile({...attachment,size:fileLimit+1},signal,async()=>{throw Error('network called')}),/invalid attachment/)
})