import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readLog} from './service-log-data.ts'
test('history is scoped to the requested service and page',async()=>{
 const get=(id:string,page=1)=>readLog('webdav',1,new AbortController().signal,async url=>{
  assert.equal(url,'/api/history?paged=1&id=webdav&page=1&size=10')
  return Response.json({total:1,page,records:[{at:123,id,label:'正常'}]})
 })
 assert.equal((await get('webdav')).records[0].label,'正常')
 await assert.rejects(get('receiver'))
 await assert.rejects(get('webdav',2))
})
