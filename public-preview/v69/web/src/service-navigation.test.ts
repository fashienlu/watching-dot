import {test} from 'node:test'
import assert from 'node:assert/strict'
import {parseServicePrefs,orderedServiceIds,toggleServicePin,moveService,serviceIdFromHash,serviceHash,serviceDisplayName} from './service-navigation.ts'
test('deep links and legacy messages map to same service; invalid paths rejected',()=>{assert.equal(serviceIdFromHash('#history'),'receiver');assert.equal(serviceIdFromHash('#messages'),'receiver');assert.equal(serviceIdFromHash(serviceHash('obs-camera')),'obs-camera');assert.equal(serviceIdFromHash('#service/../foo'),undefined);assert.equal(serviceDisplayName('receiver','Flip2 推送'),'消息')})
test('pins order reliably, new rows appended, vanished rows hidden, duplicates normalized',()=>{const p=parseServicePrefs({order:['b','b','gone'],pinned:['c','c',{},'gone']});assert.deepEqual(orderedServiceIds(['a','b','c','d'],p),['c','b','a','d']);assert.deepEqual(toggleServicePin(p,'c').pinned,['gone'])})
test('move inside pin groups, do not cross pin boundary',()=>{let p={order:['a','b','c','d'],pinned:['a','b']};assert.equal(moveService(p,['a','b','c','d'],'b',1),p);p=moveService(p,['a','b','c','d'],'b',-1);assert.deepEqual(orderedServiceIds(['a','b','c','d'],p),['b','a','c','d']);p=moveService(p,['a','b','c','d'],'d',-1);assert.deepEqual(orderedServiceIds(['a','b','c','d'],p),['b','a','d','c'])})
test('reorder while offline preserves hidden slots and unpin restores relative order',()=>{
 const p={order:['a','offline','pin','b'],pinned:['pin']}
 const next=moveService(p,['pin','a','b'],'b',-1)
 assert.deepEqual(next.order,['b','offline','pin','a'])
 const restored=parseServicePrefs(JSON.parse(JSON.stringify(next)))
 assert.deepEqual(orderedServiceIds(['a','offline','b','pin'],toggleServicePin(restored,'pin')),next.order)
 assert.deepEqual(p.order,['a','offline','pin','b'])
})
test('all visibility and pin masks preserve unrelated slots',()=>{
 const ids=['a','b','c','d']
 let checked=0
 for(let v=1;v<16;v++)for(let mask=0;mask<16;mask++){
  const visible=ids.filter((_,i)=>v&(1<<i))
  const pinned=ids.filter((_,i)=>mask&(1<<i))
  const prefs={order:ids,pinned}
  const shown=orderedServiceIds(visible,prefs)
  for(const id of shown)for(const delta of [-1,1] as const){
   const other=shown[shown.indexOf(id)+delta]
   const next=moveService(prefs,visible,id,delta)
   const swap=other!==undefined && pinned.includes(id)===pinned.includes(other)
   assert.deepEqual(next.order,ids.map(x=>!swap?x:x===id?other:x===other?id:x))
   checked++
  }
 }
 assert.equal(checked,1024)
})
