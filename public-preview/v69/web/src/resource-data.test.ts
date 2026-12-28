import {test} from 'node:test';import assert from 'node:assert/strict';import {parseHistory,splitCpu} from './resource-data.ts'
const h=parseHistory({labels:{a:'主服务',b:'低占用',c:'占用边界'},points:[{t:1000,v:{a:4,b:0.3,c:3}},{t:2000,v:{a:3,c:2}}]})
test('3% uses peak, exactly 3 stays visible',()=>{const g=splitCpu(h,3);assert.deepEqual(g.major,['a','c']);assert.deepEqual(g.other,['b']);assert.equal(g.value(h.points[0],'__other__'),0.3)})
test('threshold recomputes aggregate, missing samples stay null',()=>{const g=splitCpu(h,5);assert.deepEqual(g.other,['a','b','c']);assert.equal(g.value(h.points[1],'__other__'),5);assert.equal(splitCpu(h,3).value(h.points[1],'__other__'),null)})
test('rejects duplicate timestamps and strips bad fields',()=>{assert.throws(()=>parseHistory({labels:{a:'X'},points:[{t:1,v:{}},{t:1,v:{}}]}));assert.deepEqual(parseHistory({labels:{a:'X'},points:[{t:1,v:{a:'bad',z:2}}]}).points[0].v,{})})

import {latestServiceResource} from './resource-data.ts'
test('combines WebDAV CPU and private memory only when both samples are present',()=>{
 const t=100000
 const both={t,v:{'webdav-c:main':0,'webdav-d:main':3.5}}
 assert.equal(latestServiceResource(both,'cpu','webdav',t),3.5)
 assert.equal(latestServiceResource(both,'memMiB','webdav',t),3.5)
 assert.equal(latestServiceResource(both,'gpu','webdav',t),undefined)
 assert.equal(latestServiceResource({t,v:{'webdav-c:main':7}},'cpu','webdav',t),undefined)
 assert.equal(latestServiceResource(both,'cpu','webdav',t+31000),undefined)
})
test('system:main is labeled total usage across graph/tooltip and never merged into Other; raw values unchanged',()=>{
 const v={'system:main':1.234,'a':0.75};const h=parseHistory({labels:{'system:main':'Big · 系统',a:'其他服务'},points:[{t:1000,v}]})
 assert.equal(h.labels['system:main'],'系统总用量')
 assert.equal(h.labels.a,'其他服务')
 assert.deepEqual(h.points[0].v,v)
 const g=splitCpu(h,3);assert.deepEqual(g.major,['system:main']);assert.deepEqual(g.other,['a']);assert.equal(g.value(h.points[0],'__other__'),0.75)
})
