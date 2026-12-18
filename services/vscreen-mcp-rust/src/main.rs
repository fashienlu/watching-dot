
use serde_json::{Value,json};
use base64::{Engine,engine::general_purpose::STANDARD};
use sha2::{Sha256,Digest};
use std::{fs,io::{Read,Write},net::{SocketAddr,TcpStream},os::windows::process::CommandExt,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,Instant}};
const MAX:usize=6*1024*1024;
type Result<T>=std::result::Result<T,&'static str>;
#[repr(C)]struct Blob{len:u32,ptr:*mut u8}
#[link(name="crypt32")]unsafe extern "system"{fn CryptUnprotectData(i:*const Blob,description:*mut *mut u16,entropy:*const Blob,res:*mut u8,prompt:*mut u8,flags:u32,o:*mut Blob)->i32;}
#[link(name="kernel32")]unsafe extern "system"{fn LocalFree(p:*mut u8)->*mut u8;}
fn secret(path:&Path)->Result<String>{
 let mut cipher=hex::decode(fs::read_to_string(path).map_err(|_|"credential-access")?.trim()).map_err(|_|"credential-format")?;
 if cipher.len()>8192{return Err("credential-size")}
 let i=Blob{len:cipher.len() as u32,ptr:cipher.as_mut_ptr()};
 let mut o=Blob{len:0,ptr:std::ptr::null_mut()};
 unsafe{
  if CryptUnprotectData(&i,std::ptr::null_mut(),std::ptr::null(),std::ptr::null_mut(),std::ptr::null_mut(),1,&mut o)==0{return Err("credential-access")}
  if o.ptr.is_null(){return Err("credential-access")}
  let b=std::slice::from_raw_parts_mut(o.ptr,o.len as usize);
  let s=if b.len()<=512&&b.len()%2==0{String::from_utf16(&b.chunks_exact(2).map(|x|u16::from_le_bytes([x[0],x[1]])).collect::<Vec<_>>()).ok()}else{None};
  b.fill(0);LocalFree(o.ptr);
  let s=s.ok_or("credential-format")?;
  if s.is_empty()||!s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){return Err("credential-format")}
  Ok(s)
 }
}
fn read_limited(p:&Path,n:u64)->Result<String>{let mut s=String::new();fs::File::open(p).map_err(|_|"config-open")?.take(n+1).read_to_string(&mut s).map_err(|_|"config-format")?;if s.len() as u64>n{return Err("config-limit")}Ok(s)}
fn configured_absolute(name:&str)->Option<PathBuf>{
 let p=PathBuf::from(std::env::var_os(name)?);
 p.is_absolute().then_some(p)
}
fn adb(args:&[&str])->Result<String>{
 let exe=configured_absolute("WATCHING_DOT_ADB_EXE").filter(|p|p.is_file()&&p.file_name().is_some_and(|n|n.eq_ignore_ascii_case("adb.exe"))).ok_or("adb-not-configured")?;
 let mut c=Command::new(exe).creation_flags(0x08000000).env("ADB_MDNS_AUTO_CONNECT","0").args(args).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|_|"adb-spawn")?;
 let o=c.stdout.take().ok_or("adb-pipe")?;
 let j=std::thread::spawn(move||{let mut b=String::new();o.take(16385).read_to_string(&mut b).ok()?;(b.len()<=16384).then_some(b)});
 let until=Instant::now()+Duration::from_secs(5);
 loop{
  if let Some(s)=c.try_wait().map_err(|_|"adb-wait")?{if !s.success(){return Err("adb-exit")}break}
  if Instant::now()>=until{let _=c.kill();let _=c.wait();return Err("adb-timeout")}
  std::thread::sleep(Duration::from_millis(25));
 }
 j.join().ok().flatten().ok_or("adb-output")
}
fn enrolled_addr(s:&str)->bool{let Ok(SocketAddr::V4(a))=s.parse::<SocketAddr>()else{return false};a.ip().octets()[..3]==[192,168,3]&&a.port()>=1000}
fn candidates<'a>(output:&'a str,exact:&str)->Vec<&'a str>{
 output.lines().filter_map(|l|{let mut i=l.split_ascii_whitespace();let serial=i.next()?;if i.next()!=Some("device")||(!enrolled_addr(serial)&&serial!=exact){return None}
 let tags=i.collect::<Vec<_>>();["product:bixi","model:2505APX7BC","device:bixi"].iter().all(|k|tags.contains(k)).then_some(serial)}).collect()
}
fn identity(exact:&str,pin:&str)->Result<String>{
 for s in candidates(&adb(&["devices","-l"])?,exact).into_iter().take(12){
  if let Ok(text)=adb(&["-s",s,"shell","getprop ro.product.marketname; getprop ro.serialno"]){
   let x:Vec<_>=text.lines().map(str::trim).collect();
   if x.len()==2&&x[0]=="Xiaomi MIX Flip 2"&&hex::encode(Sha256::digest(x[1].as_bytes()))==pin{return Ok(s.to_owned())}
  }
 }
 Err("device-identity")
}
struct Forward{device:String,port:u16}
impl Drop for Forward{fn drop(&mut self){let _=adb(&["-s",&self.device,"forward","--remove",&format!("tcp:{}",self.port)]);}}
fn valid_header(v:&str)->bool{!v.is_empty()&&v.len()<=512&&v.bytes().all(|c|(33..=126).contains(&c))}
struct Response{status:u16,session:Option<String>,body:Vec<u8>}
fn chunks(mut input:&[u8])->Result<Vec<u8>>{
 let mut out=vec![];
 loop{
  let pos=input.windows(2).position(|x|x==b"\r\n").ok_or("http-chunk")?;
  let size=std::str::from_utf8(&input[..pos]).map_err(|_|"http-chunk")?.split(';').next().ok_or("http-chunk")?;
  let n=usize::from_str_radix(size,16).map_err(|_|"http-chunk")?;
  input=&input[pos+2..];if n==0{return Ok(out)}
  if input.len()<n.saturating_add(2)||input.get(n..n+2)!=Some(b"\r\n")||out.len().saturating_add(n)>MAX{return Err("http-chunk")}
  out.extend_from_slice(&input[..n]);input=&input[n+2..];
 }
}
fn parse_response(raw:&[u8])->Result<Response>{
 let stop=raw.windows(4).position(|x|x==b"\r\n\r\n").ok_or("http-headers")?;
 if stop>16384{return Err("http-headers")}
 let mut lines=std::str::from_utf8(&raw[..stop]).map_err(|_|"http-headers")?.split("\r\n");
 let status=lines.next().and_then(|x|x.split(' ').nth(1)).and_then(|x|x.parse().ok()).ok_or("http-status")?;
 let mut length=None;let mut chunked=false;let mut session=None;
 for line in lines{
  let (k,v)=line.split_once(':').ok_or("http-header")?;let v=v.trim();
  if k.eq_ignore_ascii_case("mcp-session-id"){if session.is_some()||!valid_header(v){return Err("http-session")}session=Some(v.to_string())}
  if k.eq_ignore_ascii_case("content-length"){if length.is_some(){return Err("http-length")}length=Some(v.parse::<usize>().map_err(|_|"http-length")?)}
  if k.eq_ignore_ascii_case("transfer-encoding"){if !v.eq_ignore_ascii_case("chunked"){return Err("http-transfer")}chunked=true}
 }
 let rest=&raw[stop+4..];if rest.len()>MAX||(chunked&&length.is_some()){return Err("http-length")}
 let body=if chunked{chunks(rest)?}else{if length.is_some_and(|n|n!=rest.len()){return Err("http-length")}rest.to_vec()};
 Ok(Response{status,session,body})
}
fn wire(port:u16,path:&str,post:Option<&Value>,token:Option<&str>,sid:Option<&str>,timeout:Duration)->Result<Response>{
 if !["/mcp","/v2/ping"].contains(&path){return Err("path")}
 let addr=SocketAddr::from(([127,0,0,1],port));
 let mut s=TcpStream::connect_timeout(&addr,timeout).map_err(|_|"loopback-connect")?;
 s.set_read_timeout(Some(timeout)).map_err(|_|"loopback-timeout")?;
 s.set_write_timeout(Some(timeout)).map_err(|_|"loopback-timeout")?;
 let msg=post.map(Value::to_string).unwrap_or_default();
 let mut req=format!("{} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json, text/event-stream\r\n",if post.is_some(){"POST"}else{"GET"});
 if let Some(t)=token{if !valid_header(t){return Err("credential-format")}req.push_str(&format!("Authorization: Bearer {t}\r\n"));}
 if let Some(i)=sid{if !valid_header(i){return Err("http-session")}req.push_str(&format!("Mcp-Session-Id: {i}\r\n"));}
 if post.is_some(){req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n",msg.len()));}
 req.push_str("\r\n");s.write_all(req.as_bytes()).and_then(|_|s.write_all(msg.as_bytes())).map_err(|_|"loopback-send")?;
 let mut raw=vec![];let deadline=Instant::now()+timeout;
 loop{if Instant::now()>=deadline{return Err("loopback-timeout")}let mut b=[0u8;8192];let n=s.read(&mut b).map_err(|_|"loopback-read")?;if n==0{break}
  raw.extend_from_slice(&b[..n]);if raw.len()>MAX+16384{return Err("response-limit")}
  if let Ok(v)=parse_response(&raw){
   if raw.windows(4).position(|x|x==b"\r\n\r\n").is_some_and(|k|{let h=String::from_utf8_lossy(&raw[..k]).to_ascii_lowercase();
     h.contains("\r\ncontent-length:")||h.contains("\r\ntransfer-encoding:")||v.status==202||v.status==204}){
      return Ok(v)
    }
  }
 }
 parse_response(&raw)
}
fn result_body(response:Response,id:Option<u64>)->Result<Option<Value>>{
 if !(200..300).contains(&response.status){return Err(if response.status==401{"credential-rejected"}else{"http-error"})}
 if response.body.is_empty(){return if id.is_none(){Ok(None)}else{Err("rpc-empty")}}
 let valid=|v:&Value|v["jsonrpc"]=="2.0"&&id.is_none_or(|wanted|v["id"].as_u64()==Some(wanted));
 if let Ok(v)=serde_json::from_slice::<Value>(&response.body){return if valid(&v){Ok(Some(v))}else{Err("rpc-id")}}
 let s=std::str::from_utf8(&response.body).map_err(|_|"rpc-body")?;
 let mut data=String::new();
 for line in s.lines().chain(Some("")){
  if line.is_empty(){
   if let Ok(v)=serde_json::from_str::<Value>(&data){if valid(&v){return Ok(Some(v))}}
   data.clear();
  }else if let Some(d)=line.strip_prefix("data:"){if !data.is_empty(){data.push('\n')}data.push_str(d.strip_prefix(' ').unwrap_or(d));}
 }
 Err("rpc-body")
}
struct Rpc<'a>{port:u16,token:&'a str,sid:Option<String>,count:u64}
impl<'a> Rpc<'a>{
 fn call(&mut self,method:&str,params:Option<Value>)->Result<Option<Value>>{
  self.count+=1;
  let id=(!method.starts_with("notifications/")).then_some(self.count);
  let mut q=json!({"jsonrpc":"2.0","method":method});
  if let Some(p)=params{q["params"]=p}
  if let Some(i)=id{q["id"]=json!(i)}
  let r=wire(self.port,"/mcp",Some(&q),Some(self.token),self.sid.as_deref(),Duration::from_secs(20))?;
  if let Some(v)=&r.session{self.sid=Some(v.clone())}
  result_body(r,id)
 }
}
fn config(root:&Path)->Result<(u16,String,String)>{
 let data:Value=serde_json::from_str(&read_limited(&root.join(".codex/skills/flip2-agent-vscreen/mcp.json"),16384)?).map_err(|_|"mcp-config")?;
 let e=&data["mcpServers"]["agent-vscreen"];if e["type"]!="http"{return Err("mcp-config")}
 let p=e["url"].as_str().and_then(|x|x.strip_prefix("http://127.0.0.1:")).and_then(|x|x.strip_suffix("/mcp")).and_then(|x|x.parse::<u16>().ok()).filter(|p|(18765..=18774).contains(p)).ok_or("mcp-config")?;
 let cfg:Value=serde_json::from_str(&read_limited(&root.join("AI/EasyTierDiagnostics/phone-recovery-watch.config.json"),65536)?).map_err(|_|"device-config")?;
 let exact=cfg["serial"].as_str().filter(|s|s.len()<128&&s.bytes().all(|c|c.is_ascii_alphanumeric()||[b'.',b':',b'_',b'-'].contains(&c))).ok_or("device-config")?.to_string();
 let v=read_limited(&root.join("AI/EasyTierDiagnostics/matrix-20261213/qualify-et.cjs"),131072)?;
 let pin=v.split("const pinned='").nth(1).and_then(|p|p.split('\'').next()).filter(|p|p.len()==64&&p.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))).ok_or("reference-missing")?.to_string();
 Ok((p,exact,pin))
}
fn vendor_tool(cmd:&str)->Option<Value>{
 Some(if cmd=="done"{json!({"name":"vscreen_done","arguments":{}})}else{
 if !["status","look","launch com.android.deskclock","launch com.miui.calculator","launch com.miui.compass"].contains(&cmd){return None}
 json!({"name":"vscreen","arguments":{"command":cmd}})
 })
}
fn image(reply:&Value)->Result<Option<Vec<u8>>>{
 let im=reply["result"]["content"].as_array().and_then(|a|a.iter().find(|e|e["type"]=="image"));
 let Some(s)=im.and_then(|e|e["data"].as_str())else{return Ok(None)};
 let b=STANDARD.decode(s).map_err(|_|"image-format")?;
 if b.len()>4*1024*1024||!b.starts_with(b"\x89PNG\r\n\x1a\n")&&!b.starts_with(&[255,216,255]){return Err("image-format")}
 Ok(Some(b))
}
fn invoke(cmd:&str,output:Option<PathBuf>)->Result<Value>{
 let tool=vendor_tool(cmd).ok_or("tool-scope")?;
 let home=configured_absolute("WATCHING_DOT_DEVICE_OWNER_HOME").ok_or("owner-profile-not-configured")?;
 if std::env::var_os("USERPROFILE").as_deref().map(Path::new)!=Some(home.as_path()){return Err("wrong-user-profile")}
 let (low,exact,pin)=config(&home)?;
 let dev=identity(&exact,&pin)?;
 let local=std::env::var_os("LOCALAPPDATA").ok_or("credential-path")?;
 if Path::new(&local)!=home.join("AppData/Local"){return Err("wrong-user-profile")}
 let auth=secret(&Path::new(&local).join("AgentVScreen/dot-token.dpapi"))?;
 let mut f=None;
 for port in low..=18774{
  let rem=format!("tcp:{port}");
  let p=adb(&["-s",&dev,"forward","tcp:0",&rem]).ok().and_then(|x|x.trim().parse().ok()).filter(|p:&u16|*p>1023);
  if let Some(port)=p{
   let t=Forward{device:dev.clone(),port};
   let ok=wire(port,"/v2/ping",None,None,None,Duration::from_secs(2)).ok().is_some_and(|r|r.status==200&&serde_json::from_slice::<Value>(&r.body).is_ok_and(|v|v["app"]=="agent-vscreen"));
   if ok{f=Some(t);break}
  }
 }
 let f=f.ok_or("loopback-unreachable")?;
 let mut c=Rpc{port:f.port,token:&auth,sid:None,count:0};
 let initialized=c.call("initialize",Some(json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Watching Dot","version":"1.0"}})))?.ok_or("mcp-initialize")?;
 if !initialized["result"]["serverInfo"].is_object(){return Err("mcp-initialize")}
 let _=c.call("notifications/initialized",None)?;
 let r=c.call("tools/call",Some(tool))?.ok_or("mcp-tool")?;
 if !r["error"].is_null()||r["result"]["isError"]==true{return Err("mcp-tool")}
 let result=r["result"]["structuredContent"].clone();
 if !result["ok"].is_boolean(){return Err("mcp-shape")}
 if let Some(path)=output{
  if let Some(b)=image(&r)?{fs::OpenOptions::new().create_new(true).write(true).open(path).and_then(|mut f|f.write_all(&b)).map_err(|_|"image-output")?;}
 }
 let reduced=json!({"ok":result["ok"],"code":result["code"],"result":{
  "ready":result["result"]["ready"],"display_id":result["result"]["display_id"],"generation":result["result"]["generation"],
  "idle":result["result"]["idle"],"owned_by_this_session":result["result"]["owned_by_this_session"],"user_takeover":result["result"]["user_takeover"],"user_stopped":result["result"]["user_stopped"]}});
 Ok(reduced)
}
#[link(name="advapi32")]unsafe extern "system"{fn GetUserNameW(out:*mut u16,len:*mut u32)->i32;}
#[link(name="kernel32")]unsafe extern "system"{fn GetCurrentProcessId()->u32; fn ProcessIdToSessionId(pid:u32,sid:*mut u32)->i32;}
fn interactive_owner()->bool{
 let (mut n,mut sid)=(256,0);let mut user=[0u16;256];unsafe {
  GetUserNameW(user.as_mut_ptr(),&mut n)!=0&&(1..=256).contains(&n)
  &&String::from_utf16_lossy(&user[..n as usize-1]).eq_ignore_ascii_case("watchingdot-example")
  &&ProcessIdToSessionId(GetCurrentProcessId(),&mut sid)!=0&&sid!=0
 }
}
#[cfg(feature="isolated-clock")]

fn isolated_clock()->Result<Value>{
 let a=invoke("status",None)?["result"].clone();
 if a["ready"]!=true||a["user_takeover"]==true||a["user_stopped"]==true||
    !(a["display_id"].is_null()||a["idle"]==true&&a["owned_by_this_session"]==true&&a["display_id"].as_u64().is_some_and(|d|d>1)){return Err("phone-not-idle")}
 let dir=std::env::current_exe().map_err(|_|"test-location")?.parent().ok_or("test-location")?.join(format!("clock-fixture-{}",std::process::id()));
 fs::create_dir(&dir).map_err(|_|"test-folder")?;
 let image1=dir.join("launch.bin");let image2=dir.join("look.bin");
 let proof=(||{
  let first=invoke("launch com.android.deskclock",Some(image1.clone()));
  let current=invoke("status",None)?["result"].clone();
  let owned=current["owned_by_this_session"]==true&&current["idle"]==false&&current["user_takeover"]!=true&&current["user_stopped"]!=true&&current["display_id"].as_u64().is_some_and(|d|d>1);
  if !owned{return Err("isolated-display-not-owned")}
  let look=if first.as_ref().is_ok_and(|r|r["ok"]==true){invoke("look",Some(image2.clone()))}else{Err("launch-failed")};
  let same=invoke("status",None)?["result"].clone();
  if same["owned_by_this_session"]!=true||same["idle"]!=false||same["user_takeover"]==true||same["user_stopped"]==true||same["display_id"]!=current["display_id"]||same["generation"]!=current["generation"]{return Err("ownership-changed")}
  let done=invoke("done",None)?;
  if done["ok"]!=true{return Err("done-not-confirmed")}
  let next=invoke("status",None);
  let next_state=next.as_ref().ok().map(|v|&v["result"]);
  let n1=fs::metadata(&image1).map_err(|_|"missing-launch-frame")?.len();
  let n2=fs::metadata(&image2).map_err(|_|"missing-look-frame")?.len();
  if !look.is_ok_and(|r|r["ok"]==true)||n1<1000||n2<1000{return Err("frames-not-confirmed")}
  Ok(json!({"ok":true,"display":current["display_id"],"generation":current["generation"],"launch_frame_bytes":n1,"look_frame_bytes":n2,"done_ack":true,
    "idle_after":next_state.and_then(|s|s["idle"].as_bool()),"display_released_after":next_state.map(|s|s["display_id"].is_null())}))
 })();
 let _=fs::remove_file(image1);let _=fs::remove_file(image2);let _=fs::remove_dir(dir);proof
}

fn main(){
 if !interactive_owner(){eprintln!("wrong-interactive-identity");std::process::exit(2)}
 let args:Vec<_>=std::env::args().skip(1).collect();
 let r=match args.as_slice(){
#[cfg(feature="isolated-clock")] [cmd] if cmd=="verify-clock"=>isolated_clock(),[cmd] if cmd=="status"=>invoke(cmd,None),_=>Err("standalone-status-only")};
 match r{Ok(v)=>println!("{v}"),Err(code)=>{eprintln!("{code}");std::process::exit(1)}}
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn dpapi_fixture_roundtrip_same_user() {
  #[link(name="crypt32")]unsafe extern "system"{fn CryptProtectData(i:*const Blob,description:*const u16,entropy:*const Blob,res:*mut u8,prompt:*mut u8,flags:u32,o:*mut Blob)->i32;}
  let fixture="synthetic_scope_fixture";
  let mut b:Vec<u8>=fixture.encode_utf16().flat_map(u16::to_le_bytes).collect();
  let i=Blob{len:b.len() as u32,ptr:b.as_mut_ptr()};let mut o=Blob{len:0,ptr:std::ptr::null_mut()};
  let cipher=unsafe{assert_ne!(CryptProtectData(&i,std::ptr::null(),std::ptr::null(),std::ptr::null_mut(),std::ptr::null_mut(),1,&mut o),0);
   let ciphertext=hex::encode(std::slice::from_raw_parts(o.ptr,o.len as usize)); LocalFree(o.ptr);ciphertext};
  b.fill(0);
  let path=std::env::temp_dir().join(format!("wd-mcp-synthetic-dpapi-{}",std::process::id()));
  fs::write(&path,cipher).unwrap();
  let recovered=secret(&path); fs::remove_file(path).unwrap();
  assert_eq!(recovered.unwrap(),fixture);
 }
 #[test]fn enrolled_candidates(){
  let s="192.0.2.52:35001 device product:bixi model:2505APX7BC device:bixi\n192.0.2.52:35002 offline product:bixi model:2505APX7BC device:bixi\n192.0.2.4:5555 device product:bixi model:2505APX7BC device:bixi";
  assert_eq!(candidates(s,"other"),vec!["192.0.2.52:35001"]);
 }
 #[test]fn flat_json_and_sse_correlation(){
  let p="HTTP/1.1 200 OK\r\nMcp-Session-Id: example\r\nContent-Length: 999\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1}";
  assert!(parse_response(p.as_bytes()).is_err());
  let b=b"{\"jsonrpc\":\"2.0\",\"id\":1}";
  let wire=format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",b.len(),String::from_utf8_lossy(b));
  assert_eq!(result_body(parse_response(wire.as_bytes()).unwrap(),Some(1)).unwrap().unwrap()["id"],1);
  let data=b"data: {\"jsonrpc\":\"2.0\",\"id\":7}\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{}}\n\n";
  let head=format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nMcp-Session-Id: valid\r\n\r\n{:x}\r\n",data.len());
  let wire=[head.as_bytes(),data,b"\r\n0\r\n\r\n"].concat();
  let response=parse_response(&wire).unwrap();assert_eq!(response.session.as_deref(),Some("valid"));
  assert_eq!(result_body(response,Some(2)).unwrap().unwrap()["id"],2);
  assert!(result_body(parse_response(&wire).unwrap(),Some(99)).is_err());
 }
 #[test]fn malformed_replies_and_fixed_commands(){
  assert!(parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx").is_err());
  assert!(result_body(parse_response(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n").unwrap(),Some(1)).is_err());
  assert!(vendor_tool("act tap").is_none());assert!(vendor_tool("handoff out").is_none());
  assert_eq!(vendor_tool("done").unwrap()["name"],"vscreen_done");
  assert_eq!(vendor_tool("look").unwrap()["arguments"]["command"],"look");
 }
}