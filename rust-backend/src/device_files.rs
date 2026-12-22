use super::{Shared,authenticated,devices};
use axum::{Json,extract::{Form,FromRequest,Path,Query,Request,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use base64::{Engine,engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value,json};
use std::time::Duration;
use tokio::sync::Semaphore;
const MAX:usize=16*1024*1024;
const SCOPE:&str="/storage/emulated/0";
const ROOTS:[(&str,&str);3]=[("Download","下载"),("Documents","文档"),("Pictures","图片")];
const DIR_GUARD:&str=r#"test -d "$dir" && test "$dir" = "$(realpath "$dir")" && test ! -L "$dir" || exit 70; "#;
const FILE_GUARD:&str=r#"test -f "$file" && test "$file" = "$(realpath "$file")" && test ! -L "$file" || exit 70; "#;
static SLOTS:Semaphore=Semaphore::const_new(3);
#[derive(Default,Deserialize)]pub struct Input { root:Option<String>,path:Option<String>,name:Option<String>,overwrite:Option<String> }
fn quote(s:&str)->String{format!("'{}'",s.replace('\'',"'\\''"))}
fn name(s:&str)->bool{
 !s.is_empty()&&s.len()<=240&&s.chars().count()<=160&&!s.starts_with('.')&&s.trim()==s&&
 !s.chars().any(|c|c.is_control()||r#"\/<>:"|?*"#.contains(c))
}
fn resolve(q:&Input)->Option<(String,Option<String>)>{
 let root=q.root.as_deref()?;if !ROOTS.iter().any(|(x,_)|*x==root){return None}
 let rel=q.path.as_deref().unwrap_or("");
 if rel.len()>620||(!rel.is_empty()&&!rel.split('/').all(name)){return None}
 let dir=if rel.is_empty(){format!("{SCOPE}/{root}")}else{format!("{SCOPE}/{root}/{rel}")};
 let f=match q.name.as_deref(){Some(n) if name(n)=>Some(format!("{dir}/{n}")),Some(_)=>return None,None=>None};
 Some((dir,f))
}
fn segment(s:&str)->String{s.bytes().map(|b|if b.is_ascii_alphanumeric()||b"-._~".contains(&b){(b as char).to_string()}else{format!("%{b:02X}")}).collect()}
fn cmd(s:&devices::Spec,command:&str,limit:usize)->Option<Vec<u8>>{
 devices::run(s,vec!["shell".to_owned(),command.to_owned()],limit)
}
fn list(s:&devices::Spec,dir:&str)->Option<Value>{
 let pre=format!("dir={}; {DIR_GUARD}",quote(dir));
 let all=cmd(s,&format!(r#"{pre}find "$dir" -mindepth 1 -maxdepth 1 \( -type f -o -type d \) -print0 | head -c 200000"#),200001)?;
 let ds=cmd(s,&format!(r#"{pre}find "$dir" -mindepth 1 -maxdepth 1 -type d -print0 | head -c 200000"#),200001)?;
 let prefix=format!("{dir}/");
 let parse=|bytes:&[u8]|->Vec<String>{bytes.split_inclusive(|c|*c==0).filter_map(|v|std::str::from_utf8(v.strip_suffix(&[0])?).ok()?.strip_prefix(&prefix).filter(|n|name(n)).map(str::to_owned)).collect()};
 let dirs=parse(&ds).into_iter().collect::<std::collections::HashSet<_>>();
 let mut entries=parse(&all).into_iter().map(|n|(dirs.contains(&n),n)).collect::<Vec<_>>();
 entries.sort_by(|a,b|b.0.cmp(&a.0).then_with(||a.1.cmp(&b.1)));
 let clipped=entries.len()>200||all.len()>=197000;
 let items=entries.into_iter().take(200).map(|(d,n)|json!({"name":n,"directory":d})).collect::<Vec<_>>();
 Some(json!({"entries":items,"truncated":clipped}))
}
fn downloaded(s:&devices::Spec,f:&str)->Result<Vec<u8>,StatusCode>{
 let pre=format!("file={}; {FILE_GUARD}",quote(f));
 let count=cmd(s,&format!(r#"{pre}stat -c %s "$file""#),64).and_then(|v|String::from_utf8(v).ok()).and_then(|n|n.trim().parse::<usize>().ok()).ok_or(StatusCode::NOT_FOUND)?;
 if count>MAX{return Err(StatusCode::PAYLOAD_TOO_LARGE)}
 let b=cmd(s,&format!(r#"{pre}head -c {} "$file" | base64"#,count+1),MAX.div_ceil(3)*4+512*1024).ok_or(StatusCode::CONFLICT)?;
 let encoded=b.into_iter().filter(|x|!x.is_ascii_whitespace()).collect::<Vec<_>>();
 if encoded.len()!=count.div_ceil(3)*4{return Err(StatusCode::CONFLICT)}
 let result=STANDARD.decode(&encoded).map_err(|_|StatusCode::CONFLICT)?;
 if result.len()!=count||STANDARD.encode(&result).as_bytes()!=encoded{return Err(StatusCode::CONFLICT)}
 Ok(result)
}
pub async fn get(State(a):State<Shared>,Path((device,op)):Path<(String,String)>, h:HeaderMap,Query(input):Query<Input>)->Response{
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
 let Some(s)=devices::spec(&device)else{return StatusCode::NOT_FOUND.into_response()};
 let Ok(permit)=SLOTS.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 if op=="status"{
    let out=tokio::task::spawn_blocking(move||{let _p=permit;
     let online=devices::identify(s).is_some();let mut roots=serde_json::Map::new();
     if online{for (k,v) in ROOTS{
      let p=quote(&format!("{SCOPE}/{k}"));
      if cmd(s,&format!("dir={p}; {DIR_GUARD}printf yes"),8).is_some_and(|o|o==b"yes"){roots.insert(k.to_owned(),json!(v));}
     }}
     json!({"online":online,"roots":roots,"limit":MAX,"reason":if online{""}else{"已登记设备 ADB 未连接。"}})
    }).await;
    return match out{Ok(v)=>Json(v).into_response(),Err(_)=>StatusCode::SERVICE_UNAVAILABLE.into_response()}
 }
 let Some((dir,file))=resolve(&input)else{return (StatusCode::BAD_REQUEST,"路径不在共享目录范围内。").into_response()};
 if op=="list"{
   let out=tokio::task::spawn_blocking(move||{let _p=permit;devices::identify(s)?;list(s,&dir)}).await.ok().flatten();
   return match out{Some(v)=>Json(v).into_response(),None=>StatusCode::NOT_FOUND.into_response()}
 }
 if op!="download"{return StatusCode::NOT_FOUND.into_response()}
 let (Some(file),Some(n))=(file,input.name)else{return StatusCode::BAD_REQUEST.into_response()};
 let out=tokio::task::spawn_blocking(move||{let _p=permit;if devices::identify(s).is_none(){return Err(StatusCode::SERVICE_UNAVAILABLE)}downloaded(s,&file)}).await;
 match out{
  Ok(Ok(b))=>([(header::CONTENT_TYPE,"application/octet-stream".to_owned()),(header::CONTENT_DISPOSITION,format!("attachment; filename*=UTF-8''{}",segment(&n)))],b).into_response(),
  Ok(Err(code))=>code.into_response(),Err(_)=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
 }
}
#[cfg(test)]mod test{
 use super::*;
 #[test]fn containment(){let good=Input{root:Some("Download".into()),path:Some("共享/安全".into()),name:Some("文档.txt".into()),overwrite:None};assert!(resolve(&good).is_some());
 for bad in ["../private","/absolute","safe\\unsafe","/","a//b","directory/.hidden"]{assert!(resolve(&Input{path:Some(bad.into()),..Input{root:Some("Download".into()),..Default::default()}}).is_none())}
 assert!(!name("hidden\nfile"));assert_eq!(quote("d'a"),"'d'\\''a'");assert_eq!(segment("a b"),"a%20b");}
}


#[derive(Deserialize)]struct Change{
 form_token:String, root:Option<String>,path:Option<String>,name:Option<String>,
 #[serde(rename="oldName")]old:Option<String>
}
fn validate_upload(s:&devices::Spec,dir:&str,file:&str,data:Vec<u8>,replace:bool)->Option<()>{
 let len=data.len();
 let tmp=format!("{dir}/.watching-dot-upload-{}",hex::encode(rand::random::<[u8;16]>()));
 let guard=if replace{r#"if test -e "$dest" || test -L "$dest"; then test -f "$dest" && test ! -L "$dest" && test "$dest" = "$(realpath "$dest")" || exit 70; fi; "#}else{r#"if test -e "$dest" || test -L "$dest"; then exit 72; fi; "#};
 let put=if replace{r#"mv -fT -- "$temp" "$dest" || exit 74; "#}else{r#"mv -nT -- "$temp" "$dest" || exit 74; test ! -e "$temp" || exit 72; "#};
 let script=format!(r#"dir={}; dest={}; temp={}; {DIR_GUARD}{guard}umask 077; (set -C; : > "$temp") || exit 74; trap 'rm -f -- "$temp"' EXIT HUP INT TERM; base64 -d > "$temp" || exit 74; test "$(stat -c %s "$temp")" = {len} || exit 74; {DIR_GUARD}{guard}{put}test -f "$dest" && test ! -L "$dest" && test "$dest" = "$(realpath "$dest")" || exit 74; printf yes"#,quote(dir),quote(file),quote(&tmp));
 let encoded=STANDARD.encode(data).into_bytes();
 devices::run_input(s,vec!["shell".to_owned(),"-T".to_owned(),script],8,Some(encoded),Duration::from_secs(22)).filter(|b|b==b"yes").map(|_|())
}
static WRITES:Semaphore=Semaphore::const_new(1);
pub async fn post(State(a):State<Shared>,Path((device,op)):Path<(String,String)>,Query(query):Query<Input>,req:Request)->Response{
 let h=req.headers().clone();
 if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
 if !super::same_origin(&h){return StatusCode::FORBIDDEN.into_response()}
 let Some(s)=devices::spec(&device)else{return StatusCode::NOT_FOUND.into_response()};
 let kind=h.get(header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).unwrap_or("").split(';').next().unwrap_or("");
 let (q,old,bytes,replace)=if op=="upload"{
   let tk=h.get("x-console-form").and_then(|v|v.to_str().ok()).unwrap_or("");
   if !super::csrf(&h,tk){return StatusCode::FORBIDDEN.into_response()}
   if kind!="application/octet-stream"{return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response()}
   let Some(n)=h.get(header::CONTENT_LENGTH).and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<usize>().ok())else{return StatusCode::LENGTH_REQUIRED.into_response()};
   if n>MAX{return StatusCode::PAYLOAD_TOO_LARGE.into_response()}
   if !a.ops.windows_enabled(){return (StatusCode::NOT_IMPLEMENTED,"预览不修改设备文件。").into_response()}
   let replace=match query.overwrite.as_deref(){Some("0")=>false,Some("1")=>true,_=>return StatusCode::BAD_REQUEST.into_response()};
   let Ok(b)=axum::body::to_bytes(req.into_body(),MAX).await else{return StatusCode::PAYLOAD_TOO_LARGE.into_response()};
   if b.len()!=n{return StatusCode::BAD_REQUEST.into_response()}
   (query,None,Some(b.to_vec()),replace)
 }else if matches!(op.as_str(),"mkdir"|"rename"){
   if kind!="application/x-www-form-urlencoded"{return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response()}
   let Ok(Form(f))=Form::<Change>::from_request(req,&a).await else{return StatusCode::BAD_REQUEST.into_response()};
   if !super::csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
   (Input{root:f.root,path:f.path,name:f.name,overwrite:None},f.old,None,false)
 }else{return StatusCode::NOT_FOUND.into_response()};
 let Some((dir,Some(dest)))=resolve(&q)else{return StatusCode::BAD_REQUEST.into_response()};
 let operation=op;
 let rename_src=if operation=="rename"{
    let Some(n)=old.filter(|v|name(v)&&q.name.as_ref()!=Some(v))else{return StatusCode::BAD_REQUEST.into_response()};
    Some(format!("{dir}/{n}"))
 }else{None};
 if !a.ops.windows_enabled(){return (StatusCode::NOT_IMPLEMENTED,"预览不修改设备文件。").into_response()}
 let Ok(p)=WRITES.try_acquire()else{return StatusCode::CONFLICT.into_response()};
 let ok=tokio::task::spawn_blocking(move||{
   let _guard=p;devices::identify(s)?;
   if let Some(b)=bytes{return validate_upload(s,&dir,&dest,b,replace)}
   let pre=format!("dir={}; dest={}; {DIR_GUARD}",quote(&dir),quote(&dest));
   let absence=r#"if test -e "$dest" || test -L "$dest"; then exit 72; fi; "#;
   let command=if let Some(source)=rename_src{
    format!(r#"{pre}src={}; test ! -L "$src" && test "$src" = "$(realpath "$src")" && {{ test -d "$src" || test -f "$src"; }} || exit 70; {absence}mv -nT -- "$src" "$dest" || exit 74; test ! -e "$src" && test -e "$dest" && test ! -L "$dest" || exit 72; printf yes"#,quote(&source))
   }else{
    format!(r#"{pre}{absence}mkdir -- "$dest" || exit 74; test -d "$dest" && test ! -L "$dest" || exit 74; printf yes"#)
   };
   cmd(s,&command,8).filter(|r|r==b"yes").map(|_|())
 }).await.ok().flatten();
 if ok.is_some(){Json(json!({"ok":true,"name":q.name})).into_response()}else{(StatusCode::CONFLICT,"设备未完成修改；检查同名文件、目录权限或连接后重试。").into_response()}
}
