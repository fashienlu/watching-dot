import {test} from 'node:test'
import assert from 'node:assert/strict'
import {configuredIngresses, callableModels, management, protocols, requestRoutes} from './codex-proxy-inventory.ts'
test('uses only server-advertised literal model IDs',()=>{
 const items=callableModels(['gpt-6.3-astra','quant/test:q4','gpt-6.3-astra','bad\nvalue',' bad ',0])
 assert.deepEqual(items.map(x=>x.id),['gpt-6.3-astra','quant/test:q4'])
 assert.deepEqual(items[0].protocols,protocols)
 assert.deepEqual(callableModels(undefined),[])
})
const ingresses=configuredIngresses({easytier:'10.1.1.1',tailscaleIp:'100.64.0.1',tailscaleDns:'host.example.ts.net'})
test('exactly four configured addresses preserve the actual path allowlist',()=>{
 assert.deepEqual(ingresses.map(x=>x.id),['loopback','easytier','tail-ip','tail-dns'])
 const et=ingresses.find(x=>x.id==='easytier')!
 assert.equal(et.base,'http://10.1.1.1:18451')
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
test('validated receipt puts public API first and preserves all private entries',()=>{
 const hosts={easytier:'10.1.1.1',tailscaleIp:'100.64.0.1',tailscaleDns:'host.example.ts.net'}
 const r={configured:true,url:'https://wd-example.invalid:8443/codex/v1',verifiedAtUnixMs:Date.now(),isRealtime:false}
 const result=configuredIngresses(hosts,r)
 assert.deepEqual(result.map(x=>x.id),['public-funnel','loopback','easytier','tail-ip','tail-dns'])
 assert.equal(result[0].base+'/v1',r.url)
 assert.deepEqual(requestRoutes(result[0]),['/v1/responses','/v1/models','/v1/chat/completions'])
 assert.ok(requestRoutes(result[0]).every(x=>x.startsWith('/v1/')))
 for(const bad of [undefined,{...r,configured:false},{...r,url:'https://bad.ts.net:8443/codex/v1'},{...r,isRealtime:true},{...r,verifiedAtUnixMs:Date.now()+120000},{...r,verifiedAtUnixMs:0}]){
  assert.deepEqual(configuredIngresses(hosts,bad).map(x=>x.id),['loopback','easytier','tail-ip','tail-dns'])
 }
})
