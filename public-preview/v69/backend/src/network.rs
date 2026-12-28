use axum::{extract::{ConnectInfo,Request,State},http::{HeaderMap,HeaderValue,StatusCode,header},middleware::Next,response::{IntoResponse,Response}};
use std::net::{IpAddr,Ipv4Addr,SocketAddr};
use super::CSP;
#[derive(Clone,Copy)]pub struct Scope{pub port:u16,pub private:bool}
static PUBLIC_INGRESS:std::sync::OnceLock<super::public_ingress::PublicIngress>=std::sync::OnceLock::new();
fn policy()->&'static super::public_ingress::PublicIngress {
 PUBLIC_INGRESS.get_or_init(super::public_ingress::PublicIngress::default)
}
pub fn configure_public(root:&std::path::Path)->bool {
 let path=root.join("data/public-ingress.txt");
 let ingress=match std::fs::symlink_metadata(&path){
  Ok(_)=>match super::public_ingress::PublicIngress::load(&path){Some(p)=>p,None=>return false},
  Err(e) if e.kind()==std::io::ErrorKind::NotFound=>super::public_ingress::PublicIngress::default(),
  Err(_)=>return false,
 };
 PUBLIC_INGRESS.set(ingress).is_ok()
}
pub fn listen_public()->Ipv4Addr{policy().listen()}
pub fn enrolled_source(ip:IpAddr)->bool{policy().enrolled_source(ip)}
impl Scope{
 pub fn host(self,h:&HeaderMap)->bool{
    let mut items=h.get_all(header::HOST).iter();
    let Some(s)=items.next().and_then(|v|v.to_str().ok())else{return false};
    if items.next().is_some(){return false}
    if self.private {policy().authority(s,self.port)} else {super::public_ingress::PublicIngress::default().authority(s,self.port)}
 }
 pub fn peer(self,i:IpAddr)->bool{
    if self.private {policy().network_source(i)} else {super::public_ingress::PublicIngress::default().network_source(i)}
 }
}
fn normalize_authority(req:&mut Request)->bool{
 if req.version()!=axum::http::Version::HTTP_2{return true}
 let Some(h2)=req.uri().authority().map(|a|a.as_str().to_owned())else{return false};
 let mut h=req.headers().get_all(header::HOST).iter();
 if let Some(first)=h.next(){
   return h.next().is_none()&&first.to_str().is_ok_and(|v|v.eq_ignore_ascii_case(&h2))
 }
 if let Ok(v)=HeaderValue::from_str(&h2){req.headers_mut().insert(header::HOST,v);true}else{false}
}
pub async fn protect(State(scope):State<Scope>,mut req:Request,next:Next)->Response{

 let peer=req.extensions().get::<ConnectInfo<SocketAddr>>().map(|v|v.0.ip());
 let mut r=if !peer.is_some_and(|p|scope.peer(p)){(StatusCode::FORBIDDEN,"Forbidden").into_response()}
 else if !normalize_authority(&mut req){StatusCode::MISDIRECTED_REQUEST.into_response()}
 else if matches!(scope.port,28450|29450) || super::entry::serve_host(req.headers()) || super::entry::proxy_headers(req.headers()) {
    if !matches!(scope.port,28446|29446|28450|29450) || !req.extensions().get::<ConnectInfo<SocketAddr>>().is_some_and(|addr|super::entry::from_serve(req.headers(),addr.0)){StatusCode::FORBIDDEN.into_response()}else{next.run(req).await}
 } else if !scope.host(req.headers()){(StatusCode::MISDIRECTED_REQUEST,"Unknown console address").into_response()}
 else{next.run(req).await};
 let csp=if r.status()==StatusCode::OK && r.extensions().get::<super::flutter_preview::FlutterHtml>().is_some(){super::flutter_preview::CSP}else{CSP};
 let style_nonce=r.extensions().get::<super::desktop_react::WebStyleNonce>().map(|n| n.0.clone());
 let h=r.headers_mut();
 h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
 for (k,v) in [("x-content-type-options","nosniff"),("x-frame-options","DENY"),("referrer-policy","same-origin"),("content-security-policy",csp)]{h.insert(k,HeaderValue::from_static(v));}
 if let Some(nonce)=style_nonce {
     let policy=CSP.replace("style-src 'self';",&format!("style-src 'self' 'nonce-{nonce}';"));
     h.insert("content-security-policy",HeaderValue::from_str(&policy).expect("URL-safe style nonce"));
 }
 r
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn http2_authority_is_validated_not_bypassed(){
  let mut req=axum::http::Request::builder().version(axum::http::Version::HTTP_2).uri("https://127.0.0.1:28446/").body(axum::body::Body::empty()).unwrap();
  assert!(normalize_authority(&mut req));
  assert!(Scope{port:28446,private:true}.host(req.headers()));
  req.headers_mut().insert("host","example.com:28446".parse().unwrap());assert!(!normalize_authority(&mut req));
 }
 #[test]fn rejects_public_peers_and_spoofed_host(){
  let s=Scope{port:28446,private:true};
  for ip in ["127.0.0.1","::ffff:127.0.0.1"]{assert!(s.peer(ip.parse().unwrap()),"{ip}")}
  for ip in ["8.8.8.8","192.168.50.1","10.8.0.2","::ffff:10.8.0.2","100.64.0.1","100.127.255.2","::1"]{assert!(!s.peer(ip.parse().unwrap()),"{ip}")}
  let mut h=HeaderMap::new();h.insert("host","127.0.0.1:28446".parse().unwrap());assert!(s.host(&h));
  h.append("host","localhost:28446".parse().unwrap());assert!(!s.host(&h));
 }
}

