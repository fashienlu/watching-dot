import {test} from 'node:test'
import assert from 'node:assert/strict'
import {parseStart,archiveDates,archiveDay,slotLabel,archiveRange} from './archive-timeline.ts'
const entry=(start:string,yes=true)=>({start,bytes:123,playbackId:yes?'a'.repeat(64):undefined})
test('device wall-clock boundaries without browser timezone conversion',()=>{
 for(const [start,slot] of [['2026-12-28 00:00:00',0],['2026-12-28 00:29:59',0],['2026-12-28 00:30:00',1],['2026-12-28 01:10:25',2],['2026-12-28 01:30:00',3],['2026-12-28 23:59:59',47]] as const)assert.equal(parseStart(start)?.slot,slot)
 assert.equal(parseStart('2026-12-29 00:00:00')?.date,'2026-12-29')
 assert.equal(slotLabel(47),'23:30');assert.equal(slotLabel(48),'24:00')
})
test('calendar validation including leap days and impossible times',()=>{
 assert.ok(parseStart('2024-02-29 03:04:05'));assert.equal(parseStart('2026-02-29 03:04:05'),undefined)
 for(const s of ['2026-04-31 00:00:00','2026-01-01 24:00:00','2026-01-01 23:60:00','2026-01-00 00:00:00','2026-01-01T00:00:00Z'])assert.equal(parseStart(s),undefined)
})
test('actual entries only, multiple and unavailable entries, dates and empty gap',()=>{
 const entries=[entry('2026-12-28 01:10:25'),entry('2026-12-28 01:30:00'),entry('2026-12-28 01:45:00',false),entry('2026-12-27 23:59:59')]
 assert.deepEqual(archiveDates(entries),['2026-12-28','2026-12-27'])
 const d=archiveDay({entries,count:4},'2026-12-28');assert.equal(d.rows.length,3);assert.equal(d.slots[2].entries.length,1);assert.equal(d.slots[3].entries.length,2);assert.equal(d.slots[3].playable,1);assert.equal(d.slots[4].entries.length,0);assert.equal(d.slots[4].unknown,false)
})
test('truncated listing distinguishes unknown oldest day and no fake coverage',()=>{
 const entries=[entry('2026-12-28 00:00:00'),entry('2026-12-27 23:40:00')];const l={entries,count:241}
 assert.equal(archiveDay(l,'2026-12-28').slots[1].unknown,false);const d=archiveDay(l,'2026-12-27');assert.equal(d.incomplete,true);assert.equal(d.slots[0].unknown,true);assert.equal(d.slots[47].playable,1)
 assert.equal(archiveDay({entries:[],count:0},'2026-12-27').rows.length,0)
})

test('half-open range selects across clips and excludes exact end; midnight end valid',()=>{
 const entries=[entry('2026-12-28 01:29:59'),entry('2026-12-28 01:30:00'),entry('2026-12-28 02:00:00'),entry('2026-12-28 02:29:59'),entry('2026-12-28 02:30:00'),entry('2026-12-28 23:59:59')]
 assert.deepEqual(archiveRange(entries,3,5).map(e=>e.start),entries.slice(1,4).map(e=>e.start))
 assert.equal(archiveRange(entries,47,48).length,1);assert.equal(archiveRange(entries,48,48).length,0);assert.equal(archiveRange(entries,-1,3).length,0)
})
test('oldest day only before cutoff is unknown, intermediate day without sealed files is empty',()=>{
 const l={count:250,entries:[entry('2026-12-28 10:20:00'),entry('2026-12-26 05:01:00')]}
 assert.equal(archiveDay(l,'2026-12-26').slots.filter(s=>s.unknown).length,10)
 assert.equal(archiveDay(l,'2026-12-27').slots.filter(s=>s.unknown).length,0)
 assert.equal(archiveDay(l,'2026-12-25').slots.filter(s=>s.unknown).length,48)
 assert.equal(archiveDay({count:2,entries:[]},'2026-12-28').incomplete,true)
})
