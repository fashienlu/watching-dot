
use crate::{Shared,err,respond};
use axum::{Router,extract::{ConnectInfo,Request},http::{Method,StatusCode},middleware::{Next,from_fn},response::Response};
use axum_server::{Handle,tls_rustls::RustlsConfig};
use serde_json::{Value,json};
use std::{collections::{HashMap,HashSet},net::{Ipv4Addr,SocketAddr,SocketAddrV4},path::PathBuf,sync::{Arc,RwLock},time::Duration};

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum Kind{Local,Lan,Overlay,Tail}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) struct Route{ip:Ipv4Addr,base:Ipv4Addr,bits:u8,kind:Kind}
const LOCAL:Route=Route{ip:Ipv4Addr::LOCALHOST,base:Ipv4Addr::LOCALHOST,bits:32,kind:Kind::Local};
fn subnet(ip:Ipv4Addr,base:Ipv4Addr,bits:u8)->bool{
    let mask=u32::MAX.checked_shl(32-u32::from(bits)).unwrap_or(0);
    u32::from(ip)&mask==u32::from(base)&mask
}
fn lan(ip:Ipv4Addr)->bool{subnet(ip,Ipv4Addr::new(10,0,0,0),8)||subnet(ip,Ipv4Addr::new(172,16,0,0),12)||subnet(ip,Ipv4Addr::new(192,168,0,0),16)}
fn eligible(rows:Value)->Result<Vec<Route>,&'static str>{
    let rows=rows.as_array().filter(|x|x.len()<=40).ok_or("no verified interface inventory")?;
    let mut out=vec![LOCAL];let mut have=HashSet::from([LOCAL.ip]);
    for row in rows{
       let Some(ip)=row.get("ip").and_then(Value::as_str).and_then(|x|x.parse::<Ipv4Addr>().ok()) else{continue};
       if have.contains(&ip){continue}
       let route=match row.get("kind").and_then(Value::as_str){
           Some("lan") if lan(ip)=>row.get("bits").and_then(Value::as_u64).filter(|b|(16..=30).contains(b)).map(|b|Route{ip,base:ip,bits:b as u8,kind:Kind::Lan}),
           Some("overlay") if subnet(ip,Ipv4Addr::new(10,250,201,0),24)=>Some(Route{ip,base:Ipv4Addr::new(10,250,201,0),bits:24,kind:Kind::Overlay}),
           Some("tail") if subnet(ip,Ipv4Addr::new(100,64,0,0),10)=>Some(Route{ip,base:Ipv4Addr::new(100,64,0,0),bits:10,kind:Kind::Tail}),
           _=>None
       };
       if let Some(r)=route{have.insert(ip);out.push(r);}
    }
    Ok(out)
}
fn allowed(r:Route,remote:Ipv4Addr)->bool{subnet(remote,r.base,r.bits)&&(r.kind!=Kind::Lan||lan(remote))}
fn routes_path(req:&Request)->bool{req.method()==Method::GET&&req.uri().path_and_query().is_some_and(|s|s.as_str()=="/v2/routes")}
fn governed(req:&Request)->Option<bool>{
    let s=req.uri().path_and_query()?.as_str();
    if s=="/v1/notices"&&req.method()==Method::POST||routes_path(req){return Some(false)}
    if matches!(s,"/v2/files"|"/v2/events"|"/v2/uploads"){return Some(true)}
    if let Some(rest)=s.strip_prefix("/v2/uploads/"){
        let id=rest.strip_suffix("/complete").unwrap_or(rest);
        if id.len()==36&&id.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f'|b'-')){return Some(true)}
    }
    None
}
async fn inventory()->Result<Vec<Route>,Box<dyn std::error::Error+Send+Sync>>{
    let sys=std::env::var_os("SystemRoot").unwrap_or_else(||"C:\\Windows".into());
    let shell=PathBuf::from(sys).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let query=r#"$ErrorActionPreference='Stop';$physical=@(Get-NetAdapter -Physical -ErrorAction Stop|Where-Object Status -eq Up|ForEach-Object ifIndex);$v4=@(Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred -ErrorAction Stop);$rows=@(foreach($a in $v4){$r=if($physical -contains $a.InterfaceIndex){'lan'}elseif($a.InterfaceAlias -match '^et_[A-Za-z0-9_-]+$'){'overlay'}elseif($a.InterfaceAlias -eq 'Tailscale'){'tail'}else{continue};[ordered]@{ip=$a.IPAddress;bits=[int]$a.PrefixLength;kind=$r}});ConvertTo-Json -InputObject $rows -Compress"#;
    tokio::task::spawn_blocking(move||->Result<Vec<Route>,Box<dyn std::error::Error+Send+Sync>>{
       use std::{io::Read,process::{Command,Stdio},time::Instant};
       let mut cmd=Command::new(shell);
       cmd.args(["-NoLogo","-NoProfile","-NonInteractive","-Command",query]).stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null());
       #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x0800_0000);}
       let mut child=cmd.spawn()?;
       let stdout=child.stdout.take().ok_or("no inventory output")?;
       let reader=std::thread::spawn(move||->std::io::Result<Vec<u8>>{let mut out=Vec::new();stdout.take(65537).read_to_end(&mut out)?;Ok(out)});
       let start=Instant::now();
       let status=loop{
          if let Some(status)=child.try_wait()?{break status}
          if start.elapsed()>Duration::from_secs(9){let _=child.kill();let _=child.wait();return Err("interface inventory timeout".into())}
          std::thread::sleep(Duration::from_millis(60));
       };
       let out=reader.join().map_err(|_|"interface inventory reader failed")??;
       if !status.success()||out.len()>65536{return Err("interface inventory check failed".into())}
       Ok(eligible(serde_json::from_slice(&out)?)?)
    }).await?
}
pub(crate) async fn read_only_validate()->Result<(),Box<dyn std::error::Error+Send+Sync>>{
 let routes=inventory().await?;
 println!("verified private interface policy: {} local, {} LAN, {} overlay, {} tailnet",
    routes.iter().filter(|r|r.kind==Kind::Local).count(),routes.iter().filter(|r|r.kind==Kind::Lan).count(),
    routes.iter().filter(|r|r.kind==Kind::Overlay).count(),routes.iter().filter(|r|r.kind==Kind::Tail).count());
 Ok(())
}

#[derive(Clone)]
struct SocketCap(Arc<tokio::sync::Semaphore>);
struct Capped {io:tokio::net::TcpStream,_slot:tokio::sync::OwnedSemaphorePermit}
impl<S> axum_server::accept::Accept<tokio::net::TcpStream,S> for SocketCap{
    type Stream=Capped;type Service=S;type Future=std::future::Ready<std::io::Result<(Capped,S)>>;
    fn accept(&self,io:tokio::net::TcpStream,s:S)->Self::Future{
       std::future::ready(self.0.clone().try_acquire_owned().map(|slot|(Capped{io,_slot:slot},s))
          .map_err(|_|std::io::Error::new(std::io::ErrorKind::ConnectionAborted,"listener full")))
    }
}
impl tokio::io::AsyncRead for Capped{
    fn poll_read(mut self:std::pin::Pin<&mut Self>,cx:&mut std::task::Context<'_>,buf:&mut tokio::io::ReadBuf<'_>)->std::task::Poll<std::io::Result<()>>{
        std::pin::Pin::new(&mut self.io).poll_read(cx,buf)
    }
}
impl tokio::io::AsyncWrite for Capped{
    fn poll_write(mut self:std::pin::Pin<&mut Self>,cx:&mut std::task::Context<'_>,buf:&[u8])->std::task::Poll<std::io::Result<usize>>{
        std::pin::Pin::new(&mut self.io).poll_write(cx,buf)
    }
    fn poll_flush(mut self:std::pin::Pin<&mut Self>,cx:&mut std::task::Context<'_>)->std::task::Poll<std::io::Result<()>>{
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self:std::pin::Pin<&mut Self>,cx:&mut std::task::Context<'_>)->std::task::Poll<std::io::Result<()>>{
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[derive(Default)]
struct Live{eligible:Vec<Route>,active:HashSet<Ipv4Addr>}
type LiveSet=Arc<RwLock<Live>>;
struct Listener{handle:Handle<SocketAddr>,task:tokio::task::JoinHandle<()>}
fn guard(app:Shared,state:LiveSet,ip:Ipv4Addr,port:u16)->impl Fn(Request,Next)->std::pin::Pin<Box<dyn Future<Output=Response>+Send>>+Clone{
 move |req,next|{
    let app=app.clone();let state=state.clone();
    Box::pin(async move{
        let header_bytes=req.uri().path_and_query().map_or(0,|x|x.as_str().len())+req.headers().iter().map(|(k,v)|k.as_str().len()+v.as_bytes().len()+4).sum::<usize>();
        if header_bytes>4096{return err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE,"headers_too_large");}
        if let Some(v2)=governed(&req){
            let selected=state.read().ok().and_then(|s|s.eligible.iter().copied().find(|r|r.ip==ip));
            let origin=req.extensions().get::<ConnectInfo<SocketAddr>>().and_then(|p|match p.0.ip(){std::net::IpAddr::V4(v4)=>Some(v4),std::net::IpAddr::V6(v6)=>v6.to_ipv4_mapped()});
            if !selected.zip(origin).is_some_and(|(r,p)|allowed(r,p)){
                return if v2{err(StatusCode::UNAUTHORIZED,"unauthorized")}else{err(StatusCode::FORBIDDEN,"peer_not_allowed")}
            }
            if routes_path(&req){
                 if !app.authorized(req.headers()){return err(StatusCode::UNAUTHORIZED,"unauthorized")}
                 let s=state.read().unwrap_or_else(|e|e.into_inner());
                 let addresses=s.eligible.iter().filter(|r|r.kind!=Kind::Local&&s.active.contains(&r.ip)).map(|r|r.ip.to_string()).collect::<Vec<_>>();
                 return respond(StatusCode::OK,json!({"service":"big-main","port":port,"addresses":addresses}))
            }
        }
        next.run(req).await
    })
 }
}
pub(crate) async fn serve(app:Shared,router:Router,tls:RustlsConfig,port:u16,fixture_local_only:bool)->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    let state=LiveSet::default();
    let mut listeners:HashMap<Ipv4Addr,Listener>=HashMap::new();
    let mut first=true;
    loop{
       let scan=if fixture_local_only{Ok(vec![LOCAL])}else{inventory().await};
       match scan{
          Ok(routes)=>{
             {
                let mut s=state.write().unwrap_or_else(|e|e.into_inner());
                s.eligible=routes.clone();
             }
             let wanted=routes.iter().map(|r|r.ip).collect::<HashSet<_>>();
             listeners.retain(|ip,l|{
               if !wanted.contains(ip)||l.task.is_finished(){l.handle.graceful_shutdown(Some(Duration::ZERO));false}else{true}
             });
             for r in routes{
                if listeners.contains_key(&r.ip){continue}
                let tcp=match std::net::TcpListener::bind(SocketAddrV4::new(r.ip,port)){
                  Ok(t)=>t,Err(e) if first&&r.kind==Kind::Local=>return Err(e.into()),Err(_)=>continue,
                };
                tcp.set_nonblocking(true)?;
                let h=Handle::new();
                let svc=router.clone().layer(from_fn(guard(app.clone(),state.clone(),r.ip,port)));
                let mut server=axum_server::from_tcp_rustls(tcp,tls.clone())?.handle(h.clone())
                    .map(|a|a.handshake_timeout(Duration::from_secs(5)).acceptor(SocketCap(Arc::new(tokio::sync::Semaphore::new(24)))));
                server.http_builder().http1().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(Duration::from_secs(5)).max_buf_size(8192).keep_alive(false);
                server.http_builder().http2().max_header_list_size(4096).max_concurrent_streams(24);
                let task=tokio::spawn(async move{let _=server.serve(svc.into_make_service_with_connect_info::<SocketAddr>()).await;});
                listeners.insert(r.ip,Listener{handle:h,task});
             }
             let mut s=state.write().unwrap_or_else(|e|e.into_inner());
             s.active=listeners.keys().copied().collect();
          }
          Err(e) if first=>return Err(e),Err(_)=>{}
       }
       first=false;tokio::time::sleep(Duration::from_secs(20)).await;
    }
}
#[cfg(test)]
mod test{
 use super::*;
 #[test]fn exact_adapters_and_peers(){
    fn ip(s:&str)->Ipv4Addr{s.parse().unwrap()}
    let r=eligible(json!([
      {"ip":"192.168.203.100","bits":24,"kind":"lan"},
      {"ip":"192.168.254.4","bits":8,"kind":"lan"},
      {"ip":"1.1.1.1","bits":24,"kind":"lan"},
      {"ip":"10.250.201.1","bits":32,"kind":"overlay"},
      {"ip":"10.251.201.1","bits":24,"kind":"overlay"},
      {"ip":"100.127.249.75","bits":32,"kind":"tail"},
      {"ip":"100.3.249.75","bits":24,"kind":"tail"},
      {"ip":"172.31.209.2","bits":24,"kind":"generic_wintun"},
      {"ip":"192.168.203.100","bits":16,"kind":"lan"}
    ])).unwrap();
    assert_eq!(r.len(),4);
    for (r,yes,no) in [(r[0],"127.0.0.1","127.0.0.2"),(r[1],"192.168.203.24","192.168.202.24"),(r[2],"10.250.201.2","10.250.202.2"),(r[3],"100.64.0.1","100.128.0.1")]{assert!(allowed(r,ip(yes)));assert!(!allowed(r,ip(no)));}
 }
}
