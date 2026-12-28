import assert from 'node:assert/strict'
import test from 'node:test'
import {fetchDeviceFile,folder,listUrl,names,uploadDeviceFile} from './device-files.ts'
test('lists only supported roots and safely encodes chosen path',()=>{
 assert.deepEqual(names({online:true,roots:{Download:'x',Unknown:'y'}}),[{key:'Download',label:'下载'}])
 assert.throws(()=>names({online:false,roots:{Download:'x'}}))
 const u=new URL(listUrl('flip','Download',['空 格','a#?']),'https://fixture.invalid')
 assert.equal(u.searchParams.get('path'),'空 格/a#?')
 assert.throws(()=>listUrl('flip','Download',['../b']))
 assert.throws(()=>listUrl('flip','Download',Array(9).fill('a')))
})
test('discards hidden entries and bounds listing',()=>{
 assert.deepEqual(folder({entries:[{name:'.hidden',directory:true},{name:'visible',directory:false}]}),{clipped:false,entries:[{name:'visible',directory:false}]})
 assert.throws(()=>folder({entries:Array(201).fill({})}))
})
test('downloads only selected files with a bounded octet stream',async()=>{
 const signal=new AbortController().signal
 let called=0
 const request:typeof fetch=async(u,o)=>{
  called++;const url=new URL(String(u),'https://fixture.invalid')
  assert.equal(url.pathname,'/api/device-files/flip/download')
  assert.equal(url.searchParams.get('name'),'示例.txt')
  assert.equal(o?.redirect,'error')
  return new Response('test',{headers:{'Content-Type':'application/octet-stream','Content-Length':'4'}})
 }
 assert.equal(await (await fetchDeviceFile('flip','Download',['fixture'],'示例.txt',signal,request)).text(),'test')
 await assert.rejects(fetchDeviceFile('flip','Download',[],'../file',signal,request))
 assert.equal(called,1)
 for(const len of ['1','999999999','8'])await assert.rejects(fetchDeviceFile('flip','Download',[],'示例.txt',signal,async()=>new Response('test',{headers:{'Content-Type':'application/octet-stream','Content-Length':len}})))
})

test('uploads once without overwrite and accepts only matching receipt',async()=>{
 const f=new File(['sample'],'测试.txt'), signal=new AbortController().signal
 let sent=0
 const request:typeof fetch=async(u,o)=>{
  sent++;const url=new URL(String(u),'https://fixture.invalid')
  assert.equal(url.pathname,'/api/device-files/flip/upload')
  assert.equal(url.searchParams.get('overwrite'),'0')
  assert.equal(url.searchParams.get('path'),'fixture')
  assert.equal(o?.method,'POST')
  assert.equal(new Headers(o?.headers).get('x-console-form'),'a'.repeat(48))
  assert.equal(o?.body,f)
  return Response.json({ok:true,name:f.name})
 }
 assert.equal(await uploadDeviceFile('flip','Download',['fixture'],f,'a'.repeat(48),signal,request),f.name)
 await assert.rejects(uploadDeviceFile('flip','Download',['fixture'],f,'',signal,request))
 assert.equal(sent,1)
 let conflicts=0
 await assert.rejects(uploadDeviceFile('flip','Download',[],f,'a'.repeat(48),signal,async()=>{conflicts++;return new Response(null,{status:409})}))
 assert.equal(conflicts,1)
 await assert.rejects(uploadDeviceFile('flip','Download',[],f,'a'.repeat(48),signal,async()=>Response.json({ok:true,name:'not-it'})))
})
