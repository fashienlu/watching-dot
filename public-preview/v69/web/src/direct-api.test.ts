import test from 'node:test'
import assert from 'node:assert/strict'
import {directRequests} from './direct-api.ts'
const signal=new AbortController().signal,csrf='z'.repeat(43)
const t={id:'a'.repeat(64),device:'b'.repeat(32),approved:false,expires:Math.floor(Date.now()/1000)+60,
 intent:{entries:2,bytes:8,upload:true,certificate:'C'.repeat(64),manifest:'D'.repeat(64)}}
test('direct approval and withdrawal bind exact device, file intent and CSRF',async()=>{
 for(const allow of [true,false]){
  let n=0
  await directRequests(signal,{t,csrf,allow},async(path,opts)=>{
   assert.equal(path,'/api/wd/v1/admin/direct')
   assert.equal(opts?.redirect,'error')
   if(++n===1){
    assert.equal(opts?.method,'POST')
    assert.equal(new Headers(opts.headers).get('X-WD-CSRF'),csrf)
    assert.deepEqual(JSON.parse(String(opts.body)),{id:t.id,device:t.device,intent:t.intent,allow})
    return Response.json({accepted:true})
   }
   return Response.json({tickets:[]})
  })
  assert.equal(n,2)
 }
})
test('reject stale approval, duplicate IDs, invalid device and certificate',async()=>{
 let sent=false
 await assert.rejects(directRequests(signal,{t:{...t,expires:1},csrf,allow:true},async()=>{sent=true;return Response.error()}))
 assert.equal(sent,false)
 for(const tickets of [[t,t],[{...t,device:'../'}],[{...t,intent:{...t.intent,certificate:'invalid'}}]]){
  await assert.rejects(directRequests(signal,undefined,async()=>Response.json({tickets})))
 }
})
