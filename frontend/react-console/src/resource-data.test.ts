import {test} from 'node:test';import assert from 'node:assert/strict';import {parseHistory,splitCpu} from './resource-data.ts'
const h=parseHistory({labels:{a:'主服务',b:'低占用',c:'占用边界'},points:[{t:1000,v:{a:4,b:0.3,c:3}},{t:2000,v:{a:3,c:2}}]})
test('3% uses peak, exactly 3 stays visible',()=>{const g=splitCpu(h,3);assert.deepEqual(g.major,['a','c']);assert.deepEqual(g.other,['b']);assert.equal(g.value(h.points[0],'__other__'),0.3)})
test('threshold recomputes aggregate, missing samples stay null',()=>{const g=splitCpu(h,5);assert.deepEqual(g.other,['a','b','c']);assert.equal(g.value(h.points[1],'__other__'),5);assert.equal(splitCpu(h,3).value(h.points[1],'__other__'),null)})
test('rejects duplicate timestamps and strips bad fields',()=>{assert.throws(()=>parseHistory({labels:{a:'X'},points:[{t:1,v:{}},{t:1,v:{}}]}));assert.deepEqual(parseHistory({labels:{a:'X'},points:[{t:1,v:{a:'bad',z:2}}]}).points[0].v,{})})
