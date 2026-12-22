import test from 'node:test'
import assert from 'node:assert/strict'
import {verifyAck,type Command} from './notice-send.ts'
const c:Command={kind:'live',sid:'a'.repeat(32),rev:1,op:'begin',issued:100,title:'正在使用主屏',body:'测试',silent:false,picture:'',progress:-1}
const token=c.sid+'.1'
const make=(status:string)=>({kind:'text',id:'wdack.'+token,peer:'phone',at:101,out:false,body:'WDA1 '+JSON.stringify({token,op:'begin',status,allowed:true,at:101})})
test('live requires exact device acknowledgement and a fresh token',()=>{
 const e=make('promoted')
 assert.equal(verifyAck(e,'phone',c,102)?.ok,true)
 for(const bad of [{...e,out:true},{...e,peer:'stale'},{...e,id:'wrong'},{...e,body:'accepted'},{...e,kind:'notification'}])assert.equal(verifyAck(bad,'phone',c,102),undefined)
 assert.equal(verifyAck(e,'phone',c,130),undefined)
 // A late response from a slow device can look fresh against its own timestamp.
 const delayed={...e,at:132,body:'WDA1 '+JSON.stringify({token,op:'begin',status:'promoted',allowed:true,at:115})}
 assert.equal(verifyAck(delayed,'phone',c,133),undefined)
 assert.equal(verifyAck(e,'phone',{...c,rev:2},102),undefined)
})
test('delivery state cannot stand in for live status or removal',()=>{
 assert.equal(verifyAck(make('posted'),'phone',c,102)?.ok,false)
 assert.equal(verifyAck(make('removed'),'phone',c,102)?.ok,false)
 assert.equal(verifyAck(make('ongoing-denied'),'phone',c,102)?.ok,true)
})
import {mainScreenNotices} from './notice-send.ts'
test('authenticated adapter checks target and QA never grants a control lease',async()=>{
 const peer='b'.repeat(32), token='q'.repeat(48)
 let command:Command|undefined
 const http:typeof fetch=async(url,init)=>{
  if(String(url).endsWith('/devices'))return Response.json({devices:[{id:peer,status:'paired'}]})
  if(String(url).endsWith('/display-policy'))return Response.json({hidden:[]})
  if(init?.method==='POST'){
   assert.equal(new Headers(init.headers).get('X-WD-CSRF'),token)
   const sent=JSON.parse(String(init.body));command=JSON.parse(sent.body.slice(5))
   return Response.json({...sent,seq:10,source:'big',target:peer})
  }
  if(!command||String(url).includes('after=0&'))return Response.json({events:[],nextAfter:0})
  const c=command, at=c.issued, key=c.sid+'.'+c.rev
  return Response.json({events:[{seq:11,source:peer,target:'big',at,id:'wdack.'+key,kind:'text',
   body:'WDA1 '+JSON.stringify({at,op:c.op,token:key,status:c.op==='end'?'removed':'ongoing',allowed:false})}],nextAfter:11})
 }
 for(const qa of [true,false]){
  const session=mainScreenNotices(peer,token,http,'d'.repeat(32),'测试',qa)
  assert.equal(session.valid(),false)
  assert.equal((await session.begin()).notificationLease,!qa)
  assert.equal((await session.update()).rev,2)
  assert.equal((await session.end()).status,'removed')
  assert.equal(session.valid(),false)
  await assert.rejects(session.update())
 }
})
