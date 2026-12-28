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

const MUTE_MARKER:&str="wd-windows-banners.off";
fn banner_path(root:&Path)->std::io::Result<std::path::PathBuf>{
    use std::os::windows::fs::MetadataExt;
    let parent=root.parent().ok_or_else(||std::io::Error::other("missing service parent"))?;
    let inbox=parent.join("MixFlip-Inbox");
    let receipts=inbox.join(".receipts");
    for d in [&inbox,&receipts]{
        let m=std::fs::symlink_metadata(d)?;
        if !m.is_dir() || m.file_attributes() & 0x400 != 0 {return Err(std::io::Error::other("unexpected receiver directory"))}
    }
    if receipts.canonicalize()? != parent.canonicalize()?.join("MixFlip-Inbox").join(".receipts"){
        return Err(std::io::Error::other("unexpected receiver directory"));
    }
    Ok(receipts.join(MUTE_MARKER))
}
fn banners_enabled(p:&Path)->std::io::Result<bool>{
    use std::os::windows::fs::MetadataExt;
    match std::fs::symlink_metadata(p){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(true),
        Err(e)=>Err(e),
        Ok(m) if m.is_file() && m.file_attributes()&0x400==0 => Ok(false),
        _=>Err(std::io::Error::other("unexpected banner state")),
    }
}
fn banner_state(p:&Path,set:Option<bool>)->std::io::Result<bool>{
    if let Some(wanted)=set && banners_enabled(p)? != wanted {
        if wanted{
            match std::fs::remove_file(p){
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                other=>other?,
            }
        }else{
            match std::fs::OpenOptions::new().write(true).create_new(true).open(p){
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>(),
                other=>{other?;},
            }
        }
    }
    banners_enabled(p)
}
static BANNER_LOCK:Semaphore=Semaphore::const_new(1);
async fn banner_response(a:Shared,set:Option<bool>)->Response{
    let Ok(permit)=BANNER_LOCK.try_acquire() else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
    let root=a.root.clone();
    let op=tokio::task::spawn_blocking(move||{let _permit=permit;banner_path(&root).and_then(|p|banner_state(&p,set))});
    match tokio::time::timeout(Duration::from_secs(2),op).await{
        Ok(Ok(Ok(enabled)))=>([(axum::http::header::CACHE_CONTROL,"no-store")],Json(json!({"enabled":enabled}))).into_response(),
        _=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
pub async fn get_banners(State(a):State<Shared>,h:HeaderMap)->Response{
    if !super::same_origin(&h){return StatusCode::FORBIDDEN.into_response()}
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    banner_response(a,None).await
}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]struct BannerChange{enabled:bool}
pub async fn set_banners(State(a):State<Shared>,h:HeaderMap,body:axum::body::Bytes)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !h.get("x-wd-csrf").and_then(|v|v.to_str().ok()).is_some_and(|v|super::csrf(&h,v)){
        return StatusCode::FORBIDDEN.into_response();
    }
    if body.len()>128 || !h.get("content-type").and_then(|x|x.to_str().ok()).is_some_and(|x|x.split(';').next()==Some("application/json")){
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Ok(change)=serde_json::from_slice::<BannerChange>(&body) else{return StatusCode::BAD_REQUEST.into_response()};
    banner_response(a,Some(change.enabled)).await
}
#[cfg(test)]
#[test]
fn banner_marker_is_persistent_idempotent_and_does_not_touch_history(){
    let folder=std::env::temp_dir().join(format!("wd-banner-{}-{}",std::process::id(),now()));
    std::fs::create_dir(&folder).unwrap();
    let flag=folder.join(MUTE_MARKER);
    let archive=folder.join("synthetic-history");
    std::fs::write(&archive,b"test notification").unwrap();
    for (requested,expected) in [(None,true),(Some(false),false),(None,false),(Some(false),false),(Some(true),true),(Some(true),true)]{
        assert_eq!(banner_state(&flag,requested).unwrap(),expected);
        assert_eq!(std::fs::read(&archive).unwrap(),b"test notification");
    }
    std::fs::remove_file(archive).unwrap();
    std::fs::remove_dir(folder).unwrap();
}