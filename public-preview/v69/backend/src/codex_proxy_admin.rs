//! Fixed local broker. Watching Dot login gates every call; admin credential stays server-side.
use axum::{Json,extract::State,http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{io::{Read,Write},net::{SocketAddr,TcpStream},os::windows::fs::MetadataExt,path::Path as FsPath,time::Duration};
use super::{Shared,authenticated,same_origin,csrf};
const LIMIT:usize=256*1024;
pub(crate) const BUSINESS_PORT:u16=18451;
const PORT:u16=18452;
#[derive(Deserialize)]pub struct Mutation{form_token:String,label:Option<String>,config:Option<String>,id:Option<String>,enabled:Option<String>}
fn token(root:&FsPath)->Option<String>{
    let data=root.join("data");let path=data.join("codex-proxy-admin.token");
    let m=std::fs::symlink_metadata(&path).ok()?;
    if !m.is_file()||m.file_attributes()&0x400!=0||m.len()>150{return None}
    let data=std::fs::canonicalize(data).ok()?;
    if !data.starts_with(root)||std::fs::canonicalize(&path).ok()?!=data.join("codex-proxy-admin.token"){return None}
    let s=std::fs::read_to_string(path).ok()?.trim().to_owned();
    ((43..=128).contains(&s.len())&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')).then_some(s)
}
fn key_id(s:&str)->bool{
    s.len()==36&&s.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_digit()||matches!(b,b'a'..=b'f')})
}
fn err(status:StatusCode)->Response{(status,Json(json!({"error":"Codex Proxy 管理端未确认请求"}))).into_response()}
fn local(secret:String,method:&'static str,path:String,data:Vec<u8>)->Option<(u16,Value)>{
    let mut c=TcpStream::connect_timeout(&SocketAddr::from(([127,0,0,1],PORT)),Duration::from_millis(650)).ok()?;
    c.set_read_timeout(Some(Duration::from_secs(if path=="/admin/v1/request-content/detail"{6}else{2}))).ok()?;
    c.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    write!(c,"{method} {path} HTTP/1.0\r\nHost: 127.0.0.1:{PORT}\r\nAuthorization: Bearer {secret}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).ok()?;
    c.write_all(&data).ok()?;
    // Only the bounded aggregate statistics endpoint needs a larger body; never enlarge secret or audit content responses.
    let limit=if method=="POST" && path=="/admin/v1/request-content/detail"{12*1024*1024}else if method=="POST" && path=="/admin/v1/statistics"{2*1024*1024}else{LIMIT};
    let mut bytes=Vec::new();c.take((limit+1) as u64).read_to_end(&mut bytes).ok()?;
    if bytes.len()>limit{return None}
    let i=bytes.windows(4).position(|w|w==b"\r\n\r\n")?;
    if i>4096{return None}
    let header=std::str::from_utf8(&bytes[..i]).ok()?;
    let mut lines=header.lines();let mut first=lines.next()?.split_whitespace();
    if !matches!(first.next()?, "HTTP/1.0"|"HTTP/1.1"){return None}
    let code=first.next()?.parse::<u16>().ok()?;
    let mut length=None;
    for l in lines{let (key,val)=l.split_once(':')?;
      if key.eq_ignore_ascii_case("transfer-encoding"){return None}
      if key.eq_ignore_ascii_case("content-length"){
        if length.is_some(){return None} length=Some(val.trim().parse::<usize>().ok()?);
      }
    }
    let body=&bytes[i+4..];if length!=Some(body.len()){return None}
    let value=serde_json::from_slice::<Value>(body).ok()?;
    if !value.is_object(){return None}
    Some((code,value))
}
async fn invoke(a:&Shared,method:&'static str,path:String,body:Value,one_time:bool)->Response{
    let Some(secret)=token(&a.root)else{return err(StatusCode::SERVICE_UNAVAILABLE)};
    let data=if body.is_null(){Vec::new()}else{serde_json::to_vec(&body).unwrap_or_default()};
    let add_public_ingress=method=="GET"&&path=="/admin/v1/status";
    let deadline=if path=="/admin/v1/request-content/detail"{8}else{4};
    let t=tokio::task::spawn_blocking(move||local(secret,method,path,data));
    match tokio::time::timeout(Duration::from_secs(deadline),t).await.ok().and_then(|o|o.ok()).flatten(){
      Some((code,mut value)) if (200..300).contains(&code)=>{
        if !one_time && let Some(obj)=value.as_object_mut(){obj.remove("token");}
        if add_public_ingress && let Some(obj)=value.as_object_mut(){obj.insert("publicIngress".into(),super::public_proxy_funnel::snapshot(&a.root));}
        (StatusCode::from_u16(code).unwrap_or(StatusCode::OK),[(axum::http::header::CACHE_CONTROL,"no-store")],Json(value)).into_response()
      },
      Some((400|404|409|422|429,_))=>err(StatusCode::CONFLICT),
      _=>err(StatusCode::SERVICE_UNAVAILABLE)
    }
}
pub async fn status(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return StatusCode::FORBIDDEN.into_response()}
    invoke(&a,"GET","/admin/v1/status".into(),Value::Null,false).await
}
fn local_reveal_allowed(ingress_port:u16,peer:SocketAddr,h:&HeaderMap)->bool{
    let Some(host)=h.get(axum::http::header::HOST).and_then(|v|v.to_str().ok())else{return false};
    let local=ingress_port==28446 && peer.ip()==std::net::Ipv4Addr::LOCALHOST
        && matches!(host,"127.0.0.1:28446"|"localhost:28446") && !super::entry::proxy_headers(h);
    // Only the configured Tailscale owner, forwarded by native Serve on the loopback listener.
    let owner=matches!(ingress_port,28450|29450) && super::entry::from_serve(h,peer);
    (local||owner)
        && h.get(axum::http::header::ORIGIN).is_some_and(|v|v.as_bytes()==format!("https://{host}").as_bytes())
        && h.get("sec-fetch-site").is_some_and(|v|v=="same-origin")
}
fn request_content_path(op:&str)->Option<&'static str>{
    match op{
        "request-content-settings"=>Some("/admin/v1/request-content/settings"),
        "request-content-configure"=>Some("/admin/v1/request-content/configure"),
        "request-content-list"=>Some("/admin/v1/request-content/list"),
        "request-content-detail"=>Some("/admin/v1/request-content/detail"),
        _=>None
    }
}
pub async fn mutate(a:Shared,peer:SocketAddr,ingress_port:u16,h:HeaderMap,op:String,f:Mutation)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !same_origin(&h)||!csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
    if let Some(path)=request_content_path(&op){
        // Request bodies can contain personal/student information: reuse exactly the verified-owner
        // ingress policy of key reveal, in addition to the session, same-origin and CSRF checks above.
        if !local_reveal_allowed(ingress_port,peer,&h)&&!super::desktop_managed::owner_allowed(ingress_port,peer,&h){return StatusCode::FORBIDDEN.into_response()}
        let Some(raw)=f.config.filter(|x|x.len()<=8000)else{return err(StatusCode::BAD_REQUEST)};
        let Ok(v)=serde_json::from_str::<Value>(&raw)else{return err(StatusCode::BAD_REQUEST)};
        if !v.is_object(){return err(StatusCode::BAD_REQUEST)}
        return invoke(&a,"POST",path.into(),v,false).await
    }
    match op.as_str(){
      "statistics"|"statistics-tips"=>{
        let Some(raw)=f.config.filter(|x|x.len()<=8000)else{return err(StatusCode::BAD_REQUEST)};
        let Ok(v)=serde_json::from_str::<Value>(&raw)else{return err(StatusCode::BAD_REQUEST)};
        if !v.is_object(){return err(StatusCode::BAD_REQUEST)}
        if op=="statistics-tips"{
            let Some(enabled)=v["enabled"].as_bool()else{return err(StatusCode::BAD_REQUEST)};
            invoke(&a,"PUT","/admin/v1/statistics/tips".into(),json!({"enabled":enabled}),false).await
        }else{
            invoke(&a,"POST","/admin/v1/statistics".into(),v,false).await
        }
      },
      "config"=>{
        let Some(raw)=f.config.filter(|x|x.len()<=8000)else{return err(StatusCode::BAD_REQUEST)};
        let Ok(v)=serde_json::from_str::<Value>(&raw)else{return err(StatusCode::BAD_REQUEST)};
        if !v.is_object(){return err(StatusCode::BAD_REQUEST)}
        invoke(&a,"PUT","/admin/v1/config".into(),v,false).await
      },
      "create-key"=>{
        if !local_reveal_allowed(ingress_port,peer,&h)&&!super::desktop_managed::owner_allowed(ingress_port,peer,&h){return StatusCode::FORBIDDEN.into_response()}
        let Some(label)=f.label.map(|s|s.trim().to_owned()).filter(|s|!s.is_empty()&&s.chars().count()<=64&&!s.chars().any(char::is_control))else{return err(StatusCode::BAD_REQUEST)};
        invoke(&a,"POST","/admin/v1/keys".into(),json!({ "label":label }),true).await
      },
      "reveal-key"=>{
        if !local_reveal_allowed(ingress_port,peer,&h)&&!super::desktop_managed::owner_allowed(ingress_port,peer,&h){return StatusCode::FORBIDDEN.into_response()}
        let Some(id)=f.id.filter(|x|x=="legacy-default"||key_id(x))else{return err(StatusCode::BAD_REQUEST)};
        invoke(&a,"POST","/admin/v1/keys/reveal".into(),json!({ "id":id }),true).await
      },
      "update-key"|"revoke-key"=>{
        let Some(id)=f.id.filter(|x|x=="legacy-default"||key_id(x))else{return err(StatusCode::BAD_REQUEST)};
        let mut patch=serde_json::Map::new();
        if op=="revoke-key" { patch.insert("enabled".into(),json!(false)); }
        else {
          if let Some(label)=f.label {
            let label=label.trim();
            if label.is_empty()||label.chars().count()>64||label.chars().any(char::is_control){return err(StatusCode::BAD_REQUEST)}
            patch.insert("label".into(),json!(label));
          }
          if let Some(enabled)=f.enabled {
            let enabled=match enabled.as_str(){"true"=>true,"false"=>false,_=>return err(StatusCode::BAD_REQUEST)};
            patch.insert("enabled".into(),json!(enabled));
          }
        }
        if patch.is_empty(){return err(StatusCode::BAD_REQUEST)}
        invoke(&a,"PATCH",format!("/admin/v1/keys/{id}"),Value::Object(patch),false).await
      },
      "delete-key"=>{
        let Some(id)=f.id.filter(|x|x=="legacy-default"||key_id(x))else{return err(StatusCode::BAD_REQUEST)};
        invoke(&a,"DELETE",format!("/admin/v1/keys/{id}"),Value::Null,false).await
      },
      _=>StatusCode::NOT_FOUND.into_response()
    }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn secret_reveal_rejects_remote_and_forwarded_origin(){
   let peer:SocketAddr="127.0.0.1:40123".parse().unwrap();
   let remote:SocketAddr="100.72.32.8:40123".parse().unwrap();
   let mut h=HeaderMap::new();
   h.insert("host","127.0.0.1:28446".parse().unwrap());
   h.insert("origin","https://127.0.0.1:28446".parse().unwrap());
   h.insert("sec-fetch-site","same-origin".parse().unwrap());
   assert!(local_reveal_allowed(28446,peer,&h));
   assert!(!local_reveal_allowed(28446,remote,&h));
   assert!(!local_reveal_allowed(28446,"192.168.3.5:40123".parse().unwrap(),&h));
   assert!(!local_reveal_allowed(28446,"10.1.1.2:40123".parse().unwrap(),&h));
   let mut lan=h.clone();lan.insert("host","192.168.3.1:28446".parse().unwrap());lan.insert("origin","https://192.168.3.1:28446".parse().unwrap());
   assert!(!local_reveal_allowed(28446,"192.168.3.5:40123".parse().unwrap(),&lan));
   assert!(!local_reveal_allowed(28447,peer,&h));
   h.remove("origin");
   assert!(!local_reveal_allowed(28446,peer,&h));
   h.insert("origin","https://big.example.com:18449".parse().unwrap());
   assert!(!local_reveal_allowed(28446,peer,&h));
 }
 #[test]fn secret_reveal_refuses_unconfigured_serve_owner(){
   let root=std::env::temp_dir().join(format!("wd-owner-{}",std::process::id()));
   std::fs::create_dir_all(root.join("data")).unwrap();
   std::fs::write(root.join("data/wd-serve-owner.txt"),"qa-owner@example.invalid").unwrap();
   assert!(!super::super::entry::configure_owner(&root,true));
   let peer:SocketAddr="127.0.0.1:40123".parse().unwrap();
   let remote:SocketAddr="100.72.32.8:40123".parse().unwrap();
   let mut h=HeaderMap::new();
   h.insert("host",super::super::entry::DNS.parse().unwrap());
   h.insert("origin",format!("https://{}",super::super::entry::DNS).parse().unwrap());
   h.insert("sec-fetch-site","same-origin".parse().unwrap());
   h.insert("tailscale-user-login","qa-owner@example.invalid".parse().unwrap());
   h.insert("x-forwarded-for","100.64.0.2".parse().unwrap());
   h.insert("x-forwarded-proto","https".parse().unwrap());
   assert!(!local_reveal_allowed(28450,peer,&h));
   assert!(!local_reveal_allowed(28446,peer,&h));
   assert!(!local_reveal_allowed(28450,remote,&h));
   let mut wrong=h.clone();wrong.insert("tailscale-user-login","other@example.invalid".parse().unwrap());
   assert!(!local_reveal_allowed(28450,peer,&wrong));
   let mut wrong=h.clone();wrong.insert("x-forwarded-for","10.1.1.2".parse().unwrap());
   assert!(!local_reveal_allowed(28450,peer,&wrong));
   let mut wrong=h.clone();wrong.insert("origin","https://evil.invalid".parse().unwrap());
   assert!(!local_reveal_allowed(28450,peer,&wrong));
   let mut wrong=h.clone();wrong.remove("tailscale-user-login");
   assert!(!local_reveal_allowed(28450,peer,&wrong));
   std::fs::remove_file(root.join("data/wd-serve-owner.txt")).unwrap();
   std::fs::remove_dir(root.join("data")).unwrap();
   std::fs::remove_dir(root).unwrap();
 }
 #[test]fn request_content_paths_are_fixed(){
   assert_eq!(request_content_path("request-content-settings"),Some("/admin/v1/request-content/settings"));
   assert_eq!(request_content_path("request-content-configure"),Some("/admin/v1/request-content/configure"));
   assert_eq!(request_content_path("request-content-list"),Some("/admin/v1/request-content/list"));
   assert_eq!(request_content_path("request-content-detail"),Some("/admin/v1/request-content/detail"));
   assert_eq!(request_content_path("request-content-../keys/reveal"),None);
   assert_eq!(request_content_path("request-content-detail?other=1"),None);
 }
 #[test]fn ids_are_strict(){
   assert!(key_id("01ae1436-e408-4645-941d-0c9fabae7d99"));
   assert!(!key_id("../anything"));assert!(!key_id("01AE1436-e408-4645-941d-0c9fabae7d99"));
 }
}

