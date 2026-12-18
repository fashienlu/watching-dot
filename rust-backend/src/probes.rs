use std::{io::{BufReader,Write},net::{SocketAddr,TcpStream},path::Path,sync::Arc,time::Duration,process::{Command,Stdio},os::windows::process::CommandExt};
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
pub async fn notifier(root:&Path)->Option<bool>{
 let pid=std::fs::read_to_string(root.parent()?.join("obs-dual-capture/desktop-notifier.pid")).ok()?.trim().parse::<u32>().ok().filter(|n|*n>0)?;
 tokio::task::spawn_blocking(move||{
    let system=std::env::var_os("SystemRoot")?;
    let out=Command::new(std::path::PathBuf::from(system).join("System32/netstat.exe")).creation_flags(0x08000000)
       .args(["-ano","-p","tcp"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success(){return None}
    let present=String::from_utf8_lossy(&out.stdout).lines().any(|l|{let v=l.split_whitespace().collect::<Vec<_>>();v.len()==5&&v[0]=="TCP"&&v[2]=="127.0.0.1:28615"&&v[3]=="ESTABLISHED"&&v[4].parse::<u32>().ok()==Some(pid)});
    Some(present)
 }).await.ok().flatten()
}
