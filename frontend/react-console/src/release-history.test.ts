import test from 'node:test'
import assert from 'node:assert/strict'
import {visibleNotes,actualDate,type Note} from './release-history.ts'
const row=(version:string):Note=>({version,title:version,date:'legacy',items:['ok']})
const fallback=[row('v33.7'),row('v33.6'),row('v33')]
test('server records take precedence and preserve older history',()=>{
 const server=[{...row('v33.7'),date:'verified'},row('v33.6')]
 assert.deepEqual(visibleNotes({version:'v33.7',notes:server},fallback),server)
})
test('old server only shows released fallback rows, not future versions',()=>assert.deepEqual(visibleNotes({version:'v33.6'},fallback),fallback.slice(1)))
test('missing or malformed server version never exposes candidate notes',()=>{assert.deepEqual(visibleNotes(undefined,fallback),[]);assert.deepEqual(visibleNotes({version:'invalid'},fallback),[])})
test('duplicate or incomplete history uses safe fallback',()=>{assert.deepEqual(visibleNotes({version:'v33.7',notes:[row('v33.7'),row('v33.7')]},fallback),fallback);assert.deepEqual(visibleNotes({version:'v33.7',notes:[]},fallback),fallback)})
test('release time retains seconds and rejects malformed/impossible dates',()=>{assert.equal(actualDate('2026-12-23T18:51:21+08:00'),'2026-12-23 18:51:21（北京时间）');assert.equal(actualDate('2026-02-31T18:51:21+08:00'),undefined);assert.equal(actualDate('2026-12-23T18:51:21Z'),undefined)})
