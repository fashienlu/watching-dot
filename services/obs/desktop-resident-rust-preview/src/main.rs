#![cfg(windows)]
#![cfg_attr(not(test),windows_subsystem="windows")]
mod worker;
mod production;
mod archive;
mod scene;
mod profile;
mod supervisor_process;
use std::{env,fs,io::{self,Read},path::{Path,PathBuf},os::windows::fs::{MetadataExt,OpenOptionsExt},collections::BTreeMap,net::{SocketAddr,TcpStream},time::{Duration,SystemTime,UNIX_EPOCH}};
use serde_json::{json,Value};
use tungstenite::{Message,WebSocket};
use sha2::{Digest,Sha256};
use base64::Engine;
type Res<T>=Result<T,Box<dyn std::error::Error>>;
fn profile_join(profile:&Path, suffix:&Path)->io::Result<PathBuf>{
 if !profile.is_absolute() || !matches!(profile.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    || profile.components().any(|c|matches!(c,std::path::Component::ParentDir))
    || !suffix.components().all(|c|matches!(c,std::path::Component::Normal(_))){
     return Err(bad("expected local profile and a normal relative path"));
 }
 Ok(profile.join(suffix))
}
fn profile_path(suffix:&str)->Res<PathBuf>{
 let p=PathBuf::from(env::var_os("USERPROFILE").ok_or_else(||bad("Windows profile unavailable"))?);
 let path=profile_join(&p,Path::new(suffix))?;
 dir(&p)?;
 Ok(path)
}
#[cfg(test)]
#[test]
fn paths_follow_current_local_profile(){
 let p=Path::new(r"E:\Account Profiles\Example");
 assert_eq!(profile_join(p,Path::new(r"AI\obs-dual-capture")).unwrap(), PathBuf::from(r"E:\Account Profiles\Example\AI\obs-dual-capture"));
 for bad_profile in [r"C:account",r"\\share\profiles\account",r"C:\profiles\..\account"]{
  assert!(profile_join(Path::new(bad_profile),Path::new("AI")).is_err());
 }
 for bad_child in [r"..\other",r"C:\other",r"\other"]{assert!(profile_join(p,Path::new(bad_child)).is_err());}
}
const ADDR:&str="127.0.0.1:28615";
const WS:&str="ws://127.0.0.1:28615";
const REPARSE:u32=0x400;
fn bad(s:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,s)}
fn norm(p:&Path)->String{let s=p.to_string_lossy();s.strip_prefix(r"\\?\").unwrap_or(&s).to_ascii_lowercase()}
fn dir(p:&Path)->Res<PathBuf>{
 let m=fs::symlink_metadata(p)?;
 if !m.is_dir()||m.file_attributes()&REPARSE!=0||norm(p)!=norm(&p.canonicalize()?){return Err(bad("unexpected recorder path").into())}
 Ok(p.to_owned())
}
fn read(p:&Path,n:usize)->Res<Option<String>>{
 let f=match fs::OpenOptions::new().read(true).share_mode(7).custom_flags(0x00200000).open(p){Ok(x)=>x,Err(e)if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.into())};
 let m=f.metadata()?;
 if !m.is_file()||m.file_attributes()&REPARSE!=0||m.len()>n as u64||norm(p)!=norm(&p.canonicalize()?){return Err(bad("recorder state not a bounded ordinary file").into())}
 let mut text=String::new();f.take(n as u64+1).read_to_string(&mut text)?;
 if text.len()>n{return Err(bad("recorder state exceeded maximum length").into())}
 Ok(Some(text))
}
fn data(p:&Path)->Res<Value>{let v=read(p,65536)?.ok_or_else(||bad("required recorder state absent"))?;Ok(serde_json::from_str(&v)?)}
fn matches_flag(p:&Path)->Res<bool>{
 match fs::symlink_metadata(p){Ok(x) if x.is_file()&&x.file_attributes()&REPARSE==0=>Ok(true),Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(false),_=>Err(bad("ambiguous recorder control flag").into())}
}
fn now()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64}
fn epoch_ms(s:&str)->Option<i64>{
 let b=s.as_bytes();
 if b.len()!=24||b[4]!=b'-'||b[7]!=b'-'||b[10]!=b'T'||b[13]!=b':'||b[16]!=b':'||b[19]!=b'.'||b[23]!=b'Z'{return None}
 let parse=|a:usize,z:usize|->Option<i64>{if !b[a..z].iter().all(u8::is_ascii_digit){return None}std::str::from_utf8(&b[a..z]).ok()?.parse().ok()};
 let (y,m,d,h,mi,sec,ms)=(parse(0,4)?,parse(5,7)?,parse(8,10)?,parse(11,13)?,parse(14,16)?,parse(17,19)?,parse(20,23)?);
 if !(1..=12).contains(&m)||!(1..=31).contains(&d)||h>=24||mi>=60||sec>=60{return None}
 let y=y-if m<=2{1}else{0};let era=y.div_euclid(400);let yoe=y-era*400;let mp=m+if m>2{-3}else{9};
 let doy=(153*mp+2)/5+d-1;let doe=yoe*365+yoe/4-yoe/100+doy;let days=era*146097+doe-719468;
 Some((((days*24+h)*60+mi)*60+sec)*1000+ms)
}
fn deadline(t:i64, abnormal:bool)->i64{t.saturating_add(if abnormal{30000}else{6000})}
const ROLES:[&str;2]=["Desktop","Camera"];
#[derive(Default)]
struct Supervisor{workers:BTreeMap<String,u64>,retries:BTreeMap<String,i64>,id:u64}
impl Supervisor{
 fn step(&mut self,role:Option<&str>,paused:bool,owned:&Value,time:i64)->Vec<Value>{
  let scope:Vec<_>=role.map_or(ROLES.to_vec(),|v|vec![v]);
  let mut actions=vec![];
  if paused{return actions;}
  for r in scope{
    if role.is_none()&&owned[r]==true||self.workers.contains_key(r)||self.retries.get(r).copied().unwrap_or(0)>time{continue}
    self.id+=1;self.workers.insert(r.into(),self.id);
    actions.push(json!({"spawn":r,"token":self.id,"splitTask":role.is_some()}));
  }
  actions
 }
 fn finished(&mut self,r:&str,id:u64,time:i64,abnormal:bool){
   if self.workers.get(r)==Some(&id){self.workers.remove(r);self.retries.insert(r.into(),deadline(time,abnormal));}
 }
}
fn simulate(x:&Value)->Res<Value>{
 let selected=x["selected"].as_str();
 if selected.is_some_and(|x|!ROLES.contains(&x)){return Err(bad("invalid worker role").into())}
 let mut s=Supervisor::default();
 let rows=x["events"].as_array().ok_or_else(||bad("fixture timeline missing"))?;
 let mut out=vec![];
 for e in rows{
  let at=e["at"].as_i64().ok_or_else(||bad("invalid timestamp"))?;
  if e["type"]=="tick"{out.extend(s.step(selected,e["paused"]==true,&e["owned"],at))}
  else if e["type"]=="exit"||e["type"]=="error"{
    let r=e["role"].as_str().ok_or_else(||bad("bad exit role"))?;
    let id=e["token"].as_u64().ok_or_else(||bad("bad worker identity"))?;
    s.finished(r,id,at,e["type"]=="error"||e["code"].as_i64().is_some_and(|x|x!=0))
  }else{return Err(bad("invalid fixture event").into())}
 }
 Ok(json!(out))
}
fn fixture_dir(p:&Path)->Res<PathBuf>{
 let b=dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp"))?;let p=dir(p)?;
 if p.parent()!=Some(&b)||!p.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("resident-supervisor-fixture-")){return Err(bad("invalid fixture scope").into())}
 Ok(p)
}
fn shadow()->Res<Value>{
 let root=dir(&profile_path(r"AI\obs-dual-capture")?)?;
 let f=dir(&profile_path(r"AI\big-service-console\data")?)?;
 let paused=matches_flag(&root.join("paused.flag"))?;
 let owned=matches_flag(&root.join("owned-Desktop.flag"))?;
 let held=matches_flag(&f.join("obs-desktop.hold"))?;
 let status=data(&root.join("status-Desktop.json"))?;
 let age=status["ts"].as_str().and_then(epoch_ms).map(|x|now().saturating_sub(x));
 let config=dir(&root.join(r"Desktop\config\obs-studio\plugin_config\obs-websocket"))?;
 let cfg=data(&config.join("config.json"))?;
 if cfg["server_port"]!=28615||cfg["auth_required"]!=true{return Err(bad("OBS authentication settings changed").into())}
 let password=cfg["server_password"].as_str().filter(|s|!s.is_empty()).ok_or_else(||bad("OBS authentication unavailable"))?;
 let mut s=Obs::connect(ADDR.parse()?,WS,password)?;
 let recording=s.get("GetRecordStatus")?;
 let r=s.get("GetReplayBufferStatus")?;
 let storage=s.get("GetRecordDirectory")?;
 let stream=s.get("GetStreamStatus")?;
 let _=s.inner.close(None);
 let raw=storage["recordDirectory"].as_str().unwrap_or_default().replace('/',r"\").to_ascii_lowercase();
 let d=raw.starts_with(r"d:\obs_replay\managed\.recorder-staging\");
 Ok(json!({
   "observeOnly":true,"authenticated":true,"role":"Desktop","paused":paused,"splitOwnedMarker":owned,"workerHeld":held,
   "workerStatusRecognized":status["state"].as_str().is_some_and(|x|["active","paused","starting","retrying"].contains(&x)),
   "workerStatusAgeMs":age,"workerSaysManagedD":status["recordStorage"]=="D","verifiedManagedStagingD":d,
   "recording":recording["outputActive"]==true,"replay":r["outputActive"]==true,"stream":stream["outputActive"]==true,
   "recordingElapsedSeconds":recording["outputDuration"].as_u64().map(|ms|ms/1000)
 }))
}
fn run()->Res<Value>{
 let a:Vec<_>=env::args().skip(1).collect();
 match a.first().map(String::as_str){
  Some("--production-preflight-canary") if a.len()==2=>production::preflight_canary(Path::new(&a[1])),
  Some("--observe-desktop-contract") if a.len()==1=>production::observe_contract(),
  Some("--observe-desktop-owner") if a.len()==1=>production::observe_owners(),
  Some("--run-desktop-production") if a.len()==1=>production::run(),
  Some("--shadow-desktop")if a.len()==1=>shadow(),
  Some("--fixture-profile") if a.len()==2=>profile::fixture(Path::new(&a[1])),
  Some("--fixture-scene-plan") if a.len()==2=>scene::fixture(Path::new(&a[1])),
  Some("--fixture-archive") if a.len()==2=>archive::fixture(Path::new(&a[1])),
  Some("--fixture-supervisor-worker") if a.len()==4=>supervisor_process::fixture(Path::new(&a[1]),Path::new(&a[2]),a[3].parse()?),
  Some("--fixture-worker")if a.len()==4=>worker::fixture(Path::new(&a[1]),Path::new(&a[2]),a[3].parse()?),
  Some("--shadow-pressure")if a.len()==1=>worker::real_pressure_observe(),
  Some("--fixture-timeline")if a.len()==2=>{
    let root=fixture_dir(Path::new(&a[1]))?;
    let raw=data(&root.join("timelines.json"))?;
    let cases=raw.as_array().ok_or_else(||bad("fixture timeline list missing"))?;
    Ok(json!(cases.iter().map(simulate).collect::<Res<Vec<_>>>()?))
  }
  _=>Err(bad("observation and synthetic timelines only; no process or OBS control").into())
 }
}
fn main(){match run(){Ok(v)=>println!("{v}"),Err(_)=>{eprintln!("Read-only desktop resident observation failed");std::process::exit(1)}}}

fn h(s:&str)->String{base64::engine::general_purpose::STANDARD.encode(Sha256::digest(s.as_bytes()))}
struct Obs{inner:WebSocket<TcpStream>,id:u64}
impl Obs{
 fn read(&mut self)->Res<Value>{
  for _ in 0..10 {
   match self.inner.read()?{
    Message::Text(s) if s.len()<=65536=>return Ok(serde_json::from_str(&s)?),
    Message::Close(_)=>return Err(bad("OBS disconnected").into()),
    Message::Ping(_)|Message::Pong(_)=>continue,
    _=>return Err(bad("unexpected OBS frame").into()),
   }
  }
  Err(bad("OBS handshake did not advance").into())
 }
 fn send(&mut self,message:Value)->Res<()>{
  self.inner.send(Message::Text(serde_json::to_string(&message)?.into()))?;Ok(())
 }
 fn connect(addr:SocketAddr,uri:&str,password:&str)->Res<Self>{
  let s=TcpStream::connect_timeout(&addr,Duration::from_secs(3))?;
  s.set_read_timeout(Some(Duration::from_secs(3)))?;s.set_write_timeout(Some(Duration::from_secs(3)))?;
  let (socket,_)=tungstenite::client(uri,s).map_err(|_|bad("OBS websocket handshake failed"))?;
  let mut x=Self{inner:socket,id:0};let a=x.read()?;
  if a["op"]!=0{return Err(bad("invalid OBS hello").into())}
  let salt=a["d"]["authentication"]["salt"].as_str().ok_or_else(||bad("OBS authentication missing"))?;
  let challenge=a["d"]["authentication"]["challenge"].as_str().ok_or_else(||bad("OBS challenge missing"))?;
  let auth=h(&format!("{}{challenge}",h(&format!("{password}{salt}"))));
  x.send(json!({"op":1,"d":{"rpcVersion":1,"eventSubscriptions":0,"authentication":auth}}))?;
  if x.read()?["op"]!=2{return Err(bad("OBS authentication rejected").into())}
  Ok(x)
 }
 fn get(&mut self,t:&str)->Res<Value>{
  if !["GetRecordStatus","GetStreamStatus","GetStreamServiceSettings","GetReplayBufferStatus","GetRecordDirectory"].contains(&t){return Err(bad("shadow refuses non-read-only request").into())}
  self.request(t,None)
 }
 fn request(&mut self,t:&str,data:Option<Value>)->Res<Value>{
  self.id+=1;let id=self.id.to_string();
  let mut request=json!({"op":6,"d":{"requestType":t,"requestId":id}});
  if let Some(v)=data{request["d"]["requestData"]=v;}
  self.send(request)?;
  let deadline=std::time::Instant::now()+Duration::from_millis(3500);
  loop{
    if std::time::Instant::now()>deadline{return Err(bad("OBS request timeout").into())}
    let v=self.read()?;
    if v["op"]==7&&v["d"]["requestId"]==id{
      if v["d"]["requestStatus"]["result"]!=true{return Err(bad("OBS read-only request rejected").into())}
      return Ok(v["d"]["responseData"].clone())
    }
  }
 }
}
