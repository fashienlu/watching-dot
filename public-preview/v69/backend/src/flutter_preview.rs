//! Authenticated, isolated Flutter Web candidate. No service mutations.
use super::{Shared,authenticated,cookie,cookie_value,random_token};
use axum::{extract::{Path as RoutePath,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response}};
use std::path::PathBuf;
mod bundled { include!(concat!(env!("OUT_DIR"), "/web_assets.rs")); }

pub const CSP:&str="default-src 'none'; style-src 'self' 'sha256-qKjeuDKVVwsx1zwycXC4/47ssRIUi38LgjxQBWttTQE=' 'sha256-LSoo2ZjDIlwxC4bXHpotpkdVc3NwVPj9SZLM0AqYAyQ=' 'sha256-Z559gOnHVh853tD2n0VTBSlLSRQIIlugZG83UOLIjyA=' 'sha256-+v7hPyQa8w+VVy7nD6CDwXylJztbUntj5nwL8we5gLI='; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; media-src 'self' blob:; img-src 'self' data: blob:; font-src 'self' data: blob:; base-uri 'self'; frame-ancestors 'none'";
fn safe_name(name:&str)->bool{
    !name.is_empty() && name.len()<=240 && name.split('/').all(|part|
       !part.is_empty() && !part.starts_with('.') &&
       part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'.'|b'-'|b'_')))
}
fn mime(name:&str)->Option<&'static str>{match name.rsplit_once('.')?.1{
  "js"=>Some("text/javascript; charset=utf-8"),"wasm"=>Some("application/wasm"),
  "bin"=>Some("application/octet-stream"),"json"=>Some("application/json"),
  "otf"=>Some("font/otf"),"ttf"=>Some("font/ttf"),"woff2"=>Some("font/woff2"),
  "png"=>Some("image/png"),"frag"=>Some("application/octet-stream"),"txt"=>Some("text/plain; charset=utf-8"),_=>None}}
async fn from_disk(a:&Shared,name:&str)->Option<Vec<u8>>{
    if cfg!(feature="bundled-web"){return bundled::asset(name).map(<[u8]>::to_vec)}
    let trusted=tokio::fs::canonicalize(a.root.join("frontend/flutter-preview")).await.ok()?;
    if !trusted.starts_with(&a.root){return None}
    let file=tokio::fs::canonicalize(trusted.join(PathBuf::from(name))).await.ok()?;
    if !file.starts_with(&trusted){return None}
    let stat=tokio::fs::metadata(&file).await.ok()?;
    if !stat.is_file()||stat.len()>8_000_000{return None}
    tokio::fs::read(&file).await.ok()
}
#[derive(Clone)] pub struct FlutterHtml;
pub async fn validate_home(root:&std::path::Path)->bool{
    if cfg!(feature="bundled-web"){return bundled::asset("index.html").and_then(|b|std::str::from_utf8(b).ok()).is_some_and(valid_html);}
    let Ok(base)=tokio::fs::canonicalize(root.join("frontend/flutter-preview")).await else{return false};
    if !base.starts_with(root){return false}
    for f in ["index.html","flutter_bootstrap.js","main.dart.js","canvaskit/canvaskit.wasm"]{
      let Ok(path)=tokio::fs::canonicalize(base.join(f)).await else{return false};
      if !path.starts_with(&base){return false}
      let Ok(stat)=tokio::fs::metadata(&path).await else{return false};
      if !stat.is_file()||stat.len()==0||stat.len()>8_000_000{return false}
    }
    tokio::fs::read_to_string(base.join("index.html")).await.is_ok_and(|html|valid_html(&html))
}
fn valid_html(html:&str)->bool{
      html.contains("<base href=\"/flutter-preview/\">")&&html.contains("{{FORM_TOKEN}}")
}
pub async fn browser(State(a):State<Shared>,h:HeaderMap)->Response{
    if !a.flutter_home||!authenticated(&a,&h).await{return (StatusCode::SEE_OTHER,[(header::LOCATION,"/")]).into_response()}
    render(&a,&h).await
}
pub async fn home(State(a):State<Shared>,h:HeaderMap)->Response{
    if a.flutter_home || !authenticated(&a,&h).await{return (StatusCode::SEE_OTHER,[(header::LOCATION,"/")]).into_response()}
    render(&a,&h).await
}
pub async fn render(a:&Shared,h:&HeaderMap)->Response{
    match from_disk(a,"index.html").await{
      Some(b)=>{
        let Ok(text)=String::from_utf8(b)else{return StatusCode::NOT_FOUND.into_response()};
        let form=cookie_value(h,"__Host-wd-rust-form").filter(|v|super::token_valid(v)).unwrap_or_else(random_token);
        let mut r=([(header::CONTENT_TYPE,"text/html; charset=utf-8".to_string()),(header::SET_COOKIE,cookie("__Host-wd-rust-form",&form,3600))],text.replace("{{FORM_TOKEN}}",&form)).into_response();
        r.extensions_mut().insert(FlutterHtml);
        r
      },
      None=>StatusCode::NOT_FOUND.into_response(),
    }
}
pub async fn asset(State(a):State<Shared>,h:HeaderMap,RoutePath(name):RoutePath<String>)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !safe_name(&name){return StatusCode::NOT_FOUND.into_response()}
    let allowed=matches!(name.as_str(),"main.dart.js"|"flutter_bootstrap.js"|"flutter.js"|"version.json"|"media.js"|"hls.min.js"|"hls-LICENSE.txt"|"theme.js"|"theme-LICENSE.txt"|"queue.js")
      ||name.starts_with("assets/")||name.starts_with("canvaskit/")||name.starts_with("fallback-fonts/");
    if !allowed{return StatusCode::NOT_FOUND.into_response()}
    let Some(kind)=mime(&name)else{return StatusCode::NOT_FOUND.into_response()};
    match from_disk(&a,&name).await{
      Some(b)=>([(header::CONTENT_TYPE,kind)],b).into_response(),
      None=>StatusCode::NOT_FOUND.into_response(),
    }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn paths_and_types(){
  for bad in ["","../secret.js","canvaskit//a.js","a/.cache.js","assets\\outside.js","assets/a%2eb.js"]{assert!(!safe_name(bad));}
  assert!(safe_name("canvaskit/chromium/canvaskit.wasm"));
  assert_eq!(mime("engine.wasm"),Some("application/wasm"));
  assert_eq!(mime("page.html"),None);
 }
}