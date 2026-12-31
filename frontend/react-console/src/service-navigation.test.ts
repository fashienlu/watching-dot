import {test} from 'node:test'
import assert from 'node:assert/strict'
import {toggleTile,visibleTiles,parseServicePrefs,orderedServiceIds,toggleServicePin,moveService,serviceIdFromHash,serviceHash,serviceDisplayName} from './service-navigation.ts'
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

test('tiles persist separately from menu visibility and reorder across hidden slots',()=>{
 const ids=['a','b','c','_resources']
 let p=toggleTile(parseServicePrefs({order:ids}),'b')
 p=moveService(p,visibleTiles(ids,p),'a',1)
 p=parseServicePrefs(JSON.parse(JSON.stringify(toggleTile(p,'_resources'))))
 assert.deepEqual(visibleTiles(ids,p),['c','a'])
 assert.deepEqual(orderedServiceIds(ids,p),['c','b','a','_resources'])
 assert.deepEqual(visibleTiles(ids,toggleTile(toggleTile(p,'a'),'c')),[])
 assert.deepEqual(visibleTiles(ids,toggleTile(p,'b')),['c','b','a'])
})
