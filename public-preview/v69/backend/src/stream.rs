use super::{Shared,authenticated,csrf,now,same_origin};
use axum::{Json,extract::{Form,Path,RawQuery,State},http::{HeaderMap,HeaderValue,StatusCode,header},response::{IntoResponse,Response}};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{io::{Read,Write},net::{SocketAddr,TcpStream},os::windows::fs::MetadataExt,path::{Path as FsPath,PathBuf},time::Duration};
use tokio::sync::Semaphore;
static SLOTS:Semaphore=Semaphore::const_new(8);
fn cross(h:&HeaderMap)->bool{h.get("sec-fetch-site").is_some_and(|v|v=="cross-site")}
fn directory(root:&FsPath)->Option<PathBuf>{let d=root.parent()?.join("obs-dual-capture").join("desktop-live");let m=std::fs::symlink_metadata(&d).ok()?;(m.is_dir()&&m.file_attributes()&0x400==0).then_some(d)}
fn small(path:&FsPath,max:u64)->Option<String>{
 let m=std::fs::symlink_metadata(path).ok()?;
 if !m.is_file()||m.file_attributes()&0x400!=0||m.len()>max{return None}
 let mut s=String::new();std::fs::File::open(path).ok()?.take(max+1).read_to_string(&mut s).ok()?;
 (s.len() as u64<=max).then_some(s)
}
fn line_id(s:&str)->bool{s.len()==36&&s.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()&& !b.is_ascii_uppercase()})}
fn track(s:&str)->bool{["audio","video"].iter().any(|p|s.strip_prefix(p).is_some_and(|n|(1..=2).contains(&n.len())&&n.bytes().all(|b|b.is_ascii_digit())))}
fn media_target(name:&str,query:Option<&str>)->Option<(String,&'static str,usize)>{
 if name=="index.m3u8"&&query.is_none(){return Some(("/desktop/index.m3u8?cookieCheck=1".into(),"application/vnd.apple.mpegurl",384*1024))}
 let session=query?.strip_prefix("session=")?;
 if !line_id(session){return None}
 let (mime,limit)=if let Some(x)=name.strip_suffix("_stream.m3u8"){
      if !track(x){return None}("application/vnd.apple.mpegurl",384*1024)
 }else{
     let stem=name.strip_suffix(".mp4")?;
     let (salt,remainder)=stem.split_once('_')?;let (tr,seg)=remainder.split_once('_')?;
     if salt.len()!=12||!salt.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())||!track(tr){return None}
     if seg!="init"&&!seg.strip_prefix("seg").is_some_and(|n|(1..=10).contains(&n.len())&&n.bytes().all(|x|x.is_ascii_digit())){return None}
     ("video/mp4",8*1024*1024)
 };
 Some((format!("/desktop/{name}?session={session}"),mime,limit))
}
fn fetch(path:&str,limit:usize)->Result<(u16,Vec<u8>),()>{
 let mut s=TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],48988)),Duration::from_secs(2)).map_err(|_|())?;
 s.set_read_timeout(Some(Duration::from_secs(9))).map_err(|_|())?;s.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_|())?;
 write!(s,"GET {path} HTTP/1.0\r\nHost: 127.0.0.1:48988\r\nAccept: */*\r\nConnection: close\r\n\r\n").map_err(|_|())?;
 let mut raw=Vec::new();s.take((limit+8193) as u64).read_to_end(&mut raw).map_err(|_|())?;
 let i=raw.windows(4).position(|w|w==b"\r\n\r\n").filter(|i|*i<8192).ok_or(())?;
 let headers=std::str::from_utf8(&raw[..i]).map_err(|_|())?;
 let mut lines=headers.split("\r\n");let mut first=lines.next().ok_or(())?.split_whitespace();
 if !matches!(first.next(),Some("HTTP/1.0"|"HTTP/1.1")){return Err(())}
 let code=first.next().ok_or(())?.parse::<u16>().map_err(|_|())?;
 let body=&raw[i+4..];
 if body.len()>limit{return Err(())}
 for l in lines{
    if let Some((k,v))=l.split_once(':'){
      if k.eq_ignore_ascii_case("transfer-encoding"){return Err(())}
      if k.eq_ignore_ascii_case("content-length")&&v.trim().parse::<usize>()!=Ok(body.len()){return Err(())}
    }
 }
 Ok((code,body.to_vec()))
}
pub async fn file(State(a):State<Shared>,h:HeaderMap,Path(name):Path<String>,RawQuery(q):RawQuery)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 let Some((target,mime,limit))=media_target(&name,q.as_deref())else{return StatusCode::NOT_FOUND.into_response()};
 let Ok(permit)=SLOTS.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 let r=tokio::task::spawn_blocking(move||{let _permit=permit;fetch(&target,limit)}).await;
 match r{Ok(Ok((200,b)))=>([(header::CONTENT_TYPE,mime)],b).into_response(),Ok(Ok((404,_)))=>StatusCode::NOT_FOUND.into_response(),_=>(StatusCode::SERVICE_UNAVAILABLE,"录屏直播尚未就绪").into_response()}
}
pub async fn status(State(a):State<Shared>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if cross(&h){return StatusCode::FORBIDDEN.into_response()}
 let archive=tokio::task::spawn_blocking(super::archive::desktop).await.unwrap_or(Value::Null);
 let Some(d)=directory(&a.root)else{return Json(json!({"archive":archive,"enabled":false,"active":false,"reason":"推流服务暂未部署。"})).into_response()};
 let enabled=d.join("enabled.flag").is_file();
 let stamp=small(&d.join("status.json"),10000).and_then(|s|serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
 let n=now();let fresh=stamp["at"].as_u64().is_some_and(|ts|ts<=n+2000&&ts>n.saturating_sub(25000));
 let active=fresh&&stamp["active"]==true;
 let reason=if active{"按需转发，仅登录可看。"}else if enabled{"正在等待录屏推流启动。"}else{"录屏推流已关闭。"};
 Json(json!({"enabled":enabled,"active":active,"reason":reason,"archive":archive})).into_response()
}
#[derive(Deserialize)]pub struct Change{mode:String,form_token:String}
pub async fn control(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Change>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !same_origin(&h)||!csrf(&h,&f.form_token)||!matches!(f.mode.as_str(),"on"|"off"){return StatusCode::FORBIDDEN.into_response()}
 if !a.ops.windows_enabled(){return (StatusCode::NOT_IMPLEMENTED,"预览不改变现有推流。").into_response()}
 let Some(d)=directory(&a.root)else{return StatusCode::SERVICE_UNAVAILABLE.into_response()};
 let file=d.join("enabled.flag");let enabled=f.mode=="on";
 let r=if enabled{std::fs::OpenOptions::new().create_new(true).write(true).open(file).and_then(|mut f|f.write_all(b"enabled\n"))}else{std::fs::remove_file(file)};
 if let Err(e)=r{
    if !((enabled&&e.kind()==std::io::ErrorKind::AlreadyExists)||(!enabled&&e.kind()==std::io::ErrorKind::NotFound)){return StatusCode::SERVICE_UNAVAILABLE.into_response()}
 }
 (StatusCode::ACCEPTED,Json(json!({"enabled":enabled}))).into_response()
}
pub async fn camera(State(a):State<Shared>,h:HeaderMap)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 let local=super::network::Scope{port:if a.scope.private{28447}else{29447},private:false};
 if cross(&h)||!(a.scope.host(&h)||cfg!(feature="bundled-web")&&local.host(&h)){return StatusCode::FORBIDDEN.into_response()}
 if super::zte_native::enabled(&a.root){return StatusCode::CONFLICT.into_response()}
 let Some(host)=h.get(header::HOST).and_then(|v|v.to_str().ok()).and_then(|v|v.rsplit_once(':')).map(|(x,_)|x)else{return StatusCode::BAD_REQUEST.into_response()};
 let Some(k)=a.root.parent().and_then(|p|small(&p.join("obs-dual-capture/camera-live/view-key.txt"),128))else{return StatusCode::CONFLICT.into_response()};
 let k=k.trim();
 if !(10..=64).contains(&k.len())||!k.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'){return StatusCode::CONFLICT.into_response()}
 match HeaderValue::from_str(&format!("http://{host}:48888/{k}/")){
   Ok(v)=>(StatusCode::SEE_OTHER,[(header::LOCATION,v)]).into_response(),Err(_)=>StatusCode::CONFLICT.into_response()
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn preserves_only_local_hls_paths(){
  let q="session=01234567-1111-2222-abcd-111111111111";
  for f in ["video1_stream.m3u8","123456789abc_video1_init.mp4","123456789abc_audio1_seg123.mp4"]{assert!(media_target(f,Some(q)).is_some())}
  for f in ["../video1_stream.m3u8","evil.com","audio100_stream.m3u8","a12_audio1_seg1.mp4"]{assert!(media_target(f,Some(q)).is_none())}
  assert!(media_target("index.m3u8",None).is_some());assert!(media_target("index.m3u8",Some(q)).is_none());
  assert!(media_target("video1_stream.m3u8",Some("session=01234567-1111-2222-abcd-111111111111&extra=x")).is_none())
 }
}

