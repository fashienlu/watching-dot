import test from 'node:test'
import assert from 'node:assert/strict'
import {catalog,slot,defaults,move,restore} from './widgets.ts'
test('37 unique catalog entries in prototype order',()=>{
 assert.deepEqual(catalog.map(x=>x.id),Array.from({length:37},(_,i)=>i+1))
 assert.equal(new Set(catalog.map(x=>x.title)).size,37)
 assert.equal(new Set(catalog.map(x=>x.group)).size,6)
})
test('persist size, order, visibility and intentional empty layout',()=>{
 const list=move([{...slot(1),hidden:true,w:4},slot(36)],0,1)
 assert.equal(list[0].id,36)
 assert.deepEqual(restore(JSON.stringify(list)),list)
 assert.deepEqual(restore('[]'),[])
 for(const v of ['bad',JSON.stringify([slot(1),slot(1)]),'[null]','[{"id":37}]'])assert.deepEqual(restore(v),defaults())
})
test('37 remains opt-in and survives width, move and hide without changing original defaults',()=>{
 assert.deepEqual(defaults().map(x=>x.id),[1,7,19,35])
 const extra={...slot(37),w:1,hidden:true}
 const next=move([...defaults(),extra],4,0)
 assert.deepEqual(restore(JSON.stringify(next)),next)
 assert.equal(catalog[36].title,'自动化')
})
