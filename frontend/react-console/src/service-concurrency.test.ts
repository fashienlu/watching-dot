import {test} from 'node:test'
import assert from 'node:assert/strict'
import {actionAllowed,conflicts,receiptOutcome} from './actions.ts'
import {parseSnapshot} from './status.ts'
import {stateText} from './service-cards.ts'
const now=Date.now(),ids=['webdav','webdav-c','webdav-d','receiver','obs-desktop','obs-notifier','obs-camera','relay','codex-proxy']
const raw=(operations:unknown,latest?:unknown)=>({at:now+10,error:null,services:ids.map(id=>({id,name:id,status:'stopped',label:'stopped'})),controls:ids,operation:latest,operations})
const op=(id:string,state:string,startedAt=now,at=now)=>({id,action:'start',state,startedAt,at,message:'fixture'})
test('same service/shared resource exclusion preserves unrelated operations',()=>{
 for(const a of ids)for(const b of ids)assert.equal(conflicts(a,b),conflicts(b,a));
 const s=parseSnapshot(raw([op('obs-desktop','working'),op('receiver','working')],op('receiver','working')))
 for(const id of ['obs-desktop','obs-notifier','receiver'])assert(!actionAllowed(s,id,'start',now+10));
 for(const id of ['obs-camera','codex-proxy'])assert(actionAllowed(s,id,'start',now+10));
 for(const id of ['webdav','webdav-c','webdav-d'])assert(!actionAllowed(s,id,'start',now+10))
 assert(conflicts('webdav','webdav-c'));assert(!conflicts('webdav-c','webdav-d'));assert(conflicts('obs-camera','relay'));
})
test('a failure releases its resource, but not another active service',()=>{
 const s=parseSnapshot(raw([op('obs-desktop','error',now,now+1),op('receiver','working')]))
 assert(actionAllowed(s,'obs-desktop','start',now+10));assert(!actionAllowed(s,'receiver','start',now+10));
})
test('legacy global lock stays fail-closed when new operation list absent',()=>{
 const s=parseSnapshot(raw(undefined,op('obs-desktop','working')));assert(!actionAllowed(s,'codex-proxy','start',now+10));
})
test('receipt ignores unrelated service; stale generation waits, new generation rejects, only actual readback can complete',()=>{
 const id='obs-desktop',at=now;
 const other=parseSnapshot(raw([op('receiver','working')]));assert.equal(receiptOutcome(other,id,'start',at).kind,'pending');
 const stale=parseSnapshot(raw([op(id,'done',now-5,now-1)]));assert.equal(receiptOutcome(stale,id,'start',at).kind,'pending');
 const newer=parseSnapshot(raw([op(id,'working',now+1,now+1)]));assert.equal(receiptOutcome(newer,id,'start',at).kind,'mismatch');
 const failure=parseSnapshot(raw([op(id,'error',at,now+1)]));assert.equal(receiptOutcome(failure,id,'start',at).kind,'error');
 const done=parseSnapshot(raw([op(id,'done',at,now+1)]));assert.equal(receiptOutcome(done,id,'start',at).kind,'pending');
 const actual={...done,services:done.services.map(row=>row.id===id?{...row,status:'running'}:row)};
 assert.equal(receiptOutcome(actual,id,'start',at).kind,'done');assert.equal(receiptOutcome({...actual,at:now},id,'start',at).kind,'pending');
})
test('malformed/duplicate active operations fail closed, state badges remain exactly three states',()=>{
 for(const operations of [[{id:'obs-desktop',state:'working'}],[op('receiver','working'),op('receiver','done')],[op('receiver','unrecognized')],{}])assert.throws(()=>parseSnapshot(raw(operations)),/操作列表/);
 const row={id:'obs-desktop',name:'synthetic',status:'running',label:''};
 assert.deepEqual(['healthy','stopped','degraded'].map(status=>stateText({...row,status}).text),['运行中','未运行','异常']);
})