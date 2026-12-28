import {test} from 'node:test'
import assert from 'node:assert/strict'
import {tokenLines,quotaLines,modelLabel,type TokenPoint} from './meter-history.ts'
const row=(key:string,model:string|null,kind:string,at:number,totalTokens:number):TokenPoint=>({key,model,kind,at,totalTokens,inputTokens:totalTokens-1,cachedInputTokens:0,outputTokens:1,reasoningOutputTokens:0,requests:1})
test('Token grouping separates official, estimate and unknown; filters through server, preserves actual metrics',()=>{
 const rows=[row('a','gpt-6.1-terra','official',100,10),row('b','gpt-6.1-terra','official',100,20),row('a',null,'estimated',100,30),row('b',null,'unknown',200,0)]
 const all=tokenLines(rows,'totalTokens','total',new Map())
 assert.deepEqual(all.map(a=>a.data),[[[100,30]],[[100,30]]])
 assert.equal(tokenLines(rows,'inputTokens','key',new Map([['a','A'],['b','B']])).length,3)
 const models=tokenLines(rows,'outputTokens','model',new Map())
 assert.equal(models.length,2);assert.ok(models.some(x=>x.name.includes('未知模型')))
 assert.equal(modelLabel('__unknown__'),'未知模型')
})
test('quota chart uses actual observations, splits reset, and preserves weekly percentages',()=>{
 const lines=quotaLines([{account:'a',observations:3,sampled:false,points:[
 {at:100,phase:'after',snapshot:{five:{remaining:20,reset:1000},week:{remaining:74,reset:9000}}},
 {at:200,phase:'after',snapshot:{five:{remaining:18,reset:1001},week:{remaining:74,reset:9000}}},
 {at:300,phase:'after',snapshot:{five:{remaining:90,reset:5000},week:{remaining:73,reset:9000}}}
 ]}])
 assert.deepEqual(lines[0].data,[[100,20,1000],[200,18,1001],[250,null,null],[300,90,5000]])
 assert.deepEqual(lines[1].data,[[100,74,9000],[200,74,9000],[300,73,9000]])
})
test('quota labels distinguish sources only when required',()=>{
 const source={account:'a',observations:0,sampled:false,points:[]}
 assert.deepEqual(quotaLines([source]).map(x=>x.name),['5小时','周额度'])
 assert.deepEqual(quotaLines([source,{...source,account:'b'}]).map(x=>x.name),['账号 1 · 5小时','账号 1 · 周额度','账号 2 · 5小时','账号 2 · 周额度'])
})
