import {test} from 'node:test'
import assert from 'node:assert/strict'
import {projectWebDav} from './src/webdav-manager.mjs'
const manager={id:'webdav-manager',name:'WebDAV 管理',status:'healthy',label:'管理正常'}
for(const states of [[],['stopped','stopped'],['offline','offline'],['degraded','healthy'],['healthy','healthy']])test('manager independent: '+states.join(','),()=>{
 const drives=states.map((status,i)=>({id:i===0?'webdav-c':'webdav-d',status,label:status}))
 const projected=projectWebDav([manager,...drives])
 assert.equal(projected.length,1);assert.equal(projected[0].status,'healthy');assert.deepEqual(projected[0].drives,drives)
})
test('manager failure independent of healthy child',()=>{
 const [r]=projectWebDav([{...manager,status:'degraded'},{id:'webdav-c',status:'healthy'}]);assert.equal(r.status,'degraded')
})
test('legacy mounts do not imply manager state',()=>{
 const [r]=projectWebDav([{id:'webdav-c',status:'offline'}]);assert.equal(r.status,'unknown');assert.equal(r.drives[0].status,'offline')
})
