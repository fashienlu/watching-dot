use axum::{Json,extract::{Form,Path,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest,Sha256};
use std::{collections::HashMap,io::{Read,Write},os::windows::process::CommandExt,path::Path as FsPath,process::{Command,Stdio},time::{Duration,Instant}};
use tokio::sync::Mutex;
use super::{Shared,authenticated,cookie_value,csrf,now};
pub(crate) struct Spec{ key:&'static str, address:&'static str, product:&'static str, pin:&'static str, name:&'static str }
static DEVICES:std::sync::OnceLock<Vec<Spec>>=std::sync::OnceLock::new();
static ADB:std::sync::OnceLock<Option<std::path::PathBuf>>=std::sync::OnceLock::new();
fn bounded_config(path:&FsPath,max:u64)->Option<String>{
 use std::os::windows::fs::MetadataExt;
 let m=std::fs::symlink_metadata(path).ok()?;
 if !m.is_file()||m.file_attributes()&0x400!=0||m.len()>max{return None}
 std::fs::read_to_string(path).ok()
}
fn local_adb(path:&str)->Option<std::path::PathBuf>{
 use std::os::windows::fs::MetadataExt;
 let p=std::path::PathBuf::from(path.trim());
 if !p.is_absolute()||p.to_string_lossy().starts_with(r"\\")||!p.file_name()?.to_str()?.eq_ignore_ascii_case("adb.exe"){return None}
 let m=std::fs::symlink_metadata(&p).ok()?;
 if !m.is_file()||m.file_attributes()&0x400!=0{return None}
 p.canonicalize().ok()
}
pub(crate) fn configure_public(root:&FsPath)->bool{
 let file=root.join("data/public-devices.txt");
 let records=match std::fs::symlink_metadata(&file){
   Ok(_)=>match bounded_config(&file,4096).and_then(|s|super::public_device_registry::parse(&s)){Some(v)=>v,None=>return false},
   Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Vec::new(),Err(_)=>return false,
 };
 let tool=root.join("data/public-adb-path.txt");
 let adb=match std::fs::symlink_metadata(&tool){
    Ok(_)=>match bounded_config(&tool,2048).and_then(|p|local_adb(&p)){Some(p)=>Some(p),None=>return false},
    Err(e) if e.kind()==std::io::ErrorKind::NotFound=>None,Err(_)=>return false,
 };
 if !records.is_empty()&&adb.is_none(){return false}
 let keep=|s:String|->&'static str{Box::leak(s.into_boxed_str())};
 let specs=records.into_iter().map(|r|Spec{key:keep(r.key),address:keep(r.address),product:keep(r.product),pin:keep(r.pin),name:keep(r.name)}).collect();
 DEVICES.set(specs).is_ok()&&ADB.set(adb).is_ok()
}
fn adb()->Option<&'static FsPath>{ADB.get()?.as_deref()}
fn adb_command_for(path:&FsPath)->Command{
 let mut command=Command::new(path);
 command.creation_flags(0x08000000).args(["-H","127.0.0.1","-P","15037"]);
 command
}
fn adb_command()->Option<Command>{Some(adb_command_for(adb()?))}
#[cfg(test)]
#[test]
fn public_adb_broker_never_uses_personal_port(){
 let p=FsPath::new("adb.exe");
 let c=adb_command_for(p);
 assert_eq!(c.get_program(),p.as_os_str());
 assert_eq!(c.get_args().collect::<Vec<_>>(),["-H","127.0.0.1","-P","15037"]);
}

pub(crate) fn spec(key:&str)->Option<&'static Spec>{DEVICES.get()?.iter().find(|s|s.key==key)}
pub(crate) fn run(s:&Spec,args:Vec<String>,max:usize)->Option<Vec<u8>>{run_input(s,args,max,None,Duration::from_secs(7))}
pub(crate) fn run_input(s:&Spec,args:Vec<String>,max:usize,input:Option<Vec<u8>>,ttl:Duration)->Option<Vec<u8>>{
 return adb_at(Some(s.address),args,max,input,ttl);
}
fn adb_at(selector:Option<&str>,args:Vec<String>,max:usize,input:Option<Vec<u8>>,ttl:Duration)->Option<Vec<u8>>{
 let mut command=adb_command()?;
 if let Some(s)=selector{command.args(["-s",s]);}
 let mut p=command.args(args)
  .stdin(if input.is_some(){Stdio::piped()}else{Stdio::null()}).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
 if let Some(b)=input{let mut w=p.stdin.take()?;std::thread::spawn(move||{let _=w.write_all(&b);});}
 let mut out=p.stdout.take()?.take(max as u64+1);
 let reader=std::thread::spawn(move||{let mut b=Vec::new();out.read_to_end(&mut b).ok()?;(b.len()<=max).then_some(b)});
 let deadline=Instant::now()+ttl;
 loop{
   if let Ok(Some(exit))=p.try_wait(){return if exit.success(){reader.join().ok().flatten()}else{None}}
   if Instant::now()>=deadline{let _=p.kill();let _=p.wait();return None}
   std::thread::sleep(Duration::from_millis(40));
 }
}
fn args(a:&[&str])->Vec<String>{a.iter().map(|s|(*s).to_owned()).collect()}
pub(crate) fn identify(s:&Spec)->Option<String>{
 let property=if s.key=="flip"{"getprop ro.product.marketname; getprop ro.serialno; getprop ro.build.version.release"}else{"getprop ro.product.model; getprop ro.serialno; getprop ro.build.version.release"};
 let t=String::from_utf8(run(s,args(&["shell",property]),1024)?).ok()?;
 let p=t.lines().map(str::trim).collect::<Vec<_>>();
 if p.len()!=3||p[0]!=s.product||hex::encode(Sha256::digest(p[1].as_bytes()))!=s.pin{return None}
 Some(p[2].chars().take(48).collect())
}
fn zte_archive_selector<'a>(list:&'a str,address:&str)->Option<&'a str>{
 let mut matches=list.lines().filter_map(|line|{let mut f=line.split_ascii_whitespace();let name=f.next()?;(name==address&&f.next()==Some("device")).then_some(name)});
 let chosen=matches.next()?;if matches.next().is_some(){return None}Some(chosen)
}
fn read_zte_local(script:&str,binary:bool,max:usize)->Option<Vec<u8>>{
 let registered=spec("zte")?;
 let ttl=Duration::from_secs(7);
 let list=String::from_utf8(adb_at(None,args(&["devices","-l"]),16384,None,ttl)?).ok()?;
 let target=zte_archive_selector(&list,registered.address)?;
 let id=String::from_utf8(adb_at(Some(target),args(&["shell","getprop ro.product.model; getprop ro.serialno"]),1024,None,ttl)?).ok()?;
 let mut fields=id.lines().map(str::trim);
 if fields.next()?!=registered.product||hex::encode(Sha256::digest(fields.next()?.as_bytes()))!=registered.pin||fields.next().is_some(){return None}
 adb_at(Some(target),args(&[if binary{"exec-out"}else{"shell"},script]),max,None,ttl)
}
pub(crate) fn read_zte_archive(script:&'static str)->Option<Vec<u8>>{
 read_zte_local(script,false,524288)
}
pub(crate) fn read_zte_archive_bytes(script:&str,max:usize)->Option<Vec<u8>>{
 read_zte_local(script,true,max)
}
#[test]
fn archive_adb_uses_only_exact_registered_endpoint(){
 let registered="192.168.50.7:5555";
 let one="192.168.50.7:5555 device model:Example";
 assert_eq!(zte_archive_selector(one,registered),Some(registered));
 assert_eq!(zte_archive_selector(&format!("{one}\n{one}"),registered),None);
 assert_eq!(zte_archive_selector("adb-other._adb-tls-connect._tcp device model:Example",registered),None);
 assert_eq!(zte_archive_selector("192.168.50.8:5555 device model:Example",registered),None);
}
#[derive(Clone)]struct Lease{session:String,id:u64,expires:u64,size:Option<(u32,u32)>,seen:u64}
#[derive(Default)]pub struct DeviceState{leases:Mutex<HashMap<&'static str,Lease>>,tv:Mutex<()>,phone:Mutex<()>,flip:Mutex<()>}
impl DeviceState{
 fn lock(&self,s:&Spec)->&Mutex<()>{match s.key{"tv"=>&self.tv,"flip"=>&self.flip,_=>&self.phone}}
 pub fn flip_guard(&self)->Result<tokio::sync::MutexGuard<'_,()>,tokio::sync::TryLockError>{self.flip.try_lock()}
 pub async fn flip_primary_active(&self)->bool{self.leases.lock().await.get("flip").is_some_and(|l|l.expires>now())}
}
fn fault(code:StatusCode,msg:&str)->Response{(code,Json(json!({"error":msg}))).into_response()}
// Reconnect only to the allowlisted adb endpoint, without disconnecting an existing session.
fn adb_link(list:&str,address:&str)->Option<&'static str>{
 list.lines().find_map(|line|{
  let mut f=line.split_ascii_whitespace();
  if f.next()!=Some(address){return None}
  match f.next()?{"device"=>Some("device"),"unauthorized"=>Some("unauthorized"),"offline"=>Some("offline"),_=>Some("other")}
 })
}
fn reconnect(s:&Spec)->Result<String,&'static str>{
 use std::net::{SocketAddr,TcpStream};
 let ttl=Duration::from_secs(3);
 if adb().is_none(){return Err("Big 上找不到 ADB 工具。")}
 let _received=adb_at(None,args(&["connect",s.address]),2048,None,ttl);
 let Some(list)=adb_at(None,args(&["devices","-l"]),16384,None,ttl)else{return Err("Big 上的 ADB 服务没有响应。")};
 match adb_link(&String::from_utf8_lossy(&list),s.address){
  Some("device")=>{
   let property=if s.key=="flip"{"getprop ro.product.marketname; getprop ro.serialno; getprop ro.build.version.release"}else{"getprop ro.product.model; getprop ro.serialno; getprop ro.build.version.release"};
   let raw=adb_at(Some(s.address),args(&["shell",property]),1024,None,ttl).ok_or("ADB 已建立，但设备未返回身份。")?;
   let t=String::from_utf8_lossy(&raw);let p=t.lines().map(str::trim).collect::<Vec<_>>();
   if p.len()!=3||p[0].is_empty()||p[1].is_empty(){return Err("设备返回的身份信息不完整。")}
   if p[0]!=s.product||hex::encode(Sha256::digest(p[1].as_bytes()))!=s.pin{return Err("连接的设备与已登记设备不符，未继续操作。")}
   Ok(p[2].chars().take(48).collect())
  }
  Some("unauthorized")=>Err("设备没有授权 Big 的 ADB 调试。请在设备上检查调试授权。"),
  Some("offline")=>Err("ADB 会话已出现，但设备报告离线。"),
  Some(_)=>Err("设备返回了不支持的 ADB 状态。"),
  None=>{
   let addr=s.address.parse::<SocketAddr>().map_err(|_|"设备的调试地址配置无效。")?;
   match TcpStream::connect_timeout(&addr,Duration::from_millis(1200)){
    Ok(_)=>Err("调试端口可达，但 ADB 握手未完成。请检查无线调试和配对。"),
    Err(e)=>match e.kind(){
     std::io::ErrorKind::ConnectionRefused=>Err("设备拒绝了调试端口连接。无线调试可能没开，或端口已变。"),
     std::io::ErrorKind::TimedOut=>Err("连接调试端口超时。请检查设备是否在线、网络是否可达。"),
     _=>Err("Big 无法连到设备的调试地址。请检查设备和网络。")
    }
   }
  }
 }
}
#[cfg(test)]#[test]fn reconnect_target_states_are_exact(){
 let list="192.168.50.130:5555 device model:other\n192.168.50.13:5555 unauthorized\n100.100.20.2:5555 offline\n192.168.50.136:35365 device model:Example";
 assert_eq!(adb_link(list,"192.168.50.13:5555"),Some("unauthorized"));
 assert_eq!(adb_link(list,"100.100.20.2:5555"),Some("offline"));
 assert_eq!(adb_link(list,"192.168.50.136:35365"),Some("device"));
 assert_eq!(adb_link(list,"192.168.3.1:5555"),None);
}

fn cross(h:&HeaderMap)->bool{h.get("sec-fetch-site").is_some_and(|v|v=="cross-site")}
fn number(s:&str)->Option<f64>{
 if s.len()>8||!s.bytes().all(|b|b.is_ascii_digit()||b==b'.'){return None}
 s.parse::<f64>().ok().filter(|n|(0.0..=1.0).contains(n))
}
fn dimension(frame:&[u8])->Option<(u32,u32)>{
 if frame.len()<33||!frame.starts_with(b"\x89PNG\r\n\x1a\n")||&frame[12..16]!=b"IHDR"{return None}
 let w=u32::from_be_bytes(frame[16..20].try_into().ok()?);let h=u32::from_be_bytes(frame[20..24].try_into().ok()?);
 ((100..=8192).contains(&w)&&(100..=8192).contains(&h)).then_some((w,h))
}
fn screen_unlocked(s:&Spec)->bool{
 if s.key!="flip"{return true}
 let Some(raw)=run(s,args(&["shell","dumpsys","window","policy"]),256*1024)else{return false};
 let text=String::from_utf8_lossy(&raw);
 text.lines().any(|x|x.trim()=="KeyguardServiceDelegate")&&text.lines().any(|x|x.trim()=="screenState=SCREEN_STATE_ON")&&text.lines().filter_map(|x|x.trim().strip_prefix("showing=")).collect::<Vec<_>>()==["false"]
}
fn opcode(device:&str,op:&str)->String{
 if device=="flip"{match op{"primary/enable"=>"remote/enable".into(),"primary/frame"=>"remote/frame".into(),"primary/input"=>"remote/touch".into(),"primary/close"=>"remote/close".into(),x if x.starts_with("remote/")=>"unregistered".into(),x=>x.into()}}else{op.into()}
}
fn input_key(s:&Spec,k:&str)->Option<&'static str>{
 Some(match k{"up"=>"DPAD_UP","down"=>"DPAD_DOWN","left"=>"DPAD_LEFT","right"=>"DPAD_RIGHT","ok"=>"DPAD_CENTER","back"=>"BACK","home"=>"HOME","menu"=>if s.key=="zte"{"APP_SWITCH"}else{"MENU"},"louder"=>"VOLUME_UP","softer"=>"VOLUME_DOWN","mute"=>"VOLUME_MUTE","play"=>"MEDIA_PLAY_PAUSE","input" if s.key=="tv"=>"TV_INPUT",_=>return None})
}
async fn lease(a:&Shared,s:&Spec,session:&str)->Option<Lease>{
 a.devices.leases.lock().await.get(s.key).filter(|l|l.session==session&&l.expires>now()).cloned()
}
#[derive(Deserialize,Default)]pub struct Body{form_token:String,consent:Option<String>,command:Option<String>,key:Option<String>,kind:Option<String>,gesture:Option<String>,x2:Option<String>,y2:Option<String>,x:Option<String>,y:Option<String>,#[serde(rename="endX")]end_x:Option<String>,#[serde(rename="endY")]end_y:Option<String>}
pub async fn get(State(a):State<Shared>,Path((device,op)):Path<(String,String)>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 let Some(s)=spec(&device)else{return StatusCode::NOT_FOUND.into_response()};
 let op=opcode(s.key,&op);
 let session=cookie_value(&h,"__Host-wd-rust").unwrap_or_default();
 let Ok(_busy)=a.devices.lock(s).try_lock()else{return fault(StatusCode::CONFLICT,"该设备正在处理上一项操作。")};
 if op=="status"{
  let data=tokio::task::spawn_blocking(move||identify(s)).await.ok().flatten();
  let expires=lease(&a,s,&session).await.map(|x|x.expires).unwrap_or(0);
  return Json(json!({"online":data.is_some(),"name":s.name,"android":data,"expires":expires,"virtualAvailable":s.key=="flip"&&super::vscreen::available(&a),"preview":a.virtual_view.view(&session).await,"primaryExpires":if s.key=="flip"{expires}else{0},"reason":if data.is_some(){""}else{"已登记设备的 ADB 未连接。"}})).into_response()
 }
 if op!="remote/frame"{return StatusCode::NOT_FOUND.into_response()}
 let Some(l)=lease(&a,s,&session).await else{return fault(StatusCode::FORBIDDEN,"主屏授权已结束。")};
 let bytes=tokio::task::spawn_blocking(move||{identify(s)?;if !screen_unlocked(s){return None}run(s,args(&["exec-out","screencap","-p"]),12*1024*1024)}).await.ok().flatten();
 let Some(b)=bytes else{return fault(StatusCode::SERVICE_UNAVAILABLE,"无法获取已登记设备的画面。")};
 let Some(d)=dimension(&b)else{return fault(StatusCode::CONFLICT,"画面尺寸无效。")};
 let mut all=a.devices.leases.lock().await;
 let Some(live)=all.get_mut(s.key).filter(|z|z.id==l.id&&z.expires>now())else{return StatusCode::FORBIDDEN.into_response()};
 live.size=Some(d);live.seen=now();
 ([(header::CONTENT_TYPE,"image/png")],b).into_response()
}
pub async fn post(State(a):State<Shared>,Path((device,op)):Path<(String,String)>,h:HeaderMap,Form(b):Form<Body>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !csrf(&h,&b.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Some(s)=spec(&device)else{return StatusCode::NOT_FOUND.into_response()};
 let op=opcode(s.key,&op);
 let session=cookie_value(&h,"__Host-wd-rust").unwrap_or_default();
 if op=="remote/close"{let mut x=a.devices.leases.lock().await;if x.get(s.key).is_some_and(|l|l.session==session){x.remove(s.key);}return Json(json!({"expires":0})).into_response()}
 let Ok(_busy)=a.devices.lock(s).try_lock()else{return fault(StatusCode::CONFLICT,"该设备正在处理上一项操作。")};
 if op=="reconnect"{
   if !super::same_origin(&h){return StatusCode::FORBIDDEN.into_response()}
   let result=tokio::task::spawn_blocking(move||reconnect(s)).await.unwrap_or(Err("Big 未能完成 ADB 重连。"));
   let (online,android,reason)=match result{Ok(v)=>(true,Some(v),None),Err(e)=>(false,None,Some(e))};
   return ([(header::CACHE_CONTROL,"no-store")],Json(json!({"online":online,"android":android,"reason":reason,"virtualAvailable":s.key=="flip"&&super::vscreen::available(&a)}))).into_response()
 }
 if op=="diagnostics"{
   let id=b.command.as_deref().unwrap_or("");
   let cmd=match id{"version"|"android-version"=>&["getprop","ro.build.version.release"][..],"display"|"display-size"=>&["wm","size"][..],"display-density" if device=="flip"=>&["wm","density"][..],"build" if device=="flip"=>&["getprop","ro.build.version.incremental"][..],"battery" if device=="flip"=>&["dumpsys","battery"][..],"uptime"=>&["uptime"][..],"storage"|"shared-space"=>&["df","-h","/sdcard"][..],"power"=>&["dumpsys","power"][..],_=>return StatusCode::BAD_REQUEST.into_response()};
   let output=tokio::task::spawn_blocking(move||{identify(s)?;run(s,args(&["shell"]).into_iter().chain(args(cmd)).collect(),80*1024)}).await.ok().flatten();
   let Some(o)=output else{return fault(StatusCode::SERVICE_UNAVAILABLE,"ADB 诊断未完成。")};
   let raw=String::from_utf8_lossy(&o);
   let text=if id=="power"{raw.lines().filter(|l|["mWakefulness=","Display Power: state="].iter().any(|p|l.trim_start().starts_with(p))).collect::<Vec<_>>().join("\n")}else{raw.trim().to_owned()};
   return Json(json!({"command":format!("adb shell {}",cmd.join(" ")),"output":text.chars().take(4000).collect::<String>()})).into_response()
 }
 if op=="remote/enable"{
    if s.key=="flip" {
      if b.consent.as_deref()!=Some("main-display-60s"){return StatusCode::FORBIDDEN.into_response()}
      if a.virtual_view.busy().await{return StatusCode::CONFLICT.into_response()}
    }else if b.consent.as_deref()!=Some(&format!("{}-primary-90s",s.key)){return StatusCode::FORBIDDEN.into_response()}
    if tokio::task::spawn_blocking(move||if screen_unlocked(s){identify(s)}else{None}).await.ok().flatten().is_none(){return fault(StatusCode::SERVICE_UNAVAILABLE,"已登记设备未连接。")}
    let mut x=a.devices.leases.lock().await;
    if x.get(s.key).is_some_and(|l|l.session!=session&&l.expires>now()){return StatusCode::CONFLICT.into_response()}
    let expires=now()+if s.key=="flip"{60000}else{90000};x.insert(s.key,Lease{session,id:rand::random(),expires,size:None,seen:0});return Json(json!({"expires":expires})).into_response()
 }
 let Some(l)=lease(&a,s,&session).await else{return StatusCode::FORBIDDEN.into_response()};
 if !a.ops.windows_enabled(){return fault(StatusCode::NOT_IMPLEMENTED,"只读预览不会发送物理屏触控。")}
 let input=if op=="remote/key"{
    let Some(key)=b.key.as_deref().and_then(|x|input_key(s,x))else{return StatusCode::BAD_REQUEST.into_response()};
    vec!["keyevent".into(),format!("KEYCODE_{key}")]
 } else if op=="remote/touch" && matches!(s.key,"zte"|"flip"){
    let Some((w,h))=l.size.filter(|_|now().saturating_sub(l.seen)<30000)else{return fault(StatusCode::CONFLICT,"先刷新手机画面。")};
    let conv=|v:Option<String>,n:u32|{let v=v?;if s.key=="flip"{Some(v.parse::<u32>().ok().filter(|x|*x<n)?.to_string())}else{Some(((number(&v)?*f64::from(n-1)).round() as u32).to_string())}};
    let (Some(x),Some(y))=(conv(b.x,w),conv(b.y,h))else{return StatusCode::BAD_REQUEST.into_response()};
    match b.kind.as_deref().or(b.gesture.as_deref()){
     Some("tap")=>vec!["tap".into(),x,y],
     Some("swipe")=>{let (Some(a),Some(c))=(conv(b.end_x.or(b.x2),w),conv(b.end_y.or(b.y2),h))else{return StatusCode::BAD_REQUEST.into_response()};vec!["swipe".into(),x,y,a,c,"350".into()]},
     _=>return StatusCode::BAD_REQUEST.into_response()
    }
 }else{return StatusCode::NOT_FOUND.into_response()};
 if tokio::task::spawn_blocking(move||if screen_unlocked(s){identify(s)}else{None}).await.ok().flatten().is_none(){return StatusCode::SERVICE_UNAVAILABLE.into_response()}
 if lease(&a,s,&session).await.is_none_or(|z|z.id!=l.id){return StatusCode::FORBIDDEN.into_response()}
 if tokio::task::spawn_blocking(move||run(s,args(&["shell","input","-d","0"]).into_iter().chain(input).collect(),1024)).await.ok().flatten().is_none(){return StatusCode::SERVICE_UNAVAILABLE.into_response()}
 Json(json!({"ok":true})).into_response()
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn default_unregistered_and_input_values(){let phone=Spec{key:"zte",address:"192.168.50.7:5555",product:"Example",pin:"",name:"Example"};let tv=Spec{key:"tv",address:"192.168.50.8:5555",product:"Example",pin:"",name:"Example"};assert!(spec("tv").is_none()&&spec("zte").is_none());assert!(spec("arbitrary").is_none());assert_eq!(number("0.123456"),Some(0.123456));assert_eq!(number("1;id"),None);assert!(input_key(&phone,"input").is_none());assert_eq!(input_key(&tv,"input"),Some("TV_INPUT"));assert!(input_key(&tv,";id").is_none());}
}

#[path="device_shell.rs"] mod shell; pub use shell::post_line;
