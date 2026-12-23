import {DatabaseSync} from 'node:sqlite'
import {existsSync,lstatSync,readFileSync,writeFileSync} from 'node:fs'
import {createCipheriv,createDecipheriv,randomBytes,randomUUID} from 'node:crypto'
import {redactBody,safeAuditLabel,safeModel} from './audit-redaction.js'
const DAY=86400000
const DEFAULTS={enabled:true,days:7}
const MAX_ENTRY=96*1024,MAX_TOTAL=128*1024*1024,MAX_ROWS=25000
const allowedEndpoints=new Set(['/v1/chat/completions','/v1/responses','/api/chat','/api/generate','/v1/models','/models','/v1/key-info','/api/tags','/v1/pricing','/pricing','/api/show'])
const validId=id=>typeof id==='string'&&(id==='legacy-default'||/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(id))
const validDays=d=>Number.isInteger(d)&&d>=1&&d<=90
const obj=x=>x!==null&&typeof x==='object'&&!Array.isArray(x)
let db,key,timer,defaultPrefs=DEFAULTS,overrides=new Map(),limits,known=[],lastClean=0,volatileFailures=0,volatileAttempts=0,volatileDisabled=0,volatileQueueDropped=0
const fields='id,at,key_id AS keyId,key_label AS keyLabel,method,endpoint,model,model_source AS modelSource,original_bytes AS originalBytes,stored_bytes AS storedBytes,redactions,omissions,truncated,capture_status AS captureStatus,expires_at AS expiresAt'
function requireDb(){if(!db||!key)throw Error('audit_unavailable')}
function tx(work){db.exec('BEGIN IMMEDIATE');try{const r=work();db.exec('COMMIT');return r}catch(e){try{db.exec('ROLLBACK')}catch{}throw e}}
const bump=(name,n=1)=>{if(!['attempts','saved','failed','truncated','redacted','omitted','expired','evicted','disabled','capacity_dropped','queue_dropped'].includes(name))throw Error('audit_counter');db.prepare('UPDATE counters SET '+name+'='+name+'+? WHERE id=1').run(n)}
function refreshPrefs(){
 const s=db.prepare('SELECT enabled,days FROM defaults WHERE id=1').get()
 defaultPrefs={enabled:s.enabled===1,days:s.days}
 overrides=new Map(db.prepare('SELECT key_id,enabled,days FROM key_prefs').all().map(r=>[r.key_id,{enabled:r.enabled===null?null:r.enabled===1,days:r.days}]))
}
function policy(keyId){const p=overrides.get(keyId);return {enabled:p?.enabled??defaultPrefs.enabled,days:p?.days??defaultPrefs.days}}
function stableKey(file){
 const p=file+'.vault'
 if(!existsSync(p)){
  if(existsSync(file)&&lstatSync(file).size>0)throw Error('audit_vault_missing')
  const b=randomBytes(32);try{writeFileSync(p,b,{flag:'wx',mode:0o600})}finally{b.fill(0)}
 }
 const st=lstatSync(p);if(!st.isFile()||st.isSymbolicLink()||st.size!==32)throw Error('audit_vault_invalid')
 const value=readFileSync(p);if(value.length!==32)throw Error('audit_vault_invalid')
 return value
}
export function init(file,options={}){
 close()
 limits={entry:options.entry??MAX_ENTRY,total:options.total??MAX_TOTAL,rows:options.rows??MAX_ROWS}
 known=(options.known??[]).filter(s=>typeof s==='string'&&s)
 try{
  key=stableKey(file)
  if(existsSync(file)){const st=lstatSync(file);if(st.isSymbolicLink()||!st.isFile()||st.size>192*1024*1024)throw Error('audit_database_invalid')}
  db=new DatabaseSync(file)
  const page=db.prepare('PRAGMA page_size').get().page_size
  db.exec('PRAGMA busy_timeout=30;PRAGMA journal_mode=DELETE;PRAGMA synchronous=NORMAL;PRAGMA secure_delete=ON;PRAGMA max_page_count='+Math.floor(192*1024*1024/page))
  db.exec("CREATE TABLE IF NOT EXISTS defaults(id INTEGER PRIMARY KEY CHECK(id=1),enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),days INTEGER NOT NULL CHECK(days BETWEEN 1 AND 90));INSERT OR IGNORE INTO defaults VALUES(1,1,7);CREATE TABLE IF NOT EXISTS key_prefs(key_id TEXT PRIMARY KEY,enabled INTEGER CHECK(enabled IN(0,1)),days INTEGER CHECK(days BETWEEN 1 AND 90));CREATE TABLE IF NOT EXISTS counters(id INTEGER PRIMARY KEY CHECK(id=1),attempts INTEGER DEFAULT 0,saved INTEGER DEFAULT 0,failed INTEGER DEFAULT 0,truncated INTEGER DEFAULT 0,redacted INTEGER DEFAULT 0,omitted INTEGER DEFAULT 0,expired INTEGER DEFAULT 0,evicted INTEGER DEFAULT 0,disabled INTEGER DEFAULT 0,capacity_dropped INTEGER DEFAULT 0,queue_dropped INTEGER DEFAULT 0,unclean_restarts INTEGER DEFAULT 0,stored_bytes INTEGER DEFAULT 0,rows INTEGER DEFAULT 0);INSERT OR IGNORE INTO counters(id) VALUES(1);CREATE TABLE IF NOT EXISTS records(id TEXT PRIMARY KEY,at INTEGER NOT NULL,key_id TEXT NOT NULL,key_label TEXT NOT NULL,method TEXT NOT NULL,endpoint TEXT NOT NULL,model TEXT,model_source TEXT NOT NULL,original_bytes INTEGER,stored_bytes INTEGER NOT NULL,redactions INTEGER NOT NULL,omissions INTEGER NOT NULL,truncated INTEGER NOT NULL,capture_status TEXT NOT NULL,expires_at INTEGER NOT NULL,iv BLOB NOT NULL,tag BLOB NOT NULL,cipher BLOB NOT NULL,size INTEGER NOT NULL);CREATE INDEX IF NOT EXISTS records_time ON records(at DESC,id DESC);CREATE INDEX IF NOT EXISTS records_expiry ON records(expires_at);CREATE INDEX IF NOT EXISTS records_key_time ON records(key_id,at DESC);CREATE TRIGGER IF NOT EXISTS audit_insert AFTER INSERT ON records BEGIN UPDATE counters SET stored_bytes=stored_bytes+NEW.size,rows=rows+1 WHERE id=1;END;CREATE TRIGGER IF NOT EXISTS audit_delete AFTER DELETE ON records BEGIN UPDATE counters SET stored_bytes=stored_bytes-OLD.size,rows=rows-1 WHERE id=1;END;")
  if(!db.prepare('PRAGMA table_info(counters)').all().some(c=>c.name==='queue_dropped'))db.exec('ALTER TABLE counters ADD COLUMN queue_dropped INTEGER DEFAULT 0')
  if(!db.prepare('PRAGMA table_info(counters)').all().some(c=>c.name==='unclean_restarts'))db.exec('ALTER TABLE counters ADD COLUMN unclean_restarts INTEGER DEFAULT 0')
  db.exec('CREATE TABLE IF NOT EXISTS audit_session(id INTEGER PRIMARY KEY CHECK(id=1),clean INTEGER NOT NULL,started_at INTEGER NOT NULL)');tx(()=>{const prior=db.prepare('SELECT clean FROM audit_session WHERE id=1').get();if(prior?.clean===0)db.exec('UPDATE counters SET unclean_restarts=unclean_restarts+1 WHERE id=1');db.prepare('INSERT OR REPLACE INTO audit_session VALUES(1,0,?)').run(Date.now())})
  db.exec('UPDATE counters SET stored_bytes=(SELECT COALESCE(SUM(size),0) FROM records),rows=(SELECT COUNT(*) FROM records) WHERE id=1')
  refreshPrefs();cleanup()
  timer=setInterval(()=>{try{cleanup()}catch{/* Never log content, keys or paths. */}},5*60*1000);timer.unref()
 }catch(e){close();throw Error('audit_init_failed')}
}
export function close(){if(timer)clearInterval(timer);timer=undefined;if(db){try{db.exec('UPDATE audit_session SET clean=1 WHERE id=1')}catch{};db.close()};db=undefined;key?.fill(0);key=undefined;defaultPrefs=DEFAULTS;overrides=new Map();known=[];volatileAttempts=volatileFailures=volatileDisabled=0,volatileQueueDropped=0;lastClean=0}
const aad=r=>Buffer.from(JSON.stringify([r.id,r.keyId,r.at,r.endpoint,r.method]))
function encrypt(r,plain){
 const iv=randomBytes(12),c=createCipheriv('aes-256-gcm',key,iv);c.setAAD(aad(r))
 const b=Buffer.from(plain,'utf8')
 try{return {iv,tag:null,cipher:Buffer.concat([c.update(b),c.final()]),get authTag(){return c.getAuthTag()}}}finally{b.fill(0)}
}
function decrypt(r){
 const d=createDecipheriv('aes-256-gcm',key,r.iv);d.setAAD(aad(r));d.setAuthTag(r.tag)
 const b=Buffer.concat([d.update(r.cipher),d.final()])
 try{return JSON.parse(b.toString('utf8'))}finally{b.fill(0)}
}
function clean(now){const n=db.prepare('DELETE FROM records WHERE expires_at<=?').run(now).changes;if(n)bump('expired',n);lastClean=now}
export function cleanup(now=Date.now()){requireDb();return tx(()=>clean(now))}
function currentCounters(){
 const v=db.prepare('SELECT attempts,saved,failed,truncated,redacted,omitted,expired,evicted,disabled,capacity_dropped AS capacityDropped,queue_dropped AS queueDropped,unclean_restarts AS uncleanRestarts,stored_bytes AS storedBytes,rows FROM counters WHERE id=1').get()
 v.attempts+=volatileAttempts;v.failed+=volatileFailures;v.disabled+=volatileDisabled;v.queueDropped+=volatileQueueDropped
 return {...v,saveRate:v.attempts?Math.round(1000*v.saved/v.attempts)/10:null}
}
function capacity(size){
 let v=currentCounters()
 if(size>limits.total||limits.rows<1)return false
 while(v.storedBytes+size>limits.total||v.rows>=limits.rows){
  const candidates=db.prepare('SELECT id,size FROM records ORDER BY at,id LIMIT 128').all()
  if(!candidates.length)return false
  const remove=[];let bytes=v.storedBytes,rows=v.rows
  for(const r of candidates){if(bytes+size<=limits.total&&rows<limits.rows)break;remove.push(r.id);bytes-=r.size;rows--}
  if(!remove.length)return false
  const n=db.prepare('DELETE FROM records WHERE id IN ('+remove.map(()=>'?').join(',')+')').run(...remove).changes
  bump('evicted',n);v=currentCounters()
 }
 return true
}
function modelOf(v,credentials){const s=safeModel(v);return s&&safeAuditLabel(s,credentials)===s?s:null}
export function record(meta,body,credential,status='json',now=Date.now()){
 if(!meta||!validId(meta.keyId)||!allowedEndpoints.has(meta.endpoint)||!['GET','POST'].includes(meta.method))return null
 if(!db||!key){volatileAttempts++;volatileFailures++;return null}
 if(!policy(meta.keyId).enabled){try{bump('disabled')}catch{volatileDisabled++};return null}
 const credentials=[...known,credential].filter(s=>typeof s==='string'&&s)
 const r={id:validId(meta.id)&&meta.id!=='legacy-default'?meta.id:randomUUID(),at:Number.isSafeInteger(meta.at)?meta.at:now,keyId:meta.keyId,keyLabel:safeAuditLabel(meta.keyLabel,credentials),method:meta.method,endpoint:meta.endpoint}
 let measured
 try{
  const actual=body===undefined?null:body
  measured=redactBody(actual,credentials,limits.entry);if(status==='body-too-large')measured.truncated=true
  r.model=modelOf(obj(body)?body.model:null,credentials)
  r.modelSource=r.model?'requested':'unknown'
  if(!r.model&&meta.defaultModel){r.model=modelOf(meta.defaultModel,credentials);if(r.model)r.modelSource='configured-default'}
  const enc=encrypt(r,measured.json)
  const size=enc.cipher.length+enc.iv.length+enc.authTag.length+512
  const state=policy(r.keyId)
  return tx(()=>{
    bump('attempts')
    if(now-lastClean>=60000)clean(now)
    if(!capacity(size)){bump('capacity_dropped');return null}
    db.prepare('INSERT INTO records VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)').run(r.id,r.at,r.keyId,r.keyLabel,r.method,r.endpoint,r.model,r.modelSource,Number.isSafeInteger(meta.originalBytes)&&meta.originalBytes>=0?meta.originalBytes:null,measured.storedBytes,measured.redactions,measured.omissions,+measured.truncated,status,r.at+state.days*DAY,enc.iv,enc.authTag,enc.cipher,size)
    bump('saved');if(measured.truncated)bump('truncated');if(measured.redactions)bump('redacted');if(measured.omissions)bump('omitted');return r.id
  })
 }catch{try{tx(()=>{bump('attempts');bump('failed')})}catch{volatileAttempts++;volatileFailures++};return null}
}
export function updateResolved(id,value,credential){
 if(!db||typeof id!=='string')return
 const name=modelOf(value,[...known,credential]);if(!name)return
 try{db.prepare("UPDATE records SET model=?,model_source='resolved' WHERE id=?").run(name,id)}catch{/* Request succeeds independently of audit. */}
}
export function settings(keyIds=[]){
 requireDb();cleanup()
 return {default:defaultPrefs,keys:keyIds.filter(validId).map(id=>({id,override:overrides.get(id)??{enabled:null,days:null},effective:policy(id)})),limits:{entryBytes:limits.entry,totalBytes:limits.total,maxRows:limits.rows,minDays:1,maxDays:90},counters:currentCounters()}
}
export function configure(body,keyIds,now=Date.now()){
 requireDb()
 if(!obj(body)||!['global','key'].includes(body.scope)||Object.keys(body).some(k=>!['scope','keyId','enabled','days'].includes(k)))throw RangeError()
 if(body.scope==='global'){
  if(Object.hasOwn(body,'keyId')||typeof body.enabled!=='boolean'||!validDays(body.days))throw RangeError()
  tx(()=>{db.prepare('UPDATE defaults SET enabled=?,days=? WHERE id=1').run(+body.enabled,body.days);db.prepare('UPDATE records SET expires_at=MIN(expires_at,at+?) WHERE key_id NOT IN(SELECT key_id FROM key_prefs WHERE days IS NOT NULL)').run(body.days*DAY);clean(now)})
 }else{
  if(!validId(body.keyId)||!keyIds.includes(body.keyId)||!(body.enabled===null||typeof body.enabled==='boolean')||!(body.days===null||validDays(body.days)))throw RangeError()
  tx(()=>{if(body.enabled===null&&body.days===null)db.prepare('DELETE FROM key_prefs WHERE key_id=?').run(body.keyId)
    else db.prepare('INSERT OR REPLACE INTO key_prefs VALUES(?,?,?)').run(body.keyId,body.enabled===null?null:+body.enabled,body.days)
    db.prepare('UPDATE records SET expires_at=MIN(expires_at,at+?) WHERE key_id=?').run((body.days??defaultPrefs.days)*DAY,body.keyId);clean(now)})
 }
 refreshPrefs();return settings(keyIds)
}
export function list(body,now=Date.now()){
 requireDb();cleanup(now)
 if(!obj(body)||Object.keys(body).some(k=>!['from','to','page','size','keyId','model','endpoint'].includes(k)))throw RangeError()
 const {from=now-7*DAY,to=now+1,page=1,size=25,keyId,model,endpoint}=body
 if(!Number.isSafeInteger(from)||!Number.isSafeInteger(to)||from<0||to<=from||to-from>91*DAY||!Number.isInteger(page)||page<1||page>25001||!Number.isInteger(size)||size<1||size>50)throw RangeError()
 const where=['at>=?','at<?'],params=[from,to]
 if(keyId){if(!validId(keyId))throw RangeError();where.push('key_id=?');params.push(keyId)}
 if(model){if(model==='__unknown__')where.push('model IS NULL');else{if(!safeModel(model))throw RangeError();where.push('model=?');params.push(model)}}
 if(endpoint){if(!allowedEndpoints.has(endpoint))throw RangeError();where.push('endpoint=?');params.push(endpoint)}
 const sql=' WHERE '+where.join(' AND ')
 const total=db.prepare('SELECT COUNT(*) AS n FROM records'+sql).get(...params).n
 const rows=db.prepare('SELECT '+fields+' FROM records'+sql+' ORDER BY at DESC,id DESC LIMIT ? OFFSET ?').all(...params,size,(page-1)*size)
 const keyChoices=db.prepare('SELECT key_id AS id,key_label AS label FROM records GROUP BY key_id').all()
 const modelChoices=db.prepare("SELECT DISTINCT model FROM records WHERE model IS NOT NULL ORDER BY model").all().map(r=>r.model)
 return {rows,total,page,size,keyChoices,modelChoices,endpointChoices:[...allowedEndpoints]}
}
export function detail(id,now=Date.now()){
 requireDb();cleanup(now)
 if(!validId(id)||id==='legacy-default')throw RangeError()
 const r=db.prepare('SELECT '+fields+',iv,tag,cipher FROM records WHERE id=?').get(id)
 if(!r)return null
 const {iv,tag,cipher,...meta}=r
 return {...meta,body:decrypt(r)}
}

export function snapshotPolicy(){requireDb();return {default:defaultPrefs,overrides:[...overrides]}}
export function countDisabled(n){if(!Number.isSafeInteger(n)||n<=0)return;try{requireDb();bump('disabled',n)}catch{volatileDisabled+=n}}
export function countQueueDropped(n){if(!Number.isSafeInteger(n)||n<=0)return;try{requireDb();tx(()=>{bump('attempts',n);bump('queue_dropped',n)})}catch{volatileAttempts+=n;volatileQueueDropped+=n}}
