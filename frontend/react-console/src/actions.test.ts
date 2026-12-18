import {test} from 'node:test'
import assert from 'node:assert/strict'
import {actionAllowed,submitAction} from './actions.ts'
import {parseSnapshot} from './status.ts'
const id='obs-desktop', token='X'.repeat(48)
const mk=()=>({at:Date.now(),controls:[id],services:[{id,name:'桌面录屏',status:'healthy',label:'正在录像'}]})
test('production timestamps are numeric',()=>{const s=mk();assert.equal(parseSnapshot(s).at,s.at)})
test('stale/locked or undeclared service cannot mutate',()=>{const base=parseSnapshot(mk());assert(!actionAllowed({...base,at:Date.now()-25000},id,'stop'));assert(!actionAllowed(base,'receiver','start'));assert(!actionAllowed({...base,services:base.services.map(s=>({...s,parentId:'down'}))},id,'restart'))})
test('posts once with current grant and validates ticket',async()=>{const seen:string[]=[];const t=Date.now();const req:typeof fetch=async(url,opt)=>{seen.push(String(url));if(seen.length===1)return Response.json(mk());assert.equal(opt?.method,'POST');assert.equal((opt?.body as URLSearchParams).get('form_token'),token);return Response.json({id,action:'restart',at:t})};assert.equal(await submitAction(id,'restart',token,new AbortController().signal,req),t);assert.deepEqual(seen,['/api/status','/api/services/obs-desktop/action'])})
test('fails closed when the return ticket does not match, without replay',async()=>{let count=0;const req:typeof fetch=async()=>Response.json(++count===1?mk():{id:'other',action:'start',at:Date.now()});await assert.rejects(()=>submitAction(id,'start',token,new AbortController().signal,req),/回执不匹配/);assert.equal(count,2)})
