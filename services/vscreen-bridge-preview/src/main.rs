#![cfg_attr(not(test),windows_subsystem="windows")]
use serde::Deserialize;
use serde_json::{Value,json};
use std::{ffi::c_void,fs,io::{Read,Write},os::windows::{fs::{MetadataExt,OpenOptionsExt}},path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH,Instant,Duration}};
const REPARSE:u32=0x400;
const CAP:u64=4*1024*1024;
type Handle=*mut c_void;
#[link(name="advapi32")] unsafe extern "system" {fn GetUserNameW(out:*mut u16,len:*mut u32)->i32;}
#[link(name="kernel32")] unsafe extern "system" {fn WaitForSingleObject(h:Handle, millis:u32)->u32;fn GetCurrentProcessId()->u32;fn ProcessIdToSessionId(pid:u32,session:*mut u32)->i32;fn CreateMutexW(attrs:*mut c_void,owner:i32,name:*const u16)->Handle;fn CreateMutexExW(attrs:*mut c_void,name:*const u16,flags:u32,access:u32)->Handle;fn GetLastError()->u32;fn ReleaseMutex(h:Handle)->i32;fn CloseHandle(h:Handle)->i32;}
fn probe_mutex(name:&str,wait_ms:u32)->std::result::Result<Guard,String>{
 let w:Vec<_>=name.encode_utf16().chain(Some(0)).collect();
 unsafe{
  const SYNCHRONIZE:u32=0x0010_0000;
  const MUTEX_MODIFY_STATE:u32=0x0000_0001;
  let h=CreateMutexExW(std::ptr::null_mut(),w.as_ptr(),0,SYNCHRONIZE|MUTEX_MODIFY_STATE);
  if h.is_null(){return Err(format!("mutex-open-win32-{}",GetLastError()))}
  let status=WaitForSingleObject(h,wait_ms);
  if matches!(status,0|128){return Ok(Guard(h))}
  let why=if status==0xffff_ffff{format!("mutex-wait-win32-{}",GetLastError())}else{format!("mutex-wait-result-{status}")};
  CloseHandle(h);Err(why)
 }
}
fn legacy_probe(name:&str)->String{
 let w:Vec<_>=name.encode_utf16().chain(Some(0)).collect();
 unsafe{
  let h=CreateMutexW(std::ptr::null_mut(),0,w.as_ptr());
  if h.is_null(){return format!("open-win32-{}",GetLastError())}
  let status=WaitForSingleObject(h,0);
  let ret=if status==0xffff_ffff{format!("wait-win32-{}",GetLastError())}else{format!("wait-result-{status}")};
  if matches!(status,0|128){ReleaseMutex(h);}
  CloseHandle(h);ret
 }
}
fn lock(name:&str)->Option<Guard>{probe_mutex(name,6000).ok()}
struct Guard(Handle);
impl Drop for Guard{fn drop(&mut self){unsafe{ReleaseMutex(self.0);CloseHandle(self.0);}}}
fn same_interactive_user()->bool{let (mut n,mut sid)=(256,0);let mut b=[0u16;256];unsafe{
 GetUserNameW(b.as_mut_ptr(),&mut n)!=0&&(1..=256).contains(&n)&&String::from_utf16_lossy(&b[..n as usize-1]).eq_ignore_ascii_case("watchingdot-example")
 && ProcessIdToSessionId(GetCurrentProcessId(),&mut sid)!=0&&sid!=0
}}
fn now()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
fn command(op:&str)->Option<(&'static str,bool)>{Some(match op{
 "status"=>("status",false),"done"=>("done",false),"look"=>("look",true),
 "clock"=>("launch com.android.deskclock",true),
 "compass"=>("launch com.miui.compass",true),
 "calculator"=>("launch com.miui.calculator",true),_=>return None
})}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Req{nonce:String,op:String,deadline:u64,#[serde(default)]spec:Option<Value>}
fn validated(raw:&[u8],ms:u64)->Option<Req>{
 if raw.len()>512{return None}
 let r:Req=serde_json::from_slice(raw).ok()?;
 (r.nonce.len()==32&&r.nonce.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
 &&r.deadline>=ms&&r.deadline<=ms.saturating_add(48000)&&r.spec.is_none()&&command(&r.op).is_some()).then_some(r)
}
fn plain(path:&Path,max:u64)->Option<Vec<u8>>{
 let file=fs::OpenOptions::new().read(true).custom_flags(0x00200000).open(path).ok()?;
 let m=file.metadata().ok()?; if !m.is_file()||m.file_attributes()&REPARSE!=0||m.len()>max{return None}
 let mut b=vec![];file.take(max+1).read_to_end(&mut b).ok()?;
 (b.len() as u64<=max).then_some(b)
}
fn real_dir(p:&Path)->bool{fs::symlink_metadata(p).is_ok_and(|m|m.is_dir()&&(m.file_attributes()&REPARSE)==0)}
fn publish(path:&Path,bytes:&[u8])->std::io::Result<()>{
 let temp=path.with_extension("next");
 let mut f=fs::OpenOptions::new().create_new(true).write(true).open(&temp)?;
 let result=(||{f.write_all(bytes)?;f.sync_all()?;drop(f);fs::rename(&temp,path)})();
 if result.is_err(){let _=fs::remove_file(temp);}result
}
fn projection(v:Value)->Option<Value>{
 if !v["ok"].is_boolean(){return None}
 let r=&v["result"];
 Some(json!({"ok":v["ok"],"result":{
 "ready":r["ready"].as_bool(),"display_id":r["display_id"].as_u64(),"generation":r["generation"].as_u64(),
 "idle":r["idle"].as_bool(),"owned_by_this_session":r["owned_by_this_session"].as_bool(),
 "user_takeover":r["user_takeover"].as_bool(),"user_stopped":r["user_stopped"].as_bool()
 }}))
}
mod transport;
fn bridge(queue:&Path,r:&Req)->Option<Value>{
 let (cmd,frame)=command(&r.op)?;
 let scratch=queue.join(format!(".{}.capture",r.nonce));
 if fs::create_dir(&scratch).is_err(){return None}
 let file=scratch.join("frame");
 let result=(||{
  let answer=transport::invoke(cmd,frame.then(||file.clone()),Instant::now()+Duration::from_millis(r.deadline.saturating_sub(now()))).ok()?;
  let response=projection(answer)?;
  if frame&&response["ok"]==true{
   let b=plain(&file,CAP)?;
   if !b.starts_with(b"\x89PNG\r\n\x1a\n")&&!b.starts_with(&[255,216,255]){return None}
   publish(&queue.join(format!("{}.image",r.nonce)),&b).ok()?;
  }
  Some(response)
 })();
 let _=fs::remove_file(file);let _=fs::remove_dir(scratch);result
}
fn daemon(queue:PathBuf,mutex:&str)->std::result::Result<(),String>{
 if !real_dir(&queue){return Err("queue-not-plain".into())}
 let _g=probe_mutex(mutex,6000)?;
 let req=queue.join("request.json");let beat=queue.join("broker-alive.txt");let mut last=String::new();let mut pulse=0;
 loop {
  let t=now();
  if t.saturating_sub(pulse)>=4000{publish(&beat,t.to_string().as_bytes()).map_err(|e|format!("heartbeat-write-{:?}",e.raw_os_error()))?;pulse=t;}
  if let Some(r)=plain(&req,512).and_then(|b|validated(&b,t)).filter(|r|r.nonce!=last){
   last=r.nonce.clone();
   let v=bridge(&queue,&r).unwrap_or_else(||json!({"ok":false,"reason":"mcp-unavailable","result":{"ready":false}}));
   if now()<=r.deadline{
    let published=publish(&queue.join(format!("{}.json",r.nonce)),v.to_string().as_bytes()).is_ok();
    let safe=json!({"operation":r.op,"at_ms":now(),"ok":published&&v["ok"]==true});
    let _=publish(&queue.join("native-last-operation.json"),safe.to_string().as_bytes());
   }
  }
  std::thread::sleep(Duration::from_millis(400));
 }
}
fn verify(queue:PathBuf)->Option<()>{
 if !real_dir(&queue){return None}
 let _g=lock(r"Local\WatchingDotVScreenRustManualVerify")?;
 let seq=std::cell::Cell::new(0u8);
 let call=|op:&str|{
  let n=seq.get();seq.set(n+1);
  let nonce=format!("{:016x}{:08x}{:08x}",now(),std::process::id(),n);
  let r=Req{nonce:nonce.clone(),op:op.to_string(),deadline:now()+40000,spec:None};
  let v=bridge(&queue,&r)?;
  let image=queue.join(format!("{nonce}.image"));
  let bytes=fs::metadata(&image).ok().map(|m|m.len()).unwrap_or(0);
  let _=fs::remove_file(image);
  (v["ok"]==true).then_some((v["result"].clone(),bytes))
 };
 let (before,_)=call("status")?;
 if before["ready"]!=true||before["user_takeover"]==true||before["user_stopped"]==true||(!before["display_id"].is_null()&&!(before["idle"]==true&&before["owned_by_this_session"]==true&&before["display_id"].as_u64().is_some_and(|i|i>1))){return None}
 let first=call("clock").map(|x|x.1);
 let (during,_)=call("status")?;
 if during["owned_by_this_session"]!=true||during["idle"]==true||during["user_takeover"]==true||!during["display_id"].as_u64().is_some_and(|i|i>1){return None}
 let second=call("look").map(|x|x.1);
 let after=call("status").map(|x|x.0);
 let ours=after.as_ref().is_some_and(|r|r["owned_by_this_session"]==true&&r["idle"]!=true&&r["user_takeover"]!=true&&r["user_stopped"]!=true&&r["display_id"]==during["display_id"]&&r["generation"]==during["generation"]);
 let done=if ours{call("done")}else{None};
 if done.is_none()||first.unwrap_or(0)<=1000||second.unwrap_or(0)<=1000{return None}
 publish(&queue.join(format!("proof-{}.json",now())),json!({"isolatedDisplay":during["display_id"],"firstBytes":first,"secondBytes":second,"doneAcknowledged":true}).to_string().as_bytes()).ok()?;
 Some(())
}
fn main(){
 if !same_interactive_user(){std::process::exit(2)}
 let a:Vec<_>=std::env::args().skip(1).collect();
 let configured=std::env::var_os("WATCHING_DOT_BRIDGE_ROOT").map(PathBuf::from).filter(|p|p.is_absolute()&&real_dir(p));
 let Some(root)=configured.as_deref() else {std::process::exit(2)};
 let owner=std::env::var_os("WATCHING_DOT_DEVICE_OWNER_HOME").map(PathBuf::from).filter(|p|p.is_absolute());
 let outcome=if a.is_empty(){daemon(root.join("vscreen-queue"),r"Local\WatchingDotVScreenBridge")}
 else if a==["--inspect-live-mutex"]{ let m=match probe_mutex(r"Local\WatchingDotVScreenBridge",0){Ok(_)=>"available".to_string(),Err(e)=>e};let path=root.join("rust-vscreen-preview/mutex-canary.json");publish(&path,json!({"result":m,"legacy":legacy_probe(r"Local\WatchingDotVScreenBridge"),"localAppDataOwnerProfile":owner.as_ref().is_some_and(|home|std::env::var_os("LOCALAPPDATA").as_deref().map(Path::new)==Some(home.join("AppData/Local").as_path())),"tempInUserProfile":owner.as_ref().is_some_and(|home|std::env::temp_dir().starts_with(home)),"queuePlain":real_dir(&root.join("vscreen-queue")),"heartbeatReadable":plain(&root.join("vscreen-queue/broker-alive.txt"),128).is_some()}).to_string().as_bytes()).map_err(|_|"canary-result-path".to_owned())}
 else if a==["--isolated-queue"]{daemon(root.join("rust-vscreen-preview/isolated-queue"),r"Local\WatchingDotVScreenNativeFixture")}
 else if a==["--verify"]{verify(root.join("rust-vscreen-preview/isolated-queue")).ok_or_else(||"verification-not-complete".to_owned())}
 else{Err("invalid-argument".into())};
 if let Err(reason)=outcome{
   if a.is_empty(){
    let log=root.join("vscreen-native-runtime/startup-failure.json");
    let _=publish(&log,json!({"at_ms":now(),"reason":reason}).to_string().as_bytes());
   }
   std::process::exit(1)
 }
}

#[cfg(test)] mod tests{
 use super::*;
 fn q(n:&str,op:&str,d:u64)->Vec<u8>{json!({"nonce":n,"op":op,"deadline":d,"spec":null}).to_string().into_bytes()}
 #[test]fn protocol(){let n="0123456789abcdef0123456789abcdef";assert_eq!(n.len(),32);assert!(validated(&q(n,"clock",111),100).is_some());assert!(validated(&q(n,"obs-window",111),100).is_none());assert!(validated(&q(n,"status",99),100).is_none());assert!(validated(&q(n,"status",48101),100).is_none());assert!(validated(&q("../bad","clock",111),100).is_none());}
 #[test]fn redaction(){let q=projection(json!({"ok":true,"result":{"ready":true,"idle":true,"private":"omit"},"token":"omit"})).unwrap();assert_eq!(q["result"]["idle"],true);assert!(!q.to_string().contains("omit"));}
 #[test]fn atomic_files(){let d=std::env::temp_dir().join(format!("wd-vscreen-test-{}-{}",std::process::id(),now()));fs::create_dir(&d).unwrap();let x=d.join("req.json");publish(&x,b"a").unwrap();assert_eq!(plain(&x,1).unwrap(),b"a");assert!(plain(&x,0).is_none());publish(&x,b"two").unwrap();assert_eq!(plain(&x,3).unwrap(),b"two");fs::remove_file(x).unwrap();fs::remove_dir(d).unwrap();}
}
