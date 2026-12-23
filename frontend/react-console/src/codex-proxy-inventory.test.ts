import {test} from 'node:test'
import assert from 'node:assert/strict'
import {configuredIngresses, callableModels, ingresses, management, protocols, requestRoutes} from './codex-proxy-inventory.ts'
test('uses only server-advertised literal model IDs',()=>{
 const items=callableModels(['gpt-6.3-astra','quant/test:q4','gpt-6.3-astra','bad\nvalue',' bad ',0])
 assert.deepEqual(items.map(x=>x.id),['gpt-6.3-astra','quant/test:q4'])
 assert.deepEqual(items[0].protocols,protocols)
 assert.deepEqual(callableModels(undefined),[])
})
test('every private address preserves the actual path allowlist',()=>{
 const et=ingresses.find(x=>x.id==='easytier')!
 assert.equal(et.base,'http://easytier.invalid:18451')
 assert.deepEqual(requestRoutes(et),['/v1/responses','/v1/models','/v1/chat/completions'])
 const https=ingresses.find(x=>x.id==='tail-dns')!
 assert.ok(https.base.startsWith('https://')&&https.base.endsWith('/codex'))
 assert.equal(new URL(https.base+'/v1').pathname,'/codex/v1')
 assert.equal(new URL(https.base).port,'')
 for(const item of ingresses.filter(x=>x!==https)) assert.equal(new URL(item.base).port,'18451')
 assert.ok(!requestRoutes(https).some(s=>s.startsWith('/api/')))
 for(const id of ['loopback','tail-ip','tail-dns-direct']) assert.ok(requestRoutes(ingresses.find(x=>x.id===id)!).includes('/api/chat'))
 assert.equal(management.upstream,'http://127.0.0.1:18452/admin/v1/status')
 assert.ok(!ingresses.some(x=>x.base.includes(':18452')))
})

test('configured host preserves HTTPS path and HTTP port',()=>{
 const items=configuredIngresses({'tail-dns.invalid':'host.example','easytier.invalid':'10.240.10.39'})
 assert.equal(items.find(x=>x.id==='tail-dns')!.base,'https://host.example/codex')
 assert.equal(items.find(x=>x.id==='easytier')!.base,'http://10.240.10.39:18451')
})

