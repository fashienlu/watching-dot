import {test} from 'node:test'
import assert from 'node:assert/strict'
import {effectiveLayout,readPage} from './layout.ts'
test('browser signals including desktop site and tablet',()=>{
 for(const [ua,ch,result] of [['Android Mobile',true,'mobile'],['iPhone',undefined,'mobile'],['Linux; Android',false,'mobile'],['X11; Linux x86_64',false,'desktop'],['Windows NT',undefined,'desktop'],['unknown',true,'mobile']] as const)assert.equal(effectiveLayout('auto',ua,ch),result)
})
test('manual modes override browser signals',()=>{
 assert.equal(effectiveLayout('desktop','Android Mobile',true),'desktop')
 assert.equal(effectiveLayout('mobile','Windows NT',false),'mobile')
})
test('routes survive hash navigation',()=>{
 for(const [hash,result] of Object.entries({'#settings':'settings','#history':'history','#messages':'messages','#services':'services','#tools':'devices'}))assert.equal(readPage(hash),result)
})
