//! Fail-closed public distribution ingress configuration. No default remote peer.
use std::{net::{IpAddr, Ipv4Addr},path::Path};
#[derive(Default,Debug,PartialEq,Eq)]
pub struct PublicIngress { local:Option<Ipv4Addr>, peer:Option<Ipv4Addr> }
fn private(ip:Ipv4Addr)->bool {matches!(ip.octets(),[10,_,_,_]|[172,16..=31,_,_]|[192,168,_,_]|[100,64..=127,_,_])}
fn strict(value:&str)->Option<Ipv4Addr> {let ip=value.parse::<Ipv4Addr>().ok()?;(private(ip)&&ip.to_string()==value).then_some(ip)}
impl PublicIngress {
 pub fn parse(text:&str,is_local:impl Fn(Ipv4Addr)->bool)->Option<Self>{
   if text.len()>512 || text.chars().any(|c| c.is_control() && c!='\n'&&c!='\r'){return None}
   let(mut local,mut peer)=(None,None);
   for line in text.lines() {
      if line.is_empty(){continue}
      let (key,value)=line.split_once('=')?;
      let ip=strict(value)?;
      match key {"local" if local.is_none()&&is_local(ip)=>local=Some(ip),"peer" if peer.is_none()=>peer=Some(ip),_=>return None}
   }
   match (local,peer){(None,None)=>Some(Self::default()),(Some(l),Some(p)) if l!=p=>Some(Self{local:Some(l),peer:Some(p)}),_=>None}
 }
 pub fn load(path:&Path)->Option<Self>{
   let metadata=std::fs::symlink_metadata(path).ok()?;
   if !metadata.is_file()||metadata.file_type().is_symlink()||metadata.len()>512{return None}
   #[cfg(windows)] { use std::os::windows::fs::MetadataExt;if metadata.file_attributes() & 0x400 !=0{return None} }
   let text=std::fs::read_to_string(path).ok()?;
   Self::parse(&text,|ip|std::net::UdpSocket::bind((ip,0)).is_ok())
 }
 pub fn listen(&self)->Ipv4Addr {self.local.unwrap_or(Ipv4Addr::LOCALHOST)}
 /// Verify Host exactly; never accept arbitrary aliases or public DNS names.
 pub fn authority(&self,authority:&str,port:u16)->bool {
   let Some((host,p))=authority.rsplit_once(':') else{return false};
   p==port.to_string() && (host=="127.0.0.1"||host.eq_ignore_ascii_case("localhost")||self.local.is_some_and(|i|i.to_string()==host))
 }
 /// Exact enrolled source, no whole private subnet trust. IPv6 not enabled.
 pub fn network_source(&self,ip:IpAddr)->bool {
   let ip=match ip {IpAddr::V4(v)=>v, IpAddr::V6(v)=>match v.to_ipv4_mapped(){Some(v)=>v,None=>return false}};
   ip==Ipv4Addr::LOCALHOST || self.peer==Some(ip) || self.local==Some(ip)
 }
 /// Mobile proof must come from the explicitly enrolled peer, never from local browser.
 pub fn enrolled_source(&self,ip:IpAddr)->bool {
   match ip {IpAddr::V4(v)=>self.peer==Some(v),IpAddr::V6(v)=>v.to_ipv4_mapped().is_some_and(|p|self.peer==Some(p))}
 }
}
#[cfg(test)] mod tests {
 use super::*;
 fn local(i:Ipv4Addr)->bool{i=="100.100.20.1".parse::<Ipv4Addr>().unwrap()}
 fn fixture()->PublicIngress{PublicIngress::parse("local=100.100.20.1\npeer=100.100.20.2\n",local).unwrap()}
 fn addr(i:&str)->IpAddr{i.parse().unwrap()}
 #[test] fn default_never_listens_remotely(){let x=PublicIngress::default();assert_eq!(x.listen(),Ipv4Addr::LOCALHOST);assert!(x.authority("localhost:19446",19446));assert!(x.network_source(addr("127.0.0.1")));assert!(!x.network_source(addr("100.100.20.2")));assert!(!x.enrolled_source(addr("127.0.0.1")));}
 #[test] fn exact_config_not_subnet(){let x=fixture();assert_eq!(x.listen(),"100.100.20.1".parse::<Ipv4Addr>().unwrap());assert!(x.authority("100.100.20.1:19446",19446));assert!(!x.authority("100.100.20.2:19446",19446));assert!(x.network_source(addr("100.100.20.2")));assert!(!x.network_source(addr("100.100.20.3")));assert!(x.enrolled_source(addr("::ffff:100.100.20.2")));assert!(!x.enrolled_source(addr("100.100.20.1")));assert!(!x.enrolled_source(addr("127.0.0.1")));assert!(!x.enrolled_source(addr("::1")));}
 #[test] fn invalid_config_refused(){for text in ["local=100.100.20.1", "peer=100.100.20.2", "local=100.100.20.1\npeer=100.100.20.1", "local=100.100.20.9\npeer=100.100.20.2", "local=100.100.20.1\npeer=8.8.8.8", "local=100.100.20.1\npeer=127.0.0.1", "local=100.100.20.1\npeer=100.100.020.2", "local=100.100.20.1\npeer=100.100.20.2\npeer=100.100.20.3", "local=100.100.20.1\npeer=100.100.20.2\nunknown=true", "local =100.100.20.1\npeer=100.100.20.2", "local=100.100.20.1\npeer=100.100.20.2\0"]{assert!(PublicIngress::parse(text,local).is_none(),"{text:?}")}}
 #[test]fn malformed_authorities_refused(){let x=fixture();for a in ["100.100.20.1","100.100.20.1:19447","100.100.20.1:019446","100.100.20.1:19446/path","localhost:19446@evil.invalid","evil.invalid:19446","0.0.0.0:19446","::1:19446"]{assert!(!x.authority(a,19446),"{a}")}}
}
