import assert from 'node:assert/strict'
import test from 'node:test'
import {clipboardLink,peers,packet} from './clipboard-api.ts'
const device='a'.repeat(32),other='b'.repeat(32),session='c'.repeat(64),csrf='d'.repeat(43)
const signal=new AbortController().signal
const png=Uint8Array.from(atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='),c=>c.charCodeAt(0))
for(const blob of [new Blob(['合成 WD'],{type:'text/plain'}),new Blob([png],{type:'image/png'})]){
 test(blob.type+' explicit consent, cursor and echo',async()=>{
  const data=await packet(blob)
  let ready=false,origin=device,applied=0,posts=0
  const id='1'.repeat(64)
  const fake:typeof fetch=async(url,opt)=>{
   const path=String(url),h=new Headers(opt?.headers)
   assert.equal(opt?.redirect,'error')
   assert.equal(opt?.cache,'no-store')
   if(path.endsWith('/devices'))return Response.json({devices:[{id:device,status:'paired'},{id:other,status:'blocked'}]})
   assert.ok(path.startsWith('/api/wd/v1/admin/devices/'+device+'/clipboard-'))
   const body=opt?.body?JSON.parse(String(opt.body)):null
   if(body)assert.equal(h.get('X-WD-CSRF'),csrf)
   if(path.endsWith('-sync'))return Response.json({device,enabled:body?.enabled??true,ready,session:ready?session:null})
   assert.equal(h.get('X-WD-Clip-Session'),session)
   if(body){posts++;assert.deepEqual(body,posts===1?data:{...data,receivedId:id});return new Response(null,{status:204})}
   if(applied)assert.ok(path.endsWith('?after='+id))
   return Response.json({clipboard:{...data,id,origin,expiresAt:Date.now()/1000+60}})
  }
  assert.deepEqual(await peers(signal,fake),[device])
  const link=clipboardLink(device,csrf,fake)
  await assert.rejects(link.send(signal,blob))
  assert.equal(await link.sync(signal,true),false)
  await assert.rejects(link.send(signal,blob))
  ready=true
  assert.equal(await link.sync(signal),true)
  assert.equal(await link.send(signal,blob),true)
  const apply=async(value:Blob)=>{assert.deepEqual(await packet(value),data);applied++}
  origin=other;await assert.rejects(link.receive(signal,apply))
  origin=device
  assert.equal(await link.receive(signal,apply),true)
  assert.equal(await link.receive(signal,apply),false)
  assert.equal(await link.send(signal,blob),false)
  assert.equal(applied,1);assert.equal(posts,2)
  ready=false;await link.sync(signal,false)
  await assert.rejects(link.send(signal,blob))
 })
}
test('reject unsafe target, invalid PNG and stale permission',async()=>{
 assert.throws(()=>clipboardLink('../',csrf))
 await assert.rejects(packet(new Blob(['bad'],{type:'image/png'})))
 const stale=clipboardLink(device,csrf,async()=>Response.json({device:other,enabled:true,ready:true,session}))
 await assert.rejects(stale.sync(signal,true))
})
