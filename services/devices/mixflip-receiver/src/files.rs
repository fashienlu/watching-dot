
use crate::{Shared,content_type,err,events::{event_text,uuid},get,now,respond,safety::{self,Identity}};
use axum::{body::{Body,to_bytes},extract::{Request,State},http::{Method,StatusCode,header},response::Response};
use base64::{Engine,engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::StreamExt;
use rusqlite::{Connection,OptionalExtension,Row,Transaction,TransactionBehavior,params};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{collections::{HashMap,HashSet},fs::{File,OpenOptions},io::{self,Read},path::{Path,PathBuf},sync::Mutex,time::Duration};
use tokio::{io::{AsyncSeekExt,AsyncWriteExt},sync::Semaphore};

const MAX_FILE:usize=64*1024*1024;
const MAX_RESUME:usize=512*1024*1024;
const MAX_CHUNK:usize=4*1024*1024;
const QUOTA:i64=2*1024*1024*1024;
const TTL:i64=7*86400000;
pub(crate) type R<T>=Result<T,Failure>;
pub(crate) struct Failure(StatusCode,&'static str,u64);
impl std::fmt::Debug for Failure {fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{}",self.1)}}
impl std::fmt::Display for Failure {fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{}",self.1)}}
impl std::error::Error for Failure{}
impl Failure {
 fn new(s:u16,error:&'static str)->Self{Self(StatusCode::from_u16(s).unwrap(),error,0)}
 fn retry(s:u16,error:&'static str,after:u64)->Self{Self(StatusCode::from_u16(s).unwrap(),error,after)}
 fn response(self)->Response{
   let mut r=err(self.0,self.1);
   if self.2>0{r.headers_mut().insert(header::RETRY_AFTER,self.2.to_string().parse().unwrap());}
   r
 }
}
impl From<io::Error> for Failure{fn from(_:io::Error)->Self{Self::retry(503,"attachment_store_unavailable",15)}}
impl From<rusqlite::Error> for Failure{fn from(_:rusqlite::Error)->Self{Self::new(500,"v2_receiver_error")}}
#[derive(Clone)]struct Meta{id:String,batch:String,name:String,size:u64,sha:String,state:String}
impl Meta{
 fn decode(r:&Row<'_>)->rusqlite::Result<Self>{Ok(Self{id:r.get(0)?,batch:r.get(1)?,name:r.get(2)?,size:r.get(3)?,sha:r.get(4)?,state:r.get(5)?})}
 fn matches(&self,o:&Self)->bool{(self.batch.as_str(),self.name.as_str(),self.size,self.sha.as_str())==(o.batch.as_str(),o.name.as_str(),o.size,o.sha.as_str())}
 fn final_state(&self)->bool{matches!(self.state.as_str(),"saved"|"missing")}
 fn receipt(&self,how:&str,saved:bool)->Value{json!({"id":self.id,"batch":self.batch,"receipt":how,"saved":saved,"displayName":self.name,"size":self.size})}
 fn complete(&self,how:&str,saved:bool)->Value{let mut v=self.receipt(how,saved);v["offset"]=json!(self.size);v["status"]=json!("complete");v}
 fn progress(&self,offset:u64)->Value{json!({"id":self.id,"batch":self.batch,"offset":offset,"size":self.size,"maxChunk":MAX_CHUNK,"status":"uploading"})}
}
pub(crate) struct Files{
 root:PathBuf,stage:PathBuf,
 rates:Mutex<HashMap<&'static str,(i64,u32)>>,
 slots:Semaphore,initial:Semaphore,active:Mutex<HashSet<String>>,
 swept:Mutex<i64>,
 _instance:Mutex<Connection>,
}
struct Active<'a>(&'a Files,String);
impl Drop for Active<'_>{fn drop(&mut self){if let Ok(mut a)=self.0.active.lock(){a.remove(&self.1);}}}
impl Files {
 pub(crate) fn setup(inbox:&Path)->R<Self>{

    let state=inbox.join(".receipts");safety::directory(&inbox,&state,true)?;
    let stage=inbox.join(".incoming");safety::directory(&inbox,&stage,true)?;
    let lock_path=state.join("instance.sqlite3");safety::sqlite_preflight(&lock_path)?;
    let lock=Connection::open(lock_path)?;
    lock.busy_timeout(Duration::from_millis(350))?;
    lock.execute_batch("BEGIN EXCLUSIVE")?;
    Ok(Self{root:inbox.to_owned(),stage,rates:Mutex::new(HashMap::new()),slots:Semaphore::new(2),initial:Semaphore::new(8),active:Mutex::new(HashSet::new()),swept:Mutex::new(0),_instance:Mutex::new(lock)})
 }
 pub(crate) fn schema(&self,db:&mut Connection)->R<()>{
    db.execute_batch("
     CREATE TABLE IF NOT EXISTS files(id TEXT PRIMARY KEY,batch TEXT NOT NULL,filename TEXT NOT NULL,size INTEGER NOT NULL,digest TEXT NOT NULL,state TEXT NOT NULL,stamp INTEGER NOT NULL);
     CREATE INDEX IF NOT EXISTS files_by_batch ON files(batch);
     CREATE TABLE IF NOT EXISTS uploads(id TEXT PRIMARY KEY,offset INTEGER NOT NULL,stamp INTEGER NOT NULL);
     CREATE INDEX IF NOT EXISTS uploads_by_stamp ON uploads(stamp);
     CREATE TABLE IF NOT EXISTS upload_publish(id TEXT PRIMARY KEY,device TEXT NOT NULL,inode TEXT NOT NULL);")?;
    let rows={
      let mut q=db.prepare("SELECT id,batch,filename,size,digest,state FROM files WHERE state IN ('receiving','saved')")?;
      q.query_map([],Meta::decode)?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for row in rows {
      let result=(||->R<bool>{
         let dest=self.destination(&row,false)?;
         let valid=match safety::identity(&dest,1){
           Ok(x)=>x,
           Err(_) if row.state=="receiving"=>self.unlink_linked(&dest,&self.part(&row.id)?)?,
           Err(e)=>return Err(e.into())
         };
         Ok(valid.size==row.size&&(row.state!="receiving"||hash_file(&dest)?==row.sha))
      })().unwrap_or(false);
      if row.state=="receiving"{
        set_state(db,&row.id,"receiving",if result{"saved"}else{"failed"})?;
        if let Ok(part)=self.part(&row.id){owned_unlink(&part);}
      }else if !result{set_state(db,&row.id,"saved","missing")?;}
    }
    Ok(())
 }
 fn rate(&self,key:&'static str,limit:u32)->u64{
    let Ok(mut rates)=self.rates.lock()else{return 60};
    let t=now();let r=rates.entry(key).or_insert((t,0));
    if t-r.0>=60_000{*r=(t,0);}
    r.1=r.1.saturating_add(1);
    if r.1<=limit{0}else{((60_000-(t-r.0)+999)/1000).max(1) as u64}
 }
 fn active(&self,id:&str)->R<Active<'_>>{
    let mut a=self.active.lock().map_err(|_|Failure::new(500,"v2_receiver_error"))?;
    if !a.insert(id.to_owned()){return Err(Failure::retry(425,"upload_in_progress",3))}
    Ok(Active(self,id.to_owned()))
 }
 fn part(&self,id:&str)->R<PathBuf>{
    if !uuid(id){return Err(Failure::new(404,"unknown_upload"))}
    safety::directory(&self.root,&self.stage,false)?;
    Ok(self.stage.join(format!("{id}.part")))
 }
 fn destination(&self,m:&Meta,create:bool)->R<PathBuf>{
    if !uuid(&m.id)||!uuid(&m.batch)||safe_name(m.name.as_bytes()).as_deref()!=Some(&m.name){return Err(Failure::new(500,"v2_receiver_error"))}
    let dir=self.root.join(&m.batch);
    safety::directory(&self.root,&dir,create)?;
    Ok(dir.join(format!("{}--{}",m.id,m.name)))
 }
 fn unlink_linked(&self,dst:&Path,tmp:&Path)->R<Identity>{
    let a=safety::identity(dst,2)?;let b=safety::identity(tmp,2)?;
    if a!=b{return Err(Failure::new(409,"inbox_destination_conflict"))}
    std::fs::remove_file(tmp)?;
    Ok(safety::identity(dst,1)?)
 }
 fn is_available(&self,conn:&Connection,row:&Meta)->R<bool>{
    let ok=row.state=="saved"&&self.destination(row,false).ok().and_then(|p|safety::identity(&p,1).ok()).is_some_and(|s|s.size==row.size);
    if row.state=="saved"&&!ok{set_state(conn,&row.id,"saved","missing")?;}
    Ok(ok)
 }
 fn finish_display(&self,db:&Connection,m:&Meta)->R<Value>{Ok(m.complete("duplicate",self.is_available(db,m)?))}
 fn sweep(&self,db:&mut Connection,t:i64)->R<()>{
    let mut stamp=self.swept.lock().map_err(|_|Failure::new(500,"v2_receiver_error"))?;
    if t-*stamp<=60_000{return Ok(())}
    *stamp=t;
    db.execute("DELETE FROM files WHERE stamp<? AND state IN ('missing','failed')",[t-TTL])?;
    let expired={
      let mut q=db.prepare("SELECT id FROM uploads WHERE stamp<?")?;
      q.query_map([t-TTL],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for id in expired{
       let Ok(_use)=self.active(&id) else{continue};
       let Ok(tmp)=self.part(&id) else{continue};
       owned_unlink(&tmp);
       if matches!(std::fs::symlink_metadata(&tmp),Err(e) if e.kind()==io::ErrorKind::NotFound){
          let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
          clear_upload(&tx,&id,"failed")?;tx.commit()?;
       }
    }
    Ok(())
 }
}
fn tx<T>(db:&mut Connection,f:impl FnOnce(&Transaction<'_>)->R<T>)->R<T>{
 let t=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
 let r=f(&t)?;t.commit()?;Ok(r)
}
fn conn(app:&Shared)->R<std::sync::MutexGuard<'_,Connection>>{app.events.db.lock().map_err(|_|Failure::new(500,"v2_receiver_error"))}
fn find(c:&Connection,id:&str)->R<Option<Meta>>{Ok(c.query_row("SELECT id,batch,filename,size,digest,state FROM files WHERE id=?",[id],Meta::decode).optional()?)}
fn offset(c:&Connection,id:&str)->R<Option<u64>>{Ok(c.query_row("SELECT offset FROM uploads WHERE id=?",[id],|r|r.get(0)).optional()?)}
fn set_state(c:&Connection,id:&str,expected:&str,next:&str)->R<usize>{Ok(c.execute("UPDATE files SET state=?,stamp=? WHERE id=? AND state=?",params![next,now(),id,expected])?)}
fn clear_upload(c:&Connection,id:&str,state:&str)->R<()>{
 if set_state(c,id,"uploading",state)?!=1{return Err(Failure::new(409,"not_uploading"))}
 c.execute("DELETE FROM uploads WHERE id=?",[id])?;
 c.execute("DELETE FROM upload_publish WHERE id=?",[id])?;
 Ok(())
}
fn limits(c:&Connection,m:&Meta,existed:bool)->R<()>{
 let (count,used):(i64,i64)=c.query_row("SELECT COUNT(*),COALESCE(SUM(size),0) FROM files WHERE state IN ('receiving','uploading','saved')",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if count>=1024||used+m.size as i64>QUOTA||(!existed&&c.query_row("SELECT COUNT(*) FROM files",[],|r|r.get::<_,i64>(0))?>=8192){return Err(Failure::retry(503,"inbox_capacity",60))}
 if c.query_row("SELECT COUNT(*) FROM files WHERE batch=? AND state IN ('receiving','uploading','saved')",[&m.batch],|r|r.get::<_,i64>(0))?>=12{return Err(Failure::new(413,"batch_file_limit"))}
 Ok(())
}
fn insert(c:&Connection,m:&Meta,existed:bool)->R<()>{
 if existed{
    if set_state(c,&m.id,"failed",&m.state)?!=1{return Err(Failure::retry(425,"upload_in_progress",3))}
 }else{c.execute("INSERT INTO files(id,batch,filename,size,digest,state,stamp) VALUES(?,?,?,?,?,?,?)",params![&m.id,&m.batch,&m.name,m.size,&m.sha,&m.state,now()])?;}
 Ok(())
}
fn exists_no_follow(p:&Path)->bool{!matches!(std::fs::symlink_metadata(p),Err(e) if e.kind()==io::ErrorKind::NotFound)}
fn owned_unlink(p:&Path){if safety::identity(p,1).is_ok(){let _=std::fs::remove_file(p);}}
fn hash_file(p:&Path)->io::Result<String>{
    let mut f=open_checked(p,false,false)?;
    let mut digest=Sha256::new();let mut buf=[0u8;64*1024];
    loop{let n=f.read(&mut buf)?;if n==0{break;}digest.update(&buf[..n]);}
    Ok(hex::encode(digest.finalize()))
}
fn open_checked(p:&Path,write:bool,new:bool)->io::Result<File>{
    let mut options=OpenOptions::new();
    options.read(true).write(write).create_new(new);
    #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;options.custom_flags(0x0020_0000);}
    let f=options.open(p)?;
    safety::file_identity(&f,1)?;
    if p.canonicalize()?!=p{return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid fixture partial path"))}
    Ok(f)
}
fn motw(p:&Path)->io::Result<()>{
    #[cfg(windows)]{
      let mut os=p.as_os_str().to_owned();os.push(":Zone.Identifier");
      std::fs::write(os,b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    }
    Ok(())
}
fn strict_decimal(s:&str)->Option<u64>{
 if s=="0"||(!s.is_empty()&&s.len()<=10&&!s.starts_with('0')&&s.bytes().all(|c|c.is_ascii_digit())){s.parse().ok()}else{None}
}
fn len(h:&header::HeaderMap,max:usize,code:&'static str,empty_ok:bool)->R<usize>{
 let n=get(h,header::CONTENT_LENGTH).and_then(strict_decimal).ok_or(Failure::new(411,code))?;
 if n>max as u64{return Err(Failure::new(413,code))}
 if n==0&&!empty_ok{return Err(Failure::new(400,code))}
 Ok(n as usize)
}
fn hash(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
#[cfg(windows)]
#[link(name="Normaliz")]
unsafe extern "system" { fn NormalizeString(form:i32,src:*const u16,src_len:i32,dst:*mut u16,dst_len:i32)->i32; }
fn normalize(s:&str)->Option<String>{
    #[cfg(windows)]{
        let input=s.encode_utf16().collect::<Vec<_>>();
        let n=unsafe{NormalizeString(1,input.as_ptr(),input.len().try_into().ok()?,std::ptr::null_mut(),0)};
        if n<0{return None}
        let mut output=vec![0u16;(n as usize).max(1)];
        let n=unsafe{NormalizeString(1,input.as_ptr(),input.len().try_into().ok()?,output.as_mut_ptr(),output.len().try_into().ok()?)};
        if n<0{return None}
        String::from_utf16(output.get(..n as usize)?).ok()
    }
    #[cfg(not(windows))]{Some(s.to_owned())}
}
fn name_header(s:&str)->Option<String>{
    if !(2..=1088).contains(&s.len())||!s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'){return None}
    let b=URL_SAFE_NO_PAD.decode(s).ok()?;
    if URL_SAFE_NO_PAD.encode(&b)!=s{return None}
    safe_name(&b)
}
fn safe_name(b:&[u8])->Option<String>{
    if !(1..=800).contains(&b.len()){return None}
    let original=std::str::from_utf8(b).ok()?.trim_start_matches('\u{feff}');
    let word=normalize(original)?.chars().map(|c|if "<>:\"/\\|?*".contains(c)||matches!(c,'\u{0}'..='\u{1f}'|'\u{7f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){'_'}else{c}).collect::<String>();
    let trimmed=word.trim_matches(|c:char|c=='.'||c.is_whitespace()||c=='\u{feff}');
    if trimmed.is_empty(){return Some("shared-file".to_owned())}
    let (stem,ext)=trimmed.rsplit_once('.').filter(|(_,x)|(1..=10).contains(&x.len())&&x.bytes().all(|b|b.is_ascii_alphanumeric())).map(|(s,e)|(s,&trimmed[s.len()..s.len()+1+e.len()])).unwrap_or((trimmed,""));
    let name=stem.chars().take(68).collect::<String>()+ext;
    let name=name.trim_end_matches(|c:char|c=='.'||c.is_whitespace()||c=='\u{feff}');
    Some(if name.is_empty(){"shared-file"}else{name}.to_owned())
}
fn raw(h:&header::HeaderMap)->R<()>{if get(h,header::CONTENT_TYPE)==Some("application/octet-stream"){Ok(())}else{Err(Failure::new(415,"raw_bytes_required"))}}
fn empty(h:&header::HeaderMap,code:&'static str)->R<()>{
 if h.contains_key(header::TRANSFER_ENCODING)||h.get_all(header::CONTENT_LENGTH).iter().count()>1||get(h,header::CONTENT_LENGTH).is_some_and(|s|s!="0"){Err(Failure::new(400,code))}else{Ok(())}
}
async fn bytes(req:Request<Body>,n:usize,large:&'static str,truncated:&'static str)->R<axum::body::Bytes>{
 match tokio::time::timeout(Duration::from_secs(180),to_bytes(req.into_body(),n)).await{
    Ok(Ok(b)) if b.len()==n=>Ok(b),
    Ok(Err(e)) if std::error::Error::source(&e).is_some_and(|e|e.to_string().contains("length limit"))=>Err(Failure::new(413,large)),
    _=>Err(Failure::new(400,truncated))
 }
}

fn file_receipt_response(code:StatusCode,v:Value)->R<Response>{Ok(respond(code,v))}
async fn direct(app:&Shared,req:Request<Body>)->R<Response>{
 raw(req.headers())?;
 let n=len(req.headers(),MAX_FILE,"invalid_length",true)?;
 let h=req.headers();
 let fields=(get(h,"x-mixflip-id".parse().unwrap()),get(h,"x-mixflip-batch".parse().unwrap()),
             get(h,"x-mixflip-sha256".parse().unwrap()),get(h,"x-mixflip-name".parse().unwrap()).and_then(name_header));
 let (Some(id),Some(batch),Some(sha),Some(name))=fields else{return Err(Failure::new(400,"invalid_attachment_metadata"))};
 if !uuid(id)||!uuid(batch)||!hash(sha){return Err(Failure::new(400,"invalid_attachment_metadata"))}
 let seconds=app.files.rate("direct",24);
 if seconds>0{return Err(Failure::retry(429,"upload_rate_limited",seconds))}
 let _slot=app.files.slots.try_acquire().map_err(|_|Failure::retry(503,"upload_slots_busy",3))?;
 let row=Meta{id:id.to_owned(),batch:batch.to_owned(),name,size:n as u64,sha:sha.to_owned(),state:"receiving".to_owned()};
 let _active=app.files.active(&row.id)?;
 let part=app.files.part(&row.id)?;
 {
    let mut db=conn(app)?;
    app.files.sweep(&mut db,now())?;
    let result=tx(&mut db,|t|{
        let old=find(t,&row.id)?;
        if let Some(m)=old.as_ref(){
            if !m.matches(&row){return Err(Failure::new(409,"id_conflict"))}
            if matches!(m.state.as_str(),"receiving"|"uploading"){return Err(Failure::retry(425,"upload_in_progress",3))}
            if m.final_state(){return Ok(Some(m.receipt("duplicate",app.files.is_available(t,m)?)))}
        }
        limits(t,&row,old.is_some())?;
        insert(t,&row,old.is_some())?;
        Ok(None)
    })?;
    if let Some(v)=result{return file_receipt_response(StatusCode::OK,v)}
 }
 let mut created=false;
 let mut published=false;
 let result=async{
    let f=open_checked(&part,true,true)?;
    created=true;
    let mut f=tokio::fs::File::from_std(f);
    let mut stream=req.into_body().into_data_stream();
    let mut digest=Sha256::new();
    let mut received=0usize;
    let transfer=async{
        while let Some(data)=stream.next().await{
            let data=data.map_err(|_|Failure::new(422,"attachment_size_or_hash_mismatch"))?;
            received+=data.len();
            if received>n{return Err(Failure::new(413,"upload_too_large"))}
            digest.update(&data);
            f.write_all(&data).await?;
        }
        if received!=n||hex::encode(digest.finalize())!=row.sha{return Err(Failure::new(422,"attachment_size_or_hash_mismatch"))}
        f.sync_all().await?;Ok(())
    };
    tokio::time::timeout(Duration::from_secs(180),transfer).await.map_err(|_|Failure::retry(503,"attachment_store_unavailable",15))??;
    drop(f);
    safety::identity(&part,1)?;
    motw(&part)?;
    let dest=app.files.destination(&row,true)?;
    match std::fs::hard_link(&part,&dest){
        Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>return Err(Failure::new(409,"inbox_destination_conflict")),Err(e)=>return Err(e.into())
    }
    published=true;
    let info=app.files.unlink_linked(&dest,&part)?;
    if info.size!=row.size{return Err(Failure::retry(503,"receipt_recovery_required",15))}
    let db=conn(app)?;if set_state(&db,&row.id,"receiving","saved")?!=1{return Err(Failure::retry(503,"receipt_recovery_required",15))}
    file_receipt_response(StatusCode::CREATED,row.receipt("accepted",true))
 }.await;
 if result.is_err(){
   if published{return Err(Failure::retry(503,"receipt_recovery_required",15))}
   if created{owned_unlink(&part);}
   if let Ok(db)=conn(app){let _=set_state(&db,&row.id,"receiving","failed");}
 }
 result
}
async fn start_upload(app:&Shared,req:Request<Body>)->R<Response>{
 if app.files.slots.available_permits()==0{return Err(Failure::retry(503,"upload_slots_busy",3))}
 let seconds=app.files.rate("start",24);
 if seconds>0{return Err(Failure::retry(429,"upload_start_rate_limited",seconds))}
 let reading=app.files.initial.try_acquire().map_err(|_|Failure::retry(503,"upload_slots_busy",3))?;
 if !content_type(req.headers()){return Err(Failure::new(415,"invalid_upload_request"))}
 let n=len(req.headers(),4096,"invalid_upload_request",false)?;
 let data=bytes(req,n,"invalid_upload_request","invalid_upload_request").await?;
 drop(reading);
 let obj=serde_json::from_slice::<Value>(&data).map_err(|_|Failure::new(400,"invalid_upload_request"))?;
 let m=(||{
    let o=obj.as_object()?;
    if o.len()!=5{return None}
    let id=o.get("id")?.as_str()?;let batch=o.get("batch")?.as_str()?;let sha=o.get("sha256")?.as_str()?;
    let size=o.get("size")?.as_f64().filter(|x|x.fract()==0.0&&*x>=1.0&&*x<=9_007_199_254_740_991.)? as u64;
    let name=o.get("name")?;
    let s=name.as_str()?;
    if !uuid(id)||!uuid(batch)||!hash(sha)||!event_text(name,240)||s.len()>800{return None}
    Some((id,batch,sha,size,s))
 })().ok_or(Failure::new(400,"invalid_upload_metadata"))?;
 let (id,batch,sha,size,s)=m;
 if size>MAX_RESUME as u64{return Ok(respond(StatusCode::PAYLOAD_TOO_LARGE,json!({"error":"file_limit","maxFile":MAX_RESUME})))}
 let name=safe_name(s.as_bytes()).ok_or(Failure::new(400,"invalid_upload_name"))?;
 let row=Meta{id:id.to_owned(),batch:batch.to_owned(),name,size,sha:sha.to_owned(),state:"uploading".to_owned()};
 let mut db=conn(app)?;
 app.files.sweep(&mut db,now())?;
 tx(&mut db,|t|{
    let old=find(t,&row.id)?;
    if let Some(m)=old.as_ref(){
        if !m.matches(&row){return Err(Failure::new(409,"id_conflict"))}
        if m.final_state(){return file_receipt_response(StatusCode::OK,app.files.finish_display(t,m)?)}
        if m.state=="receiving"{return Err(Failure::retry(425,"upload_in_progress",3))}
        if m.state=="uploading"{
          let off=offset(t,&m.id)?.ok_or(Failure::retry(503,"partial_store_corrupt",15))?;
          t.execute("UPDATE uploads SET stamp=? WHERE id=?",params![now(),m.id])?;
          return file_receipt_response(StatusCode::OK,m.progress(off))
        }
    }
    limits(t,&row,old.is_some())?;
    if t.query_row("SELECT COUNT(*) FROM uploads",[],|r|r.get::<_,i64>(0))?>=20{return Err(Failure::retry(503,"resumable_slots_reserved",60))}
    if exists_no_follow(&app.files.part(&row.id)?){return Err(Failure::new(409,"inbox_destination_conflict"))}
    insert(t,&row,old.is_some())?;
    t.execute("INSERT INTO uploads(id,offset,stamp) VALUES(?,0,?)",params![row.id,now()])?;
    file_receipt_response(StatusCode::CREATED,row.progress(0))
 })
}
fn known(app:&Shared,id:&str)->R<(Meta,Option<u64>)>{
 let db=conn(app)?;let m=find(&db,id)?.ok_or(Failure::new(404,"unknown_upload"))?;
 let off=offset(&db,id)?;
 if off.is_none()&&!m.final_state(){return Err(Failure::new(404,"unknown_upload"))}
 Ok((m,off))
}
fn progress(app:&Shared,id:&str)->R<Response>{
 let (m,off)=known(app,id)?;
 let db=conn(app)?;
 if let Some(off)=off{
    db.execute("UPDATE uploads SET stamp=? WHERE id=?",params![now(),m.id])?;
    return file_receipt_response(StatusCode::OK,m.progress(off))
 }
 file_receipt_response(StatusCode::OK,app.files.finish_display(&db,&m)?)
}
fn at_offset(s:StatusCode,reason:&str,offset:u64)->Response{respond(s,json!({"error":reason,"offset":offset}))}
async fn chunk(app:&Shared,id:&str,r:Request<Body>)->R<Response>{
 let (prior,prior_off)=known(app,id)?;
 if prior.state!="uploading"||prior_off.is_none(){return Err(Failure::new(409,"not_uploading"))}
 raw(r.headers())?;
 let n=len(r.headers(),MAX_CHUNK,"invalid_chunk_length",false)?;
 let fields=(get(r.headers(),"upload-offset".parse().unwrap()).and_then(strict_decimal),get(r.headers(),"x-mixflip-chunk-sha256".parse().unwrap()).filter(|h|hash(h)));
 let (Some(off),Some(sha))=fields else{return Err(Failure::new(400,"invalid_chunk_metadata"))};
 let sha=sha.to_owned();
 if Some(off)!=prior_off{return Ok(at_offset(StatusCode::CONFLICT,"offset_conflict",prior_off.unwrap()))}
 if off+n as u64>prior.size{return Ok(at_offset(StatusCode::PAYLOAD_TOO_LARGE,"chunk_exceeds_total",off))}
 let seconds=app.files.rate("chunk",180);
 if seconds>0{return Err(Failure::retry(429,"chunk_rate_limited",seconds))}
 let _slot=app.files.slots.try_acquire().map_err(|_|Failure::retry(425,"upload_in_progress",3))?;
 let _active=app.files.active(id)?;
 let (m,current)=known(app,id)?;
 if m.state!="uploading"||current.is_none(){return Err(Failure::new(409,"not_uploading"))}
 if current!=Some(off){return Ok(at_offset(StatusCode::CONFLICT,"offset_conflict",current.unwrap()))}
 let b=bytes(r,n,"chunk_too_large","chunk_truncated").await?;
 if hex::encode(Sha256::digest(&b))!=sha{return Ok(at_offset(StatusCode::UNPROCESSABLE_ENTITY,"chunk_hash_mismatch",off))}
 let tmp=app.files.part(id)?;
 let f=if !exists_no_follow(&tmp)&&off==0{open_checked(&tmp,true,true)}else{
    match safety::identity(&tmp,1){
      Ok(s) if s.size<off=>return Ok(at_offset(StatusCode::CONFLICT,"partial_store_corrupt",off)),
      Ok(_)=>open_checked(&tmp,true,false),
      Err(e)=>Err(e),
    }
 }.map_err(|_|Failure::retry(503,"chunk_store_unavailable",10))?;
 let mut f=tokio::fs::File::from_std(f);
 async{f.set_len(off).await?;f.seek(io::SeekFrom::Start(off)).await?;f.write_all(&b).await?;f.sync_all().await}.await
   .map_err(|_|Failure::retry(503,"chunk_store_unavailable",10))?;
 drop(f);
 let end=off+n as u64;
 let db=conn(app)?;
 if db.execute("UPDATE uploads SET offset=?,stamp=? WHERE id=? AND offset=?",params![end,now(),id,off])?!=1{return Err(Failure::retry(503,"chunk_store_unavailable",10))}
 file_receipt_response(StatusCode::OK,json!({"id":id,"receipt":"chunk","offset":end,"size":m.size}))
}
fn finalize_sync(app:&Shared,m:Meta)->R<Response>{
 let tmp=app.files.part(&m.id)?;
 let dest=app.files.destination(&m,true)?;
 if exists_no_follow(&dest){
    let expected={
      let c=conn(app)?;
      c.query_row("SELECT device,inode FROM upload_publish WHERE id=?",[&m.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?
    };
    let (actual,has_link)=match safety::identity(&dest,1){Ok(x)=>(x,false),Err(_)=>(safety::identity(&dest,2)?,true)};
    if expected!=Some((actual.dev.to_string(),actual.inode.to_string())){return Err(Failure::new(409,"inbox_destination_conflict"))}
    let actual=if has_link{app.files.unlink_linked(&dest,&tmp)?}else{actual};
    if actual.size!=m.size||hash_file(&dest)?!=m.sha{return Err(Failure::new(409,"inbox_destination_conflict"))}
    let mut db=conn(app)?;tx(&mut db,|t|clear_upload(t,&m.id,"saved"))?;
    return file_receipt_response(StatusCode::OK,m.complete("duplicate",true))
 }
 let info=safety::identity(&tmp,1)?;
 if info.size!=m.size||hash_file(&tmp)?!=m.sha{return Err(Failure::new(422,"attachment_size_or_hash_mismatch"))}
 motw(&tmp)?;
 {
   let db=conn(app)?;
   db.execute("INSERT INTO upload_publish(id,device,inode) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET device=excluded.device,inode=excluded.inode",params![&m.id,info.dev.to_string(),info.inode.to_string()])?;
 }
 match std::fs::hard_link(&tmp,&dest){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>return Err(Failure::new(409,"inbox_destination_conflict")),Err(e)=>return Err(e.into())}
 if app.files.unlink_linked(&dest,&tmp)?.size!=m.size{return Err(Failure::retry(503,"upload_finalize_unavailable",15))}
 let mut db=conn(app)?;tx(&mut db,|t|clear_upload(t,&m.id,"saved"))?;
 file_receipt_response(StatusCode::CREATED,m.complete("accepted",true))
}
async fn complete(app:&Shared,id:&str,r:Request<Body>)->R<Response>{
 empty(r.headers(),"complete_body_must_be_empty")?;
 let (m,off)=known(app,id)?;
 if m.final_state(){let db=conn(app)?;return file_receipt_response(StatusCode::OK,app.files.finish_display(&db,&m)?)}
 if m.state!="uploading"||off.is_none(){return Err(Failure::new(409,"not_uploading"))}
 if off!=Some(m.size){return Ok(at_offset(StatusCode::CONFLICT,"upload_incomplete",off.unwrap()))}
 let seconds=app.files.rate("complete",24);
 if seconds>0{return Err(Failure::retry(429,"finalize_rate_limited",seconds))}
 let _slot=app.files.slots.try_acquire().map_err(|_|Failure::retry(425,"upload_in_progress",3))?;
 let _active=app.files.active(id)?;
 let (m,current)=known(app,id)?;
 if m.final_state(){let db=conn(app)?;return file_receipt_response(StatusCode::OK,app.files.finish_display(&db,&m)?)}
 if current!=Some(m.size){return Err(Failure::new(409,"not_uploading"))}
 let a=app.clone();
 match tokio::task::spawn_blocking(move||finalize_sync(&a,m)).await{
    Ok(Ok(r))=>Ok(r),Ok(Err(e)) if e.0.as_u16()<500=>Err(e),_=>Err(Failure::retry(503,"upload_finalize_unavailable",15))
 }
}
fn abandon(app:&Shared,id:&str,r:Request<Body>)->R<Response>{
 empty(r.headers(),"delete_body_must_be_empty")?;
 let _active=app.files.active(id)?;
 let (m,off)=known(app,id)?;
 if m.state!="uploading"||off.is_none(){return Err(Failure::new(409,"not_uploading"))}
 if app.files.destination(&m,false).is_ok_and(|p|exists_no_follow(&p)){return Err(Failure::new(409,"finalize_recovery_required"))}
 let tmp=app.files.part(id)?;
 owned_unlink(&tmp);
 if exists_no_follow(&tmp){return Err(Failure::retry(503,"partial_cleanup_unavailable",15))}
 let mut db=conn(app)?;tx(&mut db,|t|clear_upload(t,id,"failed"))?;
 file_receipt_response(StatusCode::OK,json!({"id":id,"receipt":"abandoned"}))
}
pub(crate) async fn receive(State(app):State<Shared>,req:Request<Body>)->Response{
 let path=req.uri().path().to_owned();
 let route=path.as_str();
 if req.uri().query().is_some(){return err(StatusCode::NOT_FOUND,"not_found")}
 let other=route.strip_prefix("/v2/uploads/").map(|x|x.strip_suffix("/complete").map_or((x,false),|y|(y,true)));
 if other.is_some_and(|(id,_)|id.len()!=36||!id.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f'|b'-'))){return err(StatusCode::NOT_FOUND,"not_found")}
 if !app.authorized(req.headers()){return err(StatusCode::UNAUTHORIZED,"unauthorized")}
 let result=match (route,other){
    ("/v2/files",_) if req.method()==Method::POST=>direct(&app,req).await,
    ("/v2/uploads",_) if req.method()==Method::POST=>start_upload(&app,req).await,
    ("/v2/files"|"/v2/uploads",_)=>Err(Failure::new(405,"post_required")),
    (_,Some((id,_))) if !uuid(id)=>Err(Failure::new(404,"unknown_upload")),
    (_,Some((id,true))) if req.method()==Method::POST=>complete(&app,id,req).await,
    (_,Some((id,true)))=>match known(&app,id){Ok(_)=>Err(Failure::new(405,"post_required")),Err(e)=>Err(e)},
    (_,Some((id,false))) if req.method()==Method::GET=>progress(&app,id),
    (_,Some((id,false))) if matches!(*req.method(),Method::PATCH|Method::PUT)=>chunk(&app,id,req).await,
    (_,Some((id,false))) if req.method()==Method::DELETE=>abandon(&app,id,req),
    (_,Some((id,false)))=>match known(&app,id){Ok(_)=>Err(Failure::new(405,"unsupported_upload_method")),Err(e)=>Err(e)},
    _=>Err(Failure::new(404,"not_found"))
 };
 result.unwrap_or_else(Failure::response)
}
