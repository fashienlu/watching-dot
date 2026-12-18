use axum::{Json,extract::{Query,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use rusqlite::{Connection,OpenFlags,params};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{path::Path,time::Duration};
use tokio::sync::Semaphore;
use super::{Shared,authenticated,now};
const KEEP:u64=30*86400000;
static LIMIT:Semaphore=Semaphore::const_new(4);
#[derive(Default,Deserialize)]pub struct NoticeQuery{q:Option<String>,limit:Option<u16>,offset:Option<u16>}
fn unavailable()->Value{json!({"records":[],"total":0,"hasMore":false,"available":false})}
const FILTER:&str=r#"stamp >= ?1 AND stamp <= ?2 AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.direction') END='android_to_big'
 AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.kind') END='notification_posted'
 AND (?3='' OR instr(lower(coalesce(source,'')),?3)>0 OR instr(lower(coalesce(json_extract(payload,'$.appLabel'),'')),?3)>0 OR instr(lower(coalesce(json_extract(payload,'$.title'),'')),?3)>0 OR instr(lower(coalesce(json_extract(payload,'$.body'),'')),?3)>0)"#;
fn text(v:Option<String>,cap:usize)->String{v.unwrap_or_default().chars().take(cap).collect()}
fn uuid(s:&str)->bool{s.len()==36&&s.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()})}
fn read_inbox(root:&Path,q:String,limit:u16,offset:u16)->Option<Value>{
 let parent=root.parent()?;
 let inbox=parent.join("MixFlip-Inbox");let receipts=inbox.join(".receipts");let db=receipts.join("v2.sqlite3");
 let canonical_parent=std::fs::canonicalize(parent).ok()?;
 for (f,expected_dir) in [(&inbox,true),(&receipts,true),(&db,false)]{
   let m=std::fs::symlink_metadata(f).ok()?;
   use std::os::windows::fs::MetadataExt;
   if m.file_attributes() & 0x400 != 0 || (expected_dir&&!m.is_dir())||(!expected_dir&&!m.is_file()){return None}
 }
 if std::fs::canonicalize(&db).ok()?!=canonical_parent.join("MixFlip-Inbox/.receipts/v2.sqlite3"){return None}
 let cx=Connection::open_with_flags(db,OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
 cx.busy_timeout(Duration::from_millis(400)).ok()?;
 cx.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN").ok()?;
 let t=now();
 let n:u64=cx.query_row(&format!("SELECT count(*) FROM events WHERE {FILTER}"),params![t.saturating_sub(KEEP),t,q],|r|r.get(0)).ok()?;
 let select=format!("SELECT stamp,id,source,json_extract(payload,'$.appLabel'),json_extract(payload,'$.title'),json_extract(payload,'$.body') FROM events WHERE {FILTER} ORDER BY stamp DESC,rowid DESC LIMIT ?4 OFFSET ?5");
 let mut stmt=cx.prepare(&select).ok()?;
 let rows=stmt.query_map(params![t.saturating_sub(KEEP),t,q,limit,offset],|r|{
   let at:u64=r.get(0)?;
   let id:Option<String>=r.get(1).unwrap_or(None);let app=text(r.get(3).unwrap_or(None),128);
   let mut data=json!({"at":at,"app":if app.trim().is_empty(){text(r.get(2).unwrap_or(None),180)}else{app.trim().to_owned()},
       "title":text(r.get(4).unwrap_or(None),1024),"body":text(r.get(5).unwrap_or(None),16000)});
   if let Some(s)=id.filter(|v|uuid(v)){data["id"]=json!(s)}
   Ok(data)
 }).ok()?.collect::<rusqlite::Result<Vec<_>>>().ok()?;
 Some(json!({"total":n,"hasMore":u64::from(offset)+(rows.len() as u64)<n,"available":true,"records":rows}))
}
pub async fn inbox(State(a):State<Shared>,h:HeaderMap,Query(p):Query<NoticeQuery>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
 let q=p.q.unwrap_or_default().trim().to_lowercase();let limit=p.limit.unwrap_or(20).min(40);let offset=p.offset.unwrap_or(0).min(4800);
 if q.chars().count()>80||limit==0{return (StatusCode::BAD_REQUEST,"无效的搜索或分页").into_response()}
 let Ok(permit)=LIMIT.try_acquire()else{return Json(unavailable()).into_response()};
 let root=a.root.clone();
 let task=tokio::task::spawn_blocking(move||{let _permit=permit;read_inbox(&root,q,limit,offset)});
 let data=tokio::time::timeout(Duration::from_millis(2250),task).await.ok().and_then(|x|x.ok()).flatten().unwrap_or_else(unavailable);
 Json(data).into_response()
}
#[cfg(test)]mod test{
 use super::*;
 #[test]fn strips_non_uuid(){assert!(uuid("4b45687b-0819-41fa-a5a1-acf6e255a337"));assert!(!uuid("../not-a-id"))}
}
