use super::*;
use std::{process::{Command,Stdio,Child},os::windows::process::CommandExt,thread,time::Instant,io::Write};
const NO_WINDOW:u32=0x08000000;
const FIVE:u64=5*1024*1024*1024;
const REAL_OUTPUT_PREFIX:&str=r"d:\obs_replay\managed\.recorder-staging\";
const BRIDGE_STAMP:&str="SYNTHETIC-DESKTOP-WORKER-ONLY";
fn occupancy(scope:&Path)->Res<()>{
 if read(&scope.join(BRIDGE_STAMP),80)?.as_deref()!=Some("synthetic only\n"){
   return Err(bad("desktop worker fixture marker missing").into())
 }
 Ok(())
}
fn number(path:&Path)->Res<u64>{
 let x=read(path,80)?.ok_or_else(||bad("missing synthetic capacity"))?;
 x.trim().parse().map_err(|_|bad("invalid synthetic capacity").into())
}
fn make(root:&Path,name:&str,text:&str)->Res<()>{
 let path=root.join(name);
 if path.parent()!=Some(root)||norm(&root.canonicalize()?)!=norm(root){return Err(bad("fixture state path escaped").into())}
 let mut f=fs::OpenOptions::new().create_new(true).write(true).custom_flags(0x00200000).open(&path)?;
 f.write_all(text.as_bytes())?;f.flush()?;Ok(())
}
fn clock()->i64{super::now()}
enum Lease{Held,Cancel}
fn handling(root:&Path)->Res<Lease>{
 if matches_flag(&root.join("stop-worker.flag"))?||matches_flag(&root.join("paused.flag"))?||matches_flag(&root.join("obs-desktop.hold"))?{return Ok(Lease::Cancel)}
 Ok(Lease::Held)
}
fn cancelled(root:&Path)->Res<bool>{Ok(matches!(handling(root)?,Lease::Cancel))}
pub(crate) fn write_fixture(root:&Path,name:&str,v:Value)->Res<()>{
 let dest=root.join(name);let _=read(&dest,16384)?;
 let tmp=format!(".desktop-worker-{name}-{}-{}.next",std::process::id(),clock());
 make(root,&tmp,&v.to_string())?;
 let a=root.join(tmp);let mv=fs::rename(&a,dest);
 if mv.is_err(){let _=fs::remove_file(&a);}mv?;Ok(())
}
#[link(name="kernel32")]
unsafe extern "system"{
 fn GetDiskFreeSpaceExW(dir:*const u16,available:*mut u64,total:*mut u64,free:*mut u64)->i32;
}
fn free_disk(p:&Path)->Res<u64>{
 use std::os::windows::ffi::OsStrExt;
 let p=dir(p)?;
 let name:Vec<_>=p.as_os_str().encode_wide().chain(Some(0)).collect();
 let mut avail=0u64;
 if unsafe{GetDiskFreeSpaceExW(name.as_ptr(),&mut avail,std::ptr::null_mut(),std::ptr::null_mut())}==0{return Err(io::Error::last_os_error().into())}
 Ok(avail)
}
fn command(exe:&Path,args:&[String],cwd:&Path)->Res<Child>{
 let m=fs::symlink_metadata(exe)?;
 if !m.is_file()||m.file_attributes()&REPARSE!=0||norm(exe)!=norm(&exe.canonicalize()?){return Err(bad("retention candidate is not exact configured file").into())}
 Ok(Command::new(exe).args(args).current_dir(cwd).creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?)
}
pub(crate) enum Pressure{
 Fixture{worker:PathBuf,retention:PathBuf,added:u64,calls:u32},
 #[allow(dead_code)] Production,
}
impl Pressure{
 fn staged(worker:&Path,rt:&Path)->Res<Self>{
  let placed=dir(rt)?;
  let test=dir(&profile_path(r"AI\obs-dual-capture\retention-rust-preview\build-tmp")?)?;
  if placed.parent()!=Some(&test)||!placed.file_name().and_then(|x|x.to_str()).is_some_and(|x|x.starts_with("retention-fixture-desktop-worker-")){
     return Err(bad("worker pressure case not in protected retention fixture root").into())
  }
  if read(&placed.join("SYNTHETIC-RECORDINGS-ONLY"),128)?.as_deref()!=Some("synthetic Desktop worker\n"){return Err(bad("retention fixture consent marker absent").into())}
  Ok(Self::Fixture{worker:worker.to_owned(),retention:placed,added:0,calls:0})
 }
 fn available(&self)->Res<u64>{
  match self{
   Self::Fixture{worker,added,..}=>Ok(number(&worker.join("free-bytes.txt"))?.saturating_add(*added)),
   Self::Production=>free_disk(Path::new(r"D:\OBS_Replay\Managed"))
  }
 }
 fn calls(&self)->u32{match self{Self::Fixture{calls,..}=>*calls,Self::Production=>0}}
 fn invoke(&mut self)->Res<bool>{
  let avail=self.available()?;
  if avail>=FIVE{return Ok(false)}
  match self{
   Self::Fixture{worker,retention,added,calls}=>{
    if cancelled(worker)?{return Ok(false)}
    *calls+=1;
    let o=command(&profile_path(r"AI\obs-dual-capture\retention-rust-preview\target\release\watching-dot-retention-preview.exe")?,&[
       "--fixture-guarded-apply".into(),retention.to_string_lossy().into_owned(),avail.to_string(),clock().to_string()
    ],&profile_path(r"AI\obs-dual-capture")?)?.wait_with_output()?;
    if !o.status.success(){return Ok(false)}
    let audit=read(&retention.join("retention.log"),128*1024)?.unwrap_or_default();
    let mut events=std::collections::BTreeSet::new();
    let newly=audit.lines().filter_map(|l|serde_json::from_str::<Value>(l).ok())
      .filter_map(|v|Some((v["deleted"].as_str()?.to_string(),v["bytes"].as_u64()?))).filter(|(n,_)|events.insert(n.clone())).map(|(_,n)|n).fold(0u64,u64::saturating_add);
    *added=newly;
    Ok(true)
   },
   Self::Production=>{
    let candidate=profile_path(r"AppData\Local\WatchingDotRecorderRuntime\RecordingRetention\retention.exe")?;let p=candidate.as_path();
    // No alternate interpreter, file tree, command arguments, or C fallback.
    // Once the shared guarded pass starts, do not forcibly stop it mid-delete.
    let o=command(p,&["--live-apply".into()],&profile_path(r"AI\obs-dual-capture")?)?.wait_with_output()?;
    Ok(o.status.success())
   }
  }
 }
}
pub(crate) struct Reserve{last:Option<i64>,exhausted:bool}
impl Reserve{
 pub(crate) fn new()->Self{Self{last:None,exhausted:false}}
 pub(crate) fn pause(&mut self,mode:&mut Pressure,root:&Path)->Res<bool>{
  if cancelled(root)?{return Ok(false)}
  if mode.available()?>=FIVE{return Ok(true)}
  let n=clock();
  if self.last.is_none_or(|l|n.saturating_sub(l)>=30000){
   self.last=Some(n);
   let _=mode.invoke();
  }
  for i in 0..4{
   if cancelled(root)?{return Ok(false)}
   if mode.available()?>=FIVE{return Ok(true)}
   if i<3{thread::sleep(Duration::from_millis(700))}
  }
  self.exhausted=true;
  Ok(false)
 }
}
fn scope_path(p:&str,_synthetic:bool)->bool{
 let n=p.replace('/',r"\").to_ascii_lowercase();
 let Some(s)=n.strip_prefix(REAL_OUTPUT_PREFIX)else{return false};
 let v:Vec<_>=s.split('\\').collect();v.len()==2&&v[1]=="desktop"&&super::archive::run_name(&v[0].to_ascii_uppercase())
}
pub(crate) struct Recorder{obs:Obs,owned_record:bool,owned_replay:bool,scope:PathBuf,stopped:bool}
impl Recorder{
 pub(crate) fn from_real(obs:Obs,scope:PathBuf)->Self{Self{obs,owned_record:false,owned_replay:false,scope,stopped:false}} pub(crate) fn state(&mut self)->Res<Value>{self.obs.get("GetRecordStatus")}
 fn check_directory(&mut self)->Res<()>{
  let v=self.obs.get("GetRecordDirectory")?;
  if !v["recordDirectory"].as_str().is_some_and(|s|scope_path(s,true)){return Err(bad("OBS has no approved D recording destination; C fallback is forbidden").into())}
  Ok(())
 }
 fn command(&mut self,t:&str)->Res<()>{
  if !["StartRecord","StopRecord","StartReplayBuffer","StopReplayBuffer","SaveReplayBuffer"].contains(&t){return Err(bad("outside Desktop output subset").into())}
  self.obs.request(t,None)?;Ok(())
 }
 fn settle(&mut self,t:&str,desired:bool,must_finish:bool)->Res<bool>{
  for _ in 0..30{
   if !must_finish&&cancelled(&self.scope)?{return Ok(false)}
   if self.obs.get(t)?["outputActive"]==desired{return Ok(true)}
   thread::sleep(Duration::from_millis(220));
  }
  Err(bad("expected OBS output state did not settle").into())
 }
 pub(crate) fn start(&mut self)->Res<bool>{
  self.check_directory()?;
  if cancelled(&self.scope)?{return Ok(false)}
  if self.obs.get("GetRecordStatus")?["outputActive"]==true||self.obs.get("GetReplayBufferStatus")?["outputActive"]==true{
    return Err(bad("unknown active OBS output; not adopted or stopped").into())
  }
  if cancelled(&self.scope)?{return Ok(false)}
  self.command("StartRecord")?;self.owned_record=true;
  if !self.settle("GetRecordStatus",true,false)?{return Ok(false)}
  if cancelled(&self.scope)?{return Ok(false)}
  self.command("StartReplayBuffer")?;self.owned_replay=true;
  self.settle("GetReplayBufferStatus",true,false)
 }
 pub(crate) fn running(&mut self)->Res<bool>{
  if cancelled(&self.scope)?{return Ok(false)}
  if self.obs.get("GetRecordStatus")?["outputActive"]!=true{return Err(bad("recording stopped unexpectedly").into())}
  if self.obs.get("GetReplayBufferStatus")?["outputActive"]!=true{
   self.check_directory()?;
   if cancelled(&self.scope)?{return Ok(false)}
   self.command("StartReplayBuffer")?;self.owned_replay=true;
   if !self.settle("GetReplayBufferStatus",true,false)?{return Ok(false)}
  }
  let flag=self.scope.join("save-replay.flag");
  if matches_flag(&flag)?&&!cancelled(&self.scope)?{
    self.command("SaveReplayBuffer")?;
    if matches_flag(&flag)?{fs::remove_file(flag)?;}
  }
  Ok(true)
 }
 pub(crate) fn finish(&mut self)->Res<Value>{
  let mut replay_ok=true;let mut rec_ok=true;
  if self.owned_replay{
    replay_ok=(||->Res<bool>{if self.obs.get("GetReplayBufferStatus")?["outputActive"]==true{self.command("StopReplayBuffer")?;} self.settle("GetReplayBufferStatus",false,true)})().unwrap_or(false);
  }
  if self.owned_record{
    rec_ok=(||->Res<bool>{if self.obs.get("GetRecordStatus")?["outputActive"]==true{self.command("StopRecord")?;} self.settle("GetRecordStatus",false,true)})().unwrap_or(false);
  }
  self.stopped=rec_ok&&replay_ok;
  let _=self.obs.inner.close(None);
  Ok(json!({"ownedRecord":self.owned_record,"ownedReplay":self.owned_replay,"recordStopped":rec_ok,"replayStopped":replay_ok,"recordingCleanupConfirmed":self.stopped}))
 }
}
pub fn fixture(root:&Path,rt:&Path,port:u16)->Res<Value>{
 if !(31000..47000).contains(&port){return Err(bad("worker must use private isolated test OBS port").into())}
 let root=fixture_dir(root)?;occupancy(&root)?;
 let mut p=Pressure::staged(&root,rt)?;
 let mut reserve=Reserve::new();
 if !reserve.pause(&mut p,&root)?{
  return Ok(json!({"fixture":true,"phase":"before-OBS","cancelled":cancelled(&root)?,"spaceRefused":reserve.exhausted,"retentionCalls":p.calls(),"noCFallback":true}))
 }
 let addr=SocketAddr::from(([127,0,0,1],port));
 let obs=Obs::connect(addr,&format!("ws://{addr}"),"synthetic-password")?;
 let mut r=Recorder{obs,owned_record:false,owned_replay:false,scope:root.clone(),stopped:false};
 let result=(||->Res<&'static str>{
   if !r.start()?{return Ok("cancelled")}
   write_fixture(&root,"worker-status.json",json!({"phase":"active","recording":true,"replay":true}))?;
   let end=Instant::now()+Duration::from_secs(20);
   while Instant::now()<end{
    if !r.running()?{return Ok("cancelled")}
    if !reserve.pause(&mut p,&root)?{return Ok(if reserve.exhausted{"pressure-refused"}else{"cancelled"})}
    thread::sleep(Duration::from_millis(180));
   }
   Ok("fixture-timeout")
 })();
 let cleanup=r.finish()?;
 let phase=result.unwrap_or("refused-or-lost-confirmation");
 write_fixture(&root,"worker-status.json",json!({"phase":phase,"cleanup":cleanup}))?;
 Ok(json!({"fixture":true,"phase":phase,"cleanup":cleanup,"retentionCalls":p.calls(),"noCFallback":true}))
}
pub fn real_pressure_observe()->Res<Value>{
 let p=Pressure::Production;
 Ok(json!({"observeOnly":true,"freeBytes":p.available()?,"belowFive":p.available()?<FIVE,"noCFallback":true,"nativeBridgePresent":profile_path(r"AppData\Local\WatchingDotRecorderRuntime\RecordingRetention\retention.exe")?.is_file()}))
}
