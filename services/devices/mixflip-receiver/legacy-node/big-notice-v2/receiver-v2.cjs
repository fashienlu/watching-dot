'use strict';
// Staged v2 route library; importing it does not open any listener or touch production v1.
const fs = require('node:fs');
const asyncFs = require('node:fs/promises');
const path = require('node:path');
const crypto = require('node:crypto');
const {DatabaseSync} = require('node:sqlite');
const {createNotificationJsonl}=require('./notification-jsonl.cjs');

const UUID = /^[a-f0-9]{8}-[a-f0-9]{4}-[1-8][a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/;
const HASH = /^[a-f0-9]{64}$/;
const PKG = /^[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*){1,12}$/;
const ATTACHMENT_KINDS=new Set(['image','video','audio','document','other']);
const MIME=/^[a-z0-9][a-z0-9!#$&^_.+-]{0,39}\/[a-z0-9][a-z0-9!#$&^_.+-]{0,79}$/i;
const BRIDGE_PKGS = new Set(['com.bliss.headless','com.bliss.headless.rustpreview','com.bliss.headless.rustviewer','com.bliss.headless.composepreview']);
const MAX_FILE = 64*1024*1024;
const MAX_EVENT = 64*1024;
const DEFAULT_RESUMABLE=512*1024*1024;
const MAX_RESUMABLE=2*1024*1024*1024;
const MAX_UPLOAD_CHUNK=4*1024*1024;
const QUOTA_FILES = 2*1024*1024*1024;
const QUOTA_EVENTS = 64*1024*1024;
const MAX_BATCH = 12;
const DAYS = 7*24*60*60*1000;
const DAY = 24*60*60*1000;
const UTF8 = new TextDecoder('utf-8',{fatal:true});
const sha = x => crypto.createHash('sha256').update(x).digest('hex');

function send(res,status,obj,retry=0){
  if(res.writableEnded||res.destroyed)return;
  const h={'Content-Type':'application/json; charset=utf-8','Cache-Control':'no-store'};
  if(retry)h['Retry-After']=String(retry);
  res.writeHead(status,h);
  res.end(JSON.stringify(obj));
}
function oneHeader(req, name){
  const duplicate=(req.headersDistinct?.[name]??[]);
  const value=req.headers[name];
  return duplicate.length<=1&&typeof value==='string'?value:null;
}
function length(req, max){
  const v=oneHeader(req,'content-length');
  if(v===null||!/^(0|[1-9]\d{0,9})$/.test(v))return [0,411];
  const n=Number(v);
  return n>max?[0,413]:[n,0];
}
function strictUtf8(s,max){
  return typeof s==='string'&&Array.from(s).length<=max&&!/[\u0000-\u0008\u000b-\u001f\u007f]|\p{Surrogate}/u.test(s);
}
function validAttachmentMeta(a){
  return a&&typeof a==='object'&&!Array.isArray(a)&&Object.keys(a).sort().join(',')==='kind,mimeType,saved'&&
    ATTACHMENT_KINDS.has(a.kind)&&a.saved===false&&(a.mimeType===null||(typeof a.mimeType==='string'&&MIME.test(a.mimeType)));
}
function safeName(header){
  if(typeof header!=='string'||!/^[A-Za-z0-9_-]{2,1088}$/.test(header))return null;
  try{
    const b=Buffer.from(header,'base64url');
    if(b.toString('base64url')!==header||!b.length||b.length>800)return null;
    const original=UTF8.decode(b);
    let normalized=original.normalize('NFC').replace(/[<>:"/\\|?*\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/gu,'_').trim().replace(/^[.\s]+|[.\s]+$/gu,'');
    if(!normalized)normalized='shared-file';
    // Use a fixed short stem plus an optional short, purely descriptive extension.
    const extMatch=/\.[A-Za-z0-9]{1,10}$/.exec(normalized);
    const ext=extMatch?.[0]??'';
    const base=ext?normalized.slice(0,-ext.length):normalized;
    normalized=(Array.from(base).slice(0,68).join('')+ext).replace(/[.\s]+$/gu,'');
    return normalized||'shared-file';
  }catch{return null;}
}
function authPair(token,peer){
  if(typeof token!=='string'||!/^[A-Za-z0-9_-]{43}$/.test(token)||!peer)throw new Error('Invalid exact pair');
  const expected=Buffer.from(token,'ascii');
  return req=>{
    if(req.socket.remoteAddress!==peer)return false;
    const got=oneHeader(req,'authorization');
    if(!got||!/^Bearer [A-Za-z0-9_-]{43}$/.test(got))return false;
    return crypto.timingSafeEqual(expected,Buffer.from(got.slice(7),'ascii'));
  };
}
function keyPath(p){const normalized=path.resolve(p);return process.platform==='win32'?normalized.toLowerCase():normalized;}
function atRoot(root,target){
  const base=keyPath(root), found=keyPath(target);
  if(found!==base&&!found.startsWith(base+path.sep))throw new Error('Path outside inbox');
}
function knownDir(root, dir, create=false){
  atRoot(root,dir);
  if(create)try{fs.mkdirSync(dir,{mode:0o700});}catch(e){if(e.code!=='EEXIST')throw e;}
  const st=fs.lstatSync(dir);
  if(!st.isDirectory()||st.isSymbolicLink()||keyPath(fs.realpathSync(dir))!==keyPath(dir))
    throw new Error('Link/reparse or invalid directory in inbox');
  return dir;
}
function checkedFile(root,p,allowedLinks=1){
  atRoot(root,p);const parent=path.dirname(p);knownDir(root,parent);
  const st=fs.lstatSync(p);
  if(!st.isFile()||st.isSymbolicLink()||st.nlink!==allowedLinks||keyPath(fs.realpathSync(p))!==keyPath(p))
    throw new Error('Unexpected file object');
  return st;
}
function ownedUnlink(root,p){try{checkedFile(root,p);fs.unlinkSync(p);}catch{}}
function limiter(limit){
  const MIN=60000;
  const counts=new Map();
  return (key, now)=>{
    if(counts.size>1024)for(const [k,v] of counts)if(now-v.at>=MIN)counts.delete(k);
    if(!counts.has(key)&&counts.size>=2048)return 60;
    let r=counts.get(key);
    if(!r||now-r.at>=MIN){r={at:now,n:0};counts.set(key,r);}
    return ++r.n<=limit?0:Math.max(1,Math.ceil((MIN-(now-r.at))/1000));
  };
}
function createV2Router({inbox,authorize,notificationMode='off',allowedPackages=[],bannerMode='quiet',
    notify=async()=>{},maxFile=MAX_FILE,storedFileBytes=QUOTA_FILES,storedEventBytes=QUOTA_EVENTS,
    maxResumable=DEFAULT_RESUMABLE,maxChunk=MAX_UPLOAD_CHUNK,
    addZoneIdentifier=process.platform==='win32', verifyProvisionedAcl=null,
    eventRetentionDays=30, jsonl=true, jsonlFailure=()=>process.stderr.write('MixFlip notification JSONL refresh failed; SQLite receipt remains durable.\n')}){
  if(typeof authorize!=='function'||typeof inbox!=='string'||!path.isAbsolute(inbox)||!['off','all','allowlist'].includes(notificationMode)||
     !['quiet','desktop'].includes(bannerMode)||!Array.isArray(allowedPackages)||allowedPackages.some(p=>typeof p!=='string'||!PKG.test(p))||
     !Number.isSafeInteger(maxResumable)||maxResumable<1||maxResumable>MAX_RESUMABLE||!Number.isSafeInteger(maxChunk)||maxChunk<1||maxChunk>MAX_UPLOAD_CHUNK||
     !Number.isSafeInteger(maxFile)||maxFile<1||maxFile>MAX_FILE||!Number.isSafeInteger(storedFileBytes)||storedFileBytes<maxFile||
     storedFileBytes>50*1024*1024*1024||!Number.isSafeInteger(eventRetentionDays)||eventRetentionDays<1||eventRetentionDays>90||
     !Number.isSafeInteger(storedEventBytes)||storedEventBytes<128||storedEventBytes>512*1024*1024)throw new Error('Invalid v2 configuration');
  if(process.platform==='win32'&&typeof verifyProvisionedAcl!=='function')throw new Error('Windows deployment must prove the private inbox ACL');
  maxResumable=Math.min(maxResumable,storedFileBytes);
  const eventKeepMs=eventRetentionDays*DAY;
  const root=path.resolve(inbox);
  // Provisioning, including Windows ACL verification, is performed outside HTTP before the instance starts.
  if(verifyProvisionedAcl&&verifyProvisionedAcl(root)!==true)throw new Error('Private inbox ACL verification failed');
  knownDir(root,root);
  const stage=knownDir(root,path.join(root,'.incoming'),true);
  const state=knownDir(root,path.join(root,'.receipts'),true);
  const dbPath=path.join(state,'v2.sqlite3');
  const instancePath=path.join(state,'instance.sqlite3');
  for(const p of [dbPath,dbPath+'-wal',dbPath+'-shm',instancePath,instancePath+'-journal']){
    if(fs.existsSync(p))checkedFile(root,p);
  }
  const lockDb=new DatabaseSync(instancePath,{timeout:350});
  try{lockDb.exec('BEGIN EXCLUSIVE');}catch(e){lockDb.close();throw new Error('Another v2 receiver is using this inbox.');}
  let db;
  try{db=new DatabaseSync(dbPath,{timeout:1500});}catch(e){lockDb.close();throw e;}
  db.exec("PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;PRAGMA trusted_schema=OFF;PRAGMA foreign_keys=ON;"+
    "CREATE TABLE IF NOT EXISTS files(id TEXT PRIMARY KEY,batch TEXT NOT NULL,filename TEXT NOT NULL,size INTEGER NOT NULL,digest TEXT NOT NULL,state TEXT NOT NULL,stamp INTEGER NOT NULL);"+
    "CREATE INDEX IF NOT EXISTS files_by_batch ON files(batch);"+
    "CREATE TABLE IF NOT EXISTS uploads(id TEXT PRIMARY KEY,offset INTEGER NOT NULL,stamp INTEGER NOT NULL);"+
    "CREATE INDEX IF NOT EXISTS uploads_by_stamp ON uploads(stamp);"+
    "CREATE TABLE IF NOT EXISTS upload_publish(id TEXT PRIMARY KEY,device TEXT NOT NULL,inode TEXT NOT NULL);"+
    "CREATE TABLE IF NOT EXISTS events(id TEXT PRIMARY KEY,source TEXT NOT NULL,digest TEXT NOT NULL,payload TEXT NOT NULL,bytes INTEGER NOT NULL,stamp INTEGER NOT NULL,popup TEXT NOT NULL);"+
    "CREATE INDEX IF NOT EXISTS events_by_stamp ON events(stamp);"+
    "CREATE INDEX IF NOT EXISTS events_by_source ON events(source);"+
    "CREATE TABLE IF NOT EXISTS notification_seq(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT NOT NULL UNIQUE REFERENCES events(id) ON DELETE CASCADE);"+
    "CREATE TABLE IF NOT EXISTS notification_config(name TEXT PRIMARY KEY,value INTEGER NOT NULL);");
  db.prepare("INSERT INTO notification_config(name,value) VALUES('retention_days',?) ON CONFLICT(name) DO UPDATE SET value=excluded.value").run(eventRetentionDays);
  db.exec('BEGIN IMMEDIATE; INSERT INTO notification_seq(id) SELECT e.id FROM events e WHERE NOT EXISTS (SELECT 1 FROM notification_seq s WHERE s.id=e.id) ORDER BY e.stamp,e.rowid; COMMIT;');
  const getFile=db.prepare('SELECT * FROM files WHERE id=?');
  const fileRows=db.prepare('SELECT * FROM files WHERE state IN (\'receiving\',\'saved\')');
  const getUpload=db.prepare('SELECT offset,stamp FROM uploads WHERE id=?');
  const addUpload=db.prepare('INSERT INTO uploads(id,offset,stamp) VALUES(?,0,?)');
  const deleteUpload=db.prepare('DELETE FROM uploads WHERE id=?');
  const touchUpload=db.prepare('UPDATE uploads SET stamp=? WHERE id=?');
  const advanceUpload=db.prepare('UPDATE uploads SET offset=?,stamp=? WHERE id=? AND offset=?');
  const expiredUploads=db.prepare('SELECT id,offset FROM uploads WHERE stamp<?');
  const uploadCount=db.prepare('SELECT COUNT(*) n FROM uploads');
  const getPublisher=db.prepare('SELECT device,inode FROM upload_publish WHERE id=?');
  const setPublisher=db.prepare('INSERT INTO upload_publish(id,device,inode) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET device=excluded.device,inode=excluded.inode');
  const deletePublisher=db.prepare('DELETE FROM upload_publish WHERE id=?');
  const getEvent=db.prepare('SELECT id,digest,popup FROM events WHERE id=?');
  const forgetFiles=db.prepare("DELETE FROM files WHERE stamp<? AND state IN ('missing','failed')");
  const allFileReceipts=db.prepare('SELECT COUNT(*) AS n FROM files');
  const countFiles=db.prepare("SELECT COUNT(*) n,COALESCE(SUM(size),0) s FROM files WHERE state IN ('receiving','uploading','saved')");
  const fileBatch=db.prepare("SELECT COUNT(*) n FROM files WHERE batch=? AND state IN ('receiving','uploading','saved')");
  const setFile=db.prepare('UPDATE files SET state=?,stamp=? WHERE id=? AND state=?');
  const addFile=db.prepare("INSERT INTO files(id,batch,filename,size,digest,state,stamp) VALUES(?,?,?,?,?,'receiving',?)");
  const addUploadFile=db.prepare("INSERT INTO files(id,batch,filename,size,digest,state,stamp) VALUES(?,?,?,?,?,'uploading',?)");
  const insertEvent=db.prepare("INSERT INTO events(id,source,digest,payload,bytes,stamp,popup) VALUES (?,?,?,?,?,?,'quiet')");
  const insertNotificationSeq=db.prepare('INSERT INTO notification_seq(id) VALUES (?)');
  const eventBytes=db.prepare('SELECT COALESCE(SUM(bytes),0) n,COUNT(*) c FROM events');
  const expireEvents=db.prepare('DELETE FROM events WHERE stamp<?');
  const setBanner=db.prepare('UPDATE events SET popup=? WHERE id=?');
  const globalEvent=limiter(300), sourceEvent=limiter(120), fileRate=limiter(24), bannerRate=limiter(12);
  const packages=new Set(allowedPackages);
  const activeUploadIds=new Set(),uploadStarts=limiter(24),chunkRate=limiter(180),finalizeRate=limiter(24);
  let receiving=0,eventReading=0,uploadInitReading=0,lastRefresh=0,lastUploadSweep=0,closed=false;
  expireEvents.run(Date.now()-eventKeepMs);
  const eventJsonl=jsonl?createNotificationJsonl({db,root,knownDir,checkedFile,keepMs:eventKeepMs,
    prune:cut=>expireEvents.run(cut),reportFailure:jsonlFailure}):null;
  function partTarget(id){return path.join(stage,id+'.part');}
  function fileTarget(row, create=false){
    if(!UUID.test(row.id)||!UUID.test(row.batch)||row.filename!==safeName(Buffer.from(row.filename).toString('base64url')))throw new Error('Inconsistent inbox metadata');
    const folder=knownDir(root,path.join(root,row.batch),create);
    const p=path.join(folder,row.id+'--'+row.filename);atRoot(root,p);return p;
  }
  async function fileHash(p){
    const h=crypto.createHash('sha256');
    for await (const c of fs.createReadStream(p))h.update(c);
    return h.digest('hex');
  }
  async function recover(){
    for(const row of fileRows.all()){
      try {
        const p=fileTarget(row);
        let st;
        try{st=checkedFile(root,p);}catch(e){
          if(row.state!=='receiving')throw e;
          // Interrupted atomic publish can leave the two exact names for the same inode.
          const dst=checkedFile(root,p,2),temp=partTarget(row.id),tmp=checkedFile(root,temp,2);
          if(dst.dev!==tmp.dev||dst.ino!==tmp.ino||!dst.ino)throw e;
          fs.unlinkSync(temp);st=checkedFile(root,p);
        }
        if(st.size!==row.size)throw new Error('Unexpected file size');
        if(row.state==='receiving'){
          if(await fileHash(p)!==row.digest)throw new Error('Unexpected pending SHA');
          setFile.run('saved',Date.now(),row.id,'receiving');
        }
      }catch {
        if(row.state==='saved')setFile.run('missing',Date.now(),row.id,'saved');
        else setFile.run('failed',Date.now(),row.id,'receiving');
      }
      if(row.state==='receiving')ownedUnlink(root,partTarget(row.id));
    }
  }
  // The exclusive, separate SQLite lock avoids recovering another process's in-flight uploads.
  // Windows releases it on process exit; it never deletes a potentially live lock file.
  const activeRecovery=recover();
  function transaction(work){
    db.exec('BEGIN IMMEDIATE');
    try{const r=work();db.exec('COMMIT');return r;}
    catch(e){db.exec('ROLLBACK');throw e;}
  }
  function fileReceipt(row,receipt,available){
    return {id:row.id,batch:row.batch,receipt,saved:available,displayName:row.filename,size:row.size};
  }
  async function receiveFile(req,res){
    if(oneHeader(req,'content-type')!=='application/octet-stream')return send(res,415,{error:'raw_bytes_required'});
    const [n, invalidLength]=length(req,maxFile);
    if(invalidLength)return send(res,invalidLength,{error:'invalid_length'});
    const id=oneHeader(req,'x-mixflip-id'),batch=oneHeader(req,'x-mixflip-batch'),hash=oneHeader(req,'x-mixflip-sha256');
    const name=safeName(oneHeader(req,'x-mixflip-name'));
    if(!id||!UUID.test(id)||!batch||!UUID.test(batch)||!hash||!HASH.test(hash)||!name)return send(res,400,{error:'invalid_attachment_metadata'});
    const now=Date.now(), throttled=fileRate('pair',now);
    if(throttled)return send(res,429,{error:'upload_rate_limited'},throttled);
    if(receiving>=2)return send(res,503,{error:'upload_slots_busy'},3);
    const row={id,batch,filename:name,size:n,digest:hash};
    const claim=transaction(()=>{
      if(now-lastRefresh>60000){forgetFiles.run(now-DAYS);lastRefresh=now;}
      const old=getFile.get(id);
      if(old){
        if(old.batch!==batch||old.filename!==name||old.size!==n||old.digest!==hash)return 409;
        if(old.state==='receiving'||old.state==='uploading')return 425;
        if(old.state==='saved'||old.state==='missing'){
          let available=false;
          if(old.state==='saved')try{available=checkedFile(root,fileTarget(old)).size===old.size;}catch{}
          if(!available&&old.state==='saved')setFile.run('missing',now,id,'saved');
          return fileReceipt(old,'duplicate',available);
        }
      }
      const used=countFiles.get();
      if(used.n>=1024||used.s+n>storedFileBytes||(!old&&allFileReceipts.get().n>=8192))return 503;
      if(fileBatch.get(batch).n>=MAX_BATCH)return 413;
      if(old)setFile.run('receiving',now,id,'failed');else addFile.run(id,batch,name,n,hash,now);
      return 0;
    });
    if(claim===409)return send(res,409,{error:'id_conflict'});
    if(claim===425)return send(res,425,{error:'upload_in_progress'},3);
    if(claim===503)return send(res,503,{error:'inbox_capacity'},60);
    if(claim===413)return send(res,413,{error:'batch_file_limit'});
    if(claim)return send(res,200,claim);
    receiving++;
    const temp=partTarget(id);
    let fd=null,committed=false,ownedTemp=false,response=null;
    const abort=(status,error)=>{throw Object.assign(new Error('Attachment rejected'),{safeResponse:{status,error}});};
    try {
      knownDir(root,stage);
      fd=await asyncFs.open(temp,'wx',0o600);ownedTemp=true;
      const h=crypto.createHash('sha256');
      let read=0;
      for await(const c of req){
        read+=c.length;
        if(read>n||read>maxFile)abort(413,'upload_too_large');
        h.update(c);await fd.writeFile(c);
      }
      if(read!==n||h.digest('hex')!==hash)abort(422,'attachment_size_or_hash_mismatch');
      await fd.sync();await fd.close();fd=null;
      // Preserve Windows security prompts if the owner later opens the file manually.
      checkedFile(root,temp);
      if(addZoneIdentifier){await asyncFs.writeFile(temp+':Zone.Identifier','[ZoneTransfer]\r\nZoneId=3\r\n',{flag:'w'});}
      const final=fileTarget(row,true);
      try{await asyncFs.link(temp,final);}catch(e){if(e.code==='EEXIST')abort(409,'inbox_destination_conflict');throw e;}
      committed=true;
      checkedFile(root,temp,2);
      await asyncFs.unlink(temp);
      if(checkedFile(root,final).size!==n)throw new Error('Committed file differs');
      setFile.run('saved',Date.now(),id,'receiving');
      response=[201,fileReceipt(row,'accepted',true),0];
    }catch(e){
      response=e.safeResponse?[e.safeResponse.status,{error:e.safeResponse.error},0]:[503,{error:committed?'receipt_recovery_required':'attachment_store_unavailable'},15];
    }finally{
      try{
        if(fd)await fd.close().catch(()=>{});
        if(!committed){if(ownedTemp)ownedUnlink(root,temp);setFile.run('failed',Date.now(),id,'receiving');}
      }finally{receiving--;}
    }
    return send(res,...response);
  }
  function uploadProgress(row,upload){
    if(row.state==='saved'||row.state==='missing'){
      let available=false;
      if(row.state==='saved')try{available=checkedFile(root,fileTarget(row)).size===row.size;}catch{}
      if(!available&&row.state==='saved')setFile.run('missing',Date.now(),row.id,'saved');
      return {...fileReceipt(row,'duplicate',available),status:'complete',offset:row.size};
    }
    return {id:row.id,batch:row.batch,offset:upload.offset,size:row.size,maxChunk,status:'uploading'};
  }
  async function readJsonBody(req,max){
    const type=oneHeader(req,'content-type');
    if(!type||!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(type))return [null,415];
    const [n,bad]=length(req,max);
    if(bad||!n)return [null,bad||400];
    let size=0;const chunks=[];
    for await(const c of req){size+=c.length;if(size>n)return [null,413];chunks.push(c);}
    if(size!==n)return [null,400];
    try{return [JSON.parse(UTF8.decode(Buffer.concat(chunks))),0];}catch{return [null,400];}
  }
  function sweepUploads(now){
    if(now-lastUploadSweep<=60000)return;
    lastUploadSweep=now;
    for(const stale of expiredUploads.all(now-DAYS)){
      if(activeUploadIds.has(stale.id)||!UUID.test(stale.id))continue;
      // Never sweep final documents, only our exact verified partial path.
      const temp=partTarget(stale.id);
      if(stale.offset>0||fs.existsSync(temp))ownedUnlink(root,temp);
      if(!fs.existsSync(temp))transaction(()=>{
        deleteUpload.run(stale.id);deletePublisher.run(stale.id);setFile.run('failed',now,stale.id,'uploading');
      });
    }
  }
  async function beginUpload(req,res){
    if(receiving>=2)return send(res,503,{error:'upload_slots_busy'},3);
    const now=Date.now(),throttle=uploadStarts('pair',now);
    if(throttle)return send(res,429,{error:'upload_start_rate_limited'},throttle);
    if(uploadInitReading>=8)return send(res,503,{error:'upload_slots_busy'},3);
    uploadInitReading++;
    let data,bad;
    try{[data,bad]=await readJsonBody(req,4096);}finally{uploadInitReading--;}
    if(bad)return send(res,bad,{error:'invalid_upload_request'});
    if(!data||typeof data!=='object'||Array.isArray(data)||Object.keys(data).sort().join(',')!=='batch,id,name,sha256,size'||
      typeof data.id!=='string'||!UUID.test(data.id)||typeof data.batch!=='string'||!UUID.test(data.batch)||
      typeof data.sha256!=='string'||!HASH.test(data.sha256)||!Number.isSafeInteger(data.size)||data.size<1||
      !strictUtf8(data.name,240)||Buffer.byteLength(data.name)>800)return send(res,400,{error:'invalid_upload_metadata'});
    if(data.size>maxResumable)return send(res,413,{error:'file_limit',maxFile:maxResumable});
    const filename=safeName(Buffer.from(data.name).toString('base64url'));
    if(!filename)return send(res,400,{error:'invalid_upload_name'});
    sweepUploads(now);
    const row={id:data.id,batch:data.batch,filename,size:data.size,digest:data.sha256,state:'uploading'};
    const result=transaction(()=>{
      if(now-lastRefresh>60000){forgetFiles.run(now-DAYS);lastRefresh=now;}
      const prior=getFile.get(row.id), upload=prior?getUpload.get(row.id):null;
      if(prior){
        if(prior.batch!==row.batch||prior.filename!==filename||prior.size!==row.size||prior.digest!==row.digest)return [409,{error:'id_conflict'}];
        if(prior.state==='saved'||prior.state==='missing')return [200,uploadProgress(prior,upload)];
        if(prior.state==='receiving')return [425,{error:'upload_in_progress'},3];
        if(prior.state==='uploading'&&upload){touchUpload.run(now,row.id);return [200,uploadProgress(prior,upload)];}
      }
      const used=countFiles.get();
      if(used.n>=1024||used.s+row.size>storedFileBytes||(!prior&&allFileReceipts.get().n>=8192))
        return [503,{error:'inbox_capacity'},60];
      if(fileBatch.get(row.batch).n>=MAX_BATCH)return [413,{error:'batch_file_limit'}];
      if(uploadCount.get().n>=20)return [503,{error:'resumable_slots_reserved'},60];
      // No hidden partial is overwritten, even on an older failed ID.
      if(fs.existsSync(partTarget(row.id)))return [409,{error:'inbox_destination_conflict'}];
      if(prior)setFile.run('uploading',now,row.id,'failed');else addUploadFile.run(row.id,row.batch,filename,row.size,row.digest,now);
      addUpload.run(row.id,now);
      return [201,uploadProgress(row,{offset:0})];
    });
    return send(res,...result);
  }
  async function chunkUpload(req,res,row,upload){
    if(row.state!=='uploading'||!upload)return send(res,409,{error:'not_uploading'});
    if(oneHeader(req,'content-type')!=='application/octet-stream')return send(res,415,{error:'raw_bytes_required'});
    const [n,bad]=length(req,maxChunk);
    if(bad||!n)return send(res,bad||400,{error:'invalid_chunk_length'});
    const off=oneHeader(req,'upload-offset'),hash=oneHeader(req,'x-mixflip-chunk-sha256');
    if(!off||!/^(0|[1-9]\d{0,9})$/.test(off)||!hash||!HASH.test(hash))return send(res,400,{error:'invalid_chunk_metadata'});
    if(Number(off)!==upload.offset)return send(res,409,{error:'offset_conflict',offset:upload.offset});
    if(upload.offset+n>row.size)return send(res,413,{error:'chunk_exceeds_total',offset:upload.offset});
    const now=Date.now(),retry=chunkRate('pair',now);
    if(retry)return send(res,429,{error:'chunk_rate_limited'},retry);
    if(receiving>=2||activeUploadIds.has(row.id))return send(res,425,{error:'upload_in_progress'},3);
    const temp=partTarget(row.id);
    receiving++;activeUploadIds.add(row.id);
    let fd;
    try{
      const chunks=[];let size=0;
      for await(const c of req){size+=c.length;if(size>n)return send(res,413,{error:'chunk_too_large'});chunks.push(c);}
      if(size!==n)return send(res,400,{error:'chunk_truncated'});
      const b=Buffer.concat(chunks);
      if(sha(b)!==hash)return send(res,422,{error:'chunk_hash_mismatch',offset:upload.offset});
      knownDir(root,stage);
      if(!fs.existsSync(temp)&&upload.offset===0)fd=await asyncFs.open(temp,'wx+',0o600);
      else{
        const current=checkedFile(root,temp);
        if(current.size<upload.offset)return send(res,409,{error:'partial_store_corrupt',offset:upload.offset});
        fd=await asyncFs.open(temp,'r+');
      }
      // A crash may have written more bytes than its durable committed offset.
      await fd.truncate(upload.offset);
      let written=0;
      while(written<b.length){
        const r=await fd.write(b,written,b.length-written,upload.offset+written);
        if(r.bytesWritten<1)throw new Error('Chunk write stalled');written+=r.bytesWritten;
      }
      await fd.sync();await fd.close();fd=null;
      const end=upload.offset+n;
      if(advanceUpload.run(end,Date.now(),row.id,upload.offset).changes!==1)throw new Error('Chunk offset not committed');
      return send(res,200,{id:row.id,receipt:'chunk',offset:end,size:row.size});
    }catch{return send(res,503,{error:'chunk_store_unavailable'},10);}
    finally{
      try{if(fd)await fd.close().catch(()=>{});}
      finally{receiving--;activeUploadIds.delete(row.id);}
    }
  }
  async function completeUpload(req,res,row,upload){
    const len=oneHeader(req,'content-length');
    if((len!==null&&len!=='0')||oneHeader(req,'transfer-encoding')!==null)return send(res,400,{error:'complete_body_must_be_empty'});
    if(row.state==='saved'||row.state==='missing')return send(res,200,uploadProgress(row,upload));
    if(row.state!=='uploading'||!upload)return send(res,409,{error:'not_uploading'});
    if(upload.offset!==row.size)return send(res,409,{error:'upload_incomplete',offset:upload.offset});
    const retry=finalizeRate('pair',Date.now());
    if(retry)return send(res,429,{error:'finalize_rate_limited'},retry);
    if(receiving>=2||activeUploadIds.has(row.id))return send(res,425,{error:'upload_in_progress'},3);
    receiving++;activeUploadIds.add(row.id);
    const temp=partTarget(row.id);
    try{
      const final=fileTarget(row,true);
      if(fs.existsSync(final)){
        // Recover only our recorded inode, never claim an independently created output file.
        const intent=getPublisher.get(row.id), token=fs.lstatSync(final,{bigint:true});
        if(!intent||intent.device!==String(token.dev)||intent.inode!==String(token.ino)||token.ino===0n)
          return send(res,409,{error:'inbox_destination_conflict'});
        let st;
        try{
          st=checkedFile(root,final);
        }catch(e){
          const dst=checkedFile(root,final,2),tmp=checkedFile(root,temp,2);
          if(dst.dev!==tmp.dev||dst.ino!==tmp.ino||!dst.ino)throw e;
          await asyncFs.unlink(temp);st=checkedFile(root,final);
        }
        if(st.size!==row.size||await fileHash(final)!==row.digest)return send(res,409,{error:'inbox_destination_conflict'});
        transaction(()=>{setFile.run('saved',Date.now(),row.id,'uploading');deleteUpload.run(row.id);deletePublisher.run(row.id);});
        return send(res,200,{...fileReceipt(row,'duplicate',true),status:'complete',offset:row.size});
      }
      const st=checkedFile(root,temp);
      if(st.size!==row.size||await fileHash(temp)!==row.digest)return send(res,422,{error:'attachment_size_or_hash_mismatch'});
      if(addZoneIdentifier)await asyncFs.writeFile(temp+':Zone.Identifier','[ZoneTransfer]\r\nZoneId=3\r\n',{flag:'w'});
      const inode=fs.lstatSync(temp,{bigint:true});
      if(inode.ino===0n)throw new Error('Cannot attribute atomic file identity');
      setPublisher.run(row.id,String(inode.dev),String(inode.ino));
      try{await asyncFs.link(temp,final);}catch(e){if(e.code==='EEXIST')return send(res,409,{error:'inbox_destination_conflict'});throw e;}
      checkedFile(root,temp,2);await asyncFs.unlink(temp);
      if(checkedFile(root,final).size!==row.size)throw new Error('Published file differs');
      transaction(()=>{setFile.run('saved',Date.now(),row.id,'uploading');deleteUpload.run(row.id);deletePublisher.run(row.id);});
      return send(res,201,{...fileReceipt(row,'accepted',true),status:'complete',offset:row.size});
    }catch{return send(res,503,{error:'upload_finalize_unavailable'},15);}
    finally{receiving--;activeUploadIds.delete(row.id);}
  }
  function abandonUpload(req,res,row,upload){
    const len=oneHeader(req,'content-length');
    if((len!==null&&len!=='0')||oneHeader(req,'transfer-encoding')!==null)return send(res,400,{error:'delete_body_must_be_empty'});
    if(!upload||row.state!=='uploading')return send(res,409,{error:'not_uploading'});
    if(activeUploadIds.has(row.id))return send(res,425,{error:'upload_in_progress'},3);
    const temp=partTarget(row.id);
    // Do not remove anything if the exact final may already exist.
    try{if(fs.existsSync(fileTarget(row)))return send(res,409,{error:'finalize_recovery_required'});}catch{}
    ownedUnlink(root,temp);
    if(fs.existsSync(temp))return send(res,503,{error:'partial_cleanup_unavailable'},15);
    transaction(()=>{deleteUpload.run(row.id);deletePublisher.run(row.id);setFile.run('failed',Date.now(),row.id,'uploading');});
    return send(res,200,{id:row.id,receipt:'abandoned'});
  }
  async function resumeRoute(req,res,match){
    const id=match[1];
    if(!id)return req.method==='POST'?await beginUpload(req,res):send(res,405,{error:'post_required'});
    if(!UUID.test(id))return send(res,404,{error:'unknown_upload'});
    const row=getFile.get(id),upload=getUpload.get(id);
    if(!row||(!upload&&!['saved','missing'].includes(row.state)))return send(res,404,{error:'unknown_upload'});
    if(match[2])return req.method==='POST'?await completeUpload(req,res,row,upload):send(res,405,{error:'post_required'});
    if(req.method==='GET'){
      if(upload)touchUpload.run(Date.now(),id);
      return send(res,200,uploadProgress(row,upload));
    }
    if(req.method==='PATCH'||req.method==='PUT')return await chunkUpload(req,res,row,upload);
    if(req.method==='DELETE')return abandonUpload(req,res,row,upload);
    return send(res,405,{error:'unsupported_upload_method'});
  }

  async function receiveEvent(req,res){
    if(notificationMode==='off')return send(res,403,{error:'notification_forwarding_disabled'});
    const type=oneHeader(req,'content-type');
    if(!type||!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(type))return send(res,415,{error:'json_required'});
    const [n,bad]=length(req,MAX_EVENT);
    if(bad||!n)return send(res,bad||400,{error:'invalid_event_length'});
    const now=Date.now(),allowed=globalEvent('pair',now);
    if(allowed)return send(res,429,{error:'event_rate_limited'},allowed);
    if(eventReading>=16)return send(res,503,{error:'event_slots_busy'},3);
    let event;
    eventReading++;
    try{
      let size=0;const chunks=[];
      for await(const c of req){size+=c.length;if(size>n||size>MAX_EVENT)return send(res,413,{error:'event_too_large'});chunks.push(c);}
      if(size!==n)return send(res,400,{error:'event_truncated'});
      try{event=JSON.parse(UTF8.decode(Buffer.concat(chunks)));}catch{return send(res,400,{error:'invalid_json'});}
    }finally{eventReading--;}
    if(!event||Array.isArray(event)||typeof event!=='object'||
      Object.keys(event).filter(k=>k!=='appLabel'&&k!=='attachments').sort().join(',')!=='body,direction,id,kind,occurredAt,source,title'||
      typeof event.id!=='string'||!UUID.test(event.id)||typeof event.source!=='string'||!PKG.test(event.source)||event.source.length>180||
      event.kind!=='notification_posted'||event.direction!=='android_to_big'||
      !Number.isSafeInteger(event.occurredAt)||event.occurredAt<now-eventKeepMs||event.occurredAt>now+DAY||
      !strictUtf8(event.title,1024)||!strictUtf8(event.body,16000)||
      ('appLabel'in event&&!strictUtf8(event.appLabel,128))||
      ('attachments'in event&&(!Array.isArray(event.attachments)||event.attachments.length>8||!event.attachments.every(validAttachmentMeta))))return send(res,400,{error:'invalid_event_metadata'});
    if(BRIDGE_PKGS.has(event.source))return send(res,422,{error:'bridge_echo'});
    if(notificationMode==='allowlist'&&!packages.has(event.source))return send(res,403,{error:'source_not_enabled'});
    const sourceRetry=sourceEvent(event.source,now);
    if(sourceRetry)return send(res,429,{error:'source_rate_limited'},sourceRetry);
    // Canonical representation preserves all supplied text and redaction placeholders.
    const safe={id:event.id,source:event.source,kind:event.kind,direction:event.direction,
       title:event.title,body:event.body,occurredAt:event.occurredAt};
    if('appLabel'in event)safe.appLabel=event.appLabel;
    if('attachments'in event)safe.attachments=event.attachments.map(a=>({kind:a.kind,mimeType:a.mimeType,saved:false}));
    const payload=JSON.stringify(safe), bytes=Buffer.byteLength(payload), hash=sha(payload);
    const r=transaction(()=>{
      expireEvents.run(now-eventKeepMs);
      const prior=getEvent.get(event.id);
      if(prior)return prior.digest===hash?prior:409;
      const used=eventBytes.get();
      if(used.c>=50000||used.n+bytes>storedEventBytes)return 503;
      insertEvent.run(event.id,event.source,hash,payload,bytes,now);insertNotificationSeq.run(event.id);return null;
    });
    if(r===409)return send(res,409,{error:'id_conflict'});
    if(r===503)return send(res,503,{error:'event_capacity'},120);
    if(r)return send(res,200,{id:event.id,receipt:'duplicate',popup:r.popup});
    if(eventJsonl)eventJsonl.changed(now);
    const announced=bannerMode==='desktop'&&!bannerRate('desktop',Date.now());
    if(announced)setBanner.run('pending',event.id);
    send(res,201,{id:event.id,receipt:'accepted',popup:announced?'pending':'quiet'});
    // Native desktop policy is independent; it cannot block or lose the durable event.
    if(announced)Promise.resolve().then(()=>notify({id:event.id,title:(event.title||event.appLabel||event.source).slice(0,320),body:event.body.slice(0,1500),source:event.source}))
      .then(x=>{if(!closed)setBanner.run(typeof x==='string'&&/^[a-z_]{3,32}$/.test(x)?x:'unknown',event.id);},()=>{if(!closed)setBanner.run('failed',event.id);}).catch(()=>{});
  }
  function route(req,res){
    const upload=/^\/v2\/uploads(?:\/([a-f0-9-]{36})(\/complete)?)?$/.exec(req.url);
    if(req.url!=='/v2/files'&&req.url!=='/v2/events'&&!upload)return false;
    void (async()=>{
      try{
        if(authorize(req)!==true)return send(res,401,{error:'unauthorized'});
        await activeRecovery;
        if(upload)return await resumeRoute(req,res,upload);
        if(req.method!=='POST')return send(res,405,{error:'post_required'});
        return req.url==='/v2/files'?await receiveFile(req,res):await receiveEvent(req,res);
      }catch{return send(res,500,{error:'v2_receiver_error'});}
    })();
    return true;
  }
  route.close=async()=>{try{await activeRecovery;}finally{closed=true;try{if(eventJsonl)eventJsonl.close();}finally{try{db.close();}finally{lockDb.close();}}}};
  return route;
}
module.exports={createV2Router,authPair,safeName};
