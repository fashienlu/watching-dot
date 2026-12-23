import {Worker} from 'node:worker_threads'
import {randomUUID} from 'node:crypto'
const MAX_QUEUED=64,MAX_QUEUED_BYTES=16*1024*1024
let worker,ready=false,closing=false,next=0,pending=new Map(),policy={default:{enabled:true,days:7},overrides:[]},byKey=new Map()
let queued=0,queuedBytes=0,pendingDropped=0,pendingDisabled=0,unconfirmed=0,unavailableAttempts=0,countsTimer
function setPolicy(p){policy=p;byKey=new Map(p.overrides)}
export async function init(file,options={}){
 await close();closing=false;unconfirmed=unavailableAttempts=0;queued=queuedBytes=pendingDropped=pendingDisabled=0
 const w=new Worker(new URL('./request-content-worker.js',import.meta.url),{workerData:{file,known:options.known??[]},resourceLimits:{maxOldGenerationSizeMb:128,maxYoungGenerationSizeMb:32}})
 worker=w
 try{await new Promise((resolve,reject)=>{
  const timer=setTimeout(()=>reject(Error('audit_worker_init_timeout')),3000)
  const fail=()=>{clearTimeout(timer);reject(Error('audit_worker_unavailable'))}
  w.on('message',m=>{
   if(m.type==='ready'){clearTimeout(timer);setPolicy(m.policy);ready=true;resolve();return}
   if(m.type==='unavailable'){fail();return}
   const p=pending.get(m.id);if(!p)return;pending.delete(m.id);clearTimeout(p.timer)
   if(m.ok)p.resolve(m.value);else p.reject(m.error==='range'?RangeError():Error('audit_worker_error'))
  })
  w.on('error',()=>{workerFailed(w);fail()})
  w.on('exit',()=>{workerFailed(w);if(!ready&&!closing)fail()})
 });}catch{if(worker===w){worker=undefined;ready=false}await w.terminate().catch(()=>{});throw Error('audit_unavailable')}
}
function workerFailed(w){
 if(worker!==w)return
 ready=false;worker=undefined
 for(const p of pending.values()){clearTimeout(p.timer);p.reject(Error('audit_worker_unavailable'))};pending.clear()
}
function send(op,args=[],ms=4000){
 const w=worker;if(!w||!ready)return Promise.reject(Error('audit_unavailable'))
 return new Promise((resolve,reject)=>{
  const id=++next
  const timer=setTimeout(()=>{pending.delete(id);reject(Error('audit_worker_timeout'));if(op==='record'&&worker===w){workerFailed(w);void w.terminate().catch(()=>{})}},ms);timer.unref()
  pending.set(id,{resolve,reject,timer})
  try{w.postMessage({id,op,args})}catch{pending.delete(id);clearTimeout(timer);reject(Error('audit_enqueue_failed'))}
 })
}
function scheduleCounts(){if(countsTimer||closing)return;countsTimer=setTimeout(()=>{countsTimer=undefined;flushCounts()},500);countsTimer.unref()}
function flushCounts(){
 if(!ready)return
 if(pendingDropped){const n=pendingDropped;pendingDropped=0;void send('dropped',[n]).catch(()=>{pendingDropped+=n})}
 if(pendingDisabled){const n=pendingDisabled;pendingDisabled=0;void send('disabled',[n]).catch(()=>{pendingDisabled+=n})}
}
export async function close(){
 if(countsTimer)clearTimeout(countsTimer);countsTimer=undefined
 closing=true
 const w=worker
 if(w&&ready){flushCounts();try{await send('shutdown',[],3000)}catch{/* worker marker stays unclean */}}
 if(worker===w){worker=undefined;ready=false;for(const p of pending.values()){clearTimeout(p.timer);p.reject(Error('audit_shutdown'))}pending.clear()}
 if(w)await w.terminate().catch(()=>{})
}
export async function settings(ids=[]){flushCounts();try{const data=await send('settings',[ids]);return {...data,available:true,counters:{...data.counters,unconfirmed,unavailableAttempts,queued,queuedBytes}}}catch{return {available:false,counters:{unconfirmed,unavailableAttempts,queued,queuedBytes,queueDropped:pendingDropped}}}}
export async function configure(body,ids){flushCounts();const r=await send('configure',[body,ids]);setPolicy(r.policy);return {...r.value,available:true,counters:{...r.value.counters,unconfirmed,unavailableAttempts,queued,queuedBytes}}}
export async function list(body){return send('list',[body])}
export async function detail(id){return send('detail',[id])}
export function markAuthorized(req,res,managed,endpoint,defaultModel){res.locals.requestContentContext={at:Date.now(),keyId:managed.id,keyLabel:managed.label,method:req.method,endpoint,defaultModel}}
/** @param {any} req @param {any} res @param {null|"body-too-large"|"invalid-json"} [status] */
export function captureAuthorized(req,res,status=null){
 const meta=res.locals.requestContentContext
 if(!meta||res.locals.requestContentCaptured)return
 res.locals.requestContentCaptured=true
 if(!(byKey.get(meta.keyId)?.enabled??policy.default.enabled)){pendingDisabled++;scheduleCounts();return}
 if(!ready||closing){unavailableAttempts++;return}
 const originalBytes=Number.isSafeInteger(req.auditBodyBytes)&&req.auditBodyBytes>=0?req.auditBodyBytes:null
 const body=status||(!Number.isSafeInteger(req.auditBodyBytes)&&!req.get('content-length')&&!req.get('transfer-encoding'))?undefined:req.body
 const bytes=body===undefined?512:(originalBytes??8*1024*1024)+512
 if(queued>=MAX_QUEUED||queuedBytes+bytes>MAX_QUEUED_BYTES){pendingDropped++;scheduleCounts();return}
 const credential=req.get('authorization')?.match(/^Bearer (\S+)$/i)?.[1]
 const id=randomUUID(),captureStatus=status??(body===undefined?'no-json':'json')
 queued++;queuedBytes+=bytes
 void send('record',[{...meta,id,originalBytes},body,credential,captureStatus],15000).catch(e=>{
  if(e.message==='audit_enqueue_failed'){pendingDropped++;scheduleCounts()}else unconfirmed++
 }).finally(()=>{queued=Math.max(0,queued-1);queuedBytes=Math.max(0,queuedBytes-bytes);flushCounts()})
 res.once('finish',()=>{const model=res.locals.proxyAuditExecution?.model;if(typeof model==='string'&&ready)void send('resolved',[id,model,credential]).catch(()=>{})})
}
