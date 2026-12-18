use axum::{extract::{ConnectInfo,Request,State},http::{HeaderMap,HeaderValue,StatusCode,header},middleware::Next,response::{IntoResponse,Response}};
use std::net::{IpAddr,Ipv4Addr,SocketAddr};
use super::{Shared,CSP};
#[derive(Clone,Copy)]pub struct Scope{pub port:u16,pub private:bool}
const HOSTS:[&str;2]=["127.0.0.1","localhost"];
impl Scope{
 pub fn host(self,h:&HeaderMap)->bool{
    let mut items=h.get_all(header::HOST).iter();
    let Some(s)=items.next().and_then(|v|v.to_str().ok())else{return false};
    if items.next().is_some(){return false}
    let Some((n,p))=s.rsplit_once(':')else{return false};
    p==self.port.to_string()&&(if self.private{HOSTS.iter().any(|x|n.eq_ignore_ascii_case(x))}else{matches!(n,"127.0.0.1"|"localhost")})
 }
 pub fn peer(self,i:IpAddr)->bool{
    let v=match i{IpAddr::V4(v)=>v,IpAddr::V6(v)=>match v.to_ipv4_mapped(){Some(x)=>x,None=>return false}};
    if v==Ipv4Addr::LOCALHOST{return true}
    if !self.private{return false}
    matches!(v.octets(),[192,168,3,_]|[10,1,1,_]|[100,64..=127,_,_])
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
pub async fn protect(State(a):State<Shared>,mut req:Request,next:Next)->Response{
 let peer=req.extensions().get::<ConnectInfo<SocketAddr>>().map(|v|v.0.ip());
 let mut r=if !peer.is_some_and(|p|a.scope.peer(p)){(StatusCode::FORBIDDEN,"Forbidden").into_response()}
 else if !normalize_authority(&mut req)||!a.scope.host(req.headers()){(StatusCode::MISDIRECTED_REQUEST,"Unknown console address").into_response()}
 else{next.run(req).await};
 let csp=if r.status()==StatusCode::OK && r.extensions().get::<super::flutter_preview::FlutterHtml>().is_some(){super::flutter_preview::CSP}else{CSP};
 let h=r.headers_mut();
 h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
 for (k,v) in [("x-content-type-options","nosniff"),("x-frame-options","DENY"),("referrer-policy","same-origin"),("content-security-policy",csp)]{h.insert(k,HeaderValue::from_static(v));}
 r
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn http2_authority_is_validated_not_bypassed(){
  let mut req=axum::http::Request::builder().version(axum::http::Version::HTTP_2).uri("https://127.0.0.1:18446/").body(axum::body::Body::empty()).unwrap();
  assert!(normalize_authority(&mut req));
  assert!(Scope{port:18446,private:true}.host(req.headers()));
  req.headers_mut().insert("host","example.com:18446".parse().unwrap());assert!(!normalize_authority(&mut req));
 }
 #[test]fn rejects_public_peers_and_spoofed_host(){
  let s=Scope{port:18446,private:true};
  for ip in ["127.0.0.1","192.168.3.254","10.1.1.2","100.64.0.1","100.127.255.2","::ffff:10.1.1.2"]{assert!(s.peer(ip.parse().unwrap()),"{ip}")}
  for ip in ["8.8.8.8","192.0.2.10","10.1.2.2","100.63.1.1","100.128.1.1","::1"]{assert!(!s.peer(ip.parse().unwrap()),"{ip}")}
  let mut h=HeaderMap::new();h.insert("host","localhost:18446".parse().unwrap());assert!(s.host(&h));
  h.append("host","localhost:18446".parse().unwrap());assert!(!s.host(&h));
 }
}
