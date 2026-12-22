//! Read-only checks for explicitly registered resident services.
use std::{io::{Read,Write},net::{SocketAddr,TcpStream},os::windows::process::CommandExt,path::PathBuf,process::Command,time::Duration};
pub fn registered(id:&str)->bool{
    matches!(id,"codex-proxy"|"ssh"|"tailscale"|"easytier"|"piulink")
}
pub async fn check(id:&str)->Option<(&'static str,&'static str,&'static str)>{
    let name=match id{
       "sshd"|"ssh"=>Some("sshd"),"tailscale"=>Some("Tailscale"),
       "easytier"=>Some("easytier-gui"),"piulink"=>Some("PiuLinkRustStream"),
       "codex-proxy"=>None,_=>return None
    };
    let test=tokio::task::spawn_blocking(move||{
      if let Some(service)=name{return scm(service)}
      codex_socket(crate::codex_proxy_admin::BUSINESS_PORT)
    });
    let state=tokio::time::timeout(Duration::from_secs(2),test).await.ok().and_then(|r|r.ok()).flatten();
    Some(match (name,state){
      (None,Some(4))=>("healthy","健康检查正常","本机 /health 返回 200；不调用模型。"),
      (None,Some(1))=>("offline","端口未响应","本机代理未连通。"),
      (None,Some(5))=>("degraded","健康检查异常","本机 HTTP 健康检查未返回 200。"),
      (Some(_),Some(4))=>("healthy","后台服务运行中","由 Windows 服务管理器确认；不代表远端已连通。"),
      (Some(_),Some(1))=>("offline","后台服务未运行","由 Windows 服务管理器确认。"),
      (Some(_),Some(2|3|5|6|7))=>("degraded","服务处于过渡或暂停状态","不判为完全正常。"),
      _=>("unknown","状态未确认","本机诊断暂不可用。")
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
fn parse_state(lines:&str)->Option<u8>{
    lines.lines().find_map(|line|{
        let (label,value)=line.split_once(':')?;
        if !matches!(label.trim(),"STATE"|"状态"){return None}
        value.split_whitespace().next()?.parse::<u8>().ok().filter(|n|(1..=7).contains(n))
    })
}
fn scm(name:&str)->Option<u8>{
    let path=PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/sc.exe");
    let out=Command::new(path).args(["query",name]).creation_flags(0x08000000).output().ok()?;
    if !out.status.success(){return None}
    parse_state(&String::from_utf8_lossy(&out.stdout))
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn finite_services(){
    assert!(registered("codex-proxy")); assert!(!registered("unconfigured"));
    assert_eq!(parse_state("SERVICE_NAME: sshd\n STATE : 4 RUNNING"),Some(4));
    assert_eq!(parse_state(" PID: 4"),None);
 }
}
