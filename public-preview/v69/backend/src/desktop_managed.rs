use std::{io::{self,BufRead,Write},sync::{OnceLock,atomic::{AtomicBool,Ordering}}};
use axum::{extract::{Request,State},middleware::Next,response::{Response,IntoResponse},http::StatusCode};
use crate::network::Scope;
static MANAGED:AtomicBool=AtomicBool::new(false);
static WEB:AtomicBool=AtomicBool::new(true);
static DESKTOP_OWNER:OnceLock<String>=OnceLock::new();
pub fn start(adapter:Option<wd_messaging_rust::routes::Adapter>)->Option<tokio::sync::oneshot::Receiver<()>>{
 if !std::env::args().skip(5).any(|a|a=="--desktop-managed"){return None}
 MANAGED.store(true,Ordering::Release);
 WEB.store(true,Ordering::Release);
 // Generated once per owned launch; transmitted only down the private stdout pipe to its host.
 let owner=DESKTOP_OWNER.get_or_init(super::random_token);{let mut out=io::stdout().lock();if writeln!(out,"WD_MANAGED owner:{owner}").and_then(|_|out.flush()).is_err(){return None}}
 let (tx,rx)=tokio::sync::oneshot::channel();
 std::thread::spawn(move||{
  let pipe=crate::direct_pipe::Pipe::default();
  let mut input=io::stdin().lock();
  let mut line=String::new();
  loop{
   line.clear();
   if !matches!(std::io::Read::take(&mut input,4097).read_line(&mut line),Ok(1..=4096)){break}
   let command=line.trim_end();
   if command=="exit"{break}
   let direct;
   let reply=match command{
    x if x.starts_with("direct:")=>{direct=pipe.reply(adapter.as_ref(),&x[7..]);direct.as_str()}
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
fn owner_matches(secret:&str,ingress_port:u16,peer:std::net::SocketAddr,h:&axum::http::HeaderMap)->bool{
    if !matches!(ingress_port,28447|29447)||peer.ip()!=std::net::Ipv4Addr::LOCALHOST||super::entry::proxy_headers(h){return false}
    let host=format!("127.0.0.1:{ingress_port}");let origin=format!("https://{host}");
    if !h.get(axum::http::header::HOST).is_some_and(|v|v.as_bytes()==host.as_bytes())||!h.get(axum::http::header::ORIGIN).is_some_and(|v|v.as_bytes()==origin.as_bytes())||h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return false}
    let mut tokens=h.get_all("x-wd-desktop-capability").iter();let Some(got)=tokens.next().and_then(|h|h.to_str().ok())else{return false};
    tokens.next().is_none()&&super::token_valid(got)&&super::equal(got,secret)
}
pub(crate) fn owner_allowed(ingress_port:u16,peer:std::net::SocketAddr,h:&axum::http::HeaderMap)->bool{
    MANAGED.load(Ordering::Acquire)&&DESKTOP_OWNER.get().is_some_and(|secret|owner_matches(secret,ingress_port,peer,h))
}
pub fn web_enabled()->bool{!MANAGED.load(Ordering::Acquire)||WEB.load(Ordering::Acquire)}
// Keep only Android's native lane, pair/device session endpoints; downstream existing auth remains authoritative.
// mobile-console-session creates browser cookies and is not needed for native notification/file transport.
fn device_lane(path:&str)->bool{
 let Some(path)=path.strip_prefix("/api/wd/v1/") else{return false};
 path.starts_with("device/")||matches!(path,"pair"|"device-login"|"device-connect")
}
pub async fn gate(State(scope):State<Scope>,req:Request,next:Next)->Response{
 if !web_enabled()&&!matches!(scope.port,28447|29447)&&!device_lane(req.uri().path()){
  return (StatusCode::FORBIDDEN,"Web console disabled").into_response()
 }
 next.run(req).await
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn desktop_capability_requires_private_loopback_and_exact_origin(){
   let secret="a".repeat(43);let peer="127.0.0.1:5555".parse().unwrap();let mut h=axum::http::HeaderMap::new();h.insert("host","127.0.0.1:28447".parse().unwrap());h.insert("origin","https://127.0.0.1:28447".parse().unwrap());
   assert!(!owner_matches(&secret,28447,peer,&h));h.insert("x-wd-desktop-capability",secret.parse().unwrap());assert!(owner_matches(&secret,28447,peer,&h));
   assert!(!owner_matches(&secret,28446,peer,&h));assert!(!owner_matches(&secret,28447,"192.168.3.5:5555".parse().unwrap(),&h));
   let mut forwarded=h.clone();forwarded.insert("x-forwarded-for","100.64.1.2".parse().unwrap());assert!(!owner_matches(&secret,28447,peer,&forwarded));
   h.insert("origin","https://bad.example".parse().unwrap());assert!(!owner_matches(&secret,28447,peer,&h));
 }
 #[test]fn native_paths_only(){
  for p in ["/api/wd/v1/device/events","/api/wd/v1/device/wake","/api/wd/v1/device/attachments","/api/wd/v1/device-connect","/api/wd/v1/device-login","/api/wd/v1/pair"]{assert!(device_lane(p),"{p}")}
  for p in ["/","/wd","/react/","/api/status","/api/codex-proxy/admin","/api/wd/v1/admin/events","/api/wd/v1/mobile-console-session","/api/wd/v1/local/clipboard-content","/api/wd/v1/device-admin","/api/wd/v1/device-connect/other"]{assert!(!device_lane(p),"{p}")}
 }
}
