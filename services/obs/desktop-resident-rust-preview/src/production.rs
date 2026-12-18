use super::*;
use std::{process::{Command,Stdio}, thread,time::Instant};
const STORE:&str=r"D:\OBS_Replay\Managed";
#[repr(C)]
#[derive(Default)]
struct Time{year:u16,month:u16,dayofweek:u16,day:u16,hour:u16,min:u16,sec:u16,ms:u16}
#[link(name="kernel32")]
unsafe extern "system" {fn GetSystemTime(t:*mut Time);fn CreateMutexW(a:*const std::ffi::c_void,initial:i32,n:*const u16)->*mut std::ffi::c_void;fn GetLastError()->u32;fn CloseHandle(h:*mut std::ffi::c_void)->i32;}
#[link(name="iphlpapi")]
unsafe extern "system" {fn GetExtendedTcpTable(p:*mut u32,n:*mut u32,order:i32,af:u32,class:u32,reserved:u32)->u32;}
struct Lock(*mut std::ffi::c_void);
impl Drop for Lock{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
fn stamp(sep:&str)->String{let mut t=Time::default();unsafe{GetSystemTime(&mut t)};format!("{:04}-{:02}-{:02}T{:02}{sep}{:02}{sep}{:02}{sep}{:03}Z",t.year,t.month,t.day,t.hour,t.min,t.sec,t.ms)}
fn listeners()->Res<Vec<u32>>{
 let mut owners=vec![];
 for (af,stride,port,pid) in [(2,6,2,5),(23,14,5,13)]{
  let mut n=0;let _=unsafe{GetExtendedTcpTable(std::ptr::null_mut(),&mut n,0,af,3,0)};
  if !(4..=2000000).contains(&n){return Err(bad("invalid TCP table size").into())}
  let mut buf=vec![0u32;(n as usize+3)/4+1024];n=(buf.len()*4) as u32;
  if unsafe{GetExtendedTcpTable(buf.as_mut_ptr(),&mut n,0,af,3,0)}!=0{return Err(bad("could not inspect Desktop OBS socket ownership").into())}
  let rows=*buf.first().unwrap() as usize;if rows>(n as usize/4-1)/stride{return Err(bad("invalid TCP listener table").into())}
  owners.extend(buf[1..1+rows*stride].chunks_exact(stride).filter(|r|u16::from_be(r[port] as u16)==28615).map(|r|r[pid]));
 }
 owners.sort_unstable();owners.dedup();Ok(owners)
}
pub fn observe_owners()->Res<Value>{Ok(json!({"owners":listeners()?}))}
pub fn observe_contract()->Res<Value>{
 let root=dir(&profile_path(r"AI\obs-dual-capture")?)?;
 let cfg=data(&root.join(r"Desktop\config\obs-studio\plugin_config\obs-websocket\config.json"))?;
 if cfg["server_enabled"]!=true||cfg["server_port"]!=28615||cfg["auth_required"]!=true{return Err(bad("OBS authentication settings changed").into())}
 let password=cfg["server_password"].as_str().filter(|s|!s.is_empty()).ok_or_else(||bad("OBS authentication unavailable"))?;
 let mut obs=Obs::connect(ADDR.parse()?,WS,password)?;
 let v=obs.request("GetVersion",None)?;
 let s=obs.request("GetVideoSettings",None)?;
 let sc=obs.request("GetSceneList",None)?;
 let sn=sc["currentProgramSceneName"].as_str().ok_or_else(||bad("No active profile scene"))?;
 let items=obs.request("GetSceneItemList",Some(json!({"sceneName":sn})))?;
 let list=items["sceneItems"].as_array().ok_or_else(||bad("No scene items"))?;
 let enabled=["Dot Desktop DXGI Main","Dot Desktop DXGI Side","Dot PC sound","Dot PC microphone"].map(|n|list.iter().any(|x|x["sourceName"]==n&&x["sceneItemEnabled"]==true));
 let supported=v["availableRequests"].as_array().is_some_and(|a|a.iter().any(|x|x=="SetRecordDirectory"));
 let mut ready=vec![];
 for n in ["Dot Desktop DXGI Main","Dot Desktop DXGI Side"]{
   let item=list.iter().find(|x|x["sourceName"]==n).and_then(|x|x["sceneItemId"].as_i64()).ok_or_else(||bad("Desktop transform identity not available"))?;
   let t=obs.request("GetSceneItemTransform",Some(json!({"sceneName":sn,"sceneItemId":item})))?;
   ready.push(t["sceneItemTransform"]["sourceWidth"].as_f64().is_some_and(|x|x>0.0)&&t["sceneItemTransform"]["sourceHeight"].as_f64().is_some_and(|x|x>0.0));
 }
 let ini=read(&root.join(r"Desktop\config\obs-studio\basic\profiles\Desktop\basic.ini"),512*1024)?.ok_or_else(||bad("Desktop profile preflight missing"))?;
 let trial=Path::new(r"D:\OBS_Replay\Managed\.recorder-staging\2099-01-01T00-00-00-000Z\Desktop");
 let patched=configured_profile(&ini,trial)?;
 Ok(json!({"video":s,"enabledFour":enabled,"captureSourcesReady":ready,"setRecordDirectorySupported":supported,"productionProfilePatchPreflight":patched.matches("D:/OBS_Replay/Managed/.recorder-staging/2099").count()==3}))
}
fn configured_profile(ini:&str,destination:&Path)->Res<String>{
 let path=destination.to_string_lossy().replace('\\',"/");
 if !path.starts_with("D:/OBS_Replay/Managed/.recorder-staging/")||path.contains(['\r','\n']){return Err(bad("invalid Desktop D profile path").into())}
 let mut section="";let mut matched=[0,0,0];let mut lines=vec![];
 for raw in ini.lines(){
  let l=raw.trim();
  if l.starts_with('[')&&l.ends_with(']'){section=l;}
  let key=l.split_once('=').map(|(k,_)|k.trim());
  let slot=match (section,key){("[AdvOut]",Some("RecFilePath"))=>Some(0),("[AdvOut]",Some("FFFilePath"))=>Some(1),("[SimpleOutput]",Some("FilePath"))=>Some(2),_=>None};
  if let Some(i)=slot{matched[i]+=1;lines.push(format!("{}={path}",key.unwrap()));}else{lines.push(raw.to_owned());}
 }
 if matched!=[1,1,1]{return Err(bad("Desktop profile paths missing or ambiguous").into())}
 Ok(lines.join("\r\n")+"\r\n")
}
fn prepare_profile(root:&Path,destination:&Path)->Res<()>{
 use std::io::Write;
 let base=dir(&root.join(r"Desktop\config\obs-studio\basic\profiles\Desktop"))?;
 let ini=base.join("basic.ini");
 let old=read(&ini,512*1024)?.ok_or_else(||bad("Desktop profile file missing"))?;
 let new=configured_profile(&old,destination)?;
 let tmp=base.join(format!(".wd-rust-profile-{}.next",std::process::id()));
 let mut h=fs::OpenOptions::new().write(true).create_new(true).custom_flags(0x00200000).open(&tmp)?;
 h.write_all(new.as_bytes())?;h.sync_all()?;drop(h);
 let result=fs::rename(&tmp,&ini);
 if result.is_err(){let _=fs::remove_file(&tmp);}
 result?;Ok(())
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn d_profile_patch_limits_only_paths(){
  let ini="[AdvOut]\nRecType=Standard\nRecFilePath=old\nFFFilePath=old\nRecRB=true\n[SimpleOutput]\nFilePath=old\nRecRB=false\n[Hotkeys]\nReplayBuffer=retained";
  let folder=Path::new(r"D:\OBS_Replay\Managed\.recorder-staging\2026-12-14T15-17-00-000Z\Desktop");
  let out=configured_profile(ini,folder).unwrap();assert_eq!(out.matches("D:/OBS_Replay").count(),3);assert!(out.contains("RecRB=true")&&out.contains("ReplayBuffer=retained"));
  assert!(configured_profile(ini,Path::new(r"C:\Windows")).is_err());
  assert!(configured_profile(&ini.replace("RecFilePath=old","RecFilePath=old\nRecFilePath=conflict"),folder).is_err());
 }
}
fn hold(root:&Path)->Res<bool>{Ok(matches_flag(&root.join("paused.flag"))?||matches_flag(&&profile_path(r"AI\big-service-console\data")?.join("obs-desktop.hold"))?)}
fn status(root:&Path,state:&str,rec:Option<&Value>)->Res<()>{
 let mut j=json!({"state":state,"ts":stamp(":"),"recordStorage":"D","runtime":"rust"});
 let ts=stamp(":");j["ts"]=format!("{}.{}",&ts[..19],&ts[20..]).into();
 if let Some(v)=rec{j["seconds"]=(v["outputDuration"].as_u64().unwrap_or(0)/1000).into();j["bytes"]=v["outputBytes"].clone();j["replay"]=true.into();}
 worker::write_fixture(root,"status-Desktop.json",j)
}
fn notify(){use std::os::windows::process::CommandExt;let _=Command::new(r"C:\Windows\System32\schtasks.exe").args(["/Run","/TN","Big Desktop OBS Notifier GUI"]).creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();}
fn run_inner(gate:&mut &str)->Res<Value>{
 *gate="pinned-runtime";
 let runtime=profile_path(r"AppData\Local\WatchingDotRecorderRuntime\DesktopResident\desktop-resident.exe")?; let p=env::current_exe()?;if norm(&p)!=norm(&runtime)||norm(&p.canonicalize()?)!=norm(&runtime){return Err(bad("production entrypoint requires pinned Desktop Runtime").into())}
 *gate="single-session-owner";
 let name:Vec<u16>="Local\\WatchingDotDesktopResidentRust".encode_utf16().chain(Some(0)).collect();
 let raw=unsafe{CreateMutexW(std::ptr::null(),0,name.as_ptr())};let last=unsafe{GetLastError()};if raw.is_null(){return Err(io::Error::last_os_error().into())}let _guard=Lock(raw);if last==183{return Err(bad("Desktop Rust instance already owns this session").into())}
 *gate="strict-production-directories";
 let root=dir(&profile_path(r"AI\obs-dual-capture")?)?;let _=dir(&profile_path(r"AI\big-service-console\data")?)?;let store=dir(Path::new(STORE))?;
 *gate="legacy-split-marker";
 if !matches_flag(&root.join("owned-Desktop.flag"))?{return Err(bad("Desktop split ownership marker missing").into())}
 let exe_path=profile_path(r"AI\obs-dual-capture\Desktop\bin\64bit\obs64.exe")?;let exe=exe_path.as_path();
 *gate="vendor-symlink-metadata";
 let m=fs::symlink_metadata(exe)?;
 if !m.is_file()||m.file_attributes()&REPARSE!=0{return Err(bad("managed OBS file attributes changed").into())}
 *gate="vendor-canonical-path";
 if norm(&exe.canonicalize()?)!=norm(exe){return Err(bad("managed OBS canonical image changed").into())}
 let cfg_path=root.join(r"Desktop\config\obs-studio\plugin_config\obs-websocket\config.json");
 *gate="saved-websocket-config-read";
 let time=Instant::now()+Duration::from_secs(5);
 let cfg=loop{
  match data(&cfg_path) {
   Ok(v)=>break v,
   Err(e) if Instant::now()>=time=>return Err(e),
   Err(_)=>thread::sleep(Duration::from_millis(180)),
  }
 };
 *gate="saved-websocket-config-policy";
 if cfg["server_enabled"]!=true||cfg["server_port"]!=28615||cfg["auth_required"]!=true{return Err(bad("OBS authentication settings changed").into())}
 *gate="saved-websocket-credential-present";
 let password=cfg["server_password"].as_str().filter(|s|!s.is_empty()).ok_or_else(||bad("OBS authentication unavailable"))?;
 let mut pressure=worker::Pressure::Production;let mut reserve=worker::Reserve::new();
 let mut archive=archive::Archiver::new();
 loop{
  *gate="desktop-hold-state";
  if hold(&root)?{status(&root,"paused",None)?;thread::sleep(Duration::from_millis(3500));continue}
  *gate="exclusive-desktop-listener";
  if !listeners()?.is_empty(){return Err(bad("existing OBS listener, will not acquire or start OBS").into())}
  *gate="approved-d-reserve";
  if !reserve.pause(&mut pressure,&root)?{return Err(bad("no approved D volume capacity for OBS").into())}
  *gate="approved-d-staging-folder";
  let stage=dir(&store.join(".recorder-staging"))?;let id=stamp("-");let session=stage.join(&id);
  *gate="create-d-run";
  fs::create_dir(&session)?;let folder=session.join("Desktop");fs::create_dir(&folder)?;dir(&folder)?;
  *gate="commit-d-only-profile";
  prepare_profile(&root,&folder)?;
  *gate="initial-status";
  status(&root,"starting",None)?;
  *gate="start-vendor-in-job";
  let mut child=supervisor_process::JobChild::obs(exe,exe.parent().ok_or_else(||bad("OBS parent missing"))?)?;
  let mut gate="connect";
  let result=(||->Res<()>{
   let deadline=Instant::now()+Duration::from_secs(25);
   let mut obs=loop{
    if hold(&root)?||child.status()?.is_some(){return Err(bad("Desktop OBS startup stopped").into())}
    let owners=listeners()?;
    if owners.iter().any(|&pid|pid!=child.pid){return Err(bad("Desktop OBS socket belongs to another process").into())}
    if !owners.is_empty(){if let Ok(s)=Obs::connect(ADDR.parse()?,WS,password){break s;}}
    if Instant::now()>=deadline{return Err(bad("managed Desktop OBS did not authenticate").into())}
    thread::sleep(Duration::from_millis(350));
   };
   // Vendor WebSocket is reachable before initial rendering and device setup completes.
   thread::sleep(Duration::from_millis(2800));
   gate="video";
   let settings=obs.request("GetVideoSettings",None)?;
   if settings["baseWidth"]!=3840||settings["baseHeight"]!=1080||settings["outputWidth"]!=2880||settings["outputHeight"]!=810||settings["fpsNumerator"].as_i64().zip(settings["fpsDenominator"].as_i64()).is_none_or(|(n,d)|d<=0||n!=30*d){return Err(bad("persisted Desktop OBS settings did not match").into())}
   gate="scene";
   let scene=obs.request("GetSceneList",None)?;
   let name=scene["currentProgramSceneName"].as_str().filter(|s|!s.is_empty()).ok_or_else(||bad("managed Desktop scene unavailable"))?;
   let items=obs.request("GetSceneItemList",Some(json!({"sceneName":name})))?;
   let items=items["sceneItems"].as_array().ok_or_else(||bad("managed Desktop scene items missing"))?;
   for n in ["Dot Desktop DXGI Main","Dot Desktop DXGI Side","Dot PC sound","Dot PC microphone"]{
    if !items.iter().any(|x|x["sourceName"]==n&&x["sceneItemEnabled"]==true){return Err(bad("managed Desktop scene does not contain expected enabled sources").into())}
   }
   gate="capture-readiness";
   for n in ["Dot Desktop DXGI Main","Dot Desktop DXGI Side"]{
     let ident=items.iter().find(|x|x["sourceName"]==n).and_then(|x|x["sceneItemId"].as_i64()).ok_or_else(||bad("Desktop source identity unavailable"))?;
     let timeout=Instant::now()+Duration::from_secs(5);
     loop {
      if hold(&root)?{return Err(bad("Desktop capture suspended at handoff").into())}
      let t=obs.request("GetSceneItemTransform",Some(json!({"sceneName":name,"sceneItemId":ident})))?;
      if t["sceneItemTransform"]["sourceWidth"].as_f64().is_some_and(|x|x>0.0)&&t["sceneItemTransform"]["sourceHeight"].as_f64().is_some_and(|x|x>0.0){break}
      if Instant::now()>=timeout{return Err(bad("Desktop capture source not rendering").into())}
      thread::sleep(Duration::from_millis(250));
     }
   }
   gate="verify-directory";
   let path=obs.get("GetRecordDirectory")?;if !path["recordDirectory"].as_str().is_some_and(|s|norm(Path::new(&s.replace('/',r"\")))==norm(&folder)){return Err(bad("OBS did not accept exact D staging directory").into())}
   gate="record-replay";
   let mut r=worker::Recorder::from_real(obs,root.clone());
   let activity=(||->Res<()>{
    if hold(&root)?||!r.start()?{return Ok(())}
    notify();
    while !hold(&root)?&&r.running()?&&reserve.pause(&mut pressure,&root)?{
      let rec=r.state()?;
      status(&root,"active",Some(&rec))?;
      let _=archive.once(&store,&id,false,now());
      thread::sleep(Duration::from_secs(4));
    }
    Ok(())
   })();
   let recap=r.finish()?;
   if recap["recordingCleanupConfirmed"]!=true{return Err(bad("OBS did not acknowledge closed production outputs").into())}
   thread::sleep(Duration::from_millis(700));let _=archive.once(&store,&id,true,now());
   activity
  })();
  if let Err(e)=&result{
   let ioe=e.downcast_ref::<io::Error>();
   let kind=ioe.map(|i|format!("{:?}",i.kind())).unwrap_or_else(||"Protocol".to_owned());
   let code=ioe.and_then(io::Error::raw_os_error);
   let _=worker::write_fixture(&root,"desktop-resident-last-rust-fault.json",json!({"gate":gate,"errorKind":kind,"win32Code":code,"utc":stamp("-"),"pid":child.pid}));
  }
  child.end_obs_gracefully()?;
  if let Err(e)=result{let _=status(&root,"retrying",None);return Err(e);}
  status(&root,"paused",None)?;
 }
}

fn scrub(gate:&str,problem:&(dyn std::error::Error+'static))->Value{
 let e=problem.downcast_ref::<io::Error>();
 json!({"gate":gate,"kind":e.map(|i|format!("{:?}",i.kind())).unwrap_or_else(||"Protocol".into()),"rawCode":e.and_then(io::Error::raw_os_error),"pid":std::process::id(),"utc":stamp("-")})
}
pub fn run()->Res<Value>{
 let mut gate="entry";
 match run_inner(&mut gate){
  Ok(v)=>Ok(v),
  Err(e)=>{
   if let (Ok(p),Ok(runtime))=(env::current_exe(),profile_path(r"AppData\Local\WatchingDotRecorderRuntime\DesktopResident\desktop-resident.exe")) && norm(&p)==norm(&runtime) && let Some(parent)=runtime.parent(){
     let _=worker::write_fixture(parent,"native-startup-fault.json",scrub(gate,e.as_ref()));
   }
   Err(e)
  }
 }
}
pub fn preflight_canary(path:&Path)->Res<Value>{
 let x=dir(path)?;
 let parent=dir(&profile_path(r"AppData\Local\WatchingDotRecorderRuntime")?)?;
 if x.parent()!=Some(&parent)||!x.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("ResidentDesktopCanary_"))||read(&x.join("READONLY-CANARY"),80)?.as_deref()!=Some("synthetic only\n"){return Err(bad("canary is not in marked sanctioned scratch").into())}
 let mut gate="start";
 let r=(||->Res<Value>{
  gate="identity";
  let exact=env::current_exe()?;
  if norm(&exact)!=norm(&x.join("desktop-resident-shadow.exe")){return Err(bad("canary image wrong").into())}
  let root=dir(&profile_path(r"AI\obs-dual-capture")?)?;
  gate="storage";
  let store=dir(Path::new(STORE))?;let staging=dir(&store.join(".recorder-staging"))?;
  let _permit=fs::OpenOptions::new().access_mode(0x0004).share_mode(7).custom_flags(0x02200000).open(staging)?;
  let cap=worker::real_pressure_observe()?;
  gate="owned-marker";
  if !matches_flag(&root.join("owned-Desktop.flag"))?{return Err(bad("legacy ownership marker missing").into())}
  gate="native-listener";
  let owners=listeners()?;
  if owners.len()!=1{return Err(bad("no unique unchanged legacy listener").into())}
  gate="vendor-exact-image";
  let exe_path=profile_path(r"AI\obs-dual-capture\Desktop\bin\64bit\obs64.exe")?;let exe=exe_path.as_path();let m=fs::symlink_metadata(exe)?;if !m.is_file()||m.file_attributes()&REPARSE!=0||norm(&exe.canonicalize()?)!=norm(exe){return Err(bad("managed OBS image identity not exact").into())}
  gate="profile-authorization";
  let ini=root.join(r"Desktop\config\obs-studio\basic\profiles\Desktop\basic.ini");
  let _profile_access=fs::OpenOptions::new().access_mode(0x0002).share_mode(7).custom_flags(0x00200000).open(ini)?;
  gate="live-read-only";
  let auth=observe_contract()?;
  Ok(json!({"readOnly":true,"nativeListenerOwners":owners,"diskReserve":cap,"profileWriteHandleAcquiredWithoutWriting":true,"canAddDStagingDirectoryWithoutCreatingOne":true,"contract":auth}))
 })();
 let v=match r{Ok(v)=>json!({"ok":true,"result":v}),Err(e)=>json!({"ok":false,"failure":scrub(gate,e.as_ref())})};
 worker::write_fixture(&x,"aggregate.json",v.clone())?;
 Ok(v)
}