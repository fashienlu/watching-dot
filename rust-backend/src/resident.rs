//! Read-only health check for the self-written Codex Proxy. No external Windows service inventory.
use std::{io::{Read,Write},net::{SocketAddr,TcpStream},time::Duration};
pub fn registered(id:&str)->bool{id=="codex-proxy"}
pub async fn check(id:&str)->Option<(&'static str,&'static str,&'static str)>{
    if !registered(id){return None}
    let test=tokio::task::spawn_blocking(move||codex_socket(crate::codex_proxy_admin::BUSINESS_PORT));
    let state=tokio::time::timeout(Duration::from_secs(2),test).await.ok().and_then(|r|r.ok()).flatten();
    Some(match state{
      Some(4)=>("healthy","本机代理正常","原生 /health 返回 200，未调用模型。"),
      Some(1)=>("offline","端口未响应","本机代理未连通。"),
      Some(5)=>("degraded","代理响应异常","本机 HTTP 健康响应未返回 200。"),
      _=>("unknown","状态未确认","只读健康数据暂不可用。")
    })
}
fn codex_socket(port:u16)->Option<u8>{
      let port=SocketAddr::from(([127,0,0,1],port));
      let Ok(mut conn)=TcpStream::connect_timeout(&port,Duration::from_millis(600))else{return Some(1)};
      conn.set_read_timeout(Some(Duration::from_millis(800))).ok()?;
      conn.set_write_timeout(Some(Duration::from_millis(500))).ok()?;
      write!(conn,"GET /health HTTP/1.1\r\nHost: {port}\r\nConnection: close\r\n\r\n").ok()?;
      let mut line=Vec::new();
      for b in conn.bytes().take(128){let b=b.ok()?;if b==b'\n'{break}line.push(b);}
      let mut words=std::str::from_utf8(&line).ok()?.split_whitespace();
      if !matches!(words.next()?, "HTTP/1.0"|"HTTP/1.1"){return None}
      Some(if words.next()?=="200"{4}else{5})
}
#[cfg(test)]
pub(crate) async fn fixture_codex_check(port:u16)->Option<&'static str>{
    let test=tokio::task::spawn_blocking(move||codex_socket(port));
    match tokio::time::timeout(Duration::from_secs(2),test).await.ok()?.ok().flatten(){
        Some(4)=>Some("healthy"),
        Some(1)=>Some("offline"),
        Some(5)=>Some("degraded"),
        _=>None,
    }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn only_owned_proxy_is_registered(){assert!(registered("codex-proxy"));for id in ["ssh","sshd","tailscale","easytier","piulink","qlink","unconfigured"]{assert!(!registered(id));}}
}