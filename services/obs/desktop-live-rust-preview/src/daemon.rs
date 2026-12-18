use super::*;
use std::{io::Write,process::{Child,Command,Stdio},thread,os::windows::process::CommandExt,time::{Instant,SystemTime,UNIX_EPOCH}};
const NO_WINDOW:u32=0x08000000;
fn profile_join(profile:&Path, tail:&Path)->io::Result<PathBuf>{
 if !profile.is_absolute() || !matches!(profile.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
     || profile.components().any(|c|matches!(c,std::path::Component::ParentDir))
     || !tail.components().all(|c|matches!(c,std::path::Component::Normal(_))){
     return Err(bad("require a local Windows profile and a normal relative path"));
 }
 Ok(profile.join(tail))
}
fn profile_path(tail:&str)->Res<PathBuf>{
 let profile=PathBuf::from(env::var_os("USERPROFILE").ok_or_else(||bad("Windows profile unavailable"))?);
 let path=profile_join(&profile,Path::new(tail))?;
 exact_dir(&profile)?;
 Ok(path)
}
#[cfg(test)]
#[test]
fn live_paths_follow_local_profile(){
 let p=Path::new(r"E:\Account Profiles\Other");
 let leaf=Path::new(r"AI\obs-dual-capture\desktop-live\producer.cjs");
 assert_eq!(profile_join(p,leaf).unwrap(),PathBuf::from(r"E:\Account Profiles\Other\AI\obs-dual-capture\desktop-live\producer.cjs"));
 for base in [r"C:account",r"\\untrusted\share",r"C:\inside\..\elsewhere"]{assert!(profile_join(Path::new(base),leaf).is_err());}
 assert!(profile_join(p,Path::new(r"..\other")).is_err());
}
const LIVE_CFG:&str=include_str!("../../desktop-live/mediamtx.yml");
const STAGE_MARKER:&str="SYNTHETIC-DESKTOP-LIVE-ONLY";
fn clock()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
fn nap(ms:u64){thread::sleep(Duration::from_millis(ms))}
fn exact_vendor(p:&Path)->Res<()>{
 let m=fs::symlink_metadata(p)?;
 if !m.is_file()||m.file_attributes()&REPARSE!=0||normalized(&p.canonicalize()?)!=normalized(p){return Err(bad("invalid relay binary").into())}
 Ok(())
}
fn media_config(a:u16,b:u16)->String{
 LIVE_CFG.replace("127.0.0.1:19563",&format!("127.0.0.1:{a}")).replace("127.0.0.1:48988",&format!("127.0.0.1:{b}"))
}
fn region(path:&Path,root:&Path)->Res<()>{
 if path.parent()!=Some(root)||normalized(&root.canonicalize()?)!=normalized(root){
   return Err(bad("output directory escaped exact scope").into())
 }
 exact_dir(root)?;Ok(())
}
fn write_absent(path:&Path,root:&Path,text:&str)->Res<()>{
 region(path,root)?;
 let mut f=fs::OpenOptions::new().create_new(true).write(true).custom_flags(0x0020_0000).open(path)?;
 f.write_all(text.as_bytes())?;f.flush()?;Ok(())
}
fn atomic(path:&Path,root:&Path,text:&str)->Res<()>{
 region(path,root)?;
 let _=exact_read(path,128*1024)?;
 let tmp=root.join(format!(".{}-{}-{}.next",path.file_name().unwrap().to_string_lossy(),std::process::id(),clock()));
 write_absent(&tmp,root,text)?;
 let r=fs::rename(&tmp,path);
 if r.is_err(){let _=fs::remove_file(&tmp);}r?;Ok(())
}
fn forget(path:&Path,root:&Path,expected:&str)->Res<()>{
 region(path,root)?;
 if exact_read(path,16384)?.as_deref()!=Some(expected){return Err(bad("refusing to delete changed owned state").into())}
 fs::remove_file(path)?;Ok(())
}
struct FixtureLock{path:PathBuf,_handle:fs::File}
impl Drop for FixtureLock{fn drop(&mut self){let _=fs::remove_file(&self.path);}}

#[repr(C)]
#[derive(Default)]
struct JobLimits{
 low_user:i64,high_user:i64,flags:u32,min_ws:usize,max_ws:usize,
 process_limit:u32, affinity:usize, priority:u32,sched:u32,
}
#[repr(C)]
#[derive(Default)]
struct JobExtended{basic:JobLimits,io:[u64;6],process_mem:usize,job_mem:usize,peak_process:usize,peak_job:usize}
#[link(name="kernel32")]
unsafe extern "system"{
 fn CreateJobObjectW(attributes:*const std::ffi::c_void,name:*const u16)->*mut std::ffi::c_void;
 fn SetInformationJobObject(job:*mut std::ffi::c_void,kind:i32,info:*const std::ffi::c_void,length:u32)->i32;
 fn AssignProcessToJobObject(job:*mut std::ffi::c_void,process:*mut std::ffi::c_void)->i32;
 fn CloseHandle(handle:*mut std::ffi::c_void)->i32;
}
struct RelayJob(*mut std::ffi::c_void);
impl Drop for RelayJob{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
impl RelayJob{
 fn protect(child:&Child)->Res<Self>{
   use std::os::windows::io::AsRawHandle;
   let j=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
   if j.is_null(){return Err(io::Error::last_os_error().into())}
   let safe=RelayJob(j);
   let mut limits=JobExtended::default();limits.basic.flags=0x0000_2000;
   if unsafe{SetInformationJobObject(j,9,(&limits as *const JobExtended).cast(),std::mem::size_of::<JobExtended>() as u32)}==0{
      return Err(io::Error::last_os_error().into())
   }
   if unsafe{AssignProcessToJobObject(j,child.as_raw_handle())}==0{return Err(io::Error::last_os_error().into())}
   Ok(safe)
 }
}

struct Relay{job:Option<RelayJob>,child:Option<Child>, exe:PathBuf, ports:[u16;2], confirmed:bool}
impl Relay{
 fn new(exe:PathBuf,ports:[u16;2])->Self{Self{job:None,child:None,exe,ports,confirmed:false}}
 fn stop(&mut self){
    self.confirmed=false;
    if let Some(mut c)=self.child.take(){let _=c.kill();let _=c.wait();}self.job=None;
 }
 fn dial(port:u16)->bool{
  TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],port)),Duration::from_millis(500)).is_ok()
 }
 fn checked_ports(&self,pid:u32)->Res<bool>{
  let mut command=Command::new(r"C:\Windows\System32\netstat.exe");
  let mut p=command.args(["-ano"]).creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
  let mut r=p.stdout.take().ok_or_else(||bad("could not obtain netstat stdout"))?;
  let thread=thread::spawn(move||{let mut b=Vec::new();r.by_ref().take(1024*1024+1).read_to_end(&mut b).map(|_|b)});
  let until=Instant::now()+Duration::from_millis(5500);
  loop{match p.try_wait()?{
   Some(s) if s.success()=>break,
   Some(_)=>return Err(bad("netstat exited").into()),
   None if Instant::now()>=until=>{let _=p.kill();let _=p.wait();return Err(bad("netstat owner check timed out").into())},
   None=>nap(30),
  }}
  let b=thread.join().map_err(|_|bad("netstat reader failed"))??;if b.len()>1024*1024{return Err(bad("netstat exceeded output bound").into())}
  let text=String::from_utf8_lossy(&b);let owner=pid.to_string();
  let allowed=self.ports.map(|x|format!("127.0.0.1:{x}"));
  let mut found=[false,false];
  for l in text.lines(){
   let fields:Vec<_>=l.split_whitespace().collect();
   if fields.last().copied()!=Some(owner.as_str()){continue}
   if fields.len()<5||fields[0]!="TCP"{return Ok(false)}
   let Some(i)=allowed.iter().position(|x|x==fields[1])else{return Ok(false)};
   if fields[3]=="LISTENING"{found[i]=true;}
  }
  Ok(found.into_iter().all(|x|x))
 }
 fn ensure(&mut self,there:&Path)->Res<()>{
  if let Some(c)=self.child.as_mut(){
   if c.try_wait()?.is_none()&&self.confirmed{return Ok(())}
   self.stop()
  }
  if self.ports.into_iter().any(Self::dial){return Err(bad("relay port already occupied").into())}
  exact_vendor(&self.exe)?;
  let config=there.join("mediamtx.yml");
  let expected=media_config(self.ports[0],self.ports[1]);
  if exact_read(&config,2048)?.is_none(){write_absent(&config,there,&expected)?;}
  if exact_read(&config,2048)?.as_deref()!=Some(expected.as_str()){return Err(bad("relay config drift").into())}
  let logs=there.join("relay.log");
  if let Ok(m)=fs::symlink_metadata(&logs){
   if !m.is_file()||m.file_attributes()&REPARSE!=0||normalized(&logs.canonicalize()?)!=normalized(&logs){return Err(bad("relay log redirected").into())}
   if m.len()>5*1024*1024{
    let prev=there.join("relay.previous.log");
    if let Ok(m)=fs::symlink_metadata(&prev){if !m.is_file()||m.file_attributes()&REPARSE!=0||normalized(&prev.canonicalize()?)!=normalized(&prev){return Err(bad("relay backup redirected").into())}}
    fs::rename(&logs,prev)?;
   }
  }
  let logs=fs::OpenOptions::new().create(true).append(true).custom_flags(0x0020_0000).open(logs)?;
  let mut cmd=Command::new(&self.exe);
  for (k,_) in env::vars_os(){if k.to_string_lossy().to_ascii_uppercase().starts_with("MTX_"){cmd.env_remove(k);}}
  self.child=Some(cmd.arg(config).current_dir(there).creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(logs.try_clone()?).stderr(logs).spawn()?);
    match RelayJob::protect(self.child.as_ref().unwrap()){
   Ok(j)=>self.job=Some(j),
   Err(e)=>{self.stop();return Err(e)}
  }
  let result=(||->Res<()>{
   for _ in 0..22{
    let c=self.child.as_mut().unwrap();
    if c.try_wait()?.is_some(){return Err(bad("owned relay process exited").into())}
    let pid=c.id();
    if self.ports.into_iter().all(Self::dial)&&self.checked_ports(pid)?{return Ok(())}
    nap(150);
   }
   Err(bad("both loopback listeners not verified").into())
  })();
  if result.is_err(){self.stop()}else{self.confirmed=true}
  result
 }
}
impl Drop for Relay{fn drop(&mut self){self.stop();}}
struct Scope{there:PathBuf,profile:PathBuf,hold:PathBuf,relay:Relay,addr:SocketAddr,password:String,rtmp:String}
impl Scope{
 fn fixture(there:&Path,args:&[String])->Res<Self>{
   let there=fixture_dir(there)?;
   if exact_read(&there.join(STAGE_MARKER),80)?.as_deref()!=Some("synthetic only\n"){return Err(bad("missing fixture write marker").into())}
   let a=args[0].parse::<u16>()?;let b=args[1].parse::<u16>()?;let c=args[2].parse::<u16>()?;
   if [a,b,c].iter().any(|p|!(31000..=47000).contains(p))||a==b||b==c||c==a{return Err(bad("fixture must use distinct isolated loopback ports").into())}
   let profile=exact_dir(&there.join("profile"))?;
   Ok(Self{hold:there.clone(),there,profile,relay:Relay::new(profile_path(r"AI\obs-dual-capture\camera-live\mediamtx.exe")?,[b,c]),addr:SocketAddr::from(([127,0,0,1],a)),password:"synthetic-password".into(),rtmp:format!("rtmp://127.0.0.1:{b}/desktop")})
 }
 // Builds the normal production adapters, but no production mutation is reachable
 // from this build's public entry point. Enabling it is a separate reviewed release.
 #[allow(dead_code)]
 fn production()->Res<Self>{
   let there=exact_dir(&profile_path(r"AI\obs-dual-capture\desktop-live")?)?;
   let profile=exact_dir(&profile_path(r"AI\obs-dual-capture\Desktop\config\obs-studio\basic\profiles\Desktop")?)?;
   let hold=exact_dir(&profile_path(r"AI\big-service-console\data")?)?;
   let cfg=read_json(&profile_path(r"AI\obs-dual-capture\Desktop\config\obs-studio\plugin_config\obs-websocket\config.json")?)?;
   if cfg["server_port"]!=28615||cfg["auth_required"]!=true{return Err(bad("unexpected managed OBS configuration").into())}
   let password=cfg["server_password"].as_str().filter(|s|!s.is_empty()).ok_or_else(||bad("OBS authentication missing"))?.to_owned();
   Ok(Self{there,profile,hold,relay:Relay::new(profile_path(r"AI\obs-dual-capture\camera-live\mediamtx.exe")?,[19563,48988]),addr:OBS_ADDR.parse()?,password,rtmp:SERVER.into()})
 }
 fn want(&self)->Res<bool>{
  Ok(exact_read(&self.there.join("enabled.flag"),128)?.is_some()&&exact_read(&self.hold.join("obs-desktop.hold"),1024)?.is_none())
 }
 fn service(&self)->Value{json!({"streamServiceType":"rtmp_custom","streamServiceSettings":{"server":self.rtmp,"key":"","use_auth":false}})}
 fn owns(&self,v:&Value)->bool{v["streamServiceType"]=="rtmp_custom"&&v["streamServiceSettings"]["server"]==self.rtmp&&v["streamServiceSettings"]["key"].as_str().unwrap_or_default().is_empty()}
 fn marker_text(&self)->String{json!({"version":1,"profile":PROFILE_BYTES}).to_string()}
}
fn busy(v:&Value)->bool{v["outputActive"]==true||v["outputReconnecting"]==true}
fn mutate(x:&mut Obs,t:&str,data:Option<Value>,s:&Scope)->Res<Value>{
 match (t,data.as_ref()){
   ("StartStream"|"StopStream",None)=>{},
   ("SetStreamServiceSettings",Some(v)) if *v==s.service()||*v==restore_request()=>{},
   _=>return Err(bad("OBS mutation outside approved desktop stream subset").into()),
 }
 x.request(t,data)
}
fn restore_request()->Value{json!({"streamServiceType":"rtmp_common","streamServiceSettings":{"_desktop_live_restore":null}})}
fn matches_marker(text:&str)->bool{serde_json::from_str::<Value>(text).is_ok_and(|x|marker(&x))}
struct Daemon{scope:Scope,obs:Option<Obs>,state:Option<String>,last_at:u64}
impl Daemon{
 fn new(scope:Scope)->Self{Self{scope,obs:None,state:None,last_at:0}}
 fn transport(&mut self)->Res<Obs>{
    if let Some(w)=self.obs.take(){return Ok(w)}
    let uri=format!("ws://{}",self.scope.addr);
    // The desktop recorder can rotate its authenticated loopback credential
    // on restart. Read only the pinned WebSocket config for a new connection.
    if self.scope.addr.port()==28615 && self.scope.addr.ip().is_loopback() && self.scope.rtmp==SERVER{
      let cfg=read_json(&profile_path(r"AI\obs-dual-capture\Desktop\config\obs-studio\plugin_config\obs-websocket\config.json")?)?;
      if cfg["server_enabled"]!=true||cfg["server_port"]!=28615||cfg["auth_required"]!=true{
        return Err(bad("desktop OBS authentication is not ready").into());
      }
      let password=cfg["server_password"].as_str().filter(|v|!v.is_empty()).ok_or_else(||bad("OBS authentication missing"))?;
      return Obs::connect(self.scope.addr,&uri,password);
    }
    Obs::connect(self.scope.addr,&uri,&self.scope.password)
 }
 fn put_status(&mut self,state:&str)->Res<()>{
  let n=clock();
  if self.state.as_deref()==Some(state)&&n.saturating_sub(self.last_at)<5800{return Ok(())}
  let report=json!({"at":n,"active":state=="streaming","reason":state,"state":state,"mode":"native-x264-2400","url":(state=="streaming").then_some("/desktop/")});
  atomic(&self.scope.there.join("status.json"),&self.scope.there,&report.to_string())?;
  self.state=Some(state.into());self.last_at=n;Ok(())
 }
 fn rollback(s:&mut Scope,obs:&mut Obs)->Res<()>{
  let owner=s.there.join("owner.json");
  let Some(m)=exact_read(&owner,4096)?else{return Ok(())};
  if !matches_marker(&m){return Err(bad("ambiguous stream owner; leave current application untouched").into())}
  let setting=obs.get("GetStreamServiceSettings")?;
  let o=obs.get("GetStreamStatus")?;
  if !s.owns(&setting)&&!blank(&setting){return Err(bad("stream service no longer owned").into())}
  // Refuse before sending any stream command if the current encoder was changed.
  let enc=s.profile.join("streamEncoder.json");
  let e=exact_read(&enc,4096)?;
  if e.as_deref().is_some_and(|x|x!=PROFILE_BYTES){return Err(bad("owned encoder settings were changed").into())}
  if s.owns(&setting)&&busy(&o){
    mutate(obs,"StopStream",None,s)?;
    let mut stopped=false;
    for _ in 0..30{
      if !busy(&obs.get("GetStreamStatus")?){stopped=true;break}
      nap(130);
    }
    if !stopped{return Err(bad("stream stop unconfirmed").into())}
  }
  if s.owns(&setting){mutate(obs,"SetStreamServiceSettings",Some(restore_request()),s)?;}
  if !blank(&obs.get("GetStreamServiceSettings")?){return Err(bad("could not restore blank desktop stream profile").into())}
  let disk="{\n    \"settings\": {},\n    \"type\": \"rtmp_common\"\n}";
  let srv=s.profile.join("service.json");
  atomic(&srv,&s.profile,disk)?;
  let backup=s.profile.join("service.json.bak");
  if let Some(raw)=exact_read(&backup,30000)?{if let Ok(j)=serde_json::from_str::<Value>(&raw){
    if s.owns(&json!({"streamServiceType":j["type"],"streamServiceSettings":j["settings"]})){atomic(&backup,&s.profile,disk)?;}
  }}
  if let Some(v)=e{forget(&enc,&s.profile,&v)?;}
  forget(&owner,&s.there,&m)?;Ok(())
 }
 fn do_tick(s:&mut Scope,x:&mut Obs,wants:bool,m:Option<String>)->Res<&'static str>{
   if m.as_deref().is_some_and(|v|!matches_marker(v)){return Err(bad("existing owner marker is invalid").into())}
   let rec=x.get("GetRecordStatus")?;
   if !wants||rec["outputActive"]!=true{
    if m.is_some(){Self::rollback(s,x)?;}
    s.relay.stop();
    return Ok(if wants{"awaiting-recording"}else{"disabled"})
   }
   let settings=x.get("GetStreamServiceSettings")?;
   let out=x.get("GetStreamStatus")?;
   if !(blank(&settings)||m.is_some()&&s.owns(&settings))||busy(&out)&&!(m.is_some()&&s.owns(&settings)){
      s.relay.stop();return Ok("occupied")
   }
   if !s.want()?{return Ok("")}
   let enc=s.profile.join("streamEncoder.json");
   let e=exact_read(&enc,4096)?;
   if e.as_deref().is_some_and(|a|m.is_none()||a!=PROFILE_BYTES){s.relay.stop();return Ok("encoder-conflict")}
   s.relay.ensure(&s.there)?;
   if !s.want()?{s.relay.stop();return Ok("")}
   let owner=s.there.join("owner.json");
   if m.is_none(){write_absent(&owner,&s.there,&s.marker_text())?;}
   if e.is_none(){write_absent(&enc,&s.profile,PROFILE_BYTES)?;}
   // Recheck both local ownership and the current remote settings at the last
   // possible point; never adopt a changed third-party stream.
   let observed=exact_read(&owner,4096)?;
   if !observed.as_deref().is_some_and(matches_marker)||exact_read(&enc,4096)?.as_deref()!=Some(PROFILE_BYTES){return Err(bad("desktop ownership changed").into())}
   let newer=x.get("GetStreamServiceSettings")?;
   let recent=x.get("GetStreamStatus")?;
   if !s.want()?||!blank(&newer)&&!s.owns(&newer)||busy(&recent)&&!s.owns(&newer){return Err(bad("live OBS changed before application").into())}
   if !s.owns(&newer){mutate(x,"SetStreamServiceSettings",Some(s.service()),s)?;}
   if !s.owns(&x.get("GetStreamServiceSettings")?){return Err(bad("managed desktop destination unverified").into())}
   if !busy(&recent){mutate(x,"StartStream",None,s)?;}
   let v=x.get("GetStreamStatus")?;
   Ok(if v["outputActive"]==true&&v["outputReconnecting"]!=true&&v["outputBytes"].as_u64().unwrap_or(0)>0{"streaming"}else{"starting"})
 }
 fn tick(&mut self)->Res<()>{
  let wants=self.scope.want()?;
  let m=exact_read(&self.scope.there.join("owner.json"),4096)?;
  if !wants&&m.is_none(){self.scope.relay.stop();return self.put_status("disabled")}
  let run=(||->Res<&'static str>{
   let mut x=self.transport()?;
   let res=Self::do_tick(&mut self.scope,&mut x,wants,m);
   if res.is_ok(){self.obs=Some(x);}
   res
  })();
  match run{
   Ok("")=>Ok(()),
   Ok(state)=>self.put_status(state),
   Err(_)=>self.put_status("unavailable"),
  }
 }
 fn eof(&mut self)->Res<()>{
  if exact_read(&self.scope.there.join("owner.json"),4096)?.is_some(){
   let mut x=self.transport()?;
   Self::rollback(&mut self.scope,&mut x)?;
   let _=x.inner.close(None);
  }
  self.scope.relay.stop();self.put_status("disabled")
 }
 pub fn synthetic(dir:&Path,args:&[String])->Res<Value>{
   let scope=Scope::fixture(dir,args)?;
   let lease=scope.there.join("rust-producer.lock");
   region(&lease,&scope.there)?;
   let handle=fs::OpenOptions::new().create_new(true).write(true).share_mode(4).custom_flags(0x0020_0000).open(&lease)?;
   let _guard=FixtureLock{path:lease,_handle:handle};
   let mut d=Self::new(scope);
   let mut ticks=0;let until=Instant::now()+Duration::from_secs(32);
   while Instant::now()<until{
    if exact_read(&d.scope.there.join("stop-test.flag"),128)?.is_some(){break}
    d.tick()?;ticks+=1;
    nap(250);
   }
   d.eof()?;
   Ok(json!({"fixture":true,"ticks":ticks,"safeShutdown":true}))
 }
}
pub fn fixture_daemon(p:&Path,args:&[String])->Res<Value>{Daemon::synthetic(p,args)}

const AUTH_MARKER:&str="native-cutover-approved.flag";
const SLOT_STOP:&str="native-daemon-stop.flag";

#[link(name="advapi32")]
unsafe extern "system"{
 fn OpenProcessToken(process:*mut std::ffi::c_void,access:u32,token:*mut *mut std::ffi::c_void)->i32;
 fn GetTokenInformation(token:*mut std::ffi::c_void,class:i32,info:*mut std::ffi::c_void,size:u32,used:*mut u32)->i32;
 fn ConvertSidToStringSidW(sid:*mut std::ffi::c_void,text:*mut *mut u16)->i32;
}
#[link(name="kernel32")]
unsafe extern "system"{
 fn GetCurrentProcess()->*mut std::ffi::c_void;
 fn LocalFree(value:*mut std::ffi::c_void)->*mut std::ffi::c_void;
}
struct IdentityToken(*mut std::ffi::c_void);
impl Drop for IdentityToken{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
fn runtime_identity()->Res<()>{
 const USER:&str="S-1-5-21-111111111-222222222-333333333-1001";
 let mut raw=std::ptr::null_mut();
 if unsafe{OpenProcessToken(GetCurrentProcess(),8,&mut raw)}==0{return Err(io::Error::last_os_error().into())}
 let token=IdentityToken(raw);let mut n=0u32;
 unsafe{GetTokenInformation(token.0,1,std::ptr::null_mut(),0,&mut n);}
 if !(16..=4096).contains(&n){return Err(bad("unexpected Windows token size").into())}
 let mut u=vec![0usize;(n as usize).div_ceil(std::mem::size_of::<usize>())];
 if unsafe{GetTokenInformation(token.0,1,u.as_mut_ptr().cast(),n,&mut n)}==0{return Err(io::Error::last_os_error().into())}
 let mut text=std::ptr::null_mut();
 if unsafe{ConvertSidToStringSidW(u[0] as *mut _,&mut text)}==0{return Err(io::Error::last_os_error().into())}
 let len=(0..128).find(|i|unsafe{*text.add(*i)}==0);
 let actual=len.map(|i|unsafe{String::from_utf16_lossy(std::slice::from_raw_parts(text,i))});
 unsafe{LocalFree(text.cast());}
 if actual.as_deref()!=Some(USER){return Err(bad("runtime user is not original desktop producer user").into())}
 let mut e=0u32;let mut size=0u32;
 if unsafe{GetTokenInformation(token.0,20,(&mut e as *mut u32).cast(),4,&mut size)}==0{return Err(io::Error::last_os_error().into())}
 if e!=0{return Err(bad("runtime producer requires the existing limited task token").into())}
 Ok(())
}
fn restart_guard(first:bool,p:&Value)->bool{
 if first{return p["safeDormantHandoff"]==true;}
 p["legacyProducerAbsent"]==true&&p["relayPortsFree"]==true&&p["confirmedRelayConfig"]==true&&
  (p["blankProfile"]==true&&p["cleanOwnership"]==true&&p["live"]==false ||
   p["ownedService"]==true&&p["ownedRecoveryMarker"]==true)
}

fn slot()->Res<PathBuf>{
 runtime_identity()?;
 let expected_owned=profile_path(r"AppData\Local\WatchingDotRecorderRuntime\DesktopLiveProducer\desktop-live.exe")?; let expected=expected_owned.as_path();
 if normalized(&env::current_exe()?.canonicalize()?)!=normalized(expected){return Err(bad("runtime launch path is not the installed slot").into())}
 let parent=expected.parent().ok_or_else(||bad("invalid runtime path"))?;
 exact_dir(parent)
}
fn legacy_absent()->Res<bool>{
 // The check is only for the exact old recorder script's Node process. Results
 // are boolean; no command lines leave the machine. No process is signalled.
 let script=r#"$ErrorActionPreference = 'Stop'; $pattern='(?i)'+[regex]::Escape(($env:WD_EXPECTED_LEGACY_PRODUCER -replace '\\','/') )+'[" ]+\s*daemon(?:\s|$)'; if (Get-CimInstance Win32_Process -Filter "Name='node.exe'" | Where-Object { ($_.CommandLine -replace '\\','/') -match $pattern }){exit 10}else{exit 0}"#;
 let mut p=Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
    .env("WD_EXPECTED_LEGACY_PRODUCER",profile_path(r"AI\obs-dual-capture\desktop-live\producer.cjs")?).args(["-NoProfile","-NonInteractive","-WindowStyle","Hidden","-Command",script])
    .creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
 let end=Instant::now()+Duration::from_secs(5);
 loop{
  if let Some(r)=p.try_wait()?{
    return match r.code(){Some(0)=>Ok(true),Some(10)=>Ok(false),_=>Err(bad("could not verify old producer process").into())}
  }
  if Instant::now()>=end{let _=p.kill();let _=p.wait();return Err(bad("old producer ownership check timed out").into())}
  nap(50);
 }
}
fn preflight_inner()->Res<Value>{
 let s=Scope::production()?;
 let mut obs=Obs::connect(s.addr,WS,&s.password)?;
 let record=obs.get("GetRecordStatus")?;
 let replay=obs.get("GetReplayBufferStatus")?;
 let settings=obs.get("GetStreamServiceSettings")?;
 let stream=obs.get("GetStreamStatus")?;
 let _=obs.inner.close(None);
 let owner=exact_read(&s.there.join("owner.json"),4096)?;
 let encoder=exact_read(&s.profile.join("streamEncoder.json"),4096)?;
 let config=exact_read(&s.there.join("mediamtx.yml"),2048)?;
 let legacy=legacy_absent()?;
 let blocked_ports=s.relay.ports.into_iter().map(Relay::dial).any(|b|b);
 let wanted=s.want()?;
 let desktop_stream=s.owns(&settings);
 let blank_profile=blank(&settings);
 let clean_owner=owner.is_none()&&encoder.is_none();
 Ok(json!({
  "observeOnly":true,"authenticated":true,"recording":record["outputActive"]==true,
  "replayReady":replay["outputActive"]==true,"live":busy(&stream),
  "liveHadData":stream["outputBytes"].as_u64().unwrap_or(0)>0,"ownedService":desktop_stream,
  "blankProfile":blank_profile,"cleanOwnership":clean_owner,"ownedRecoveryMarker":owner.as_deref().is_some_and(matches_marker)&&encoder.as_deref()==Some(PROFILE_BYTES),"legacyProducerAbsent":legacy,"relayPortsFree":!blocked_ports,
  "enabled":wanted,"confirmedRelayConfig":config.as_deref()==Some(LIVE_CFG),
  "safeDormantHandoff":record["outputActive"]==true&&replay["outputActive"]==true&&!busy(&stream)&&blank_profile&&clean_owner&&legacy&&!blocked_ports&&!wanted&&config.as_deref()==Some(LIVE_CFG)
 }))
}
pub fn production_preflight()->Res<Value>{
 slot()?;
 preflight_inner()
}
pub fn production_daemon()->Res<Value>{
 let place=slot()?;
 if exact_read(&place.join(AUTH_MARKER),128)?.as_deref()!=Some("approved desktop live cutover\n"){
   return Err(bad("desktop live production authorization flag is absent").into())
 }
 if exact_read(&place.join(SLOT_STOP),128)?.is_some(){return Err(bad("desktop live runtime stop is still set").into())}
 let p=preflight_inner()?;
 let lineage=place.join("native-managed.marker");
 let raw=exact_read(&lineage,128)?;
 if raw.as_deref().is_some_and(|x|x!="desktop-native-owner-v1\n"){return Err(bad("managed lineage changed").into())}
 let first=raw.is_none();
 if !restart_guard(first,&p){return Err(bad("desk stream is not in an independently verified dormant handoff or owned recovery").into())}
 let scope=Scope::production()?;
 let lease=place.join("desktop-live-native.lock");
 region(&lease,&place)?;
 let _=exact_read(&lease,128)?;
 let _guard=fs::OpenOptions::new().create(true).read(true).write(true).truncate(false).share_mode(0).custom_flags(0x0020_0000).open(&lease)?;
 if first{write_absent(&lineage,&place,"desktop-native-owner-v1\n")?;}
 let mut d=Daemon::new(scope);
 loop{
  if exact_read(&place.join(SLOT_STOP),128)?.is_some(){break;}
  d.tick()?;
  for _ in 0..30{
    if exact_read(&place.join(SLOT_STOP),128)?.is_some(){break;}
    nap(100)
  }
 }
 d.eof()?;
 Ok(json!({"safeShutdown":true}))
}
