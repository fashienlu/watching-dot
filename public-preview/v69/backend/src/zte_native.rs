
use super::{Shared,authenticated,csrf,now,same_origin};
use axum::{Json,extract::{Form,Path,RawQuery,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{fs,io::{Read,Write},net::{SocketAddr,TcpStream},os::windows::fs::MetadataExt,path::Path as FsPath,time::Duration};
use tokio::sync::Semaphore;
const OPS:u16=48961;
const MEDIA:u16=48968;
static SLOTS:Semaphore=Semaphore::const_new(10);
#[derive(Deserialize)]struct Config{active:bool,ops_token:String,media_path:String}
fn word(v:&str,min:usize,max:usize)->bool{(min..=max).contains(&v.len())&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
fn config(root:&FsPath)->Option<Config>{
 let p=root.join("data/zte-native.json"); let m=fs::symlink_metadata(&p).ok()?;
 if !m.is_file()||m.len()>2048||m.file_attributes()&0x400!=0{return None}
 let d=fs::read(p).ok()?; if d.len()>2048{return None}
 let c:Config=serde_json::from_slice(&d).ok()?;
 (c.active&&word(&c.ops_token,32,128)&&word(&c.media_path,6,100)).then_some(c)
}
pub(crate) fn enabled(root:&FsPath)->bool{config(root).is_some()}
fn cross(h:&HeaderMap)->bool{h.get("sec-fetch-site").is_some_and(|v|v=="cross-site")}
fn request(port:u16,path:&str,token:Option<&str>,body:Option<&[u8]>,limit:usize)->Result<(u16,Vec<u8>),()>{
 let mut s=TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],port)),Duration::from_millis(850)).map_err(|_|())?;
 s.set_read_timeout(Some(Duration::from_secs(if path=="/favicon.ico"{1}else if port==OPS{3}else{9}))).map_err(|_|())?;
 s.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_|())?;
 write!(s,"{} {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n",if body.is_some(){"POST"}else{"GET"}).map_err(|_|())?;
 if let Some(t)=token{write!(s,"Authorization: Bearer {t}\r\n").map_err(|_|())?;}
 if let Some(b)=body{write!(s,"Content-Type: application/json\r\nContent-Length: {}\r\n",b.len()).map_err(|_|())?;}
 s.write_all(b"\r\n").map_err(|_|())?;
 if let Some(b)=body{s.write_all(b).map_err(|_|())?;}
 let mut raw=Vec::new();s.take((limit+8193) as u64).read_to_end(&mut raw).map_err(|_|())?;
 let split=raw.windows(4).position(|w|w==b"\r\n\r\n").filter(|n|*n<8192).ok_or(())?;
 let mut lines=std::str::from_utf8(&raw[..split]).map_err(|_|())?.split("\r\n"); let mut first=lines.next().ok_or(())?.split_whitespace();
 if !matches!(first.next(),Some("HTTP/1.0"|"HTTP/1.1")){return Err(())}
 let code=first.next().ok_or(())?.parse().map_err(|_|())?;
 let data=&raw[split+4..];if data.len()>limit{return Err(())}
 for l in lines{if let Some((k,v))=l.split_once(':'){
  if k.eq_ignore_ascii_case("transfer-encoding")||k.eq_ignore_ascii_case("content-length")&&v.trim().parse::<usize>()!=Ok(data.len()){return Err(())}
 }}
 Ok((code,data.to_vec()))
}
fn name_ok(name:&str,q:Option<&str>)->Option<(&'static str,usize)>{
 if !name.is_ascii()||name.len()>115{return None}
 let (stem,mime,limit)=if let Some(v)=name.strip_suffix(".m3u8"){(v,"application/vnd.apple.mpegurl",384*1024)}
 else if let Some(v)=name.strip_suffix(".mp4"){(v,"video/mp4",8*1024*1024)}
 else if let Some(v)=name.strip_suffix(".m4s"){(v,"video/iso.segment",8*1024*1024)}
 else{return None};
 if !word(stem,1,110)||name=="index.m3u8"&&q.is_some(){return None}
 if let Some(s)=q{if !s.strip_prefix("session=").is_some_and(|v|word(v,10,100)){return None}}
 Some((mime,limit))
}
async fn state(c:&Config)->Option<Value>{
 let token=c.ops_token.clone();
 let (_,data)=tokio::task::spawn_blocking(move||request(OPS,"/ops/v1/state",Some(&token),None,12000)).await.ok()?.ok().filter(|x|x.0==200)?;
 serde_json::from_slice(&data).ok()
}
fn battery_public(t:&Value,online:bool)->Value{
 if !online{return json!({"percent":null,"charging":null,"state":null});}
 let percent=t["batteryPercent"].as_u64().filter(|n|*n<=100);
 let state=t["chargeState"].as_str().filter(|s|matches!(*s,"charging"|"full"|"not_charging"|"discharging"));
 let charging=match state{
  Some("charging")=>Some(true),
  Some("full"|"not_charging"|"discharging")=>Some(false),
  _=>t["charging"].as_bool(),
 };
 json!({"percent":percent,"charging":charging,"state":state})
}
fn battery_detail(v:&Value)->Option<String>{
 if v["online"]!=true{return None;}
 let percent=v["battery"]["percent"].as_u64().filter(|n|*n<=100).map(|n|format!("{n}%")).unwrap_or_else(||"未知".into());
 let charge=match v["battery"]["state"].as_str(){
  Some("charging")=>"充电中",Some("full")=>"已充满",Some("not_charging")=>"未充电",Some("discharging")=>"未充电",
  _=>match v["battery"]["charging"].as_bool(){Some(true)=>"充电中",Some(false)=>"未充电",None=>"充电状态未知"},
 };
 let temp=v["thermal"]["batteryC"].as_f64().filter(|n|(-30.0..=80.0).contains(n)).map(|n|format!("{n:.1}℃")).unwrap_or_else(||"未知".into());
 Some(format!("电量 {percent} · {charge} · 手机温度 {temp}"))
}
fn public(v:Option<Value>,has_live:bool,at:u64)->Value{
 let v=v.unwrap_or(Value::Null);
 let t=&v["telemetry"];
 let ts=t["lastSeen"].as_u64();
 let online=v["online"]==true&&ts.is_some_and(|s|s<=at+1500&&at.saturating_sub(s)<20_000);
 let p=t["phase"].as_str().filter(|x|matches!(*x,"off"|"starting"|"recording"|"cooling"|"waiting-safe"|"error")).unwrap_or("off");
 let mut res=json!({"online":online,"enabled":online&&t["enabled"]==true,"thermal":{"state":if online{p}else{"offline"},"batteryC":if online{t["temp"].clone()}else{Value::Null},"level":if online{t["thermal"].clone()}else{Value::Null}},"capture":if online{match p{"off"=>"stopped","waiting-safe"=>"waiting_safe",x=>x}}else{"offline"},"live":online&&p=="recording"&&has_live,"lastSeen":ts,"pending":null,"receipt":null});
 res["battery"]=battery_public(t,online);
 if let Some(action)=v["pending"]["action"].as_str().filter(|s|matches!(*s,"start"|"stop"|"restart")){
  res["pending"]=json!({"action":action,"expires":v["pending"]["expires"].as_u64()});res["receipt"]=json!({"state":"pending","action":action,"message":"正在等待中兴手机回执。"}); }
 if res["pending"].is_null() { if let Some(action)=v["receipt"]["action"].as_str().filter(|s|matches!(*s,"start"|"stop"|"restart")){
  if let Some(o)=v["receipt"]["outcome"].as_str().filter(|s|matches!(*s,"accepted"|"failed"|"expired")){
   let (state,msg)=match o{"accepted"=>("accepted","手机已收到命令，正等实际状态更新。"),"failed"=>("failed","手机未执行命令。"),_=>("expired","手机没有及时回执。")};
   res["receipt"]=json!({"state":state,"action":action,"message":msg,"at":v["receipt"]["at"].as_u64()});
  }}}
 if online { if let Some(x)=archive_summary(&t["archive"],at){res["archive"]=json!({"at":x["measuredAtMs"],"phone":x});}}
 res
}
fn relay_probe(port:u16)->Option<bool>{
 // Check the local native HLS HTTP listener, without reading a playlist or footage.
 let path="/favicon.ico";
 match request(port,path,None,None,2048){
  Ok((404,_))=>Some(true),
  Ok((_code,_))=>Some(false),
  Err(())=>None,
 }
}
pub async fn relay_health(root:&FsPath)->Option<(&'static str,&'static str,&'static str)>{
 config(root)?;
 let probe=tokio::time::timeout(Duration::from_secs(2),tokio::task::spawn_blocking(||relay_probe(MEDIA))).await;
 Some(match probe.ok().and_then(Result::ok).flatten(){
  Some(true)=>("healthy","中兴直播转发在线","已确认实际使用的中兴私网直播转发响应；不代表正在推流"),
  Some(false)=>("degraded","直播转发响应异常","中兴直播转发端口响应与预期不符"),
  None=>("offline","直播转发无法连接","未收到中兴私网直播转发响应"),
 })
}
pub async fn summary(root:&FsPath)->Option<Value>{
 let c=config(root)?;
 let v=public(state(&c).await,false,now());
 let (status,label,detail)=match v["capture"].as_str().unwrap_or("offline"){
  "recording"=>("healthy","正在录像","由中兴手机回报"),
  "cooling"=>("degraded","温控冷却","摄像头已暂时释放，达标后恢复"),
  "waiting_safe"=>("degraded","等待启动温度","尚未开始录像"),
  "starting"=>("degraded","正在启动","手机已收到命令"),
  "error"=>("degraded","手机端异常","未确认录像"),
  "stopped"=>("stopped","已停止","手机在线，未录像"),
  _=>("offline","未连接","未收到中兴手机的近期状态"),
 };
 let detail=match battery_detail(&v){Some(power)=>format!("{detail} · {power}"),None=>detail.to_owned()};
 Some(json!({"id":"obs-camera","name":"监控","parentId":null,"mode":"zte-native","controlPending":!v["pending"].is_null(),"status":status,"label":label,"detail":detail}))
}
pub async fn status(State(a):State<Shared>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 let Some(c)=config(&a.root)else{return StatusCode::NOT_FOUND.into_response()};
 let s=state(&c).await;
 let live=if s.as_ref().is_some_and(|v|v["online"]==true&&v["telemetry"]["phase"]=="recording"){
  let path=format!("/zte-test/{}/index.m3u8?cookieCheck=1",c.media_path);
  tokio::task::spawn_blocking(move||request(MEDIA,&path,None,None,384*1024)).await.is_ok_and(|r|r.is_ok_and(|(code,data)|code==200&&data.starts_with(b"#EXTM3U")))
 }else{false};
 let mut result=public(s,live,now()); if result["archive"].is_null(){result["archive"]=super::archive::cached();} Json(result).into_response()
}
#[derive(Deserialize)]pub struct Control{action:String,form_token:String}
pub async fn control(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Control>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !same_origin(&h)||!csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 let Some(c)=config(&a.root)else{return StatusCode::NOT_FOUND.into_response()};
 if !matches!(f.action.as_str(),"start"|"stop"|"restart"){return StatusCode::BAD_REQUEST.into_response()}
 let Ok(hold)=SLOTS.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 let action=f.action;
 let r=tokio::task::spawn_blocking(move||{let _permit=hold;request(OPS,"/ops/v1/action",Some(&c.ops_token),Some(json!({"action":action}).to_string().as_bytes()),12000)}).await;
 match r{Ok(Ok((202,_)))=>(StatusCode::ACCEPTED,Json(json!({"accepted":true}))).into_response(),
 Ok(Ok((409,_)))=>(StatusCode::CONFLICT,Json(json!({"error":"手机未就绪，或有操作尚未确认。"}))).into_response(),
 _=>StatusCode::SERVICE_UNAVAILABLE.into_response()}
}
pub async fn file(State(a):State<Shared>,h:HeaderMap,Path(file):Path<String>,RawQuery(q):RawQuery)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 let Some(c)=config(&a.root)else{return StatusCode::NOT_FOUND.into_response()};
 let Some((mime,limit))=name_ok(&file,q.as_deref())else{return StatusCode::NOT_FOUND.into_response()};
 let path=format!("/zte-test/{}/{}{}",c.media_path,file,if file=="index.m3u8"{"?cookieCheck=1".to_string()}else{q.map(|t|format!("?{t}")).unwrap_or_default()});
 let Ok(hold)=SLOTS.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 match tokio::task::spawn_blocking(move||{let _permit=hold;request(MEDIA,&path,None,None,limit)}).await{
 Ok(Ok((200,data)))=>([(header::CONTENT_TYPE,mime),(header::CACHE_CONTROL,"no-store")],data).into_response(),
 Ok(Ok((404,_)))=>StatusCode::NOT_FOUND.into_response(),_=>StatusCode::SERVICE_UNAVAILABLE.into_response()}
}
static ARCHIVE_PLAYBACK:Semaphore=Semaphore::const_new(2);
pub async fn archive_play(State(a):State<Shared>,h:HeaderMap,method:axum::http::Method,Path(id):Path<String>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 if !enabled(&a.root){return StatusCode::NOT_FOUND.into_response()}
 let Some((name,size))=super::archive::clip(&id)else{return StatusCode::NOT_FOUND.into_response()};
 let headers=[(header::CONTENT_TYPE,"video/mp4"),(header::ACCEPT_RANGES,"bytes"),
  (header::CACHE_CONTROL,"private, no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")];
 if method==axum::http::Method::HEAD{
  return (StatusCode::OK,headers,[(header::CONTENT_LENGTH,size.to_string())]).into_response()
 }
 let mut ranges=h.get_all(header::RANGE).iter();
 let range=ranges.next().and_then(|r|r.to_str().ok());
 let Some(span)=super::archive::clip_plan(size,range).filter(|_|ranges.next().is_none())else{
  return (StatusCode::RANGE_NOT_SATISFIABLE,[(header::CONTENT_RANGE,format!("bytes */{size}")),(header::CACHE_CONTROL,"no-store".to_string())]).into_response()
 };
 let Ok(hold)=ARCHIVE_PLAYBACK.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 let content_range=span.content_range(size);
 match tokio::task::spawn_blocking(move||{let _hold=hold;super::archive::read_clip(&name,size,&span)}).await{
  Ok(Some(bytes))=>(StatusCode::PARTIAL_CONTENT,headers,[(header::CONTENT_RANGE,content_range),(header::CONTENT_LENGTH,bytes.len().to_string())],bytes).into_response(),
  _=> (StatusCode::SERVICE_UNAVAILABLE,[(header::CACHE_CONTROL,"no-store")]).into_response()
 }
}
pub async fn archive_list(State(a):State<Shared>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 if !enabled(&a.root){return StatusCode::NOT_FOUND.into_response()}
 match super::archive::listing(){
  Some(v)=>([(header::CACHE_CONTROL,"no-store")],Json(v)).into_response(),
  None=>(StatusCode::SERVICE_UNAVAILABLE,[(header::CACHE_CONTROL,"no-store")]).into_response()
 }
}
#[derive(Deserialize)]pub struct Open{form_token:String}
pub async fn directory(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Open>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !same_origin(&h)||!csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
 if !enabled(&a.root){return StatusCode::NOT_FOUND.into_response()}
 StatusCode::GONE.into_response()
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn names_are_local(){assert!(name_ok("index.m3u8",None).is_some());assert!(name_ok("123_video1_seg2.mp4",Some("session=4354e413-797b-48d2-974f-4bf6b669f92b")).is_some());for file in ["../index.m3u8","route%2findex.m3u8","a.exe","//test.m3u8","x\r\na.mp4"]{assert!(name_ok(file,None).is_none());}assert!(name_ok("a.mp4",Some("session=123456789012&k=x")).is_none());}
 #[test]fn stale_is_offline(){let v=json!({"online":true,"telemetry":{"phase":"recording","lastSeen":50,"enabled":true}});assert_eq!(public(Some(v.clone()),true,500)["live"],true);assert_eq!(public(Some(v.clone()),false,500)["capture"],"recording");assert_eq!(public(Some(v),true,21_000)["online"],false);}
}

fn archive_summary(v:&Value,now:u64)->Option<Value>{
 let count=v.get("count")?.as_u64()?;
 let measured=v["measuredAtMs"].as_u64()?;
 let bytes=v["bytes"].as_u64()?;
 let free=v["freeBytes"].as_u64()?;
 let oldest=v.get("oldestStartMs")?;
 if count>100_000||bytes>1<<50||free>1<<50||measured>now+1500||now.saturating_sub(measured)>90_000{return None}
 if count==0 {if !oldest.is_null()||bytes!=0{return None}}
 else if bytes<count||!(1577836800000..=measured).contains(&oldest.as_u64()?){return None}
 Some(json!({"count":count,"oldestStartMs":oldest,"bytes":bytes,"freeBytes":free,"measuredAtMs":measured}))
}
#[test]fn summary_validation(){
 let n=1800000000000;
 let mut v=json!({"count":1,"oldestStartMs":n-1,"bytes":1,"freeBytes":0,"measuredAtMs":n,"path":"private"});
 assert!(archive_summary(&v,n).unwrap().get("path").is_none());
 assert!(archive_summary(&v,n+90001).is_none());
 assert!(archive_summary(&v,n-1501).is_none());
 v["count"]=json!(0);assert!(archive_summary(&v,n).is_none());
 v["bytes"]=json!(0);v["oldestStartMs"]=Value::Null;assert!(archive_summary(&v,n).is_some());
}


#[cfg(test)]
mod battery_telemetry_tests {
 use super::*;
 const AT:u64=1800000000000;
 fn sample()->Value {
  json!({"online":true,"telemetry":{"phase":"recording","lastSeen":AT,"enabled":true,
    "temp":24.1,"thermal":0,"batteryPercent":51,"charging":true,"chargeState":"charging"}})
 }
 #[test]fn online_power_uses_one_payload(){
  let v=public(Some(sample()),true,AT);
  assert_eq!(v["battery"],json!({"percent":51,"charging":true,"state":"charging"}));
  assert_eq!(v["thermal"]["batteryC"],24.1);
  assert_eq!(battery_detail(&v).as_deref(),Some("电量 51% · 充电中 · 手机温度 24.1℃"));
 }
 #[test]fn old_phone_preserves_temperature_but_unknown_battery(){
  let mut s=sample();
  for k in ["batteryPercent","charging","chargeState"]{s["telemetry"].as_object_mut().unwrap().remove(k);}
  let v=public(Some(s),false,AT);
  assert_eq!(v["battery"],json!({"percent":null,"charging":null,"state":null}));
  assert_eq!(battery_detail(&v).as_deref(),Some("电量 未知 · 充电状态未知 · 手机温度 24.1℃"));
 }
 #[test]fn stale_sample_is_not_current(){
  let v=public(Some(sample()),true,AT+30_000);
  assert_eq!(v["online"],false);
  assert_eq!(v["battery"],json!({"percent":null,"charging":null,"state":null}));
  assert!(v["thermal"]["batteryC"].is_null());
  assert!(battery_detail(&v).is_none());
 }
 #[test]fn invalid_percent_and_full_charge_have_honest_display(){
  let mut s=sample();
  s["telemetry"]["batteryPercent"]=json!(101);s["telemetry"]["chargeState"]=json!("full");
  let v=public(Some(s),false,AT);
  assert_eq!(v["battery"],json!({"percent":null,"charging":false,"state":"full"}));
  assert_eq!(battery_detail(&v).as_deref(),Some("电量 未知 · 已充满 · 手机温度 24.1℃"));
 }
}