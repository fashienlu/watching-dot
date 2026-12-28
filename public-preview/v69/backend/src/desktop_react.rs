use super::{Shared,authenticated,cookie,cookie_value,random_token};
use axum::{http::{header,HeaderMap,StatusCode},response::{IntoResponse,Response}};
mod bundled { include!(concat!(env!("OUT_DIR"),"/desktop_react_assets.rs")); }
mod web_bundled { include!(concat!(env!("OUT_DIR"),"/web_react_assets.rs")); }
fn bundle(web:bool,name:&str)->Option<&'static [u8]>{if web{web_bundled::asset(name)}else{bundled::asset(name)}}
#[derive(Clone)]
pub struct WebStyleNonce(pub String);
pub async fn render(_a:&Shared,h:&HeaderMap,web:bool)->Response{
    let Some(html)=bundle(web,"index.html").and_then(|b|std::str::from_utf8(b).ok())else{return StatusCode::NOT_FOUND.into_response()};
    let form=cookie_value(h,"__Host-wd-rust-form").filter(|v|super::token_valid(v)).unwrap_or_else(random_token);
    let mut response = ([(header::CONTENT_TYPE,"text/html; charset=utf-8".to_owned()),(header::SET_COOKIE,cookie("__Host-wd-rust-form",&form,3600))],if web{html.replace("/desktop-react/assets/","/react/assets/").replace("{{FORM_TOKEN}}",&form)}else{html.replace("{{FORM_TOKEN}}",&form)}).into_response();
    if web {
        let nonce=random_token();
        let html=html.replace("/desktop-react/assets/","/react/assets/").replace("{{FORM_TOKEN}}",&form).replace("{{WD_STYLE_NONCE}}",&nonce);
        *response.body_mut()=axum::body::Body::from(html);
        response.extensions_mut().insert(WebStyleNonce(nonce));
    }
    response
}
pub async fn asset(a:&Shared,h:&HeaderMap,name:&str,web:bool)->Response{
   if !authenticated(a,h).await{return StatusCode::UNAUTHORIZED.into_response()}
   let mime=match name.rsplit_once('.').map(|v|v.1){
      Some("svg") if web && name=="watchdog-icon.svg"=>"image/svg+xml",
      Some("js")=>"text/javascript; charset=utf-8",Some("css")=>"text/css; charset=utf-8",
      _=>return StatusCode::NOT_FOUND.into_response()
   };
   match bundle(web,&format!("assets/{name}")){
     Some(b)=>([(header::CONTENT_TYPE,mime)],b).into_response(),None=>StatusCode::NOT_FOUND.into_response()
   }
}

#[cfg(test)]
mod tests {
    use super::bundle;

    #[test]
    fn relative_entry_assets_are_bundled_for_both_routes() {
        let index = std::str::from_utf8(bundle(true,"index.html").unwrap()).unwrap();
        assert!(index.contains(r#"name="console-form" content="{{FORM_TOKEN}}""#));
        assert!(!index.contains(r#"="/assets/"#));
        let files: Vec<_> = index.split("/react/assets/").skip(1)
            .map(|s| s.split('"').next().unwrap()).collect();
        assert!(files.iter().any(|f| f.ends_with(".js")));
        assert!(files.iter().any(|f| f.ends_with(".css")));
        for file in files { assert!(bundle(true,&format!("assets/{file}")).is_some()); }
    }
}
