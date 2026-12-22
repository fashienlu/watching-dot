import test from 'node:test'
import assert from 'node:assert/strict'
import {controlMedia,mediaAllowed} from './media-controls.ts'
const signal=new AbortController().signal,token='Z'.repeat(48)
const now={online:true,enabled:true,capture:'recording',pending:null}
test('does not post camera commands when pending, stale, offline or forged',async()=>{
 for(const data of [{...now,pending:{}},{...now,online:false},{...now,stale:true},{...now,enabled:false}]){
  let calls=0
  await assert.rejects(controlMedia('restart',token,signal,async(_path,init)=>{
   calls++;assert.notEqual(init?.method,'POST');return Response.json(data)
  }),/status changed/)
  assert.equal(calls,1)
 }
 await assert.rejects(controlMedia('restart','',signal,async()=>{throw Error('network called')}),/authorization/)
 assert.equal(mediaAllowed('on',{enabled:false}),true)
})
test('posts one fixed form and rejects an ambiguous receipt without retry',async()=>{
 let writes=0
 await assert.rejects(controlMedia('restart',token,signal,async(path,init)=>{
  if(init?.method!=='POST')return Response.json(now)
  writes++
  assert.equal(path,'/api/services/obs-camera/native/control')
  assert.deepEqual(Object.fromEntries(init.body as URLSearchParams),{action:'restart',form_token:token})
  return Response.json({accepted:false},{status:202})
 }),/invalid receipt/)
 assert.equal(writes,1)
})


test('only addresses the desktop OBS window and verifies its reported visibility',async()=>{
 for(const [command,action,visibility] of [['showWindow','show','visible'],['hideWindow','hide','hidden']] as const){
  for(const state of [visibility,'missing',visibility==='visible'?'hidden':'visible']){
   let writes=0
   const work=controlMedia(command,token,signal,async(path,init)=>{
    if(init?.method!=='POST')return Response.json({at:Date.now(),services:[]})
    writes++
    assert.equal(path,'/api/services/obs-desktop/window')
    assert.deepEqual(Object.fromEntries(init.body as URLSearchParams),{window:action,form_token:token})
    return Response.json({ok:true,states:{'obs-desktop':state,'obs-camera':visibility}})
   })
   if(state===visibility)await work;else await assert.rejects(work,/invalid receipt/)
   assert.equal(writes,1)
  }
 }
})
