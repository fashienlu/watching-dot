use std::{io::{BufReader,Write},net::{SocketAddr,TcpStream},path::Path,sync::Arc,time::Duration};
use rustls::{ClientConfig,ClientConnection,RootCertStore,StreamOwned,DigitallySignedStruct,SignatureScheme,client::danger::{ServerCertVerifier,ServerCertVerified,HandshakeSignatureValid},pki_types::{CertificateDer,ServerName,UnixTime}};
use sha2::{Digest,Sha256};

#[derive(Debug)]struct Pin([u8;32]);
impl ServerCertVerifier for Pin{
 fn verify_server_cert(&self,cert:&CertificateDer<'_>,_:&[CertificateDer<'_>],_:&ServerName<'_>,_:&[u8],_:UnixTime)->Result<ServerCertVerified,rustls::Error>{
   if Sha256::digest(cert.as_ref()).as_slice()==self.0{Ok(ServerCertVerified::assertion())}else{Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))}
 }
 fn verify_tls12_signature(&self,m:&[u8],c:&CertificateDer<'_>,d:&DigitallySignedStruct)->Result<HandshakeSignatureValid,rustls::Error>{
   rustls::crypto::verify_tls12_signature(m,c,d,&rustls::crypto::ring::default_provider().signature_verification_algorithms)
 }
 fn verify_tls13_signature(&self,m:&[u8],c:&CertificateDer<'_>,d:&DigitallySignedStruct)->Result<HandshakeSignatureValid,rustls::Error>{
   rustls::crypto::verify_tls13_signature(m,c,d,&rustls::crypto::ring::default_provider().signature_verification_algorithms)
 }
 fn supported_verify_schemes(&self)->Vec<SignatureScheme>{rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()}
}
fn connect(port:u16)->Option<TcpStream>{
 let s=TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],port)),Duration::from_millis(900)).ok()?;
 s.set_read_timeout(Some(Duration::from_millis(1300))).ok()?;
 s.set_write_timeout(Some(Duration::from_millis(1000))).ok()?;
 Some(s)
}
fn status_line(mut io:impl std::io::Read+Write)->Option<u16>{
 io.write_all(b"HEAD / HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
 io.flush().ok()?;
 let mut buf=[0u8;96];let mut r=BufReader::new(io);
 for i in 0..buf.len(){
   r.read_exact(&mut buf[i..i+1]).ok()?;
   if buf[i]==b'\n'{
      let s=std::str::from_utf8(&buf[..i]).ok()?;
      let mut p=s.split_whitespace();
      if !matches!(p.next()?, "HTTP/1.0"|"HTTP/1.1"){return None}
      return p.next()?.parse::<u16>().ok().filter(|n|(100..600).contains(n));
   }
 }
 None
}
use std::io::Read;
use rustls::pki_types::pem::PemObject;
fn probe(root:&Path,id:&str,port:u16)->Option<u16>{
 let socket=connect(port)?;
 let user=root.parent()?.parent()?;
 let local=user.join("AppData/Local");
 if id=="relay"{return status_line(socket).filter(|_|connect(19363).is_some())}
 let cfg=if id=="receiver"{
    let expected=CertificateDer::from_pem_file(local.join("MixFlip.Notices/keys/big.cert.pem")).ok()?;
    let pin=Sha256::digest(expected.as_ref()).into();
    ClientConfig::builder().dangerous().with_custom_certificate_verifier(Arc::new(Pin(pin))).with_no_client_auth()
 }else{
    let ca=CertificateDer::from_pem_file(local.join("BigWebDAV/Big-WebDAV-CA.crt")).ok()?;
    let mut roots=RootCertStore::empty();roots.add(ca).ok()?;
    ClientConfig::builder().with_root_certificates(roots).with_no_client_auth()
 };
 let conn=ClientConnection::new(Arc::new(cfg),ServerName::try_from("127.0.0.1").ok()?).ok()?;
 status_line(StreamOwned::new(conn,socket))
}
pub async fn protocol(root:&Path,id:&str,port:u16)->Option<bool>{
 let root=root.to_owned();let id=id.to_owned();
 tokio::task::spawn_blocking(move||probe(&root,&id,port).map(|code|match id.as_str(){
     "webdav-c"|"webdav-d"=>code==401,"receiver"=>matches!(code,200|401|404),"relay"=>(200..500).contains(&code),_=>false
 })).await.ok().flatten()
}

pub async fn notifier_live(root:&Path)->Option<String>{
 const LIVE:&str=r"LOCAL_PATH_REQUIRED";
 let name=root.to_str()?;
 if !name.strip_prefix(r"\\?\").unwrap_or(name).eq_ignore_ascii_case(LIVE){return None}
 static CACHE:tokio::sync::Mutex<Option<(std::time::Instant,Option<String>)>>=tokio::sync::Mutex::const_new(None);
 let mut cache=CACHE.lock().await;
 if let Some((at,value))=cache.as_ref().filter(|(at,_)|at.elapsed()<Duration::from_secs(15)){
    let _=at;return value.clone()
 }
 let current=tokio::task::spawn_blocking(||{
  use base64::Engine;
  use std::os::windows::process::CommandExt;
  use std::io::Read;
  use std::process::{Command,Stdio};
  const PS:&str=r"LOCAL_PATH_REQUIRED";
  let code=include_str!("notifier_read_only.ps1").encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
  let encoded=base64::engine::general_purpose::STANDARD.encode(code);
  let mut child=Command::new(PS).creation_flags(0x0800_0000)
   .args(["-NoLogo","-NoProfile","-NonInteractive","-EncodedCommand",&encoded])
   .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
  let expires=std::time::Instant::now()+Duration::from_secs(5);
  loop{
    if let Ok(Some(s))=child.try_wait(){if !s.success(){return None}break}
    if std::time::Instant::now()>=expires{let _=child.kill();let _=child.wait();return None}
    std::thread::sleep(Duration::from_millis(45));
  }
  let mut text=String::new(); child.stdout.take()?.take(96).read_to_string(&mut text).ok()?;
  match text.trim(){"held"|"blocked"|"absent"|"connected"|"unverified"|"obs_unavailable"|"disconnected"|"unconfirmed"|"mismatch"=>Some(text.trim().to_owned()),_=>None}
 }).await.ok().flatten();
 *cache=Some((std::time::Instant::now(),current.clone()));
 current
}

pub fn notifier_state(root:&Path)->Option<String>{
 let p=root.join("rust-backend/windows-queue/notifier-health.json");
 use std::os::windows::fs::MetadataExt;
 let m=std::fs::symlink_metadata(&p).ok()?;
 if !m.is_file()||m.len()>2048||m.file_attributes()&0x400!=0{return None}
 let data:serde_json::Value=serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
 let at=data["at"].as_u64()?;
 let now=super::now();
 if at>now||now.saturating_sub(at)>45000{return None}
 Some(data["state"].as_str()?.to_owned())
}
