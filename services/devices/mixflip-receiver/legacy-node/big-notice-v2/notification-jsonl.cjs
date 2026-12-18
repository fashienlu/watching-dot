'use strict';
// Private, offline JSONL view. SQLite is the source of truth / delivery receipt.
const fs=require('node:fs');
const path=require('node:path');
const {randomUUID}=require('node:crypto');
const DAY=24*60*60*1000, KEEP=30*DAY;
const DAYFILE=/^(\d{4}-\d{2}-\d{2})\.jsonl$/;
const TEMPFILE=/^\d{4}-\d{2}-\d{2}\.jsonl\.tmp-[a-f0-9-]{36}$/;
const dayOf=ms=>new Date(ms).toISOString().slice(0,10);
function versioned(raw,stamp,sequence){
  const n=JSON.parse(raw);
  const line={schemaVersion:1,sequence,id:n.id,direction:n.direction,kind:n.kind,source:n.source,
    occurredAt:n.occurredAt,receivedAt:stamp,title:n.title,body:n.body};
  if(typeof n.appLabel==='string')line.appLabel=n.appLabel;
  if(Array.isArray(n.attachments)){
    line.attachmentAvailability=n.attachments.length?'metadata_only':'reported_none';
    line.attachments=n.attachments;
  }else{
    line.attachmentAvailability='unknown';
    line.attachments=[];
  }
  return JSON.stringify(line)+'\n';
}
function createNotificationJsonl({db,root,knownDir,checkedFile,reportFailure=()=>{},clock=Date.now,
    delayMs=400,maintenanceMs=10*60*1000,keepMs=KEEP,prune=()=>{}}){
  let retryMs=delayMs,timer=null,period=null,closed=false,full=true,maintenance=false,failed=false;
  const days=new Set();
  const getDays=db.prepare("SELECT DISTINCT strftime('%Y-%m-%d',stamp/1000,'unixepoch') AS day FROM events WHERE stamp>=?");
  const records=db.prepare('SELECT e.payload,e.stamp,s.seq FROM events e JOIN notification_seq s ON s.id=e.id WHERE e.stamp>=? AND e.stamp<? ORDER BY s.seq');
  function dir(){
    const container=knownDir(root,path.join(root,'notification-jsonl'),true);
    return knownDir(root,path.join(container,'v1'),true);
  }
  function output(d,day,cut){
    const start=Date.parse(day+'T00:00:00.000Z');
    if(!Number.isFinite(start)||dayOf(start)!==day)throw new Error('Invalid UTC segment');
    const target=path.join(d,day+'.jsonl');
    if(fs.existsSync(target))checkedFile(root,target);
    const iterator=records.iterate(Math.max(start,cut),start+DAY);
    let fd=null,tmp=null,count=0,buf=[],bytes=0;
    try{
      for(const row of iterator){
        const line=versioned(row.payload,row.stamp,row.seq);
        if(fd===null){
          tmp=path.join(d,day+'.jsonl.tmp-'+randomUUID());
          fd=fs.openSync(tmp,'wx',0o600);
        }
        buf.push(line);bytes+=Buffer.byteLength(line);count++;
        if(bytes>=128*1024){fs.writeFileSync(fd,buf.join(''),{encoding:'utf8'});buf=[];bytes=0;}
      }
      if(!count){
        if(fs.existsSync(target)){checkedFile(root,target);fs.unlinkSync(target);}
        return;
      }
      if(bytes)fs.writeFileSync(fd,buf.join(''),{encoding:'utf8'});
      fs.fsyncSync(fd);fs.closeSync(fd);fd=null;
      checkedFile(root,tmp);
      fs.renameSync(tmp,target);
      tmp=null;
    } finally {
      if(fd!==null)fs.closeSync(fd);
      if(tmp!==null)try{checkedFile(root,tmp);fs.unlinkSync(tmp);}catch{}
    }
  }
  function flush(){
    if(timer){clearTimeout(timer);timer=null;}
    const cutoff=clock()-keepMs;
    if(full||maintenance)prune(cutoff);
    const d=dir();
    if(full||maintenance){
      if(full)for(const x of getDays.iterate(cutoff))if(typeof x.day==='string')days.add(x.day);
      for(const e of fs.readdirSync(d,{withFileTypes:true})){
        const m=DAYFILE.exec(e.name);
        if(m&&(full||m[1]<=dayOf(cutoff))&&Number.isFinite(Date.parse(m[1]+'T00:00:00Z'))&&dayOf(Date.parse(m[1]+'T00:00:00Z'))===m[1])days.add(m[1]);
        else if(TEMPFILE.test(e.name)&&e.isFile()){
          const orphan=path.join(d,e.name);
          try{checkedFile(root,orphan);fs.unlinkSync(orphan);}catch{}
        }
      }
    }
    for(const day of days){
      output(d,day,cutoff);
      days.delete(day);
    }
    full=false;maintenance=false;retryMs=delayMs;failed=false;
  }
  function run(){
    try{flush();}
    catch{
      if(!failed)try{reportFailure('notification_jsonl_refresh_failed');}catch{}
      failed=true;
      schedule(true);
    }
  }
  function schedule(backoff=false){
    if(closed||timer)return;
    const ms=backoff?Math.min(60000,Math.max(2000,retryMs*2)):delayMs;
    if(backoff)retryMs=ms;
    timer=setTimeout(run,ms);timer.unref();
  }
  schedule();
  period=setInterval(()=>{maintenance=true;schedule();},maintenanceMs);period.unref();
  return {
    changed(stamp){
      if(closed)return;
      days.add(dayOf(stamp));schedule();
    },
    close(){
      if(closed)return;
      closed=true;clearInterval(period);
      try{flush();}catch{if(!failed)try{reportFailure('notification_jsonl_refresh_failed');}catch{}}
    },
  };
}
module.exports={createNotificationJsonl,versioned};
