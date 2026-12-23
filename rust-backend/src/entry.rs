//! Only a credential-free status document is served over HTTP. No plaintext requests enter the WD router.
use axum_server::{accept::Accept,tls_rustls::{RustlsAcceptor,RustlsConfig}};
use tokio::{net::TcpStream,io::{AsyncReadExt,AsyncWriteExt},time::{timeout,Duration}};
use std::{future::Future,io,pin::Pin,net::SocketAddr};
use axum::http::{HeaderMap,header};
use crate::network::Scope;
pub const DNS:&str="wd-example.invalid";
static SERVE_OWNER:std::sync::OnceLock<String>=std::sync::OnceLock::new();
pub fn configure_owner(root:&std::path::Path,production:bool)->bool{
    let login=if production{std::fs::read_to_string(root.join("data/wd-serve-owner.txt")).ok()}else{std::env::var("WD_SERVE_LOGIN").ok()};
    login.map(|v|v.trim().to_owned()).filter(|v|!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control)).is_some_and(|v|SERVE_OWNER.set(v).is_ok())
}
pub fn serve_host(h:&HeaderMap)->bool{
    h.get_all(header::HOST).iter().count()==1 &&
    h.get(header::HOST).is_some_and(|x|x.as_bytes()==DNS.as_bytes())
}
pub fn from_serve(h:&HeaderMap,peer:SocketAddr)->bool{
    if !peer.ip().is_loopback() || !serve_host(h) {return false}
    let Some(login)=SERVE_OWNER.get() else{return false};
    if login.is_empty() || login.trim()!=login{return false}
    let one=|k:&str|h.get_all(k).iter().count()==1;
    one("tailscale-user-login") && h.get("tailscale-user-login").is_some_and(|x|x.as_bytes()==login.as_bytes()) &&
    one("x-forwarded-proto") && h.get("x-forwarded-proto").is_some_and(|x|x=="https") &&
    one("x-forwarded-for") && h.get("x-forwarded-for").and_then(|x|x.to_str().ok())
      .and_then(|x|x.parse::<std::net::Ipv4Addr>().ok()).is_some_and(|a|matches!(a.octets(),[100,64..=127,_,_]))
}
pub fn proxy_headers(h:&HeaderMap)->bool{
    h.keys().any(|k|k.as_str().starts_with("tailscale-")||k.as_str().starts_with("x-forwarded-")||k.as_str()=="forwarded")
}
#[derive(Clone)]
pub struct Entry(RustlsAcceptor,Scope,crate::Shared);
impl Entry{pub fn new(config:RustlsConfig,scope:Scope,state:crate::Shared)->Self{Self(RustlsAcceptor::new(config),scope,state)}}
fn location(scope:Scope,raw:&[u8])->Option<String>{
    let mut lines=std::str::from_utf8(raw).ok()?.split("\r\n");
    if !matches!(lines.next()?, "GET / HTTP/1.1"|"GET /wd HTTP/1.1"|"GET /wd/ HTTP/1.1"|"HEAD / HTTP/1.1"|"HEAD /wd HTTP/1.1"|"HEAD /wd/ HTTP/1.1"){return None}
    let mut h=HeaderMap::new();
    for line in lines{
        if line.is_empty(){break}
        let (k,v)=line.split_once(':')?;
        let key=header::HeaderName::from_bytes(k.as_bytes()).ok()?;
        if matches!(key.as_str(),"transfer-encoding"|"content-length"|"authorization"|"cookie"|"upgrade"){return None}
        h.append(key,header::HeaderValue::from_str(v.trim()).ok()?);
    }
    if !scope.host(&h)||proxy_headers(&h){return None}
    Some(format!("https://{}/wd",h.get(header::HOST)?.to_str().ok()?))
}
async fn public_entry(stream:&mut TcpStream,scope:Scope,state:crate::Shared)->io::Result<()>{
    let mut bytes=[0u8;8192];let mut used=0;
    while used<bytes.len(){
        let n=stream.read(&mut bytes[used..]).await?;
        if n==0{return Ok(())}used+=n;
        if bytes[..used].windows(4).any(|s|s==b"\r\n\r\n"){break}
    }
    let valid=crate::desktop_managed::web_enabled().then(||location(scope,&bytes[..used])).flatten().filter(|_|bytes[..used].ends_with(b"\r\n\r\n"));
    let (reply,body)=if let Some(url)=valid {
        let snapshot=state.snapshot.read().await;
        let label=match snapshot["at"].as_u64(){
            Some(t) if crate::now().saturating_sub(t)<30_000=>"近期已刷新",
            Some(_)=>"等待下一次刷新",
            None=>"正在初始化",
        };
        ("200 OK",include_str!("entry.html").replace("{{SECURE}}",&url).replace("{{STATE}}",label))
    }else{("400 Bad Request",String::new())};
    let headers=format!("HTTP/1.1 {reply}\r\nCache-Control: no-store\r\nContent-Type: text/html; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len());
    stream.write_all(headers.as_bytes()).await?;
    if !bytes.starts_with(b"HEAD "){stream.write_all(body.as_bytes()).await?}

    stream.shutdown().await
}
impl<S:Send+'static> Accept<TcpStream,S> for Entry{
    type Stream=<RustlsAcceptor as Accept<TcpStream,S>>::Stream;
    type Service=S;
    type Future=Pin<Box<dyn Future<Output=io::Result<(Self::Stream,S)>>+Send>>;
    fn accept(&self,mut io:TcpStream,svc:S)->Self::Future{
        let Self(tls,scope,state)=self.clone();
        Box::pin(async move{
            if !scope.peer(io.peer_addr()?.ip()){return Err(io::ErrorKind::PermissionDenied.into())}
            let mut byte=[0u8;1];
            timeout(Duration::from_secs(3),io.peek(&mut byte)).await??;
            if byte[0]==0x16{return tls.accept(io,svc).await}
            timeout(Duration::from_secs(3),public_entry(&mut io,scope,state)).await??;
            Err(io::ErrorKind::ConnectionAborted.into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_safe_entry_links() {
        let scope=Scope{private:true,port:18446};
        for ip in ["127.0.0.1","192.168.240.30","100.64.240.31"] {
            for path in ["/","/wd","/wd/"] {
                let req=format!("GET {path} HTTP/1.1\r\nHost: {ip}:18446\r\n\r\n");
                assert_eq!(location(scope,req.as_bytes()),Some(format!("https://{ip}:18446/wd")));
            }
        }
        for request in ["GET /api/status","POST /","GET /?token=1","GET //evil","CONNECT /"] {
            assert!(location(scope,format!("{request} HTTP/1.1\r\nHost: 127.0.0.1:18446\r\n\r\n").as_bytes()).is_none());
        }
        for header in ["Host: evil","Cookie: x","Content-Length: 1","Transfer-Encoding: chunked","Forwarded: evil","Authorization: x"]{
            assert!(location(scope,format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:18446\r\n{header}\r\n\r\n").as_bytes()).is_none());
        }
    }
    #[test]
    fn proxy_identity_is_never_accepted_on_a_remote_socket() {
        let mut h=HeaderMap::new();
        h.insert("host",DNS.parse().unwrap());
        h.insert("tailscale-user-login","qa@example.invalid".parse().unwrap());
        h.insert("x-forwarded-for","100.64.240.32".parse().unwrap());
        h.insert("x-forwarded-proto","https".parse().unwrap());
        assert!(!from_serve(&h,"100.64.240.32:3333".parse().unwrap()));
        h.append("host",DNS.parse().unwrap());
        assert!(!serve_host(&h));
    }
}
