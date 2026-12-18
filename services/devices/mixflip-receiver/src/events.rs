
use crate::{Shared,content_type,err,get,now,respond};
use axum::{body::{Body,to_bytes},extract::{Request,State},http::{StatusCode,header},response::Response};
use rusqlite::{Connection,OptionalExtension,TransactionBehavior,params};
use serde_json::{Map,Value,json};
use sha2::{Digest,Sha256};
use std::{collections::{HashMap,BTreeSet},path::{Path,PathBuf},sync::{Arc,Mutex},time::Duration};
use tokio::sync::Semaphore;

const DAY:i64=86400000;
const MAX_EVENT:usize=65536;
const KEEP:i64=30*DAY;
const TOAST_FRESH_MS:i64=5*60_000;
const TOAST_RATE:u32=12;
const CAP:i64=64*1024*1024;
const BRIDGES:[&str;4]=["com.bliss.headless","com.bliss.headless.rustpreview","com.bliss.headless.rustviewer","com.bliss.headless.composepreview"];
pub(crate) struct Events{
    pub(crate) db:Mutex<Connection>,
    pub(crate) changed:tokio::sync::Notify,
    pub(crate) days:Mutex<BTreeSet<i64>>,
    pub(crate) inbox:PathBuf,
    rates:Mutex<HashMap<String,(i64,u32)>>,
    reading:Semaphore,
    desktop:Option<Arc<Semaphore>>
}
impl Events{

    pub(crate) fn open(inbox:&Path,desktop:bool)->crate::startup::R<Self>{
        use crate::startup::{self,InitError};
        const STORE:&str="v2-receipts";
        let receipts=inbox.join(".receipts");
        crate::safety::directory(inbox,&receipts,true).map_err(|_|InitError::logical(STORE,"open .receipts directory","NTFS identity invalid"))?;
        let db_path=receipts.join("v2.sqlite3");
        let db=startup::open(STORE,&db_path)?;
        startup::batch(&db,STORE,&[
          ("PRAGMA journal_mode=WAL","PRAGMA journal_mode=WAL"),
          ("PRAGMA synchronous=FULL","PRAGMA synchronous=FULL"),
          ("PRAGMA trusted_schema=OFF","PRAGMA trusted_schema=OFF"),
          ("PRAGMA foreign_keys=ON","PRAGMA foreign_keys=ON"),
          ("PRAGMA busy_timeout=1500","PRAGMA busy_timeout=1500"),
          ("CREATE TABLE events","CREATE TABLE IF NOT EXISTS events(id TEXT PRIMARY KEY,source TEXT NOT NULL,digest TEXT NOT NULL,payload TEXT NOT NULL,bytes INTEGER NOT NULL,stamp INTEGER NOT NULL,popup TEXT NOT NULL)"),
          ("CREATE INDEX events_by_stamp","CREATE INDEX IF NOT EXISTS events_by_stamp ON events(stamp)"),
          ("CREATE INDEX events_by_source","CREATE INDEX IF NOT EXISTS events_by_source ON events(source)"),
          ("CREATE TABLE notification_seq","CREATE TABLE IF NOT EXISTS notification_seq(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT NOT NULL UNIQUE REFERENCES events(id) ON DELETE CASCADE)"),
          ("CREATE TABLE notification_config","CREATE TABLE IF NOT EXISTS notification_config(name TEXT PRIMARY KEY,value INTEGER NOT NULL)"),
          ("UPSERT retention configuration","INSERT INTO notification_config(name,value) VALUES('retention_days',30) ON CONFLICT(name) DO UPDATE SET value=excluded.value"),
          ("BEGIN IMMEDIATE backfill","BEGIN IMMEDIATE"),
          ("INSERT missing notification sequence","INSERT INTO notification_seq(id) SELECT e.id FROM events e WHERE NOT EXISTS (SELECT 1 FROM notification_seq s WHERE s.id=e.id) ORDER BY e.stamp,e.rowid"),
          ("COMMIT sequence backfill","COMMIT"),
        ])?;
        startup::step(STORE,"DELETE expired event metadata",db.execute("DELETE FROM events WHERE stamp<?",[now()-KEEP]))?;
        // Never replay a possibly delivered Windows toast after a crash or restart.
        startup::step(STORE,"mark interrupted Windows toast receipts unknown",db.execute("UPDATE events SET popup='unknown' WHERE popup='pending'",[]))?;
        Ok(Self{db:Mutex::new(db),changed:tokio::sync::Notify::new(),days:Mutex::new(BTreeSet::new()),inbox:inbox.to_owned(),rates:Mutex::new(HashMap::new()),reading:Semaphore::new(16),desktop:desktop.then(||Arc::new(Semaphore::new(4)))})
    }

    fn rate(&self,k:&str,t:i64,limit:u32)->i64{
        let Ok(mut r)=self.rates.lock() else{return 60};
        if r.len()>1024{r.retain(|_,b|t-b.0<60_000);}
        if r.len()>=2048&&!r.contains_key(k){return 60}
        let b=r.entry(k.to_owned()).or_insert((t,0));
        if t-b.0>=60_000{*b=(t,0);}
        b.1=b.1.saturating_add(1);
        if b.1<=limit{0}else{((60_000-(t-b.0)+999)/1000).max(1)}
    }
    fn submit(&self,e:Event,t:i64,can_toast:bool)->rusqlite::Result<(Response,bool)>{
        let mut db=self.db.lock().map_err(|_|rusqlite::Error::InvalidQuery)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM events WHERE stamp<?",[t-KEEP])?;
        let hash=hex::encode(Sha256::digest(e.payload.as_bytes()));
        let known=tx.query_row("SELECT digest,popup FROM events WHERE id=?",[&e.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
        let mut toast=false;
        let out=if let Some((old,popup))=known{
            if hash==old{respond(StatusCode::OK,json!({"id":e.id,"receipt":"duplicate","popup":popup}))}else{err(StatusCode::CONFLICT,"id_conflict")}
        }else{
            let (count,bytes)=tx.query_row("SELECT COUNT(*),COALESCE(SUM(bytes),0) FROM events",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?)))?;
            if count>=50_000||bytes+e.payload.len() as i64>CAP{
                retry(StatusCode::SERVICE_UNAVAILABLE,"event_capacity",120)
            }else{
                toast=can_toast&&toast_fresh(e.occurred_at,t)&&self.rate("@desktop",t,TOAST_RATE)==0;
                let popup=if toast{"pending"}else{"quiet"};
                tx.execute("INSERT INTO events(id,source,digest,payload,bytes,stamp,popup) VALUES(?,?,?,?,?,?,?)",params![&e.id,&e.source,&hash,&e.payload,e.payload.len(),t,popup])?;
                tx.execute("INSERT INTO notification_seq(id) VALUES(?)",[&e.id])?;
                respond(StatusCode::CREATED,json!({"id":e.id,"receipt":"accepted","popup":popup}))
            }
        };
        tx.commit()?;
        if out.status()==StatusCode::CREATED{if let Ok(mut days)=self.days.lock(){days.insert(t/DAY);}self.changed.notify_one();}
        Ok((out,toast))
    }
}
pub(crate) fn uuid(s:&str)->bool{
    let b=s.as_bytes();
    b.len()==36&&matches!(b[14],b'1'..=b'8')&&matches!(b[19],b'8'|b'9'|b'a'|b'b')&&b.iter().enumerate().all(|(i,c)|if matches!(i,8|13|18|23){*c==b'-'}else{matches!(c,b'0'..=b'9'|b'a'..=b'f')})
}
fn package(s:&str)->bool{
    let pieces:Vec<_>=s.split('.').collect();
    s.len()<=180&&(2..=13).contains(&pieces.len())&&pieces.iter().all(|x|x.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)&&x.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'_'))
}
pub(crate) fn event_text(v:&Value,limit:usize)->bool{
    v.as_str().is_some_and(|s|s.chars().count()<=limit&&!s.chars().any(|c|matches!(c,'\u{0}'..='\u{8}'|'\u{b}'..='\u{1f}'|'\u{7f}')))
}
fn mime(v:&Value)->bool{
    fn part(s:&str,max:usize)->bool{ s.len()<=max&&s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)&&s.bytes().all(|c|c.is_ascii_alphanumeric()||b"!#$&^_.+-".contains(&c)) }
    v.is_null()||v.as_str().and_then(|s|s.split_once('/')).is_some_and(|(a,b)|part(a,40)&&part(b,80))
}
fn attachment(v:&Value)->Option<String>{
    let o=v.as_object()?;
    let kind=o.get("kind")?;
    let mt=o.get("mimeType")?;
    if o.len()!=3||!matches!(kind.as_str()?, "image"|"video"|"audio"|"document"|"other")||o.get("saved")?.as_bool()?||!mime(mt){return None}
    Some(format!(r#"{{"kind":{},"mimeType":{},"saved":false}}"#,kind,mt))
}
struct Event{id:String,source:String,payload:String,occurred_at:i64,toast_title:String,toast_body:String}
fn toast_fresh(happened:i64,received:i64)->bool{happened>=received-TOAST_FRESH_MS&&happened<=received+TOAST_FRESH_MS}
const REQUIRED:[&str;7]=["id","source","kind","direction","title","body","occurredAt"];
fn event(o:&Map<String,Value>,time:i64)->Option<Event>{
    if o.keys().any(|s|s!="appLabel"&&s!="attachments"&&!REQUIRED.contains(&s.as_str())){return None}
    let id=o.get("id")?.as_str()?;
    let source=o.get("source")?.as_str()?;
    let happened=o.get("occurredAt")?.as_f64().filter(|x|x.fract()==0.0&&x.abs()<=9_007_199_254_740_991.)? as i64;
    if !uuid(id)||!package(source)||o.get("kind")?.as_str()? != "notification_posted"||o.get("direction")?.as_str()? != "android_to_big"||happened<time-KEEP||happened>time+DAY||!event_text(o.get("title")?,1024)||!event_text(o.get("body")?,16000){return None}
    let label=o.get("appLabel");
    if label.is_some_and(|v|!event_text(v,128)){return None}
    let attachments=if let Some(a)=o.get("attachments"){
        let list=a.as_array()?;
        if list.len()>8{return None}
        Some(list.iter().map(attachment).collect::<Option<Vec<_>>>()?.join(","))
    }else{None};
    // Preserve Node JSON.stringify key order for previously received IDs.
    let mut payload=String::from("{");
    for (i,name) in REQUIRED.iter().enumerate(){
        if i>0{payload.push(',');}
        if *name=="occurredAt"{payload.push_str(&format!(r#""{name}":{happened}"#));}
        else{payload.push_str(&format!(r#""{name}":{}"#,o.get(*name)?));}
    }
    if let Some(v)=label{payload.push_str(&format!(r#","appLabel":{v}"#));}
    if let Some(v)=attachments{payload.push_str(&format!(r#","attachments":[{v}]"#));}
    payload.push('}');
    let notice_title=o.get("title")?.as_str()?;
    let app_label=label.and_then(Value::as_str).filter(|s|!s.trim().is_empty()).unwrap_or(source);
    let title=if notice_title.trim().is_empty(){app_label}else{notice_title};
    let toast_title=title.chars().take(96).collect();
    let toast_body=o.get("body")?.as_str()?.chars().take(512).collect();
    Some(Event{id:id.to_owned(),source:source.to_owned(),payload,occurred_at:happened,toast_title,toast_body})
}
fn retry(s:StatusCode,code:&str,seconds:i64)->Response{
    let mut r=err(s,code);
    r.headers_mut().insert(header::RETRY_AFTER,seconds.to_string().parse().unwrap());
    r
}
pub(crate) async fn receive(State(app):State<Shared>,req:Request<Body>)->Response{
    if req.uri().query().is_some(){return err(StatusCode::NOT_FOUND,"not_found")}
    if !app.authorized(req.headers()){return err(StatusCode::UNAUTHORIZED,"unauthorized")}
    if req.method()!=axum::http::Method::POST{return err(StatusCode::METHOD_NOT_ALLOWED,"post_required")}
    if !content_type(req.headers()){return err(StatusCode::UNSUPPORTED_MEDIA_TYPE,"json_required")}
    let Some(len)=get(req.headers(),header::CONTENT_LENGTH).filter(|s|*s=="0"||!s.is_empty()&&s.len()<=10&&!s.starts_with('0')&&s.bytes().all(|c|c.is_ascii_digit())).and_then(|s|s.parse::<usize>().ok()) else{return err(StatusCode::LENGTH_REQUIRED,"invalid_event_length")};
    if len==0{return err(StatusCode::BAD_REQUEST,"invalid_event_length")}
    if len>MAX_EVENT{return err(StatusCode::PAYLOAD_TOO_LARGE,"invalid_event_length")}
    let t=now();
    let secs=app.events.rate("",t,300);
    if secs>0{return retry(StatusCode::TOO_MANY_REQUESTS,"event_rate_limited",secs)}
    let Ok(permit)=app.events.reading.try_acquire() else{return retry(StatusCode::SERVICE_UNAVAILABLE,"event_slots_busy",3)};
    let bytes=match tokio::time::timeout(Duration::from_secs(7),to_bytes(req.into_body(),len)).await{
       Ok(Ok(b)) if b.len()==len=>b,
       Ok(Err(e)) if std::error::Error::source(&e).is_some_and(|e|e.to_string().contains("length limit"))=>return err(StatusCode::PAYLOAD_TOO_LARGE,"event_too_large"),
       _=>return err(StatusCode::BAD_REQUEST,"event_truncated")
    };
    let Ok(v)=serde_json::from_slice::<Value>(&bytes) else{return err(StatusCode::BAD_REQUEST,"invalid_json")};
    drop(permit);
    let Some(e)=v.as_object().and_then(|o|event(o,t)) else{return err(StatusCode::BAD_REQUEST,"invalid_event_metadata")};
    if BRIDGES.contains(&e.source.as_str()){return err(StatusCode::UNPROCESSABLE_ENTITY,"bridge_echo")}
    let secs=app.events.rate(&e.source,t,120);
    if secs>0{return retry(StatusCode::TOO_MANY_REQUESTS,"source_rate_limited",secs)}
    let slot=app.events.desktop.as_ref().and_then(|s|Arc::clone(s).try_acquire_owned().ok());
    match tokio::task::spawn_blocking(move||{
      let notice=slot.as_ref().map(|_|(e.id.clone(),e.toast_title.clone(),e.toast_body.clone()));
      let (response,claimed)=app.events.submit(e,t,slot.is_some())?;
      // Toast is a separate best-effort path, after durable commit and JSONL signalling.
      if claimed{if let (Some(slot),Some((id,title,body)))=(slot,notice){
        tokio::task::spawn_blocking(move||{
          let _slot=slot;
          let result=app.toast.clone().dispatch(&id,&title,&body);
          if let Ok(db)=app.events.db.lock(){
            let _=db.execute("UPDATE events SET popup=? WHERE id=? AND popup='pending'",params![result,id]);
          }
        });
      }}
      Ok::<_,rusqlite::Error>(response)
    }).await{
      Ok(Ok(r))=>r,Ok(Err(e))=>{eprintln!("notification event database failure: {e}");err(StatusCode::INTERNAL_SERVER_ERROR,"v2_receiver_error")},Err(e)=>{eprintln!("notification event worker failure: {e}");err(StatusCode::INTERNAL_SERVER_ERROR,"v2_receiver_error")}
    }
}

#[cfg(test)]
mod desktop_tests{
 use super::*;
 #[test] fn live_only_no_historical_backfill(){
  let t=1800000000000;
  assert!(toast_fresh(t,t));
  assert!(toast_fresh(t-TOAST_FRESH_MS,t));
  assert!(!toast_fresh(t-TOAST_FRESH_MS-1,t));
  assert!(!toast_fresh(t+TOAST_FRESH_MS+1,t));
 }
 #[test] fn pending_is_committed_once_while_quiet_and_stale_still_save(){
  let db=Connection::open_in_memory().unwrap();
  db.execute_batch("CREATE TABLE events(id TEXT PRIMARY KEY,source TEXT,digest TEXT,payload TEXT,bytes INTEGER,stamp INTEGER,popup TEXT); CREATE TABLE notification_seq(id TEXT PRIMARY KEY);").unwrap();
  let state=Events{db:Mutex::new(db),changed:tokio::sync::Notify::new(),days:Mutex::new(BTreeSet::new()),inbox:PathBuf::new(),rates:Mutex::new(HashMap::new()),reading:Semaphore::new(16),desktop:None};
  let now=1_800_000_000_000;
  let make=|id:&str,happened|Event{id:id.to_owned(),source:"org.example.fixture".to_owned(),payload:"fixture".to_owned(),occurred_at:happened,toast_title:"Example".to_owned(),toast_body:"Example body".to_owned()};
  for (id,occurred,can_toast,claimed,code) in [
   ("fresh",now,true,true,StatusCode::CREATED),
   ("fresh",now,true,false,StatusCode::OK),
   ("stale",now-TOAST_FRESH_MS-1,true,false,StatusCode::CREATED),
   ("quiet",now,false,false,StatusCode::CREATED)]{
   let (r,selected)=state.submit(make(id,occurred),now,can_toast).unwrap();
   assert_eq!((r.status(),selected),(code,claimed));
  }
  let db=state.db.lock().unwrap();
  assert_eq!(db.query_row("SELECT count(*) FROM notification_seq",[],|r|r.get::<_,i32>(0)).unwrap(),3);
  assert_eq!(db.query_row("SELECT count(*) FROM events WHERE popup='pending'",[],|r|r.get::<_,i32>(0)).unwrap(),1);
  assert_eq!(db.query_row("SELECT count(*) FROM events WHERE popup='quiet'",[],|r|r.get::<_,i32>(0)).unwrap(),2);
 }
 #[test] fn windows_text_fallback_and_bounded_without_changing_saved_event(){
  let t=1800000000000;
  let data=json!({"id":"123e4567-e89b-12d3-a456-426614174001","source":"org.example.fixture","kind":"notification_posted","direction":"android_to_big","title":"","body":"甲".repeat(550),"appLabel":"Example fixture","occurredAt":t});
  let e=event(data.as_object().unwrap(),t).unwrap();
  assert_eq!(e.toast_title,"Example fixture");
  assert_eq!(e.toast_body.chars().count(),512);
  assert_eq!(serde_json::from_str::<Value>(&e.payload).unwrap()["body"].as_str().unwrap().chars().count(),550);
 }
}
