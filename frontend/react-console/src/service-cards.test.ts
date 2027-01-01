import {test} from 'node:test'
import assert from 'node:assert/strict'
import {countStates,serviceCards,stateText} from './service-cards.ts'
const row=(id:string,status='healthy',label='',parentId?:string)=>({id,status,label,name:id,parentId})
test('removes only GUI-managed rows, merges registered DAV mounts and nests OBS Notifier',()=>{
 const cards=serviceCards([row('ssh'),row('easytier'),row('tailscale'),row('piulink'),row('codex-proxy'),row('webdav-c'),row('webdav-d','stopped'),row('obs-desktop'),row('obs-notifier','healthy','','obs-desktop')])
 assert.deepEqual(cards.map(c=>c.s.id),['webdav','codex-proxy','obs-desktop'])
 assert.deepEqual(cards[0].mounts.map(c=>c.id),['webdav-c','webdav-d'])
 assert.equal(cards[2].children[0].id,'obs-notifier')
})
test('distinguishes running, intentionally stopped, and abnormal or unverified',()=>{
 assert.deepEqual(stateText(row('recorder')),{text:'运行中',tone:'ok'})
 assert.equal(stateText(row('obs-desktop','stopped','未录像')).text,'未运行')
 assert.equal(stateText(row('obs-desktop','degraded','未录像')).text,'异常')
 assert.equal(stateText(row('recorder','offline')).tone,'error')
 assert.equal(stateText(row('obs-notifier','unknown')).text,'状态未确认')
 assert.equal(stateText(row('recorder','degraded')).tone,'error')
})
test('fixed devices and relay never count as services',()=>{
 const cards=serviceCards([row('tv'),row('relay'),row('obs-camera'),row('obs-desktop'),row('webdav-c'),row('webdav-d')])
 assert.deepEqual(cards.map(c=>c.s.id),['webdav','obs-desktop'])
 assert.deepEqual(countStates([row('tv'),row('obs-camera','offline'),row('relay')]),{ok:0,error:0,muted:0,unknown:0})
 assert.equal(cards[0].mounts.length,2)
 assert.deepEqual(serviceCards([row('relay')]),[])
})

test('shows the new device link name without changing the service identity or state',()=>{
 const [card]=serviceCards([{...row('receiver'),name:'legacy receiver'}])
 assert.equal(card.s.name,'Flip2 推送')
 assert.equal(card.s.id,'receiver')
 assert.equal(card.s.status,'healthy')
})
test('omits legacy clipboard sync rows but keeps messaging and other service cards',()=>{
 const cards=serviceCards([row('clipboard'),row('Clipboard_Sync'),row('wd-clipboard-sync'),
  {...row('old-wd-sync'),name:'剪贴板同步'},row('receiver'),row('obs-camera'),row('webdav-c')])
 assert.deepEqual(cards.map(c=>c.s.id),['webdav','receiver'])
})
test('manager is independent of zero, stopped, failed, and active mounts',()=>{
 for(const statuses of [[],['stopped','stopped'],['offline','degraded'],['healthy','stopped']]){
   const mounts=statuses.map((status,i)=>row(i===0?'webdav-c':'webdav-d',status))
   const [card]=serviceCards([row('webdav'),...mounts])
   assert.equal(card.s.status,'healthy')
   assert.equal(stateText(card.s).text,'管理正常')
   assert.equal(card.mounts.length,mounts.length)
 }
 assert.equal(serviceCards([row('webdav-c')])[0].s.status,'unknown')
 assert.equal(serviceCards([row('webdav','degraded'),row('webdav-c')])[0].s.status,'degraded')
})
test('unverified and unfamiliar states stay separate from stopped and failed',()=>{
 assert.deepEqual(countStates(['healthy','unverified','unknown','pending','stopped','disabled','degraded'].map(v=>row('s',v))),{ok:1,unknown:3,muted:2,error:1})
})
test('notifier failure does not downgrade desktop or disappear without parent metadata',()=>{
 const rows=[row('obs-desktop'),row('obs-notifier','degraded','','obs-desktop')]
 assert.equal(serviceCards(rows)[0].s.status,'healthy')
 assert.equal(serviceCards([rows[0],row('obs-notifier')]).length,2)
})
