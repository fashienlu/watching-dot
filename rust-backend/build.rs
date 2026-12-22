use std::{env,fs,path::{Path,PathBuf}};
fn gather(base:&Path, at:&Path, list:&mut Vec<(String,PathBuf)>) {
    for item in fs::read_dir(at).expect("Flutter release directory") {
        let item=item.expect("Flutter asset");
        let path=item.path();
        let kind=item.file_type().unwrap();
        assert!(!kind.is_symlink(),"release cannot contain links");
        if kind.is_dir(){gather(base,&path,list);continue}
        if !kind.is_file(){continue}
        let name=path.strip_prefix(base).unwrap().to_str().unwrap().replace('\\',"/");
        let is_root=matches!(name.as_str(),"index.html"|"main.dart.js"|"flutter_bootstrap.js"|"flutter.js"|"version.json"|"media.js"|"hls.min.js"|"hls-LICENSE.txt"|"theme.js"|"theme-LICENSE.txt"|"queue.js");
        let nested=name.starts_with("assets/")||name.starts_with("canvaskit/")||name.starts_with("fallback-fonts/");
        let extension=matches!(path.extension().and_then(|v|v.to_str()),Some("js"|"wasm"|"bin"|"json"|"otf"|"ttf"|"woff2"|"png"|"txt"|"frag"));
        if is_root||(nested&&extension){
            let size=item.metadata().unwrap().len();
            assert!(size>0 && size<=8_000_000,"invalid release asset size: {name}");
            list.push((name,path.canonicalize().unwrap()));
        }
    }
}
fn build_react_bundle(dir:&str, generated:&str){
    use std::fmt::Write;
    let root=Path::new(dir);
    println!("cargo:rerun-if-changed={}",root.display());
    if dir=="web-react" {
        let index=fs::read_to_string(root.join("index.html")).expect("Web React index");
        for marker in [r#"name="console-form" content="{{FORM_TOKEN}}""#,r#"name="wd-style-nonce" content="{{WD_STYLE_NONCE}}""#]{
            assert_eq!(index.matches(marker).count(),1,"Web React entry must contain exactly one {marker}");
        }
    }
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(generated);
    let mut source=String::from("pub fn asset(name:&str)->Option<&'static [u8]>{match name{\n");
    for path in std::iter::once(root.join("index.html")).chain(fs::read_dir(root.join("assets")).expect("React assets").map(|p|p.unwrap().path())){
        let meta=fs::symlink_metadata(&path).unwrap();
        assert!(meta.is_file() && !meta.file_type().is_symlink() && meta.len()<=8_000_000);
        let name=path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\',"/");
        assert!(name.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-'|b'/')));
        assert!(name=="index.html" || (dir=="web-react" && name=="assets/watchdog-icon.svg") || (name.starts_with("assets/") && (name.ends_with(".js")||name.ends_with(".css"))));
        writeln!(&mut source,"{name:?}=>Some(include_bytes!({:?})),",path.canonicalize().unwrap().to_str().unwrap()).unwrap();
    }
    source.push_str("_=>None}}\n");
    fs::write(out,source).unwrap();
}
fn main(){
    build_react_bundle("desktop-react","desktop_react_assets.rs");
    build_react_bundle("web-react","web_react_assets.rs");
    println!("cargo:rerun-if-env-changed=WD_WEB_RELEASE_DIR");
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("web_assets.rs");
    let mut source=String::from("pub fn asset(name:&str)->Option<&'static [u8]>{match name{\n");
    if env::var_os("CARGO_FEATURE_BUNDLED_WEB").is_some(){
        let dir=PathBuf::from(env::var_os("WD_WEB_RELEASE_DIR").expect("Set WD_WEB_RELEASE_DIR to a reviewed Flutter build/web directory"));
        println!("cargo:rerun-if-changed={}",dir.display());
        let mut list=vec![];
        gather(&dir,&dir,&mut list);
        list.sort();
        for required in ["index.html","flutter_bootstrap.js","main.dart.js","canvaskit/canvaskit.wasm"]{
            assert!(list.iter().any(|(name,_)|name==required),"missing {required}");
        }
        for (name,file) in list{
            use std::fmt::Write;
            writeln!(&mut source,"{name:?}=>Some(include_bytes!({:?})),",file.to_str().unwrap()).unwrap();
        }
    }
    source.push_str("_=>None}}\n");
    fs::write(out,source).unwrap();
}