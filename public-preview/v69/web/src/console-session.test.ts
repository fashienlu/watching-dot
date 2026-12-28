import {test} from 'node:test'
import assert from 'node:assert/strict'
import {createConsoleSession} from './console-session.ts'

test('disabled entry aborts pending reads, clears the grant and rejects later writes locally', async()=>{
 let calls=0, clears=0, notices=0
 const session=createConsoleSession(async(input,init)=>{
  calls++
  if(input==='/api/slow')return new Promise<Response>((_,reject)=>{
   init?.signal?.addEventListener('abort',()=>reject(init.signal?.reason))
  })
  return new Response(null,{status:403,headers:{'X-WD-Console':'disabled'}})
 },()=>{clears++})
 session.subscribe(()=>notices++)
 const slow=session.send('/api/slow',{signal:new AbortController().signal})
 await Promise.all([assert.rejects(slow),assert.rejects(session.send('/api/resources/current'))])
 await assert.rejects(session.send('/api/change',{method:'POST'}))
 assert.deepEqual([session.snapshot(),clears,notices,calls],['disabled',1,1,2])
})
test('feature denial and temporary outage preserve the session, status denial locks it', async()=>{
 for(const code of [401,403]){
  const session=createConsoleSession(async input=>new Response(null,{status:input==='/api/outage'?503:code}),()=>{})
  await session.send('/api/feature')
  await session.send('/api/outage')
  assert.equal(session.snapshot(),'open')
  await assert.rejects(session.send('/api/status'))
  assert.equal(session.snapshot(),'unauthorized')
 }
})
