import {test} from 'node:test'
import assert from 'node:assert/strict'
import {configuredIngresses, callableModels, management, protocols, requestRoutes} from './codex-proxy-inventory.ts'
test('uses only server-advertised literal model IDs',()=>{
 const items=callableModels(['gpt-6.3-astra','quant/test:q4','gpt-6.3-astra','bad\nvalue',' bad ',0])
 assert.deepEqual(items.map(x=>x.id),['gpt-6.3-astra','quant/test:q4'])
 assert.deepEqual(items[0].protocols,protocols)
 assert.deepEqual(callableModels(undefined),[])
})
const ingresses=configuredIngresses({easytier:'10.0.0.10',tailscaleIp:'100.64.0.1',tailscaleDns:'host.example.ts.net'})
test('exactly four configured addresses preserve the actual path allowlist',()=>{
 assert.deepEqual(ingresses.map(x=>x.id),['loopback','easytier','tail-ip','tail-dns'])
 const et=ingresses.find(x=>x.id==='easytier')!
 assert.equal(et.base,'http://10.0.0.10:18451')
 assert.deepEqual(requestRoutes(et),['/v1/responses','/v1/models','/v1/chat/completions'])
 const https=ingresses.find(x=>x.id==='tail-dns')!
 assert.ok(https.base.startsWith('https://')&&https.base.endsWith('/codex'))
 assert.equal(new URL(https.base+'/v1').pathname,'/codex/v1')
 assert.equal(new URL(https.base).port,'')
 for(const item of ingresses.filter(x=>x!==https)) assert.equal(new URL(item.base).port,'18451')
 assert.ok(!requestRoutes(https).some(s=>s.startsWith('/api/')))
 for(const id of ['loopback','tail-ip']) assert.ok(requestRoutes(ingresses.find(x=>x.id===id)!).includes('/api/chat'))
 assert.equal(management.upstream,'http://127.0.0.1:18452/admin/v1/status')
 assert.ok(!ingresses.some(x=>x.base.includes(':18452')))
})

test('unconfigured or invalid external addresses are omitted, never exposed as examples',()=>{
 assert.deepEqual(configuredIngresses({}).map(x=>x.id),['loopback'])
 assert.deepEqual(configuredIngresses({easytier:'easytier.invalid',tailscaleIp:'192.168.1.1',tailscaleDns:'tail-dns.invalid'}).map(x=>x.id),['loopback'])
 assert.equal(ingresses.find(x=>x.id==='tail-dns')!.base,'https://host.example.ts.net/codex')
 assert.equal(ingresses.find(x=>x.id==='tail-ip')!.base,'http://100.64.0.1:18451')
})
