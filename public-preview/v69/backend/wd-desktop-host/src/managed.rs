use std::{env,fs,io::{BufRead,BufReader,Write},net::{TcpListener,TcpStream},path::PathBuf,process::{Child,ChildStdin,Command,Stdio},sync::mpsc,time::{Duration,Instant},thread};
use serde_json::Value;
pub struct Owned{child:Child,input:Option<ChildStdin>,reader:mpsc::Receiver<String>,pub local_port:u16,pub external_port:u16,external_ip:std::net::Ipv4Addr,pub production:bool,pub web:bool,owner_cap:String}
impl Owned {
 pub fn start()->Result<Self,&'static str>{
  let dir=env::current_exe().map_err(|_|"backend config unavailable")?.parent().ok_or("backend config unavailable")?.to_owned();
  let data=PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("public installation data unavailable")?).join("WatchingDotPublic");
  let cfg:Value=serde_json::from_slice(&fs::read(data.join("data/desktop-backend.json")).map_err(|_|"backend config unavailable")?).map_err(|_|"backend config invalid")?;
  let param=|k:&str|->Result<PathBuf,&'static str>{let raw=cfg[k].as_str().ok_or("backend config invalid")?;let p=PathBuf::from(raw);if !p.is_absolute(){return Err("backend path must be absolute")}p.canonicalize().map_err(|_|"backend path unavailable")};
  let exe=dir.join("watching-dot.exe").canonicalize().map_err(|_|"public backend executable unavailable")?;
  let root=data.canonicalize().map_err(|_|"public installation unavailable")?;
  let cert=param("cert")?;let key=param("key")?;
  if !cert.starts_with(root.join("data"))||!key.starts_with(root.join("data")){return Err("certificate/key must remain in public installation data")};
  let production=cfg["mode"]=="production";if !production&&cfg["mode"]!="fixture"{return Err("backend mode invalid")}
  let (external_port,local_port,serve_port)=if production{(28446,28447,28450)}else{(29446,29447,29450)};
  let ingress_path=root.join("data/public-ingress.txt");
  let ingress=match fs::symlink_metadata(&ingress_path){
   Ok(_)=>super::public_ingress::PublicIngress::load(&ingress_path).ok_or("public ingress configuration invalid")?,
   Err(e) if e.kind()==std::io::ErrorKind::NotFound=>super::public_ingress::PublicIngress::default(),Err(_)=>return Err("public ingress configuration unavailable"),
  };
  let external_ip=if production{ingress.listen()}else{std::net::Ipv4Addr::LOCALHOST};
  // Reserve only our public external and owned desktop listeners. No Serve listener is used.
  let holds=[(external_ip,external_port),(std::net::Ipv4Addr::LOCALHOST,local_port)].into_iter().map(TcpListener::bind).collect::<std::io::Result<Vec<_>>>().map_err(|_|"public backend listener occupied; existing process unchanged")?;
  let mut cmd=Command::new(exe);
  cmd.arg(&root).arg(cert).arg(key).current_dir(&root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
  if production {cmd.arg("--production").arg("--desktop-managed");}
  else {cmd.arg(param("auth")?).args(["--fixture-operations","--fixture-trusted-access","--with-messaging","--flutter-home","--desktop-managed"]);if let Some(owner)=cfg["fixtureOwner"].as_str(){cmd.env("WD_SERVE_LOGIN",owner);}}
  if !production && cfg["directFixture"].as_bool()==Some(true){cmd.arg("--direct-fixture");}
  drop(holds);
  let mut child=cmd.spawn().map_err(|_|"backend startup failed")?;
  let input=child.stdin.take().ok_or("backend command pipe unavailable")?;
  let stdout=child.stdout.take().ok_or("backend event pipe unavailable")?;
  let(tx,reader)=mpsc::channel();thread::spawn(move||for line in BufReader::new(stdout).lines().map_while(Result::ok){if line.starts_with("WD_MANAGED ")&&tx.send(line).is_err(){break}});
  let mut self_=Self{child,input:Some(input),reader,local_port,external_port,external_ip,production,web:true,owner_cap:String::new()};
  let start=Instant::now();
  loop {
   if self_.child.try_wait().map_err(|_|"backend status unavailable")?.is_some(){return Err("backend exited during startup")}
   if TcpStream::connect(("127.0.0.1",local_port)).is_ok(){break}
   if start.elapsed()>Duration::from_secs(8){return Err("backend startup timeout")}
   thread::sleep(Duration::from_millis(100));
  }
  let owner=self_.reader.recv_timeout(Duration::from_secs(3)).map_err(|_|"backend owner handshake timeout")?;
  let secret=owner.strip_prefix("WD_MANAGED owner:").filter(|s|s.len()==43&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))).ok_or("backend owner handshake invalid")?;
  self_.owner_cap=secret.to_owned();self_.set_web(true)?;
  Ok(self_)
 }
 pub fn owner_cap(&self)->&str{&self.owner_cap}
 pub fn pid(&self)->u32{self.child.id()}
 pub fn endpoint(&self)->String{format!("https://127.0.0.1:{}",self.local_port)}
 pub fn console(&self)->String{format!("https://{}:{}/wd",self.external_ip,self.external_port)}
 pub fn direct(&mut self,job:&Value)->Result<Value,&'static str>{
  if self.production{return Err("direct disabled")}
  let line=job.to_string();
  let seq=job["seq"].as_str().ok_or("invalid sequence")?;
  // The certificate is public DER. Bound both hops even for an owned producer.
  if line.len()>3800 || seq.len()!=32 || !seq.bytes().all(|c|c.is_ascii_hexdigit()){return Err("invalid job")}
  let stdin=self.input.as_mut().ok_or("backend pipe closed")?;
  writeln!(stdin,"direct:{line}").and_then(|_|stdin.flush()).map_err(|_|"send failed")?;
  let reply=self.reader.recv_timeout(Duration::from_secs(3)).map_err(|_|"lease timeout")?;
  let body=reply.strip_prefix("WD_MANAGED direct:").filter(|s|s.len()<=2048).ok_or("invalid lease frame")?;
  let ack:Value=serde_json::from_str(body).map_err(|_|"invalid lease reply")?;
  if ack["seq"].as_str()!=Some(seq)||ack["ok"]!=true{return Err("lease denied")}
  Ok(ack)
 }
 pub fn set_web(&mut self,on:bool)->Result<(),&'static str>{
  if self.child.try_wait().map_err(|_|"backend status unavailable")?.is_some(){return Err("backend exited")}
  let cmd=if on{"web:on"}else{"web:off"};
  let stdin=self.input.as_mut().ok_or("backend command pipe closed")?;
  writeln!(stdin,"{cmd}").and_then(|_|stdin.flush()).map_err(|_|"backend command failed")?;
  if self.reader.recv_timeout(Duration::from_secs(3)).map_err(|_|"backend response timeout")?!=format!("WD_MANAGED {cmd}"){return Err("backend acknowledgement invalid")}
  self.web=on;Ok(())
 }
}
impl Drop for Owned{
 fn drop(&mut self){
  if let Some(mut input)=self.input.take(){let _=writeln!(input,"exit");let _=input.flush();drop(input)}
  let start=Instant::now();
  loop{match self.child.try_wait(){Ok(Some(_))=>return,Ok(None) if start.elapsed()<Duration::from_secs(3)=>thread::sleep(Duration::from_millis(75)),_=>break}}
  // Only the process object returned by our own spawn, never a process lookup or tree kill.
  let _=self.child.kill();let _=self.child.wait();
 }
}
