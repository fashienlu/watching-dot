import test from 'node:test'
import assert from 'node:assert/strict'
import {readConversations} from './conversation.ts'
const signal=new AbortController().signal
const req=(rows:number[],hasOlder=true):typeof fetch=>async input=>{
 const path=String(input)
 if(path.endsWith('/devices'))return Response.json({devices:[]})
 if(path.endsWith('/display-policy'))return Response.json({hidden:[]})
 assert.match(path,/events\?before=51&view=chat&limit=50$/)
 return Response.json({events:rows.map(seq=>({seq,at:123,kind:'text',source:'big',target:'qa',body:'synthetic'})),nextAfter:rows.at(-1)??51,hasOlder})
}
const older={before:51,view:'chat'} as const
test('older page sorted, bounded and independent of forward cursor',async()=>{
 const page=await readConversations(0,signal,req([48,49,50]),older)
 assert.equal(page.hasOlder,true);assert.equal(page.full,false)
 assert.equal((await readConversations(0,signal,req([],false),older)).entries.length,0)
})
test('duplicate, unordered or overlapping pages rejected',async()=>{
 for(const seq of [[49,49],[50,49],[51]])await assert.rejects(readConversations(0,signal,req(seq),older))
})
