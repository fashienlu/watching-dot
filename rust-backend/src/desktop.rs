use super::{Shared,authenticated,csrf,now};
use axum::{Json,extract::{Form,Path,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use serde::Deserialize;
use serde_json::json;
use std::{path::Path as FsPath,fs,io::Write,process::{Command,Stdio},os::windows::{fs::MetadataExt,process::CommandExt},time::{Duration,Instant}};
use tokio::sync::Mutex;
static WINDOW:Mutex<()>=Mutex::const_new(());
#[derive(Deserialize)]pub struct Folder{form_token:String,folder:String}
#[derive(Deserialize)]pub struct Window{form_token:String,window:String}
fn hidden(exe:&str,args:&[&str])->Option<Vec<u8>>{
 let root=std::env::var_os("SystemRoot").map(std::path::PathBuf::from)?;
 let mut proc=Command::new(root.join("System32").join(exe)).creation_flags(0x08000000).args(args)
   .stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
 use std::io::Read;
 let mut pipe=proc.stdout.take()?.take(1048577);
 let read=std::thread::spawn(move||{let mut b=Vec::new();pipe.read_to_end(&mut b).ok()?;(b.len()<1048577).then_some(b)});
 let u=Instant::now()+Duration::from_secs(4);
 loop{
  if let Ok(Some(exit))=proc.try_wait(){if !exit.success(){let mut e=Vec::new();if let Some(p)=proc.stderr.take(){let _=p.take(2048).read_to_end(&mut e);}let safe=e.iter().copied().filter(|x|x.is_ascii()).collect::<Vec<_>>();eprintln!("Windows helper {exe} exited: {:?}; {}",exit.code(),String::from_utf8_lossy(&safe));}return if exit.success(){read.join().ok().flatten()}else{None}}
  if Instant::now()>=u{let _=proc.kill();let _=proc.wait();return None}std::thread::sleep(Duration::from_millis(45));
 }
}
fn windows_task(n:&str)->Option<()>{
 if !matches!(n,"Big Console OBS Window Bridge"|"Big Console Browse Desktop"|"Big Console Browse Replay"|"Big Console Browse Camera"|"Big Console Browse ZTE"){return None}
 if hidden("schtasks.exe",&["/Run","/TN",n]).is_some(){return Some(())}
 let ps=r"C:\Program Files\WindowsApps\OpenAI.CodexPrimaryRuntime.v26-1210-742-0_26.1210.742.0_x64__3k8sg7r9htsxt\dependencies\native\powershell\pwsh.exe";
 let script=format!("$ErrorActionPreference='Stop'; Start-ScheduledTask -TaskName '{n}'");
 let mut child=Command::new(ps).creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",&script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().ok()?;
 let until=Instant::now()+Duration::from_secs(4);
 loop{
  if let Ok(Some(exit))=child.try_wait(){if !exit.success(){use std::io::Read;let mut e=Vec::new();if let Some(p)=child.stderr.take(){let _=p.take(2200).read_to_end(&mut e);}eprintln!("Scheduled task diagnostic: {}",String::from_utf8_lossy(&e));}return exit.success().then_some(())}
  if Instant::now()>=until{let _=child.kill();let _=child.wait();return None}
  std::thread::sleep(Duration::from_millis(45));
 }
}
fn folder_mapping(service:&str,key:&str)->Option<(&'static str,&'static str)>{
 match(service,key){
 ("obs-desktop","recordings")=>Some((r"D:\OBS_Replay\Managed\Desktop","Big Console Browse Desktop")),
 ("obs-desktop","replay")=>Some((r"D:\OBS_Replay\Managed\Desktop\Replay","Big Console Browse Replay")),
 ("obs-camera","recordings")=>Some((r"D:\OBS_Replay\Managed\Camera","Big Console Browse Camera")),
 _=>None}
}
fn verified_dir(f:&str)->Option<()>{
 let p=FsPath::new(f);let m=fs::symlink_metadata(p).ok()?;
 if !m.is_dir()||m.file_attributes()&0x400!=0{return None}
 if !fs::canonicalize(p).ok()?.to_string_lossy().trim_start_matches(r"\\?\").eq_ignore_ascii_case(f){return None}
 Some(())
}
pub async fn folder(State(a):State<Shared>,Path(id):Path<String>,h:HeaderMap,Form(f):Form<Folder>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Some((path,task))=folder_mapping(&id,&f.folder)else{return StatusCode::BAD_REQUEST.into_response()};
 open_archive(&a,path,task).await
}
pub(crate) async fn open_archive(a:&Shared,path:&'static str,task:&'static str)->Response{
 if !a.ops.windows_enabled(){return (StatusCode::NOT_IMPLEMENTED,"预览不打开 Big 的桌面目录。").into_response()}
 let r=tokio::task::spawn_blocking(move||{verified_dir(path)?;Some(windows_task(task).is_some())}).await.ok().flatten();
 let r=match r{Some(true)=>Some(()),Some(false)=>super::vscreen::folder_fallback(a.root.clone(),task).await,None=>None};
 match r{
   Some(())=>Json(json!({"ok":true,"path":path})).into_response(),None=>(StatusCode::CONFLICT,"未确认 Big 可打开该录像目录。").into_response()
 }
}
fn listener(rows:&str,port:u16)->Option<u32>{
 let mut ids=std::collections::HashSet::new();
 for l in rows.lines(){let c=l.split_whitespace().collect::<Vec<_>>();
 if c.len()==5&&c[0]=="TCP"&&c[3]=="LISTENING"&&c[1].rsplit_once(':').and_then(|(_,n)|n.parse::<u16>().ok())==Some(port){ids.insert(c[4].parse::<u32>().ok()?);}}
 if ids.len()>1{return None} Some(ids.into_iter().next().unwrap_or(0))
}
fn allowed(id:&str,cmd:&str)->bool{
 (id=="both"&&cmd=="query")||(matches!(id,"obs-camera"|"obs-desktop")&&matches!(cmd,"query"|"show"|"hide"))
}
async fn call(a:Shared,h:HeaderMap,id:String,b:Window)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !csrf(&h,&b.form_token){return StatusCode::FORBIDDEN.into_response()}
 if !allowed(&id,&b.window){return StatusCode::BAD_REQUEST.into_response()}
 if !a.ops.windows_enabled(){return (StatusCode::NOT_IMPLEMENTED,"隔离预览不操作桌面窗口。").into_response()}
 let Ok(_busy)=WINDOW.try_lock()else{return StatusCode::CONFLICT.into_response()};
 let Some(raw)=tokio::task::spawn_blocking(||hidden("netstat.exe",&["-ano","-p","tcp"])).await.ok().flatten()else{return StatusCode::CONFLICT.into_response()};
 let r=String::from_utf8_lossy(&raw);
 let (Some(d),Some(c))=(listener(&r,28615),listener(&r,28616))else{return StatusCode::CONFLICT.into_response()};
 if d==0&&c==0{return Json(json!({"ok":false,"states":{"obs-desktop":"missing","obs-camera":"missing"}})).into_response()}
 let n=hex::encode(rand::random::<[u8;16]>());
 let data=a.root.join("data");
 let request=data.join("obs-window-request.txt");let temp=data.join(format!("obs-window-request.{n}.next"));
 let reply=data.join(format!("obs-window-reply-{n}.txt"));
 let content=format!("{n}|{}|{id}|{}|{d}|{c}",now()+11000,b.window);
 let published=(|| -> std::io::Result<()>{
   let mut f=fs::OpenOptions::new().create_new(true).write(true).open(&temp)?;
   f.write_all(content.as_bytes())?;f.sync_all()?;drop(f);
   fs::hard_link(&temp,&request)
 })();
 let _=fs::remove_file(temp);
 if published.is_err(){return (StatusCode::CONFLICT,"有一个桌面窗口请求尚未结束。").into_response()}
 let result=async{
    if tokio::task::spawn_blocking(||windows_task("Big Console OBS Window Bridge")).await.ok().flatten().is_none(){super::vscreen::windows_fallback(a.root.clone()).await?;}
    let end=Instant::now()+Duration::from_millis(6500);
    loop{
     if let Ok(s)=tokio::fs::read_to_string(&reply).await{
      let f=s.trim_start_matches('\u{feff}').trim().split('|').collect::<Vec<_>>();
      if f.len()!=4||f[0]!=n||![f[2],f[3]].iter().all(|x|matches!(*x,"visible"|"hidden"|"missing")){eprintln!("Unexpected OBS window bridge reply format");return None}
      return Some(json!({"ok":f[1]=="ok","states":{"obs-desktop":f[2],"obs-camera":f[3]}}))
     }
     if Instant::now()>=end{eprintln!("OBS window bridge did not return");return None}
     tokio::time::sleep(Duration::from_millis(120)).await;
    }
 }.await;
 if fs::read_to_string(&request).ok().as_deref()==Some(&content){let _=fs::remove_file(request);}
 let _=fs::remove_file(reply);
 if let Some(r)=result{Json(r).into_response()}else{(StatusCode::CONFLICT,"未确认可交互的 Big 桌面窗口。").into_response()}
}
pub async fn query(State(a):State<Shared>,h:HeaderMap,Form(b):Form<Window>)->Response{call(a,h,"both".into(),b).await}
pub async fn window(State(a):State<Shared>,Path(id):Path<String>,h:HeaderMap,Form(b):Form<Window>)->Response{call(a,h,id,b).await}
#[cfg(test)]mod tests{use super::*;
 #[test]fn allows_only_registered_operations(){
   assert!(folder_mapping("obs-desktop","replay").is_some());
   assert!(folder_mapping("obs-camera","replay").is_none());
   assert!(folder_mapping("obs-desktop","../../").is_none());
   assert!(allowed("both","query")&&!allowed("both","show"));
   assert_eq!(listener("TCP 127.0.0.1:28615 0.0.0.0:0 LISTENING 400\r\nTCP 0.0.0.0:10000 0.0.0.0:0 LISTENING 900",28615),Some(400));
 }
}

