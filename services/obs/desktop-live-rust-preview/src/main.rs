#![cfg(windows)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
mod daemon;
use std::{fs,io::{self,Read},env,net::{TcpStream,SocketAddr},time::Duration,path::{Path,PathBuf},os::windows::fs::{MetadataExt,OpenOptionsExt}};
use serde_json::{json,Value};
use tungstenite::{Message,WebSocket};
use sha2::{Sha256,Digest};
use base64::Engine;
fn probe_root(name:&str)->Res<PathBuf>{
 let p=env::var_os(name).map(PathBuf::from).ok_or_else(||bad("probe directory must be set"))?;
 probe_path(&p)
}
fn probe_path(p:&Path)->Res<PathBuf>{
 if !p.is_absolute()||matches!(p.components().next(),Some(std::path::Component::Prefix(x)) if !matches!(x.kind(),std::path::Prefix::Disk(_))){return Err(bad("probe directory must be an absolute local drive path").into())}
 exact_dir(p)
}
const PROFILE_BYTES:&str=r#"{"rate_control":"CBR","bitrate":2400,"keyint_sec":2,"preset":"ultrafast","profile":"baseline","tune":"zerolatency"}"#;
const SERVER:&str="rtmp://127.0.0.1:19563/desktop";
const WS:&str="ws://127.0.0.1:28615";
const OBS_ADDR:&str="127.0.0.1:28615";
const REPARSE:u32=0x400;
type Res<T>=Result<T,Box<dyn std::error::Error>>;
fn bad(x:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,x)}
fn normalized(p:&Path)->String{let x=p.to_string_lossy();x.strip_prefix(r"\\?\").unwrap_or(&x).to_ascii_lowercase()}
fn exact_dir(p:&Path)->Res<PathBuf>{
 let m=fs::symlink_metadata(p)?;
 if !m.is_dir()||m.file_attributes()&REPARSE!=0||normalized(&p.canonicalize()?)!=normalized(p){return Err(bad("unexpected candidate directory").into())}
 Ok(p.to_owned())
}
fn exact_read(p:&Path,limit:usize)->Res<Option<String>>{
 let f=match fs::OpenOptions::new().read(true).share_mode(7).custom_flags(0x0020_0000).open(p){
  Ok(f)=>f,
  Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),
  Err(e)=>return Err(e.into())
 };
 let m=f.metadata()?;
 if !m.is_file()||m.file_attributes()&REPARSE!=0||m.len()>limit as u64||normalized(&p.canonicalize()?)!=normalized(p){return Err(bad("unexpected local state file").into())}
 let mut s=String::new();f.take(limit as u64+1).read_to_string(&mut s)?;
 if s.len()>limit{return Err(bad("local state file changed").into())}
 Ok(Some(s))
}
fn read_json(p:&Path)->Res<Value>{Ok(serde_json::from_str(&exact_read(p,30000)?.ok_or_else(||bad("required local state missing"))?)?)}
fn owned(s:&Value)->bool{
 s["streamServiceType"]=="rtmp_custom"&&s["streamServiceSettings"]["server"]==SERVER&&s["streamServiceSettings"]["key"].as_str().unwrap_or_default().is_empty()
}
fn blank(s:&Value)->bool{
 s["streamServiceType"]=="rtmp_common"&&s["streamServiceSettings"].as_object().is_none_or(|m|m.iter().all(|(k,v)|["_desktop_live_restore","_benchmark_restore"].contains(&k.as_str())&&v.as_object().is_none_or(|m|m.is_empty())))
}
fn marker(v:&Value)->bool{v["version"]==1&&v["profile"]==PROFILE_BYTES}
fn decision(v:&Value)->Value{
 let wanted=v["enabled"]==true&&v["hold"]!=true;
 let mark=v["markerExists"]==true;
 let stream=&v["stream"];
 let rec=v["recording"]==true;
 let service=&v["service"];
 let busy=stream["outputActive"]==true||stream["outputReconnecting"]==true;
 let conflict=v["encoderExists"]==true&&(!mark||v["encoderExact"]!=true);
 let ready=stream["outputActive"]==true&&stream["outputReconnecting"]!=true&&stream["outputBytes"].as_u64().unwrap_or(0)>0;
 let mut actions=vec![];
 let state=if !wanted&&!mark{actions.push("stop_relay");"disabled"}
 else if !wanted||!rec {if mark{actions.push("owned_rollback");}actions.push("stop_relay");if wanted{"awaiting-recording"}else{"disabled"}}
 else if !(blank(service)||mark&&owned(service))||busy&&!(mark&&owned(service)){actions.push("stop_relay");"occupied"}
 else if conflict{actions.push("stop_relay");"encoder-conflict"}
 else{
  actions.push("ensure_loopback_relay");
  if !mark{actions.push("write_owner_if_missing")}
  if v["encoderExists"]!=true{actions.push("write_encoder_if_missing")}
  if !owned(service){actions.push("set_owned_service")}
  actions.push("confirm_owned_service");
  if !busy{actions.push("start_stream");}
  actions.push("confirm_stream_state");
  if ready{"streaming"}else{"starting"}
 };
 json!({"state":state,"actions":actions,"markerValid":!mark||marker(&v["marker"]),"observeOnly":true})
}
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
  if !["GetRecordStatus","GetStreamStatus","GetStreamServiceSettings","GetReplayBufferStatus"].contains(&t){return Err(bad("shadow refuses non-read-only request").into())}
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
fn base_state()->Res<Value>{
 let root=probe_root("WATCHING_DOT_OBS_ROOT")?;
 let there=exact_dir(&root.join("desktop-live"))?;
 let profile=exact_dir(&root.join(r"Desktop\config\obs-studio\basic\profiles\Desktop"))?;
 let sockets=exact_dir(&root.join(r"Desktop\config\obs-studio\plugin_config\obs-websocket"))?;
 let wd=probe_root("WATCHING_DOT_SERVICE_DATA")?;
 let flag=exact_read(&there.join("enabled.flag"),128)?.is_some();
 let hold=exact_read(&wd.join("obs-desktop.hold"),2048)?.is_some();
 let m=exact_read(&there.join("owner.json"),4096)?;
 let own=m.as_ref().and_then(|v|serde_json::from_str::<Value>(v).ok());
 let e=exact_read(&profile.join("streamEncoder.json"),4096)?;
 let cfg=read_json(&sockets.join("config.json"))?;
 if cfg["server_port"]!=28615||cfg["auth_required"]!=true{return Err(bad("unexpected OBS authentication policy").into())}
 let password=cfg["server_password"].as_str().filter(|x|!x.is_empty()).ok_or_else(||bad("OBS authentication unavailable"))?;
 let mut obs=Obs::connect(OBS_ADDR.parse()?,WS,password)?;
 let rec=obs.get("GetRecordStatus")?;
 let s=obs.get("GetStreamServiceSettings")?;
 let out=obs.get("GetStreamStatus")?;
 let _=obs.inner.close(None);
 // Only these safe state fields can leave the local process. No credentials,
 // device data, service keys, destinations or stream bytes are returned.
 let v=json!({"enabled":flag,"hold":hold,"markerExists":m.is_some(),"marker":own,"encoderExists":e.is_some(),"encoderExact":e.as_deref()==Some(PROFILE_BYTES),"recording":rec["outputActive"],"service":s,"stream":out});
 Ok(json!({"decision":decision(&v),"authenticated":true,"recording":rec["outputActive"]==true,"streaming":out["outputActive"]==true,"reconnecting":out["outputReconnecting"]==true,"hasOutput":out["outputBytes"].as_u64().unwrap_or(0)>0,"ownedProfile":owned(&s),"blankProfile":blank(&s),"configuredEnabled":flag,"desktopHold":hold,"ownerPresent":m.is_some(),"encoderCompatible":e.is_none_or(|x|x==PROFILE_BYTES)}))
}
fn fixture_dir(p:&Path)->Res<PathBuf>{
 let root=exact_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp"))?;
 let p=exact_dir(p)?;
 if p.parent()!=Some(root.as_path())||!p.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("desktop-live-fixture-")){return Err(bad("unexpected fixture scope").into())}
 Ok(p)
}
fn run()->Res<Value>{
 let args:Vec<_>=env::args().skip(1).collect();
 match args.first().map(String::as_str){
  Some("--shadow-status") if args.len()==1=>base_state(),
  Some("--fixture-transitions") if args.len()==2=>{
   let raw=read_json(&fixture_dir(Path::new(&args[1]))?.join("scenarios.json"))?;
   let rows=raw.as_array().ok_or_else(||bad("fixture cases must be a JSON array"))?;
   Ok(json!(rows.iter().map(decision).collect::<Vec<_>>()))
  }
  Some("--fixture-mcp") if args.len()==3=>{
   fixture_dir(Path::new(&args[1]))?;
   let port=args[2].parse::<u16>()?;
   if port<30000||port==48988{return Err(bad("only isolated loopback fixture ports").into())}
   let addr=format!("127.0.0.1:{port}");
   let mut x=Obs::connect(addr.parse()?,&format!("ws://{addr}"),"synthetic-password")?;
   let rec=x.get("GetRecordStatus")?;
   let s=x.get("GetStreamServiceSettings")?;
   let out=x.get("GetStreamStatus")?;
   let denies_mutation=x.get("StopStream").is_err();let _=x.inner.close(None);
   Ok(json!({"auth":true,"noMutation":denies_mutation,"recording":rec["outputActive"],"streaming":out["outputActive"],"blank":blank(&s)}))
  }
  Some("--production-preflight") if args.len()==1=>daemon::production_preflight(),
  Some("--production-daemon") if args.len()==1=>daemon::production_daemon(),
  Some("--fixture-daemon") if args.len()==5=>daemon::fixture_daemon(Path::new(&args[1]),&args[2..]),
  _=>Err(bad("preview provides only read-only authenticated shadow and isolated fixtures").into())
 }
}
fn main(){match run(){Ok(v)=>println!("{v}"),Err(_)=>{eprintln!("Read-only desktop live probe failed");std::process::exit(1)}}}


#[cfg(test)]
mod probe_tests {
 use super::*;
 #[test]
 fn probe_accepts_local_existing_directory_only(){
  assert!(probe_path(Path::new("relative")).is_err());
  assert!(probe_path(Path::new(r"C:drive-relative")).is_err());
  assert!(probe_path(Path::new(r"\\not-a-real-server\share")).is_err());
  assert!(probe_path(&std::env::current_dir().unwrap()).is_ok());
 }
}