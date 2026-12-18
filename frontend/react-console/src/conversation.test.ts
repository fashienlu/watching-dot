import test from 'node:test'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {validName,uploadFile,fetchFile,fileLimit} from './conversation.ts'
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
