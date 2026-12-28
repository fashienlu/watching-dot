import {test} from 'node:test'
import assert from 'node:assert/strict'
import type {Entry} from './conversation.ts'
import {emptyNoticeFilters as defaults,selectNotices,noticeRange,noticeGroups} from './notice-filters.ts'
const t=(d:number,h:number)=>(new Date(2026,11,d,h)).getTime()/1000
const events:Entry[]=[
 {seq:1,peer:'flip2',out:false,kind:'notification',app:'calendar',at:t(22,1),publishedAt:t(21,23),title:'会议',body:'例会'},
 {seq:2,peer:'flip2',out:false,kind:'notification',app:'mail',at:t(22,9),body:'报告 Report'},
 {seq:3,peer:'other',out:false,kind:'notification',app:'mail',at:t(22,10),body:'报告'},
 {seq:4,peer:'flip2',out:false,kind:'text',app:'',at:t(22,10),body:'报告'},
 {seq:5,peer:'flip2',out:true,kind:'notification',app:'mail',at:t(22,11),body:'报告'},
]
test('application, device, date and case-insensitive keyword compose',()=>{
 assert.deepEqual(selectNotices(events,new Set(),{...defaults,app:'mail',peer:'flip2',q:'report',from:'2026-12-22',to:'2026-12-22'}).map(e=>e.seq),[2])
})
test('original publication date, boundaries and old records',()=>{
 assert.deepEqual(selectNotices(events,new Set(),{...defaults,from:'2026-12-21',to:'2026-12-21',q:'会议'}).map(e=>e.seq),[1])
 assert.equal(noticeRange({...defaults,from:'2026-02-31'}),undefined)
 assert.equal(noticeRange({...defaults,from:'2026-12-23',to:'2026-12-22'}),undefined)
})
test('hide policy and chronological ordering do not mutate events',()=>{
 assert.deepEqual(selectNotices(events,new Set(['mail']),{...defaults,order:'oldest'}).map(e=>e.seq),[1])
 assert.deepEqual(selectNotices(events,new Set(),defaults).map(e=>e.seq),[3,2,1])
 assert.deepEqual(selectNotices(events,new Set(),{...defaults,order:'oldest'}).map(e=>e.seq),[1,2,3])
 assert.deepEqual(events.map(e=>e.seq),[1,2,3,4,5])
})

test('legacy type grouping keeps category separate from style and live state',()=>{
 const base=events[0]
 const xs:Entry[]=[{...base,seq:11,notificationType:'常驻 · 消息 / 对话'},{...base,seq:12,notificationType:'实时 · 消息 / 长文本'},{...base,seq:13,notificationType:'前台服务 · 任务进度 / 进度条'},{...base,seq:14}]
 assert.deepEqual(selectNotices(xs,new Set(),{...defaults,type:'消息'}).map(e=>e.seq),[12,11])
 assert.deepEqual(selectNotices(xs,new Set(),{...defaults,type:'消息',state:'实时'}).map(e=>e.seq),[12])
 assert.deepEqual(selectNotices(xs,new Set(),{...defaults,type:'类型未提供'}).map(e=>e.seq),[14])
})

test("groups filtered notices without changing row order",()=>{const rows=selectNotices(events,new Set(),defaults);assert.deepEqual(noticeGroups(rows,"app").map(g=>[g.label,g.rows.map(e=>e.seq)]),[["mail",[3,2]],["calendar",[1]]]);assert.equal(noticeGroups(rows,"none")[0].rows.length,3)})
import {readCapture} from './conversation.ts'
test('native lifecycle, fixed icon and combined filters',()=>{
 const wire={key:'a'.repeat(64),version:2,state:'updated',rgba32:'A'.repeat(5462)+'=='}
 assert.equal(readCapture({...wire,version:0}),undefined)
 assert.equal(readCapture({...wire,rgba32:'data:image/svg+xml'})?.rgba32,undefined)
 const e:Entry={seq:4,peer:'phone',at:t(22,1),kind:'notification',app:'qa',body:'alpha',out:false,notificationType:'常驻 · 消息',capture:readCapture(wire)}
 assert.equal(e.capture?.rgba32?.length,5464)
 for(const state of ['常驻','更新'])assert.equal(selectNotices([e],new Set(),{...defaults,app:'qa',q:'alpha',type:'消息',state}).length,1)
})
test('keeps the real package and matches its supplied application label',()=>{
 const cap=readCapture({key:'a'.repeat(64),version:1,state:'posted',appLabel:'Fixture Mail'})
 const e:Entry={seq:5,peer:'phone',at:t(22,1),kind:'notification',app:'example.mail',body:'test',out:false,capture:cap}
 assert.equal(selectNotices([e],new Set(),{...defaults,q:'fixture mail'}).length,1)
 assert.equal(selectNotices([e],new Set(),{...defaults,q:'example.mail'}).length,1)
 assert.equal(e.app,'example.mail')
})

test('legacy known name does not leak to another device with the same package',()=>{
 const rows:Entry[]=[{...events[1],appLabel:'Actual Mail Name'},{...events[2]}]
 assert.deepEqual(selectNotices(rows,new Set(),{...defaults,q:'actual mail name'}).map(e=>e.seq),[2])
 assert.deepEqual(selectNotices(rows,new Set(),{...defaults,q:'mail'}).map(e=>e.seq),[3,2])
})