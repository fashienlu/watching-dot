use axum::{Json,extract::{Form,Path as RoutePath,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use rand::{RngCore,rngs::OsRng};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value,json};
use std::{os::windows::fs::MetadataExt,path::{Path,PathBuf},time::Duration};
use super::{Shared,authenticated,csrf,dav_registry as registry,same_origin};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy { roots:Vec<PathBuf> }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {form_token:String,path:Option<String>,id:Option<String>}

fn checked(path:&Path,max:u64,optional:bool)->Result<bool,StatusCode>{
    match std::fs::symlink_metadata(path){
        Ok(m) if m.is_file()&&m.file_attributes()&0x400==0&&m.len()<=max=>Ok(true),
        Err(e) if optional&&e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        _=>Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}
fn open(root:&Path)->Result<(Connection,Vec<PathBuf>),StatusCode>{
    let dir=root.join("data");
    let meta=std::fs::symlink_metadata(&dir).map_err(|_|StatusCode::NOT_FOUND)?;
    if !meta.is_dir()||meta.file_attributes()&0x400!=0{return Err(StatusCode::SERVICE_UNAVAILABLE)}
    let policy=dir.join("webdav-approved-roots.json");
    if !checked(&policy,16_384,true)?{return Err(StatusCode::NOT_FOUND)}
    let Policy{roots}=super::read_json(&policy).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    if roots.is_empty()||roots.len()>16{return Err(StatusCode::SERVICE_UNAVAILABLE)}
    let path=dir.join("webdav-extra-mounts.sqlite");
    checked(&path,16*1024*1024,true)?;
    let db=Connection::open(path).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    db.busy_timeout(Duration::from_secs(2)).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    registry::init(&db).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((db,roots))
}
fn map_err(e:registry::Error)->StatusCode{
    match e{
        registry::Error::Invalid=>StatusCode::BAD_REQUEST,
        registry::Error::Denied(_)=>StatusCode::FORBIDDEN,
        registry::Error::Capacity=>StatusCode::CONFLICT,
        registry::Error::Store(rusqlite::Error::SqliteFailure(v,_)) if v.code==rusqlite::ErrorCode::ConstraintViolation=>StatusCode::CONFLICT,
        registry::Error::Missing=>StatusCode::NOT_FOUND,
        _=>StatusCode::SERVICE_UNAVAILABLE,
    }
}
type ResultBody=Result<(StatusCode,Value),StatusCode>;
async fn run(root:PathBuf,f:impl FnOnce(Connection,Vec<PathBuf>)->ResultBody+Send+'static)->Response{
    let result=tokio::task::spawn_blocking(move||{
        let(db,roots)=open(&root)?;
        f(db,roots)
    }).await;
    match result{
        Ok(Ok((code,body)))=>(code,[(header::CACHE_CONTROL,"no-store")],Json(body)).into_response(),
        Ok(Err(code))=>code.into_response(),
        Err(_)=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
pub async fn list(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
#[cfg(feature="dav-fixture")] let fixture_root=a.root.clone();
    #[cfg(feature="dav-fixture")]
    if !a.root.join("data/webdav-approved-roots.json").exists(){
        return ([(header::CACHE_CONTROL,"no-store")],Json(json!({"mounts":[],"transportReady":false,"directoryPolicyReady":false}))).into_response()
    }
    run(a.root.clone(),move|db,_|{
        let rows=registry::registrations(&db).map_err(map_err)?;
#[cfg(feature="dav-fixture")] if lifecycle::runtime_configured(&fixture_root){return lifecycle::list(&fixture_root,rows);}
        let paths=rows.into_iter().map(|(id,path,_)|json!({"id":id,"path":path,"sharing":false})).collect::<Vec<_>>();
        Ok((StatusCode::OK,json!({"mounts":paths,"transportReady":false})))
    }).await
}
pub async fn change(State(a):State<Shared>,RoutePath(op):RoutePath<String>,h:HeaderMap,Form(v):Form<Change>)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !same_origin(&h)||!csrf(&h,&v.form_token){return StatusCode::FORBIDDEN.into_response()}
    #[cfg(any(test,feature="dav-fixture"))] let lifecycle_root=a.root.clone();
    run(a.root.clone(),move|mut db,approved|match (op.as_str(),v.path,v.id){
        ("register",Some(path),None) if !path.is_empty()&&path.len()<=2048=>{
            let mut bytes=[0;12];OsRng.fill_bytes(&mut bytes);
            let id=hex::encode(bytes);
            registry::register(&mut db,&id,Path::new(&path),&approved).map_err(map_err)?;
            Ok((StatusCode::CREATED,json!({"id":id,"sharing":false})))
        },
        ("unregister",None,Some(id))=>{
            registry::unregister(&mut db,&id).map_err(map_err)?;
            Ok((StatusCode::OK,json!({"id":id,"removed":true})))
        },
        #[cfg(any(test,feature="dav-fixture"))]
        ("start"|"pause"|"restart",None,Some(id))=>lifecycle::action(&lifecycle_root,&op,&id,&db,&approved),
        ("register"|"unregister",_,_)=>Err(StatusCode::BAD_REQUEST),
        _=>Err(StatusCode::NOT_FOUND),
    }).await
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::{App,Mutex,RwLock,HashMap,Instant,random_token,operations,devices,vscreen,network,router};
 use std::{sync::Arc,net::SocketAddr,fs};
 use tokio::io::{AsyncReadExt,AsyncWriteExt};
 fn enc(x:&str)->String{x.as_bytes().iter().map(|b|format!("%{b:02X}")).collect()}
 #[tokio::test]
 async fn owner_registers_and_removes_only_metadata_over_http(){
  let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let addr=listener.local_addr().unwrap();
  let scope=network::Scope{port:addr.port(),private:false};
  let root=std::env::temp_dir().join(format!("wd-dav-routing-{}",random_token()));
  let data=root.join("data");let approved=root.join("approved");let target=approved.join("safe");
  let outside=root.join("outside");fs::create_dir_all(&data).unwrap();fs::create_dir_all(&target).unwrap();fs::create_dir_all(&outside).unwrap();
  let file=target.join("record.txt");fs::write(&file,b"never remove original").unwrap();
  let session=random_token();let form=random_token();
  let app=Arc::new(App{
   scope,root:root.clone(),assets:root.clone(),page:String::new(),auth:None,flutter_home:false,passwordless:true,
   sessions:Mutex::new(crate::SessionCache::from_expirations(HashMap::from([(session.clone(),Instant::now()+Duration::from_secs(60))]))),
   limits:Mutex::new(super::super::Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
   snapshot:RwLock::new(json!({})),ops:Arc::new(operations::Queue::new(true)),
   devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default(),
  });
  let web=tokio::spawn(async move{axum::serve(listener,router(app,scope,None).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();});
  async fn req(addr:SocketAddr,session:Option<&str>,form:&str,site:&str,post:Option<(&str,String)>)->(u16,Value){
   let endpoint=post.as_ref().map(|(op,_)|format!("POST /api/webdav/mounts/{op}")).unwrap_or("GET /api/webdav/mounts".into());
   let body=post.map(|(_,body)|body).unwrap_or_default();
   let cookie=session.map(|s|format!("Cookie: __Host-wd-rust={s}; __Host-wd-rust-form={form}\r\n")).unwrap_or_default();
   let wire=format!("{endpoint} HTTP/1.0\r\nHost: {addr}\r\nSec-Fetch-Site: {site}\r\n{cookie}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
   let mut sock=tokio::net::TcpStream::connect(addr).await.unwrap();sock.write_all(wire.as_bytes()).await.unwrap();
   let mut reply=String::new();tokio::time::timeout(Duration::from_secs(5),sock.read_to_string(&mut reply)).await.unwrap().unwrap();
   (reply.split_whitespace().nth(1).unwrap().parse().unwrap(),serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap_or(Value::Null))
  }
  let make=|folder:&Path,f:&str|Some(("register",format!("path={}&form_token={f}",enc(folder.to_str().unwrap()))));
  assert_eq!(req(addr,Some(&session),&form,"same-origin",None).await.0,404);
  let conf=data.join("webdav-approved-roots.json");fs::write(&conf,json!({"roots":[approved]}).to_string()).unwrap();
  assert_eq!(req(addr,None,&form,"same-origin",make(&target,&form)).await.0,401);
  assert_eq!(req(addr,Some(&session),&form,"cross-site",make(&target,&form)).await.0,403);
  assert_eq!(req(addr,Some(&session),&form,"same-origin",make(&target,&random_token())).await.0,403);
  assert_eq!(req(addr,Some(&session),&form,"same-origin",make(&outside,&form)).await.0,403);
  let(code,record)=req(addr,Some(&session),&form,"same-origin",make(&target,&form)).await;
  assert_eq!(code,201);assert_eq!(record["sharing"],false);
  assert_eq!(req(addr,Some(&session),&form,"same-origin",make(&target,&form)).await.0,409);
  let transaction=format!("id={}&form_token={form}",record["id"].as_str().unwrap());
  let(_,list)=req(addr,Some(&session),&form,"same-origin",None).await;assert_eq!(list["mounts"].as_array().unwrap().len(),1);assert_eq!(list["transportReady"],false);
  if std::env::var_os("WD_DAV_TEST_RCLONE").is_some(){
   assert_eq!(req(addr,None,&form,"same-origin",Some(("start",transaction.clone()))).await.0,401);
   assert_eq!(req(addr,Some(&session),&form,"cross-site",Some(("start",transaction.clone()))).await.0,403);
   for (op,ready) in [("start",true),("pause",false),("restart",true),("pause",false)]{
    let (code, status)=req(addr,Some(&session),&form,"same-origin",Some((op,transaction.clone()))).await;
    assert_eq!(code,200,"operation {op}");
    assert_eq!(status["workerReady"],ready);
    assert_eq!(status["sharing"],false);
   }
  }
  assert_eq!(req(addr,Some(&session),&form,"same-origin",Some(("unregister",transaction))).await.0,200);
  let(_,list)=req(addr,Some(&session),&form,"same-origin",None).await;assert_eq!(list["mounts"].as_array().unwrap().len(),0);
  assert_eq!(fs::read(&file).unwrap(),b"never remove original");
  web.abort();
  for p in [file,conf,data.join("webdav-extra-mounts.sqlite")]{fs::remove_file(p).unwrap();}
  for p in [target,approved,outside,data,root]{fs::remove_dir(p).unwrap();}
 }
}
#[cfg(any(test,feature="dav-fixture"))]
mod lifecycle{
 use super::*;
 use std::{collections::HashMap,sync::{Mutex,OnceLock}};
 use crate::dav_workers::MountWorkers;
 static WORKERS:OnceLock<Mutex<HashMap<PathBuf,MountWorkers>>>=OnceLock::new();

 #[derive(Deserialize)]
 #[serde(deny_unknown_fields)]
 struct RuntimeConfig{executable:PathBuf,sha256:String}

 fn configured_worker(root:&Path)->Result<(PathBuf,Option<std::fs::File>),StatusCode>{
  // Test override is never consulted once production control mode is selected.
  if cfg!(test)||std::env::args().nth(5).as_deref()==Some("--fixture-operations"){
   if let Some(test)=std::env::var_os("WD_DAV_TEST_RCLONE"){return Ok((test.into(),None))}
  }
  let source=root.join("data/webdav-runtime.json");
  if !checked(&source,4096,true)?{return Err(StatusCode::NOT_FOUND)}
  let cfg:RuntimeConfig=super::super::read_json(&source).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let expected=hex::decode(cfg.sha256).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let folder=cfg.executable.parent().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
  if expected.len()!=32||!cfg.executable.is_absolute()
    ||!cfg.executable.file_name().is_some_and(|n|n.eq_ignore_ascii_case("rclone.exe"))
    ||!checked(&cfg.executable,128*1024*1024,false)? {
   return Err(StatusCode::SERVICE_UNAVAILABLE);
  }
  // Require a regular file in a local directory with no reparse components.
  let parent=super::super::dav_path_policy::authorized_folder(folder,&[folder.into()]).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let exe=parent.join("rclone.exe");
  let hold=validate_worker_binary(&exe,&expected)?;
  Ok((exe,Some(hold)))
 }
 fn validate_worker_binary(exe:&Path,expected:&[u8])->Result<std::fs::File,StatusCode>{
  use std::{io::Read,os::windows::fs::OpenOptionsExt};
  use sha2::{Digest,Sha256};
  let mut file=std::fs::OpenOptions::new().read(true).share_mode(1).custom_flags(0x00200000)
    .open(exe).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let meta=file.metadata().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  if !meta.is_file()||meta.file_attributes()&0x400!=0||meta.len()>128*1024*1024{
   return Err(StatusCode::SERVICE_UNAVAILABLE)
  }
  let mut hash=Sha256::new();
  let mut chunk=[0u8;65536];
  loop{
   let len=file.read(&mut chunk).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
   if len==0{break}
   hash.update(&chunk[..len]);
  }
  if hash.finalize().as_slice()!=expected{return Err(StatusCode::SERVICE_UNAVAILABLE)}
  Ok(file)
 }
 pub fn runtime_configured(root:&Path)->bool{
  (cfg!(test)||std::env::args().nth(5).as_deref()==Some("--fixture-operations"))
   &&std::env::var_os("WD_DAV_TEST_RCLONE").is_some()
   ||checked(&root.join("data/webdav-runtime.json"),4096,true).unwrap_or(false)
 }

#[cfg(feature="dav-fixture")] pub fn list(root:&Path,rows:Vec<(String,String,bool)>)->ResultBody{let mut guard=WORKERS.get_or_init(Default::default).lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;let workers=guard.entry(root.into()).or_default();let mut mounts=Vec::new();for(id,path,_) in rows{let worker_ready=workers.active(&id).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;mounts.push(json!({"id":id,"path":path,"sharing":false,"workerReady":worker_ready}));} Ok((StatusCode::OK,json!({"mounts":mounts,"transportReady":false,"controlsReady":true})))}
 #[cfg(feature="dav-fixture")]

 #[cfg(feature="dav-fixture")]
 fn safe_segment(name:&str)->bool{
  !name.is_empty()&&name.encode_utf16().count()<=255&&name!="."&&name!=".."&&!name.ends_with(['.',' '])&&
   !name.chars().any(|c|c.is_control()||matches!(c,'\\'|'/'|':'|'*'|'?'|'<'|'>'|'|'|'"'))
 }
 #[cfg(feature="dav-fixture")]
 fn hold_folder(dir:&Path)->Result<std::fs::File,StatusCode>{
  use std::os::windows::fs::OpenOptionsExt;
  let handle=std::fs::OpenOptions::new().read(true).share_mode(3)
    .custom_flags(0x02200000).open(dir).map_err(|e| match e.kind(){
        std::io::ErrorKind::NotFound=>StatusCode::NOT_FOUND,
        std::io::ErrorKind::PermissionDenied=>StatusCode::FORBIDDEN,
        _=>StatusCode::CONFLICT,
    })?;
  let meta=handle.metadata().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  if meta.file_attributes()&0x400!=0||!meta.is_dir(){return Err(StatusCode::FORBIDDEN)}
  Ok(handle)
 }

 #[cfg(feature="dav-fixture")]
 pub fn contents(root:&Path,id:&str,db:&Connection,approved:&[PathBuf],relative:&str)->ResultBody{
  if !runtime_configured(root){return Err(StatusCode::NOT_FOUND)}
  let mount=registry::lookup(db,id,approved).map_err(map_err)?;
  let mut all=WORKERS.get_or_init(Default::default).lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  if !all.get_mut(root).map(|w|w.active(id)).transpose().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?.unwrap_or(false){return Err(StatusCode::CONFLICT)}
  let segments:Vec<_>=if relative.is_empty(){vec![]}else{relative.split('/').collect()};
  if relative.len()>1536||segments.len()>16||segments.iter().any(|s|!safe_segment(s)){
   return Err(StatusCode::BAD_REQUEST);
  }
  let mut target=mount.folder.clone();
  let mut handles=vec![hold_folder(&target)?];
  for part in segments {
   target.push(part);
   handles.push(hold_folder(&target)?);
  }
  if !target.canonicalize().map_err(|_|StatusCode::NOT_FOUND)?.starts_with(&mount.folder){
   return Err(StatusCode::FORBIDDEN);
  }
  let entries=std::fs::read_dir(&target).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let mut values=Vec::new(); let mut truncated=false;
  for (position,entry) in entries.enumerate(){
   if position>=512 {truncated=true;break}
   let entry=entry.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
   let meta=std::fs::symlink_metadata(entry.path()).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
   if meta.file_attributes()&0x400!=0||(!meta.is_dir()&&!meta.is_file()){continue}
   if let Some(name)=entry.file_name().to_str().filter(|s|safe_segment(s)){
    values.push(json!({"name":name,"directory":meta.is_dir(),"bytes":if meta.is_file(){Some(meta.len())}else{None}}));
   }
  }
  values.sort_by(|a,b|a["name"].as_str().cmp(&b["name"].as_str()));
  Ok((StatusCode::OK,json!({"id":id,"entries":values,"truncated":truncated,"relative":relative})))
 }

 #[cfg(feature="dav-fixture")]
 pub fn open_download(root:&Path,id:&str,db:&Connection,approved:&[PathBuf],relative:&str)
  ->Result<(std::fs::File,u64,String),StatusCode>{
  use std::os::windows::{fs::OpenOptionsExt,io::AsRawHandle};
  use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle};
  if !runtime_configured(root){return Err(StatusCode::NOT_FOUND)}
  let mount=registry::lookup(db,id,approved).map_err(map_err)?;
  let mut all=WORKERS.get_or_init(Default::default).lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  if !all.get_mut(root).map(|w|w.active(id)).transpose().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?.unwrap_or(false){
   return Err(StatusCode::CONFLICT)
  }
  let parts:Vec<_>=relative.split('/').collect();
  if relative.len()>1536||parts.len()>17||parts.iter().any(|s|!safe_segment(s)){
   return Err(StatusCode::BAD_REQUEST)
  }
  let (name,parents)=parts.split_last().ok_or(StatusCode::BAD_REQUEST)?;
  let mut target=mount.folder.clone();
  let mut handles=vec![hold_folder(&target)?];
  for part in parents {
   target.push(part);
   handles.push(hold_folder(&target)?);
  }
  target.push(name);
  let file=std::fs::OpenOptions::new().read(true).share_mode(1)
   .custom_flags(0x00200000).open(&target).map_err(|e|match e.kind(){
     std::io::ErrorKind::NotFound=>StatusCode::NOT_FOUND,
     std::io::ErrorKind::PermissionDenied=>StatusCode::FORBIDDEN,
     _=>StatusCode::CONFLICT,
   })?;
  let meta=file.metadata().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let mut info=BY_HANDLE_FILE_INFORMATION::default();
  if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0{
   return Err(StatusCode::SERVICE_UNAVAILABLE)
  }
  if !meta.is_file()||meta.file_attributes()&0x400!=0||info.nNumberOfLinks!=1||
   !target.canonicalize().map_err(|_|StatusCode::NOT_FOUND)?.starts_with(&mount.folder){
   return Err(StatusCode::FORBIDDEN)
  }
  Ok((file,meta.len(),(*name).into()))
 }

 pub fn action(root:&Path,op:&str,id:&str,db:&Connection,approved:&[PathBuf])->ResultBody{

  if !registry::registrations(db).map_err(map_err)?.iter().any(|(key,_,_)|key==id){return Err(StatusCode::NOT_FOUND)}
  let mut all=WORKERS.get_or_init(Default::default).lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let workers=all.entry(root.into()).or_default();
  let result=match op{
   "pause"=>workers.pause(id),
   "start"|"restart"=>{
    let (exe,_hold)=configured_worker(root)?;
    let mount=registry::lookup(db,id,approved).map_err(map_err)?;
    if op=="start"{workers.start(id,&exe,&mount.folder)}else{workers.restart(id,&exe,&mount.folder)}
   },
   _=>return Err(StatusCode::NOT_FOUND),
  };
  result.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  let running=workers.active(id).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
  Ok((StatusCode::OK,json!({"id":id,"workerReady":running,"sharing":false})))
 }
}



#[cfg(feature="dav-fixture")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryQuery { #[serde(default)] relative:String }

#[cfg(feature="dav-fixture")]
pub async fn contents(State(a):State<Shared>,RoutePath(id):RoutePath<String>,axum::extract::Query(q):axum::extract::Query<DirectoryQuery>,h:HeaderMap)->Response {
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
 let root=a.root.clone();
 run(root.clone(),move|db,approved|lifecycle::contents(&root,&id,&db,&approved,&q.relative)).await
}

#[cfg(feature="dav-fixture")]
pub async fn download(State(a):State<Shared>,RoutePath(id):RoutePath<String>,axum::extract::Query(q):axum::extract::Query<DirectoryQuery>,h:HeaderMap)->Response {
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !same_origin(&h){return StatusCode::FORBIDDEN.into_response()}
 let root=a.root.clone();
 let result=tokio::task::spawn_blocking(move||{
  let (db,approved)=open(&root)?;
  lifecycle::open_download(&root,&id,&db,&approved,&q.relative)
 }).await;
 let (file,len,name)=match result{
  Ok(Ok(value))=>value,
  Ok(Err(code))=>return code.into_response(),
  Err(_)=>return StatusCode::SERVICE_UNAVAILABLE.into_response(),
 };
 use std::fmt::Write;
 let mut encoded=String::new();
 for byte in name.bytes(){let _=write!(encoded,"%{byte:02X}");}
 let disposition=format!("attachment; filename=\"download\"; filename*=UTF-8''{encoded}");
 let stream=tokio_util::io::ReaderStream::with_capacity(tokio::fs::File::from_std(file),65536);
 Response::builder()
  .header(header::CONTENT_DISPOSITION,disposition)
  .header(header::CONTENT_TYPE,"application/octet-stream")
  .header(header::CONTENT_LENGTH,len)
  .header(header::CACHE_CONTROL,"private, no-store")
  .header("x-content-type-options","nosniff")
  .body(axum::body::Body::from_stream(stream))
  .unwrap_or_else(|_|StatusCode::SERVICE_UNAVAILABLE.into_response())
}
