import {test} from 'node:test'
import assert from 'node:assert/strict'
import {banners} from './banners.ts'
const signal=new AbortController().signal
test('only reads dedicated toggle endpoint on entry',async()=>{const result=await banners(signal,async(url,opt)=>{assert.equal(url,'/api/wd/v1/admin/windows-banners');assert.equal(opt?.method,'GET');assert.equal(opt?.credentials,'same-origin');return Response.json({enabled:true})});assert.equal(result,true)})
test('writes only the enabled boolean once and checks response',async()=>{let calls=0;const token='Z'.repeat(48);await assert.rejects(()=>banners(signal,async(_url,opt)=>{calls++;assert.equal(opt?.method,'PUT');assert.equal(new Headers(opt?.headers).get('x-wd-csrf'),token);assert.equal(opt?.body,'{"enabled":false}');return Response.json({enabled:true})},{enabled:false,csrf:token}));assert.equal(calls,1)})
test('without CSRF no write is attempted',async()=>{await assert.rejects(()=>banners(signal,async()=>{assert.fail('unexpected request')},{enabled:false,csrf:''}))})
