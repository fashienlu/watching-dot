import assert from 'node:assert/strict'
import {test} from 'node:test'
import {changeMount,changeMountAuth,validMountUrl,parseMounts,readMounts} from './dav-mounts.ts'

const id='00112233445566778899aabb'
const secret='x'.repeat(43)
test('only genuine sharing-ready state can show an active registration',()=>{
 const path='D:\\教学\\资料'
 const stored={id,path,sharing:true}
 assert.deepEqual(parseMounts({mounts:[stored],transportReady:false}).mounts,[{...stored,sharing:false}])
 assert.throws(()=>parseMounts({mounts:[stored,stored],transportReady:true}))
 assert.throws(()=>parseMounts({mounts:[{...stored,id:'../../file'}],transportReady:true}))
})
test('a server with no policy does not expose the panel', async()=>{
 assert.equal(await readMounts(undefined,async()=>new Response(null,{status:404})),undefined)
})
test('writes exactly once to fixed routes with token and requires the matching receipt',async()=>{
 let seen=0
 const request:typeof fetch=async(url,init)=>{
  seen++;assert.equal(url,'/api/webdav/mounts/unregister');assert.equal(init?.method,'POST')
  assert.equal(init?.credentials,'same-origin');assert.equal((init?.body as URLSearchParams).get('form_token'),secret)
  assert.equal((init?.body as URLSearchParams).get('id'),id)
  return Response.json({id,removed:seen===1})
 }
 assert.equal(await changeMount('unregister',id,secret,request),id)
 await assert.rejects(()=>changeMount('unregister',id,secret,request))
 await assert.rejects(()=>changeMount('unregister',id,'',request))
 assert.equal(seen,2)
})

test('directory operations stay hidden unless explicitly capable and validate their receipts',async()=>{
 const row={id,path:'D:\\fixture',sharing:false,workerReady:true}
 assert.equal(parseMounts({mounts:[row],transportReady:false}).mounts[0].workerReady,undefined)
 assert.equal(parseMounts({mounts:[row],transportReady:false,controlsReady:true}).mounts[0].workerReady,true)
 const expected={start:true,pause:false,restart:true} as const
 for(const op of ['start','pause','restart'] as const){
  assert.equal(await changeMount(op,id,secret,async(url,init)=>{
   assert.equal(url,'/api/webdav/mounts/'+op)
   assert.equal((init?.body as URLSearchParams).get('id'),id)
   return Response.json({id,workerReady:expected[op],sharing:false})
  }),id)
  await assert.rejects(()=>changeMount(op,id,secret,async()=>Response.json({id,workerReady:!expected[op]})))
 }
})


test('recognized auth and health fields remain distinct, endpoint never accepts another host or mount',()=>{
 const row={id,path:'D:\\fixture',sharing:false,enabled:true,workerReady:false,state:'unverified',authMode:'windows',url:'https://other.invalid/dav/'+id+'/'}
 const parsed=parseMounts({mounts:[row],transportReady:true,controlsReady:true}).mounts[0]
 assert.equal(parsed.state,'unverified');assert.equal(parsed.authMode,'windows');assert.equal(parsed.enabled,true);assert.equal(parsed.url,undefined);assert.equal(parsed.sharing,false)
 const origin='https://fixture.invalid';const good=origin+'/dav/'+id+'/'
 assert.equal(validMountUrl(good,id,origin),true)
 for(const bad of [good+'?token=secret',good+'#fragment','http://fixture.invalid/dav/'+id+'/', 'https://evil.invalid/dav/'+id+'/',origin+'/dav/aaaaaaaaaaaaaaaaaaaaaaaa/', 'https://someone@fixture.invalid/dav/'+id+'/'])assert.equal(validMountUrl(bad,id,origin),false)
})
test('per-mount override is one explicit POST and does not retain its credential in the body',async()=>{
 let requestBody:URLSearchParams|undefined;let requests=0
 const request:typeof fetch=async(url,init)=>{requests++;assert.equal(url,'/api/webdav/mounts/override');assert.equal(init?.method,'POST');assert.equal(init?.redirect,'error');requestBody=init?.body as URLSearchParams;assert.equal(requestBody.get('form_token'),secret);assert.equal(requestBody.get('username'),'test');assert.equal(requestBody.get('password'),'synthetic-password-123');return Response.json({id,sharing:false,workerReady:false})}
 await changeMountAuth('override',id,secret,{username:'test',password:'synthetic-password-123'},request)
 assert.equal(requestBody?.has('password'),false);assert.equal(requestBody?.has('username'),false)
 await assert.rejects(()=>changeMountAuth('override',id,secret,{username:'test',password:'short'},request));assert.equal(requests,1)
 await changeMountAuth('inherit',id,secret,undefined,async(url,init)=>{assert.equal(url,'/api/webdav/mounts/inherit');assert.equal((init?.body as URLSearchParams).has('password'),false);return Response.json({id,sharing:false,workerReady:false})})
 await assert.rejects(()=>changeMountAuth('inherit',id,secret,undefined,async()=>Response.json({id,sharing:true,workerReady:true})))
})