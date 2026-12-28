import {test} from 'node:test'
import assert from 'node:assert/strict'
import type {Entry} from './conversation.ts'
import {emptyMessageSearch, matchingMessages,latestMessage,messageKind} from './message-navigation.ts'
const at=(d:number)=>(new Date(2026,11,d,10)).getTime()/1000
const a=(seq:number,day:number,body:string,kind:Entry['kind']='text'):Entry=>({seq,peer:'flip2',out:false,at:at(day),kind,app:'',body})
const xs=[a(2,22,'report.PDF','attachment'),a(1,21,'Family.JPG','attachment'),a(3,22,'text report'),a(4,22,'unsafe.svg','attachment')]
test('finds images and files with names, dates and keyword and returns stable sequence ids',()=>{
 assert.deepEqual(matchingMessages(xs,{...emptyMessageSearch,kind:'images',from:'2026-12-21',to:'2026-12-21',q:'familY'}).map(e=>e.seq),[1])
 assert.deepEqual(matchingMessages(xs,{...emptyMessageSearch,kind:'files',from:'2026-12-22',q:'report'}).map(e=>e.seq),[2])
 assert.equal(messageKind(xs[3]),'files')
 assert.deepEqual(matchingMessages(xs,{...emptyMessageSearch,from:'2026-12-23',to:'2026-12-22'}),[])
})
test('latest uses message sequence even if source order changes',()=>{
 assert.equal(latestMessage(xs),4)
 assert.equal(latestMessage([]),undefined)
 assert.deepEqual(xs.map(e=>e.seq),[2,1,3,4])
})
test('combines attachment extension and direction filters',()=>{
 const sent={...xs[0],out:true}
 assert.deepEqual(matchingMessages([sent,...xs.slice(1)],{...emptyMessageSearch,extension:'.pDf',direction:'sent'}).map(e=>e.seq),[2])
 assert.deepEqual(matchingMessages([sent,...xs.slice(1)],{...emptyMessageSearch,extension:'pdf',direction:'received'}),[])
})
