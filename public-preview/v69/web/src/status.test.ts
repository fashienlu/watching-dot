import {test} from 'node:test'
import assert from 'node:assert/strict'
import {parseSnapshot,loadStatus} from './status.ts'
const at='2026-12-15T14:25:00Z'
const svc={id:'obs',name:'桌面录屏',status:'healthy',label:'正在录像'}
test('maps service status',()=>assert.equal(parseSnapshot({at,services:[svc]}).services[0].label,'正在录像'))
test('rejects duplicate rows and malformed payloads',()=>{assert.throws(()=>parseSnapshot({at,services:[svc,svc]}));assert.throws(()=>parseSnapshot({at:null,services:[]}))})
test('uses same origin read and reports denied response',async()=>{await assert.rejects(loadStatus(new AbortController().signal,async(url, options)=>{assert.equal(url,'/api/status');assert.equal(options?.credentials,'same-origin');return new Response(null,{status:401})}),/未获授权/)})
