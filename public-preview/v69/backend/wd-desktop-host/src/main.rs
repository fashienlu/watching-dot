mod managed;
mod public_ingress;
use std::{ffi::c_void,io::{self,BufRead,Write,Read},ptr::{null,null_mut},time::{SystemTime,UNIX_EPOCH}};
use serde_json::{Value as V,json};
use windows_sys::Win32::Networking::WinHttp::*;
const DOMAIN:&str="127.0.0.1";
const CONSOLE:&str="https://127.0.0.1:28446/wd";
type Result<T>=std::result::Result<T,&'static str>;
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
struct Handle(*mut c_void);
impl Drop for Handle{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
fn handle(p:*mut c_void)->Result<Handle>{if p.is_null(){Err("连接初始化失败")}else{Ok(Handle(p))}}
fn require(ok:bool,msg:&'static str)->Result<()>{if ok{Ok(())}else{Err(msg)}}
struct Client{connection:Handle,_session:Handle,token:String,origin:String}
impl Client{
 fn open(host:&str,port:u16,origin:String)->Result<Self>{unsafe{
  let session=handle(WinHttpOpen(wide("WatchingDot/33.5").as_ptr(),WINHTTP_ACCESS_TYPE_NO_PROXY,null(),null(),0))?;
  require(WinHttpSetTimeouts(session.0,3000,3000,4000,5000)!=0,"连接超时配置失败")?;
  let connection=handle(WinHttpConnect(session.0,wide(host).as_ptr(),port,0))?;
  Ok(Self{connection,_session:session,token:String::new(),origin})
 }}
 fn exchange(&self,path:&str,body:Option<&str>)->Result<(u32,Vec<u8>)>{unsafe{
  let method=if body.is_some(){"POST"}else{"GET"};
  let r=handle(WinHttpOpenRequest(self.connection.0,wide(method).as_ptr(),wide(path).as_ptr(),null(),null(),null(),WINHTTP_FLAG_SECURE))?;
  let policy=WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
  require(WinHttpSetOption(r.0,WINHTTP_OPTION_REDIRECT_POLICY,(&policy as *const u32).cast(),4)!=0,"重定向保护不可用")?;
  let header_string=if body.is_some(){format!("Content-Type: application/x-www-form-urlencoded\r\nOrigin: {}\r\n",self.origin)}else{"Cache-Control: no-cache\r\n".into()}; let headers=wide(&header_string);
  let bytes=body.unwrap_or("").as_bytes();
  require(WinHttpSendRequest(r.0,headers.as_ptr(),(headers.len()-1) as u32,bytes.as_ptr().cast(),bytes.len() as u32,bytes.len() as u32,0)!=0 && WinHttpReceiveResponse(r.0,null_mut())!=0,"无法建立受信 HTTPS 会话")?;
  let mut code=0u32;
  require(WinHttpQueryHeaders(r.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,null(),(&mut code as *mut u32).cast(),&mut 4,null_mut())!=0,"未收到状态码")?;
  let mut out=Vec::new();let mut buf=[0u8;8192];
  loop{let mut n=0;require(WinHttpReadData(r.0,buf.as_mut_ptr().cast(),8192,&mut n)!=0,"连接中断")?;
   if n==0{break} require(out.len()+n as usize<=2_097_152,"响应过大")?;out.extend_from_slice(&buf[..n as usize]);}
  Ok((code,out))
 }}
 fn login(&mut self)->Result<()>{
  let (code,html)=self.exchange("/react/",None)?;
  require(code==200,"请检查 MagicDNS 访问权限")?;
  let html=std::str::from_utf8(&html).map_err(|_|"控制台格式错误")?;
  let t=html.split_once("name=\"console-form\" content=\"").and_then(|(_,s)|s.split_once('"')).ok_or("未获得桌面授权")?.0;
  require((40..=60).contains(&t.len())&&t.bytes().all(|c|c.is_ascii_alphanumeric()||b"_-".contains(&c)),"会话校验失败")?;
  self.token=t.into();Ok(())
 }
 fn snapshot(&mut self)->Result<V>{
  if self.token.is_empty(){self.login()?}
  let (mut code,mut raw)=self.exchange("/api/status",None)?;
  if matches!(code,401|403){self.login()?;(code,raw)=self.exchange("/api/status",None)?;}
  require(code==200,"无法读取 Big 状态")?;
  let data:V=serde_json::from_slice(&raw).map_err(|_|"响应格式无效")?;
  snapshot(&data)
 }
 fn action(&mut self,id:&str,op:&str)->Result<()>{
  let snap=self.snapshot()?;
  require(allowed(&snap,id,op),"状态已变化或无权执行，请刷新")?;
  if id=="obs-camera"&&snap["services"].as_array().is_some_and(|a|a.iter().any(|r|r["id"]==id&&r["mode"]=="zte-native")){
   let (code,raw)=self.exchange("/api/services/obs-camera/native/status",None)?;
   let status:V=serde_json::from_slice(&raw).map_err(|_|"invalid native status")?;
   require(code==200&&native_allowed(&status,op),"native status changed; refresh")?;
   let (code,raw)=self.exchange("/api/services/obs-camera/native/control",Some(&format!("action={op}&form_token={}",self.token)))?;
   let receipt:V=serde_json::from_slice(&raw).map_err(|_|"invalid native receipt")?;
   return require((200..300).contains(&code)&&receipt["accepted"]==true,"native control not accepted; no retry");
  }
  let (code,data)=self.exchange(&format!("/api/services/{id}/action"),Some(&format!("action={op}&form_token={}",self.token)))?;
  let ticket:V=serde_json::from_slice(&data).map_err(|_|"无有效回执，未重发")?;
  require(code==202&&ticket["id"]==id&&ticket["action"]==op&&ticket["at"].is_number(),"操作未获确认，未重发")
 }
}
fn snapshot(d:&V)->Result<V>{
 let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"系统时间无效")?.as_millis() as u64;
 let at=d["at"].as_u64().ok_or("状态时间无效")?;
 let active=d["error"].is_null()&&d["operation"]["state"]!="working"&&now.saturating_sub(at)<20000&&at.saturating_sub(now)<5000;
 let mut services=Vec::new();let mut controls=Vec::new();
 for row in d["services"].as_array().ok_or("服务列表无效")?{
  let id=row["id"].as_str().ok_or("服务编号无效")?;
  require(!id.is_empty()&&id.len()<=80&&id.bytes().all(|c|c.is_ascii_alphanumeric()||b"_-".contains(&c))&&row["name"].is_string()&&row["status"].is_string(),"服务字段无效")?;
  let label=row["label"].as_str().unwrap_or(row["status"].as_str().unwrap());
  services.push(json!({"id":id,"name":row["name"],"status":row["status"],"label":label,"detail":row["detail"].as_str(),"parentId":row["parentId"],"mode":row["mode"],"controlPending":row["controlPending"]==true}));
  if active&&row["controlPending"]!=true&&(if row["mode"]=="zte-native"{id=="obs-camera"}else{d["controls"].as_array().is_some_and(|a|a.contains(&row["id"]))}){controls.push(id)}
 }
 Ok(json!({"at":at,"services":services,"controls":controls}))
}
fn native_allowed(v:&V,op:&str)->bool{
 matches!(op,"start"|"stop"|"restart")&&v["stale"]!=true&&v["online"]==true&&v["capture"].as_str().is_some_and(|x|x!="offline")&&v.get("pending").is_some_and(V::is_null)&&v["enabled"].as_bool()==Some(op!="start")
}
fn allowed(s:&V,id:&str,op:&str)->bool{
 if !s["controls"].as_array().is_some_and(|a|a.iter().any(|k|k==id)){return false}
 let Some(rows)=s["services"].as_array() else{return false};
 let Some(r)=rows.iter().find(|r|r["id"]==id) else{return false};
 let state=r["status"].as_str().unwrap_or("");
 let compatible=match op{"start"=>matches!(state,"stopped"|"disabled"|"inactive"),"restart"|"stop"=>matches!(state,"running"|"healthy"),_=>false};
 let parent=if id=="relay"{Some("obs-camera")}else{r["parentId"].as_str()};
 compatible&&(op=="stop"||(id=="obs-notifier"&&op=="start")||parent.is_none_or(|p|rows.iter().any(|r|r["id"]==p&&r["status"]=="healthy")))
}
fn run(c:&mut Client,web:&mut bool,msg:&V)->Result<V>{
 match msg["op"].as_str(){
  Some("status")=>{},
  Some("web")=>*web=msg["enabled"].as_bool().ok_or("入口参数无效")?,
  Some("action")=>c.action(msg["id"].as_str().unwrap_or(""),msg["action"].as_str().unwrap_or(""))?,
  _=>return Err("不支持的桌面操作")
 }
 Ok(json!({"ok":true,"web":*web,"url":web.then_some(CONSOLE),"snapshot":c.snapshot()?}))
}
fn main(){
 let mode=std::env::args().nth(1); if mode.as_deref()==Some("--verify-local-transport"){let result=Client::open("127.0.0.1",28447,"https://127.0.0.1:28447".into()).and_then(|mut c|c.snapshot()); match result {Ok(s)=>println!("{}",json!({"ok":true,"services":s["services"].as_array().map_or(0,|v|v.len()),"noProcessStarted":true})),Err(e)=>{println!("{}",json!({"ok":false,"error":e}));std::process::exit(1)}}return;} if !matches!(mode.as_deref(),Some("--desktop-session"|"--verify-owned-session")){return}
 let fixture_verify=mode.as_deref()==Some("--verify-owned-session");
 let mut owned=match managed::Owned::start(){Ok(o)=>Some(o),Err(e)=>{println!("{}",json!({"ok":false,"error":e}));return}};
 let (hostname,port,origin)=match owned.as_ref(){Some(o)=>("127.0.0.1",o.local_port,o.endpoint()),None=>return};
 let Ok(mut c)=Client::open(hostname,port,origin) else{return};
 let mut web=owned.as_ref().is_none_or(|o|o.web);
 let mut input=io::stdin().lock();let mut output=io::stdout().lock();
 loop{
  let mut line=String::new();
  if !matches!(input.by_ref().take(4097).read_line(&mut line),Ok(1..=4096)){break}
  let Ok(msg)=serde_json::from_str::<V>(&line) else{break};
  let exit=msg["op"]=="exit";
  let reply=if exit{json!({"ok":true,"web":web})}else if msg["op"]=="init"{json!({"ok":true,"web":web,"localOrigin":owned.as_ref().map(|o|o.endpoint()),"backendPid":owned.as_ref().map(|o|o.pid()),"desktopCapability":owned.as_ref().map(|o|o.owner_cap())})}
  else if let Some(o)=owned.as_mut(){
   let result=(||->Result<V>{
    if msg["op"]=="direct-lease"{
        let ack=o.direct(&msg["job"])?;
        return Ok(json!({"ok":true,"web":web,"ack":ack,"backendPid":o.pid()}))
    }
    if msg["op"]=="web"{o.set_web(msg["enabled"].as_bool().ok_or("invalid web state")?)?;web=o.web;}
    else if msg["op"]=="action"{c.action(msg["id"].as_str().unwrap_or(""),msg["action"].as_str().unwrap_or(""))?;}
    else if msg["op"]!="status"{return Err("unsupported request")}
    let snapshot=if fixture_verify{V::Null}else{c.snapshot()?};
    Ok(json!({"ok":true,"web":web,"url":web.then(||o.console()),"snapshot":snapshot,"backendPid":o.pid()}))
   })();result.unwrap_or_else(|e|json!({"ok":false,"error":e}))
  }else if msg["op"]=="web"{json!({"ok":false,"error":"remote clients cannot change the local Web listener"})}
  else{run(&mut c,&mut web,&msg).unwrap_or_else(|e|json!({"ok":false,"error":e}))};
  if writeln!(output,"{reply}").and_then(|_|output.flush()).is_err()||exit{break}
 }
}

#[cfg(test)]
mod tests {
 use super::*;
 fn data()->V{
 let t=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
 json!({"at":t,"controls":["demo"],"services":[{"id":"demo","status":"healthy","name":"demo"}]})
 }
 #[test] fn permissions(){
 let s=snapshot(&data()).unwrap();
 assert!(allowed(&s,"demo","stop"));
 for op in ["start","delete","stop&extra"]{assert!(!allowed(&s,"demo",op))}
 assert!(!allowed(&s,"unknown","restart"));
 }
 #[test] fn stale_or_busy(){
 for (key,value) in [("at",json!(0)),("operation",json!({"state":"working"})),("error",json!("offline")),("controls",V::Null)]{
 let mut d=data();d[key]=value;assert!(!allowed(&snapshot(&d).unwrap(),"demo","stop"));
 }}
 #[test] fn dependencies(){
 let mut d=data();d["services"][0]["parentId"]=json!("missing");
 assert!(!allowed(&snapshot(&d).unwrap(),"demo","restart"));
 for (key,value) in [("mode",json!("zte-native")),("controlPending",json!(true))]{
 let mut d=data();d["services"][0][key]=value;assert!(!allowed(&snapshot(&d).unwrap(),"demo","stop"));
 }}
 #[test] fn camera_controls_only_when_fresh_and_known(){
   let mut d=data();d["services"][0]=json!({"id":"obs-camera","status":"healthy","name":"camera","mode":"zte-native"});d["controls"]=json!([]);
   let s=snapshot(&d).unwrap();assert!(allowed(&s,"obs-camera","stop"));assert!(!allowed(&s,"obs-camera","start"));assert_eq!(s["services"][0]["mode"],"zte-native");
   d["services"][0]["controlPending"]=json!(true);assert!(!allowed(&snapshot(&d).unwrap(),"obs-camera","stop"));
   let mut v=json!({"online":true,"capture":"recording","pending":null,"enabled":true,"stale":false});assert!(native_allowed(&v,"stop"));assert!(native_allowed(&v,"restart"));assert!(!native_allowed(&v,"start"));
   v["pending"]=json!({"id":"123"});assert!(!native_allowed(&v,"stop"));v["pending"]=V::Null;v["stale"]=json!(true);assert!(!native_allowed(&v,"stop"));v["stale"]=json!(false);v["enabled"]=json!(false);assert!(native_allowed(&v,"start"));
 }
 #[test] fn malformed(){
 let mut d=data();d["services"][0]["id"]=json!("../secret");assert!(snapshot(&d).is_err());assert!(snapshot(&V::Null).is_err());
 }
}