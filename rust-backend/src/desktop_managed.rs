use std::{io::{self,BufRead,Write},sync::atomic::{AtomicBool,Ordering}};
use axum::{extract::{Request,State},middleware::Next,response::{Response,IntoResponse},http::StatusCode};
use crate::network::Scope;
static MANAGED:AtomicBool=AtomicBool::new(false);
static WEB:AtomicBool=AtomicBool::new(true);
pub fn start()->Option<tokio::sync::oneshot::Receiver<()>>{
 if !std::env::args().skip(5).any(|a|a=="--desktop-managed"){return None}
 MANAGED.store(true,Ordering::Release);
 WEB.store(true,Ordering::Release);
 let (tx,rx)=tokio::sync::oneshot::channel();
 std::thread::spawn(move||{
  let mut input=io::stdin().lock();
  let mut line=String::new();
  loop{
   line.clear();
   if !matches!(input.read_line(&mut line),Ok(1..=64)){break}
   let command=line.trim_end();
   if command=="exit"{break}
   let reply=match command{
    "web:on"=>{WEB.store(true,Ordering::Release);"WD_MANAGED web:on"}
    "web:off"=>{WEB.store(false,Ordering::Release);"WD_MANAGED web:off"}
    "web:status"=>if WEB.load(Ordering::Acquire){"WD_MANAGED web:on"}else{"WD_MANAGED web:off"},
    _=>"WD_MANAGED invalid"
   };
   let mut out=io::stdout().lock();
   if writeln!(out,"{reply}").and_then(|_|out.flush()).is_err(){break}
  }
  let _=tx.send(());
 });
 Some(rx)
}
pub fn web_enabled()->bool{!MANAGED.load(Ordering::Acquire)||WEB.load(Ordering::Acquire)}
// Keep only Android's native lane, pair/device session endpoints; downstream existing auth remains authoritative.
// mobile-console-session creates browser cookies and is not needed for native notification/file transport.
fn device_lane(path:&str)->bool{
 let Some(path)=path.strip_prefix("/api/wd/v1/") else{return false};
 path.starts_with("device/")||matches!(path,"pair"|"device-login"|"device-connect")
}
pub async fn gate(State(scope):State<Scope>,req:Request,next:Next)->Response{
 if !web_enabled()&&!matches!(scope.port,18447|19447)&&!device_lane(req.uri().path()){
  return (StatusCode::FORBIDDEN,"Web console disabled").into_response()
 }
 next.run(req).await
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn native_paths_only(){
  for p in ["/api/wd/v1/device/events","/api/wd/v1/device/wake","/api/wd/v1/device/attachments","/api/wd/v1/device-connect","/api/wd/v1/device-login","/api/wd/v1/pair"]{assert!(device_lane(p),"{p}")}
  for p in ["/","/wd","/react/","/api/status","/api/codex-proxy/admin","/api/wd/v1/admin/events","/api/wd/v1/mobile-console-session","/api/wd/v1/local/clipboard-content","/api/wd/v1/device-admin","/api/wd/v1/device-connect/other"]{assert!(!device_lane(p),"{p}")}
 }
}