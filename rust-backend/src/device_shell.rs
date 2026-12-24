use super::*;
// One administrator, one explicitly registered device. No host shell or user argv.
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line{form_token:String,command:String}
struct Cancel(Arc<AtomicBool>);
impl Drop for Cancel{fn drop(&mut self){self.0.store(true,Ordering::Release)}}
const LIMIT:usize=65536;
const FIXED:[&str;10]=["shell","-T","-e","none","toybox","timeout","-k","1","8","sh"];
fn valid(line:&str)->bool{!line.trim().is_empty()&&line.len()<=4096&&!line.contains('\0')}
fn execute(s:&Spec,line:String,stop:Arc<AtomicBool>)->Result<serde_json::Value,&'static str>{
 identify(s).ok_or("已登记设备未连接或身份不符")?;
 if stop.load(Ordering::Acquire){return Err("已取消")}
 let mut child=Command::new(ADB).creation_flags(0x08000000)
 .args(["-H","127.0.0.1","-P","5037","-s",s.address]).args(FIXED).arg("-s")
 .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_|"无法启动 ADB")?;
 let mut writer=child.stdin.take().unwrap();
 let input=std::thread::spawn(move||writer.write_all(format!("{}\n",line.replace("\r\n","\n")).as_bytes()));
 fn reader(mut pipe:impl Read+Send+'static)->std::thread::JoinHandle<std::io::Result<Vec<u8>>>{
 std::thread::spawn(move||{let mut buf=vec![];pipe.by_ref().take(LIMIT as u64+1).read_to_end(&mut buf)?;Ok(buf)})
 }
 let out=reader(child.stdout.take().unwrap());let err=reader(child.stderr.take().unwrap());
 let deadline=Instant::now()+Duration::from_secs(11);
 let exit=loop{
 if let Ok(Some(status))=child.try_wait(){break status.code().unwrap_or(-1)}
 if stop.load(Ordering::Acquire)||Instant::now()>=deadline{
 let _=child.kill();let _=child.wait();return Err("等待已结束，设备端结果未确认")
 }
 std::thread::sleep(Duration::from_millis(40))
 };
 if !matches!(input.join(),Ok(Ok(()))){return Err("设备输入中断")}
 let mut a=out.join().ok().and_then(Result::ok).ok_or("输出中断")?;
 let b=err.join().ok().and_then(Result::ok).ok_or("错误流中断")?;
 if !a.is_empty()&&!b.is_empty(){a.push(b'\n')}
 a.extend(b);let truncated=a.len()>LIMIT;a.truncate(LIMIT);
 Ok(json!({"exit":exit,"output":String::from_utf8_lossy(&a),"truncated":truncated}))
}
pub async fn post_line(State(a):State<Shared>,Path(device):Path<String>,h:HeaderMap,Form(body):Form<Line>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !a.scope.private||h.get(header::ORIGIN).is_none_or(|v|v=="null")||h.get("sec-fetch-site").is_some_and(|v|v!="same-origin")||!csrf(&h,&body.form_token)||h.get("x-wd-shell").is_none_or(|v|v!="android"){return StatusCode::FORBIDDEN.into_response()}
 let Some(s)=spec(&device)else{return StatusCode::NOT_FOUND.into_response()};
 if !valid(&body.command){return fault(StatusCode::BAD_REQUEST,"请输入 1 至 4096 字节的命令")}
 let cancel=Cancel(Arc::new(AtomicBool::new(false)));let signal=cancel.0.clone();
 let result=tokio::task::spawn_blocking(move||{
 let Ok(_lock)=a.devices.lock(s).try_lock()else{return Err("设备正忙，请稍后再试")};
 execute(s,body.command,signal)
 }).await;
 drop(cancel);
 match result{Ok(Ok(v))=>Json(v).into_response(),Ok(Err(msg))=>fault(StatusCode::CONFLICT,msg),_=>fault(StatusCode::INTERNAL_SERVER_ERROR,"命令结果未知")}
}
#[cfg(test)] mod tests{
 use super::*;
 #[test]fn bounds(){assert!(!valid(" "));assert!(!valid("x\0y"));assert!(!valid(&"a".repeat(4097)));assert!(valid("echo hello | wc -c"));assert!(spec("localhost").is_none());}
 #[test]#[ignore]fn versions(){for key in ["flip","tv","zte"]{
 let r=execute(spec(key).unwrap(),"getprop ro.build.version.release".into(),Default::default()).unwrap();assert_eq!(r["exit"],0);println!("{} {}",key,r["output"].as_str().unwrap().trim());
 }}
}



#[cfg(test)]
mod gate_tests{
 use super::*;
 use crate::{App,Attempt,Auth,operations,network,vscreen,random_token};
 #[tokio::test]
 #[ignore]
 async fn signed_read_only(){
 let token=random_token();let sid=random_token();let host="127.0.0.1:18446";
 let a=Arc::new(App{scope:network::Scope{private:true,port:18446},flutter_home:false,root:Default::default(),assets:Default::default(),page:String::new(),auth:None,passwordless:false,sessions:Mutex::new(crate::SessionCache::from_expirations(HashMap::from([(sid.clone(),Instant::now()+Duration::from_secs(30))]))),limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),snapshot:Default::default(),ops:Arc::new(operations::Queue::new(false)),devices:DeviceState::default(),virtual_view:vscreen::Virtual::default()});
 let mut h=HeaderMap::new();
 let call=|dev:&str,headers,form_token:String|post_line(State(a.clone()),Path(dev.to_owned()),headers,Form(Line{command:"getprop ro.build.version.release".to_owned(),form_token}));
 assert_eq!(call("tv",h.clone(),token.clone()).await.status(),401);
 h.insert(header::COOKIE,format!("__Host-wd-rust={sid}; __Host-wd-rust-form={token}").parse().unwrap());
 h.insert(header::HOST,host.parse().unwrap());
 h.insert("x-wd-shell","android".parse().unwrap());
 assert_eq!(call("tv",h.clone(),token.clone()).await.status(),403);
 h.insert(header::ORIGIN,"https://invalid.test".parse().unwrap());
 assert_eq!(call("tv",h.clone(),token.clone()).await.status(),403);
 h.insert(header::ORIGIN,format!("https://{host}").parse().unwrap());
 assert_eq!(call("tv",h.clone(),random_token()).await.status(),403);
 assert_eq!(call("elsewhere",h.clone(),token.clone()).await.status(),404);
 for d in ["tv","zte","flip"]{
 let response=call(d,h.clone(),token.clone()).await;
 assert_eq!(response.status(),200);
 let json:serde_json::Value=serde_json::from_slice(&axum::body::to_bytes(response.into_body(),1024).await.unwrap()).unwrap();
 assert_eq!(json["exit"],0);
 }
 a.sessions.lock().await.clear();
 assert_eq!(call("tv",h,token).await.status(),401);
 }
}
