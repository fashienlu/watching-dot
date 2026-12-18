use axum::{
    extract::{Path as RoutePath,State},
    http::{HeaderMap,StatusCode,header},
    response::{IntoResponse,Response},
};
use std::{io,path::{Path,PathBuf}};
use super::{Shared,asset_mime,authenticated,cookie,cookie_value,random_token,read_ui_asset};

pub struct ReactPreview { page:String, assets:PathBuf }

// The directory comes from the operator's console root, never from the request.
pub fn load(root:&Path)->io::Result<ReactPreview>{
    let dist=root.join("frontend/react-console/dist").canonicalize()?;
    let index=dist.join("index.html").canonicalize()?;
    let assets=dist.join("assets").canonicalize()?;
    if !dist.starts_with(root)||index.parent()!=Some(dist.as_path())
        ||assets.parent()!=Some(dist.as_path())||!assets.is_dir(){
        return Err(io::Error::new(io::ErrorKind::InvalidData,"React preview files must stay inside dist"));
    }
    if std::fs::metadata(&index)?.len()>128_000{
        return Err(io::Error::new(io::ErrorKind::InvalidData,"React preview index is too large"));
    }
    let page=std::fs::read_to_string(index)?;
    if !built_page(&page,&assets){
        return Err(io::Error::new(io::ErrorKind::InvalidData,"Build the React console before enabling its preview"));
    }
    Ok(ReactPreview{page,assets})
}

fn built_page(page:&str,assets:&Path)->bool{
    if !page.contains("{{FORM_TOKEN}}")||!page.contains("id=\"root\""){return false}
    [("src=\"./assets/",".js"),("href=\"./assets/",".css")].iter().all(|(prefix,ext)| {
        page.split_once(prefix).and_then(|(_,tail)|tail.split_once('"')).is_some_and(|(name,_)|{
            if !name.ends_with(ext)||asset_mime(name).is_none(){return false}
            assets.join(name).canonicalize().is_ok_and(|path|
                path.parent()==Some(assets)&&path.is_file())
        })
    })
}

pub async fn page(State(a):State<Shared>,h:HeaderMap)->Response{
    let Some(ui)=&a.react_preview else{return StatusCode::NOT_FOUND.into_response()};
    if !authenticated(&a,&h).await{
        return (StatusCode::SEE_OTHER,[(header::LOCATION,"/")]).into_response()
    }
    let form=cookie_value(&h,"__Host-wd-rust-form").unwrap_or_else(random_token);
    let body=ui.page.replace("{{FORM_TOKEN}}",&form).replace("{{WD_STYLE_NONCE}}","");
    ([(header::CONTENT_TYPE,"text/html; charset=utf-8".to_string()),
      (header::SET_COOKIE,cookie("__Host-wd-rust-form",&form,3600))],body).into_response()
}

pub async fn asset(State(a):State<Shared>,h:HeaderMap,RoutePath(name):RoutePath<String>)->Response{
    let Some(ui)=&a.react_preview else{return StatusCode::NOT_FOUND.into_response()};
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    read_ui_asset(&ui.assets,&name).await
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn requires_real_built_assets_within_dist(){
        let root=std::env::temp_dir().join(format!("wd-react-{}",random_token()));
        let dist=root.join("frontend/react-console/dist");
        let assets=dist.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let root=root.canonicalize().unwrap();
        let index=dist.join("index.html");
        let built=r#"<div id="root">{{FORM_TOKEN}}</div><script src="./assets/index-v1.js"></script><link href="./assets/index-v1.css">"#;
        std::fs::write(&index,built).unwrap();
        assert!(load(&root).is_err());
        std::fs::write(assets.join("index-v1.js"),"export {};").unwrap();
        std::fs::write(assets.join("index-v1.css"),"body{}").unwrap();
        assert!(load(&root).is_ok());
        std::fs::write(&index,built.replace("index-v1.js","../index-v1.js")).unwrap();
        assert!(load(&root).is_err());
        for p in [index,assets.join("index-v1.js"),assets.join("index-v1.css")]{std::fs::remove_file(p).unwrap()}
        for p in [&assets,&dist,dist.parent().unwrap(),dist.parent().unwrap().parent().unwrap(),&root]{std::fs::remove_dir(p).unwrap()}
    }
}
