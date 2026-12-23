use super::{Shared,authenticated,cookie_value,csrf,now};
use axum::{Json,extract::{Form,Query,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use base64::{Engine,engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{fs,io::Read,path::Path,process::{Command,Stdio},os::windows::process::CommandExt,time::{Duration,Instant}};
use tokio::sync::Mutex;
const HELPER:&str=r"LOCAL_PATH_REQUIRED";
const PWSH:&str=r"LOCAL_PATH_REQUIRED";
const ADB_DIR:&str=r"LOCAL_PATH_REQUIRED";
const CAP:u64=4*1024*1024;
#[derive(Clone,Copy)]enum Cmd{Status,Done,Look,Window,DesktopFolder,ReplayFolder,CameraFolder,ZteFolder,Service(&'static str,&'static str),Launch(&'static str)}
const APPS:[&str;3]=["Calculator","Compass","Clock"];
fn app(k:&str)->Option<&'static str>{match k{"Calculator"=>Some("com.miui.calculator"),"Compass"=>Some("com.miui.compass"),"Clock"=>Some("com.android.deskclock"),_=>None}}
pub fn installed()->bool{Path::new(HELPER).is_file()&&Path::new(PWSH).is_file()}
fn quote(input:&str)->String{format!("'{}'",input.replace('\'',"''"))}
fn transfer(c:Cmd,frame:bool)->Option<(Value,Option<Vec<u8>>)>{
 if !installed(){return None}
 let cmd=match c{Cmd::Status=>"status".into(),Cmd::Done=>"done".into(),Cmd::Look=>"look".into(),Cmd::Window|Cmd::DesktopFolder|Cmd::ReplayFolder|Cmd::CameraFolder|Cmd::ZteFolder|Cmd::Service(..)=>return None,Cmd::Launch(s)=>format!("launch {s}")};
 let temp=std::env::temp_dir().join(format!("wd-vscreen-{}",hex::encode(rand::random::<[u8;16]>())));
 if frame{fs::create_dir(&temp).ok()?}
 let image=temp.join("frame.bin");
 let result=(||{
  let script=format!("[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); & {} -Command {}{}",quote(HELPER),quote(&cmd),if frame{format!(" -ImagePath {}",quote(&image.to_string_lossy()))}else{String::new()});
  let enc=STANDARD.encode(script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
  let path=format!("{ADB_DIR};{}",std::env::var("PATH").unwrap_or_default());
  let mut p=Command::new(PWSH).creation_flags(0x08000000).env("PATH",path).env("ADB_MDNS_AUTO_CONNECT","0")
   .args(["-NoProfile","-NonInteractive","-EncodedCommand",&enc]).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
  let mut stdout=p.stdout.take()?.take(128*1024+1);
  let reader=std::thread::spawn(move||{let mut b=Vec::new();stdout.read_to_end(&mut b).ok()?;(b.len()<=128*1024).then_some(b)});
  let end=Instant::now()+Duration::from_secs(33);
  loop{
    if let Ok(Some(e))=p.try_wait(){if !e.success(){return None}break}
    if Instant::now()>=end{let _=p.kill();let _=p.wait();return None}
    std::thread::sleep(Duration::from_millis(50));
  }
  let report=reader.join().ok().flatten().and_then(|b|serde_json::from_slice::<Value>(&b).ok())?;
  if report["ok"]!=true{return None}
  let bytes=if frame{let mut v=Vec::new();fs::File::open(&image).ok()?.take(CAP+1).read_to_end(&mut v).ok()?;if v.len() as u64>CAP{return None}Some(v)}else{None};
  Some((report["result"].clone(),bytes))
 })();
 if frame{let _=fs::remove_file(image);let _=fs::remove_dir(temp);}
 result
}
fn broker(root:&Path,c:Cmd,img:bool)->Option<(Value,Option<Vec<u8>>)>{
 use std::io::Write;
 let win=matches!(c,Cmd::Window|Cmd::DesktopFolder|Cmd::ReplayFolder|Cmd::CameraFolder|Cmd::ZteFolder|Cmd::Service(..));
 let dir=root.join(if win{"rust-backend/windows-queue"}else{"rust-backend/vscreen-queue"});
 let m=fs::symlink_metadata(&dir).ok()?;
 use std::os::windows::fs::MetadataExt;
 if !m.is_dir()||m.file_attributes()&0x400!=0{return None}
 let nonce=hex::encode(rand::random::<[u8;16]>());
 let stage=dir.join(format!("{nonce}.request"));
 let req=dir.join("request.json");let reply=dir.join(format!("{nonce}.json"));let image=dir.join(format!("{nonce}.image"));
 let op=match c{Cmd::Status=>"status",Cmd::Look=>"look",Cmd::Done=>"done",Cmd::Window=>"obs-window",Cmd::DesktopFolder=>"browse-desktop",Cmd::ReplayFolder=>"browse-replay",Cmd::CameraFolder=>"browse-camera",Cmd::ZteFolder=>"browse-zte",Cmd::Service(_,_)=>"service-operation",Cmd::Launch("com.android.deskclock")=>"clock",Cmd::Launch("com.miui.calculator")=>"calculator",Cmd::Launch("com.miui.compass")=>"compass",_=>return None};
 let spec=if let Cmd::Service(id,verb)=c{json!({"id":id,"verb":verb})}else{Value::Null};
 let content=json!({"nonce":nonce,"op":op,"spec":spec,"deadline":now()+45000}).to_string();
 let created=(||->std::io::Result<()>{
  let mut file=fs::OpenOptions::new().create_new(true).write(true).open(&stage)?;
  file.write_all(content.as_bytes())?;file.sync_all()?;drop(file);
  fs::hard_link(&stage,&req)
 })();let _=fs::remove_file(&stage);
 if created.is_err(){return None}
 let result=(||{
  let sysroot=std::env::var_os("SystemRoot")?;
  let p=std::path::PathBuf::from(sysroot).join("System32/schtasks.exe");
  let beat=fs::read_to_string(dir.join("broker-alive.txt")).ok().and_then(|s|s.trim().parse::<u64>().ok());
  if !beat.is_some_and(|ts|now().saturating_sub(ts)<15000){
   let started=Command::new(p).creation_flags(0x08000000).args(["/Run","/TN",if win{"Watching Dot Windows Interactive Bridge"}else{"Watching Dot VScreen Interactive Bridge"}]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?;
   if !started.success(){
    let ps=Path::new(PWSH);
    let name=if win{"Watching Dot Windows Interactive Bridge"}else{"Watching Dot VScreen Interactive Bridge"};
    let pc=format!("$ErrorActionPreference='Stop'; Start-ScheduledTask -TaskName '{name}'");
    if !Command::new(ps).creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",&pc]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()?.success(){return None}
   }
  }
  let end=Instant::now()+Duration::from_secs(42);
  while Instant::now()<end{
   if let Ok(file)=fs::File::open(&reply){
    let mut raw=String::new();file.take(16385).read_to_string(&mut raw).ok()?;
    if raw.len()>16384{return None}
    let v=serde_json::from_str::<Value>(&raw).ok()?;if v["ok"]!=true{return None}
    let b=if img{let mut b=Vec::new();fs::File::open(&image).ok()?.take(CAP+1).read_to_end(&mut b).ok()?;if b.len() as u64>CAP{return None}Some(b)}else{None};
    return Some((v["result"].clone(),b))
   }
   std::thread::sleep(Duration::from_millis(135));
  }
  None
 })();
 if fs::read_to_string(&req).ok().as_deref()==Some(&content){let _=fs::remove_file(req);}
 let _=fs::remove_file(reply);let _=fs::remove_file(image);result
}
pub async fn service_fallback(root:std::path::PathBuf,id:&'static str,verb:&'static str)->Option<()>{tokio::task::spawn_blocking(move||broker(&root,Cmd::Service(id,verb),false).map(|_|())).await.ok().flatten()}
pub async fn folder_fallback(root:std::path::PathBuf,task:&'static str)->Option<()>{
 let c=match task{"Big Console Browse Desktop"=>Cmd::DesktopFolder,"Big Console Browse Replay"=>Cmd::ReplayFolder,"Big Console Browse Camera"=>Cmd::CameraFolder,"Big Console Browse ZTE"=>Cmd::ZteFolder,_=>return None};
 tokio::task::spawn_blocking(move||broker(&root,c,false).map(|_|())).await.ok().flatten()
}
pub async fn windows_fallback(root:std::path::PathBuf)->Option<()>{
 tokio::task::spawn_blocking(move||broker(&root,Cmd::Window,false).map(|_|())).await.ok().flatten()
}
async fn call(root:Option<std::path::PathBuf>,c:Cmd,img:bool)->Option<(Value,Option<Vec<u8>>)>{
 tokio::task::spawn_blocking(move||if let Some(root)=root{broker(&root,c,img)}else{transfer(c,img)}).await.ok().flatten()
}
fn transport_mode(a:&Shared)->Option<std::path::PathBuf>{a.scope.private.then(||a.root.clone())}

fn active(v:&Value)->Option<(u64,u64)>{
 if v["ready"]!=true||v["owned_by_this_session"]!=true||v["idle"]==true||v["user_takeover"]==true||v["user_stopped"]==true{return None}
 Some((v["display_id"].as_u64().filter(|d|*d>1)?,v["generation"].as_u64()?))
}
#[derive(Clone)]struct Image{bytes:std::sync::Arc<Vec<u8>>,mime:&'static str,w:u16,h:u16}
fn raster(b:Vec<u8>)->Option<Image>{
 let (w,h,mime)=if b.starts_with(b"\x89PNG\r\n\x1a\n")&&b.get(12..16)==Some(b"IHDR"){
    let w=u32::from_be_bytes(b.get(16..20)?.try_into().ok()?);let h=u32::from_be_bytes(b.get(20..24)?.try_into().ok()?);
    (u16::try_from(w).ok()?,u16::try_from(h).ok()?,"image/png")
 }else if b.starts_with(&[255,216]){
    let mut i=2;loop{
      if *b.get(i)?!=255{return None}
      let m=*b.get(i+1)?;let n=u16::from_be_bytes(b.get(i+2..i+4)?.try_into().ok()?) as usize;
      if n<2||i+2+n>b.len(){return None}
      if matches!(m,0xc0..=0xc3)&&n>=8{break (u16::from_be_bytes(b.get(i+7..i+9)?.try_into().ok()?),u16::from_be_bytes(b.get(i+5..i+7)?.try_into().ok()?),"image/jpeg")}
      i+=2+n;
    }
 }else{return None};
 ((1..=4096).contains(&w)&&(1..=8192).contains(&h)).then_some(Image{bytes:std::sync::Arc::new(b),mime,w,h})
}
struct Lease{owner:String,target:String,tick:u64,expires:u64,seq:u64,pair:Option<(u64,u64)>,image:Option<Image>,updated:u64}
#[derive(Default)]pub struct Virtual{lease:Mutex<Option<Lease>>,operation:Mutex<()>}
impl Virtual {
 pub async fn busy(&self)->bool{self.lease.lock().await.is_some()}
 pub async fn view(&self,owner:&str)->Value{
  let x=self.lease.lock().await;
  let Some(d)=x.as_ref().filter(|l|l.owner==owner&&now()<l.expires)else{return json!({"state":"inactive"})};
  if let (Some(i),Some((display,_)))=(&d.image,d.pair){json!({"state":"live","display":display,"width":i.w,"height":i.h,"expires":d.expires,"tick":d.tick,"sequence":d.seq,"target":d.target})}
  else{json!({"state":"starting","expires":d.expires,"target":d.target})}
 }
 async fn cleanup(&self,root:Option<std::path::PathBuf>,owner:&str,started:Option<u64>){
  let _guard=self.operation.lock().await;
  let removed={
     let mut x=self.lease.lock().await;
     if x.as_ref().is_some_and(|l|l.owner==owner&&started.is_none_or(|s|s==l.tick)){x.take()}else{None}
  };
  if let Some(pair)=removed.and_then(|l|l.pair){
   if call(root.clone(),Cmd::Status,false).await.and_then(|v|active(&v.0))==Some(pair){let _=call(root,Cmd::Done,false).await;}
  }
 }
}
#[derive(Deserialize)]pub struct Request{form_token:String,app:Option<String>}
#[derive(Deserialize)]pub struct Frame{tick:u64,sequence:u64}
fn session(h:&HeaderMap)->Option<String>{cookie_value(h,"__Host-wd-rust")}
pub(crate) fn available(a:&Shared)->bool {
 if !a.scope.private{return installed()}
 let dir=a.root.join("rust-backend/vscreen-queue");
 use std::os::windows::fs::MetadataExt;
 fs::symlink_metadata(dir).is_ok_and(|m|m.is_dir()&&m.file_attributes()&0x400==0)
}
pub async fn check(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Request>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !super::same_origin(&h)||!csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Ok(_g)=a.virtual_view.operation.try_lock()else{return StatusCode::CONFLICT.into_response()};
 let Some((s,_))=call(transport_mode(&a),Cmd::Status,false).await else{
    return Json(json!({"ready":false,"reason":"Big 未收到 Agent-VScreen 响应，请确认 Flip 2 的无线连接及 Agent-VScreen 服务。"})).into_response()
 };
 let (ready,reason)=if s["user_stopped"]==true {
    (false,"虚拟屏已在手机端停止，请先在 Agent-VScreen 中恢复。")
 } else if s["user_takeover"]==true {
    (false,"手机端正在接管虚拟屏，请先结束接管。")
 } else if s["ready"]!=true {
    (false,"Agent-VScreen 有响应，但手机端报告虚拟屏尚未就绪。")
 } else if s["owned_by_this_session"]==true&&s["idle"]==true {
    (true,"Agent-VScreen 可用，虚拟屏空闲。选择应用后点击「开启虚拟屏」。")
 } else if s["display_id"].is_null() {
    (true,"Agent-VScreen 可用，尚未开启虚拟屏。选择应用后点击「开启虚拟屏」。")
 } else {
    (true,"Agent-VScreen 可用；其他会话中的虚拟屏不会自动接管。")
 };
 ([(header::CACHE_CONTROL,"no-store")],Json(json!({"ready":ready,"reason":reason}))).into_response()
}
pub async fn start(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Request>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Some(k)=f.app.filter(|v|APPS.contains(&v.as_str()))else{return StatusCode::BAD_REQUEST.into_response()};
 let pkg=app(&k).unwrap();let Some(owner)=session(&h)else{return StatusCode::UNAUTHORIZED.into_response()};
 let Ok(_busy)=a.virtual_view.operation.try_lock()else{return StatusCode::CONFLICT.into_response()};
 let Ok(_phone)=a.devices.flip_guard()else{return StatusCode::CONFLICT.into_response()};
 if a.devices.flip_primary_active().await{return StatusCode::CONFLICT.into_response()}
 let tick=now();let expires=tick+90000;
 {
  let mut held=a.virtual_view.lease.lock().await;if held.is_some(){return StatusCode::CONFLICT.into_response()}
  *held=Some(Lease{owner:owner.clone(),target:k,tick,expires,seq:0,pair:None,image:None,updated:0});
 }
 let a=a.clone();let copy=owner.clone();
 tokio::spawn(async move{
   let g=a.virtual_view.operation.lock().await;
   let ok=async{
     let (v,_)=call(transport_mode(&a),Cmd::Status,false).await.or_else(||{eprintln!("VScreen pre-launch status unavailable");None})?;
     let safe_idle=v["display_id"].as_u64().is_some_and(|id|id>1)&&v["owned_by_this_session"]==true&&v["idle"]==true;
     if v["ready"]!=true||(!v["display_id"].is_null()&&!safe_idle)||v["user_takeover"]==true||v["user_stopped"]==true{eprintln!("VScreen declined active or unavailable display");return None}
     {let u=a.virtual_view.lease.lock().await;if !u.as_ref().is_some_and(|l|l.tick==tick){return None}}
     // Display allocation alone does not prove the selected app started.
     let (_, bytes)=call(transport_mode(&a),Cmd::Launch(pkg),true).await.or_else(||{
        eprintln!("VScreen launch or first frame was not confirmed");None
     })?;
     let image=bytes.and_then(raster)?;
     let mut found=None;
     for j in 0..4{
      if j>0{tokio::time::sleep(Duration::from_millis(350)).await;}
      let Some((r,_))=call(transport_mode(&a),Cmd::Status,false).await else{continue};
      if r["user_takeover"]==true||r["user_stopped"]==true{break}
      if let Some(p)=active(&r){found=Some(p);break}
     }
     let pair=found.or_else(||{eprintln!("VScreen did not confirm isolated display ownership after launch");None})?;
     let mut u=a.virtual_view.lease.lock().await;let d=u.as_mut().filter(|d|d.tick==tick)?;
     d.pair=Some(pair);
     d.image=Some(image);d.seq=1;d.updated=now();
     Some(())
   }.await;drop(g);
   if ok.is_none(){a.virtual_view.cleanup(transport_mode(&a),&copy,Some(tick)).await;return}
   tokio::time::sleep(Duration::from_millis(expires.saturating_sub(now()))).await;
   a.virtual_view.cleanup(transport_mode(&a),&copy,Some(tick)).await;
 });
 (StatusCode::ACCEPTED,Json(json!({"state":"starting","expires":expires}))).into_response()
}
pub async fn state(State(a):State<Shared>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
 let Some(owner)=session(&h)else{return StatusCode::UNAUTHORIZED.into_response()};
 let query=a.virtual_view.view(&owner).await;
 let b=a.clone();tokio::spawn(async move{
   let Ok(g)=b.virtual_view.operation.try_lock()else{return};
   let candidate={let held=b.virtual_view.lease.lock().await;held.as_ref().filter(|d|d.owner==owner&&d.pair.is_some()&&now()<d.expires&&now().saturating_sub(d.updated)>=5000).map(|d|(d.tick,d.pair.unwrap()))};
   let Some((tick,pair))=candidate else{return};
   let img=async{
     if call(transport_mode(&b),Cmd::Status,false).await.and_then(|r|active(&r.0))!=Some(pair){return None}
     let i=call(transport_mode(&b),Cmd::Look,true).await.and_then(|r|r.1).and_then(raster)?;
     if call(transport_mode(&b),Cmd::Status,false).await.and_then(|r|active(&r.0))!=Some(pair){return None}
     Some(i)
   }.await;
   if let Some(img)=img{
     let mut d=b.virtual_view.lease.lock().await;if let Some(d)=d.as_mut().filter(|d|d.tick==tick){d.image=Some(img);d.updated=now();d.seq+=1;}
   }else{drop(g);b.virtual_view.cleanup(transport_mode(&b),&owner,Some(tick)).await}
 });
 Json(query).into_response()
}
pub async fn frame(State(a):State<Shared>,h:HeaderMap,Query(q):Query<Frame>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
 let Some(owner)=session(&h)else{return StatusCode::UNAUTHORIZED.into_response()};
 let x=a.virtual_view.lease.lock().await;
 let Some(i)=x.as_ref().filter(|l|l.owner==owner&&now()<l.expires&&q.tick==l.tick&&q.sequence==l.seq).and_then(|l|l.image.as_ref())else{return StatusCode::NOT_FOUND.into_response()};
 ([(header::CONTENT_TYPE,i.mime)],i.bytes.as_ref().clone()).into_response()
}
pub async fn close(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Request>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Some(owner)=session(&h)else{return StatusCode::UNAUTHORIZED.into_response()};
 tokio::spawn(async move{a.virtual_view.cleanup(transport_mode(&a),&owner,None).await;});
 Json(json!({"state":"closing"})).into_response()
}
#[cfg(test)]mod test{
 use super::*;
 #[test]fn fixed_apps_and_owner_checks(){
  assert!(app("Clock").is_some()&&app("com.example").is_none());
  let v=json!({"ready":true,"display_id":12,"generation":4,"owned_by_this_session":true});assert_eq!(active(&v),Some((12,4)));
  let v=json!({"ready":true,"display_id":0,"generation":4,"owned_by_this_session":true});assert_eq!(active(&v),None);
  let v=json!({"ready":true,"display_id":12,"generation":4,"owned_by_this_session":true,"user_takeover":true});assert_eq!(active(&v),None);
 }
}

