mod operations;
mod history;
mod windows_ops;
mod probes;
mod notices;
mod stream;
mod devices;
mod device_files;
mod desktop;
mod network;
mod vscreen;
mod zte_native;
mod flutter_preview;
mod react_preview;
mod resident;
mod codex_proxy_admin;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Form, Path as RoutePath, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use axum_server::tls_rustls::RustlsConfig;
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use futures_util::{SinkExt, StreamExt};
use rand::{rngs::OsRng, RngCore};
use scrypt::{Params, scrypt};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    error::Error, net::{Ipv4Addr, SocketAddr}, path::{Path, PathBuf},
    sync::Arc, time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::{net::TcpStream, sync::{Mutex,RwLock}, time::timeout};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const PORT: u16 = 19446;
const CSP: &str = "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' blob:; media-src 'self' blob:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";
const SESSION_LIFE: Duration = Duration::from_secs(8 * 3600);
const LOGIN_WINDOW: Duration = Duration::from_secs(600);
#[derive(Deserialize)]
struct Auth { #[serde(default="admin_name")] username: String, salt: String, hash: String }
fn admin_name() -> String {"admin".to_owned()}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Service {id:String,name:String,parent_id:Option<String>,port:Option<u16>}
#[derive(Deserialize)]
struct Catalog {services:Vec<Service>}
#[derive(Deserialize)]
struct Login {username:String,password:String,form_token:String}
#[derive(Deserialize)]
struct Logout {form_token:String}
#[derive(Deserialize)]
struct ObsAuth {server_port:u16,server_enabled:bool,auth_required:bool,server_password:String}
struct Attempt { count:u8, until:Instant }
struct App {
    scope:network::Scope, root:PathBuf, assets:PathBuf, page:String, auth:Auth, flutter_home:bool, react_preview:Option<react_preview::ReactPreview>,
    sessions:Mutex<HashMap<String,Instant>>, limits:Mutex<Attempt>,
    login_slot:Mutex<()>, snapshot:RwLock<Value>, ops:Arc<operations::Queue>, devices:devices::DeviceState, virtual_view:vscreen::Virtual,
}
type Shared = Arc<App>;

fn now() -> u64 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
fn random_token() -> String {let mut b=[0u8;32];OsRng.fill_bytes(&mut b); URL_SAFE_NO_PAD.encode(b)}
fn token_valid(s:&str)->bool{s.len()==43&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
fn equal(a:&str,b:&str)->bool{a.len()==b.len()&&bool::from(a.as_bytes().ct_eq(b.as_bytes()))}
fn cookie_value(h:&HeaderMap,name:&str)->Option<String>{
    let mut result=None;
    for v in h.get_all(header::COOKIE){
        for c in v.to_str().ok()?.split(';'){
            let Some((n,v))=c.trim().split_once('=') else {continue};
            if n==name {
                if result.is_some()||!token_valid(v){return None}
                result=Some(v.to_owned());
            }
        }
    }
    result
}
fn cookie(name:&str,value:&str,age:u64)->String{
    format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={age}")
}
#[cfg(test)]
fn host_allowed(h:&HeaderMap)->bool{network::Scope{port:PORT,private:false}.host(h)}
fn same_origin(h:&HeaderMap)->bool{
    if h.get("sec-fetch-site").is_some_and(|v|v=="cross-site"){return false}
    match h.get(header::ORIGIN){
        None=>true,
        Some(origin) if origin=="null"=>h.get("sec-fetch-site").is_some_and(|v|v=="same-origin"),
        Some(origin)=>h.get(header::HOST).and_then(|v|v.to_str().ok())
            .is_some_and(|host|origin.as_bytes()==format!("https://{host}").as_bytes()),
    }
}
fn csrf(h:&HeaderMap,value:&str)->bool{
    same_origin(h)&&token_valid(value)&&cookie_value(h,"__Host-wd-rust-form").is_some_and(|v|equal(&v,value))
}
fn auth_ok(auth:&Auth,password:&str,username:&str)->bool{
    if password.len()>128 {return false}
    let Ok(expected)=hex::decode(&auth.hash) else{return false};
    let mut actual=[0u8;64];
    let Ok(params)=Params::new(14,8,1,64) else{return false};
    scrypt(password.as_bytes(),auth.salt.as_bytes(),&params,&mut actual).is_ok()
        && bool::from(actual.as_slice().ct_eq(expected.as_slice())) && equal(username,&auth.username)
}
async fn authenticated(a:&App,h:&HeaderMap)->bool{
    let Some(token)=cookie_value(h,"__Host-wd-rust") else{return false};
    let mut s=a.sessions.lock().await;
    s.retain(|_,end|*end>Instant::now());
    s.contains_key(&token)
}
async fn home(State(a):State<Shared>,h:HeaderMap)->Response{
    let form=cookie_value(&h,"__Host-wd-rust-form").unwrap_or_else(random_token);
    let logged=authenticated(&a,&h).await;
    if a.flutter_home && logged{return flutter_preview::render(&a,&h).await}
    let page=if logged {a.page.clone()} else{
        a.page.replace("data-view=\"dashboard\"","data-view=\"login\"").replace("Watching Dot · Big","登录 · Watching Dot Rust")
    }.replace("{{FORM_TOKEN}}",&form);
    ([(header::CONTENT_TYPE,"text/html; charset=utf-8".to_string()),(header::SET_COOKIE,cookie("__Host-wd-rust-form",&form,3600))],page).into_response()
}
async fn login(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Login>)->Response{
    if !csrf(&h,&f.form_token){return (StatusCode::FORBIDDEN,"请刷新后登录").into_response()}
    let Ok(_guard)=a.login_slot.try_lock() else{return (StatusCode::TOO_MANY_REQUESTS,"请稍候").into_response()};
    {
        let mut attempt=a.limits.lock().await;
        let t=Instant::now();
        if t>=attempt.until{*attempt=Attempt{count:0,until:t+LOGIN_WINDOW}}
        if attempt.count>=10{return (StatusCode::TOO_MANY_REQUESTS,"请十分钟后再试").into_response()}
        attempt.count+=1;
    }
    let check=a.clone();
    if !tokio::task::spawn_blocking(move||auth_ok(&check.auth,&f.password,&f.username)).await.unwrap_or(false){
        return (StatusCode::UNAUTHORIZED,"账号或密码不正确").into_response()
    }
    a.limits.lock().await.count=0;
    let t=random_token();
    let mut s=a.sessions.lock().await;
    if let Some(old)=cookie_value(&h,"__Host-wd-rust"){s.remove(&old);}
    s.retain(|_,end|*end>Instant::now());
    if s.len()>=64{return (StatusCode::SERVICE_UNAVAILABLE,"会话已满").into_response()}
    s.insert(t.clone(),Instant::now()+SESSION_LIFE);
    (StatusCode::SEE_OTHER,[(header::LOCATION,"/".to_string()),(header::SET_COOKIE,cookie("__Host-wd-rust",&t,28800))]).into_response()
}
async fn logout(State(a):State<Shared>,h:HeaderMap,Form(f):Form<Logout>)->Response{
    if !csrf(&h,&f.form_token){return (StatusCode::FORBIDDEN,"请刷新后再退出").into_response()}
    if let Some(t)=cookie_value(&h,"__Host-wd-rust"){a.sessions.lock().await.remove(&t);}
    (StatusCode::SEE_OTHER,[(header::LOCATION,"/".to_string()),(header::SET_COOKIE,cookie("__Host-wd-rust","",0))]).into_response()
}
fn asset_mime(file:&str)->Option<&'static str>{
    let (stem,ext)=file.rsplit_once('.')?;
    if stem.len()>180||stem.is_empty()||stem.split('.').any(|s|s.is_empty()||!s.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_')){return None}
    match ext {"js"=>Some("text/javascript; charset=utf-8"),"css"=>Some("text/css; charset=utf-8"),_=>None}
}
async fn asset(State(a):State<Shared>,RoutePath(name):RoutePath<String>)->Response{
    read_ui_asset(&a.assets,&name).await
}
async fn read_ui_asset(assets:&Path,name:&str)->Response{
    let Some(mime)=asset_mime(name)else{return StatusCode::NOT_FOUND.into_response()};
    let Ok(path)=tokio::fs::canonicalize(assets.join(name)).await else{return StatusCode::NOT_FOUND.into_response()};
    if !path.starts_with(assets)||path.parent()!=Some(assets){return StatusCode::NOT_FOUND.into_response()}
    let Ok(meta)=tokio::fs::metadata(&path).await else{return StatusCode::NOT_FOUND.into_response()};
    if !meta.is_file()||meta.len()>8_000_000{return StatusCode::NOT_FOUND.into_response()}
    match tokio::fs::read(path).await{
        Ok(b)=> ([(header::CONTENT_TYPE,mime),(header::CACHE_CONTROL,if name=="theme-init.js"{"no-cache"}else{"private, max-age=604800, immutable"})],b).into_response(),
        Err(_)=>StatusCode::NOT_FOUND.into_response(),
    }
}
async fn snapshot(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    let mut state=a.snapshot.read().await.clone();state["operation"]=a.ops.current().await;state["controls"]=json!(a.ops.allowed()); if zte_native::enabled(&a.root) { if let Some(rows)=state["services"].as_array_mut(){if let Some(row)=rows.iter_mut().find(|r|r["id"]=="obs-camera"){row["mode"]=json!("zte-native");}} if let Some(ids)=state["controls"].as_array_mut(){ids.retain(|id|id!="obs-camera"&&id!="relay");} } Json(state).into_response()
}
async fn unported(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    (StatusCode::NOT_IMPLEMENTED,Json(json!({"error":"此功能尚未迁移，预览版不执行控制或文件操作。"}))).into_response()
}
fn read_json<T:serde::de::DeserializeOwned>(p:&Path)->Result<T,Box<dyn Error+Send+Sync>>{
    let s=std::fs::read_to_string(p)?;
    Ok(serde_json::from_str(s.trim_start_matches('\u{feff}'))?)
}
fn valid_id(id:&str)->bool{
    let n=id.as_bytes();!n.is_empty()&&n.len()<=48&&n[0].is_ascii_lowercase()
    &&n.iter().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||*b==b'-')
}
fn fixed(id:&str)->Option<u16>{ match id {
    "webdav-c"=>Some(18443),"webdav-d"=>Some(18444),"receiver"=>Some(8443),
    "relay"=>Some(48888),"obs-camera"=>Some(28616),"obs-desktop"=>Some(28615),_=>None,
}}
fn validate(c:&Catalog)->bool{
    if c.services.len()>100{return false}
    let mut by=HashMap::new();
    for s in &c.services {
        if !valid_id(&s.id)||s.name.trim().is_empty()||s.name.chars().count()>64||by.insert(&s.id,s).is_some(){return false}
        if fixed(&s.id).is_none()&&!resident::registered(&s.id)&&s.id!="obs-notifier"&&!s.port.is_some_and(|p|p>=1024&&p!=PORT&&p!=18446){return false}
    }
    for s in &c.services {
    if s.id=="obs-notifier"&&s.parent_id.as_deref()!=Some("obs-desktop"){return false}
        let mut cur=s;let mut seen=HashSet::new();
        while let Some(ref parent)=cur.parent_id{
            if seen.len()>=6||!seen.insert(&cur.id){return false}
            let Some(next)=by.get(parent)else{return false};cur=next;
        }
    }
    true
}
fn obs_hash(s:&str)->String{STANDARD.encode(Sha256::digest(s.as_bytes()))}
async fn obs(root:&Path, role:&str,port:u16)->Option<bool>{
    let cfg:ObsAuth=read_json(&root.parent()?.join("obs-dual-capture").join(role)
        .join("config/obs-studio/plugin_config/obs-websocket/config.json")).ok()?;
    if cfg.server_port!=port||!cfg.server_enabled||!cfg.auth_required||cfg.server_password.is_empty(){return None}
    timeout(Duration::from_millis(2200),async move{
        let (mut ws,_)=connect_async(format!("ws://127.0.0.1:{port}")).await.ok()?;
        for _ in 0..10{
            let Value::Object(v)=serde_json::from_str::<Value>(ws.next().await?.ok()?.to_text().ok()?).ok()? else{return None};
            let d=&v["d"];
            let frame=match v["op"].as_u64()?{
                0=>{let salt=d["authentication"]["salt"].as_str()?;let challenge=d["authentication"]["challenge"].as_str()?;
                    let auth=obs_hash(&(obs_hash(&(cfg.server_password.clone()+salt))+challenge));
                    json!({"op":1,"d":{"rpcVersion":1,"eventSubscriptions":0,"authentication":auth}})
                },
                2=>json!({"op":6,"d":{"requestType":"GetRecordStatus","requestId":"record"}}),
                7 if d["requestId"]=="record"&&d["requestStatus"]["result"]==true=>return d["responseData"]["outputActive"].as_bool(),
                _=>continue
            };
            ws.send(Message::Text(frame.to_string().into())).await.ok()?;
        }
        None
    }).await.ok().flatten()
}
async fn row(root:&Path,s:&Service)->Value{
    let v=|status:&str,label:&str,detail:&str|json!({"id":s.id,"name":s.name,"parentId":s.parent_id,"status":status,"label":label,"detail":detail});
    if s.id=="obs-camera" {if let Some(r)=zte_native::summary(root).await{return r}}
    if s.id=="obs-notifier"{return if obs(root,"Desktop",28615).await!=Some(true){v("stopped","随录屏停止","只跟随桌面录屏")}else if probes::notifier(root).await==Some(true){v("healthy","已连接","确认 Notifier 已连接桌面 OBS")}else{v("unknown","连接未确认","Notifier 尚未确认连接")}}
    if let Some((status,label,detail))=resident::check(&s.id).await{return v(status,label,detail)}
    let Some(port)=fixed(&s.id).or(s.port)else{return v("unknown","未核对","无端口")};
    let open=matches!(timeout(Duration::from_millis(900),TcpStream::connect((Ipv4Addr::LOCALHOST,port))).await,Ok(Ok(_)));
    if !open{
        if fixed(&s.id).is_some()&&root.join("data").join(format!("{}.hold",s.id)).is_file(){return v("stopped","手动停止","已读到手动暂停标记")}
        return v("offline","端口未响应","本机端口检查失败");
    }
    if s.id=="obs-desktop"||s.id=="obs-camera"{
        let role=if s.id=="obs-desktop"{"Desktop"}else{"Camera"};
        return match obs(root,role,port).await{
            Some(true)=>v("healthy","正在录像","由 OBS 只读状态接口确认"),
            Some(false)=>v("degraded","未录像","OBS 已响应"),
            None=>v("unknown","录像未确认","OBS 端口已响应，但只读状态未校验"),
        }
    }
    if matches!(s.id.as_str(),"webdav-c"|"webdav-d"|"receiver"|"relay"){return match probes::protocol(root,&s.id,port).await{Some(true)=>v("healthy","正常","已确认本机服务端点响应；未读取文件或媒体"),Some(false)=>v("degraded","响应异常","端点返回了意外状态"),None=>v("unknown","协议未确认","端点未响应或证书验证失败")}}
    v("healthy","端口可达","已确认本机端口可连接")
}
fn record_snapshot(root:&Path,state:&Value)->rusqlite::Result<()>{
    let mut db=rusqlite::Connection::open_with_flags(root.join("data/history.sqlite"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let txn=db.transaction()?;let t=now();
    if let Some(rows)=state["services"].as_array(){
     for r in rows{
      let (Some(id),Some(status))=(r["id"].as_str(),r["status"].as_str())else{continue};
      if !valid_id(id){continue}
      let mut stmt=txn.prepare_cached("SELECT status FROM history WHERE id=?1 AND status NOT LIKE 'action\\_%' ESCAPE '\\' ORDER BY at DESC,rowid DESC LIMIT 1")?;
      let old=stmt.query_row([id],|r|r.get::<_,String>(0));
      if !old.is_ok_and(|v|v==status){txn.execute("INSERT INTO history(at,id,status) VALUES (?1,?2,?3)",(t,id,status))?;}
     }
    }
    if t/5000%720==0{txn.execute("DELETE FROM history WHERE at < ?1",[t.saturating_sub(90*86400000)])?;}
    txn.commit()
}
async fn collect(root:&Path)->Value{
    let catalog=read_json::<Catalog>(&root.join("data/config.json")).ok().filter(validate);
    let metrics=read_json::<Value>(&root.join("data/argus-live.json")).unwrap_or_else(|_|json!({"status":"unavailable"}));
    let (services,error)=match catalog{
        Some(c)=>(futures_util::future::join_all(c.services.iter().map(|s|row(root,s))).await,None),
        None=>(Vec::new(),Some("无法读取服务配置")),
    };
    json!({"at":now(),"services":services,"error":error,"operation":null,"controls":[],"resources":metrics})
}
fn router(a:Shared)->Router{
    Router::new()
        .route("/",get(home)).route("/login",post(login)).route("/logout",post(logout))
        .route("/react/",get(react_preview::page))
        .route("/react/assets/{name}",get(react_preview::asset))
        .route("/flutter-preview/",get(flutter_preview::home))
        .route("/flutter-preview/{*name}",get(flutter_preview::asset))
        .route("/api/codex-proxy/admin",get(codex_proxy_admin::status))
        .route("/api/codex-proxy/admin/{op}",post(codex_proxy_admin::mutate).layer(DefaultBodyLimit::max(18000)))
        .route("/console-ui/assets/{name}",get(asset)).route("/api/status",get(snapshot))
        .route("/api/services/receiver/notices",get(notices::inbox)).route("/api/history",get(history::history)).route("/api/resources/history",get(history::history_resources)).route("/api/resources/current",get(history::current_resources))
        .route("/api/services/{id}/action",post(operations::action))
        .route("/api/fixture/operations",get(operations::fixture_history))
        .route("/api/device-files/{device}/{op}",get(device_files::get).post(device_files::post))
        .route("/api/flip/virtual/state",get(vscreen::state))
        .route("/api/flip/virtual/frame",get(vscreen::frame))
        .route("/api/flip/virtual/start",post(vscreen::start))
        .route("/api/flip/virtual/close",post(vscreen::close))
        .route("/api/{device}/{*op}",get(devices::get).post(devices::post))
        .route("/api/services/obs-camera/native/status",get(zte_native::status))
        .route("/api/services/obs-camera/native/control",post(zte_native::control))
        .route("/api/services/obs-camera/native/directory",post(zte_native::directory))
        .route("/api/services/obs-camera/native/live/{name}",get(zte_native::file))
        .route("/api/services/relay/player",get(stream::camera))
        .route("/api/windows/query",post(desktop::query))
        .route("/api/services/{id}/window",post(desktop::window))
        .route("/api/services/{id}/directory",post(desktop::folder))
        .route("/api/services/obs-desktop/live/status",get(stream::status))
        .route("/api/services/obs-desktop/live/control",post(stream::control))
        .route("/api/services/obs-desktop/live/{name}",get(stream::file))
        .fallback(unported)
        .layer(DefaultBodyLimit::max(1024)).layer(middleware::from_fn_with_state(a.clone(),network::protect)).with_state(a)
}
#[tokio::main]
async fn main()->Result<(),Box<dyn Error+Send+Sync>>{
    rustls::crypto::ring::default_provider().install_default().map_err(|_|"TLS provider already initialized")?;
    let root=std::fs::canonicalize(std::env::args_os().nth(1).ok_or("Usage: watching-dot <console dir> <cert.pem> <key.pem> [preview-auth.json]")?)?;
    let cert=std::env::args_os().nth(2).ok_or("Certificate required")?;
    let key=std::env::args_os().nth(3).ok_or("Private key required")?;
    let auth_override=std::env::args_os().nth(4).map(PathBuf::from);
    let simulated=std::env::args().nth(5).as_deref()==Some("--fixture-operations");
    if simulated&&auth_override.is_none(){return Err("Fixture mode requires explicit test credentials".into())}
    let flutter_home=std::env::args().skip(5).any(|arg|arg=="--flutter-home");
    if flutter_home && !flutter_preview::validate_home(&root).await{return Err("Flutter assets unavailable or invalid".into())}
    let production=auth_override.as_deref()==Some(Path::new("--production"));
    let windows=production||auth_override.as_deref()==Some(Path::new("--windows-operations"));
    if production&&std::fs::read_to_string(root.join("rust-backend/release-approved.txt")).ok().as_deref()!=Some("WD-RUST-PARITY-20261214\n"){return Err("Production gate: release has not passed parity acceptance".into())}
    if windows&&simulated{return Err("Conflicting control modes".into())}
    let auth_file=auth_override.filter(|_|!windows).unwrap_or_else(||root.join("data/auth.json"));
    let auth:Auth=read_json(&auth_file)?;
    if auth.username.is_empty()||auth.salt.is_empty()||hex::decode(&auth.hash)?.len()!=64{return Err("Invalid account file".into())}
    let want_react=std::env::args().skip(5).any(|arg|arg=="--react-preview");
    if want_react&&(windows||simulated){return Err("React preview requires ordinary loopback mode".into())}
    let react_preview=if want_react{Some(react_preview::load(&root)?)}else{None};
    let ui=root.join(if production{"frontend/.zte-candidate"}else{"frontend/dist"});
    let assets=std::fs::canonicalize(ui.join("assets"))?;
    let page=std::fs::read_to_string(ui.join("index.html"))?;
    if !page.contains("{{FORM_TOKEN}}")||!page.contains("data-view=\"dashboard\""){return Err("Invalid Vue build".into())}
    let ops=if windows{operations::Queue::for_windows(root.clone())}else{operations::Queue::new(simulated)};
    let scope=network::Scope{port:if production{18446}else{PORT},private:production};
    let a=Arc::new(App {scope,root,assets,page,auth,flutter_home,react_preview,sessions:Mutex::new(HashMap::new()),
        limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
        snapshot:RwLock::new(json!({"at":null,"services":[],"controls":[]})),ops:Arc::new(ops),devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default()});
    let bg=a.clone();
    tokio::spawn(async move{loop{
        let current=collect(&bg.root).await;
        if production && current.get("error").is_some_and(Value::is_null){
            let r=bg.root.clone();let s=current.clone();
            let _=tokio::task::spawn_blocking(move||record_snapshot(&r,&s)).await;
        }
        *bg.snapshot.write().await=current;
        tokio::time::sleep(Duration::from_secs(5)).await;
    }});
    let tls=RustlsConfig::from_pem_file(cert,key).await?;
    let addr=SocketAddr::from((if production{Ipv4Addr::UNSPECIFIED}else{Ipv4Addr::LOCALHOST},scope.port));
    println!("Watching Dot Rust preview at https://{addr}/");
    axum_server::bind_rustls(addr,tls).serve(router(a).into_make_service_with_connect_info::<SocketAddr>()).await?;
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn tokens_are_scoped(){let t=random_token();assert!(token_valid(&t));assert!(cookie("__Host-wd-rust",&t,1).contains("Secure; HttpOnly; SameSite=Strict"));assert!(!token_valid("known")); }
    #[test]fn rejects_paths(){assert!(asset_mime("FlipTools-B4oPFl7z.js").is_some());for p in ["../escape.js","a/../x.css","a..x.js","a\\x.js","home.html"]{assert!(asset_mime(p).is_none());}}
    #[test]fn rejects_cyclic_config(){let c:Catalog=serde_json::from_value(json!({"services":[{"id":"one","name":"one","parentId":"two","port":1234},{"id":"two","name":"two","parentId":"one","port":1235}]})).unwrap();assert!(!validate(&c));}
    #[test]fn rejects_wrong_host_and_origin(){let mut h=HeaderMap::new();h.insert(header::HOST,axum::http::HeaderValue::from_static("127.0.0.1:19446"));
        assert!(host_allowed(&h));h.insert(header::ORIGIN,axum::http::HeaderValue::from_static("null"));assert!(!same_origin(&h));h.insert("sec-fetch-site",axum::http::HeaderValue::from_static("same-origin"));assert!(same_origin(&h));h.insert("sec-fetch-site",axum::http::HeaderValue::from_static("cross-site"));assert!(!same_origin(&h));h.insert(header::HOST,axum::http::HeaderValue::from_static("example.com:19446"));assert!(!host_allowed(&h));}
}
