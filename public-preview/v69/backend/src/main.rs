mod release_history;
mod native_metrics;
mod desktop_managed;
mod direct_pipe;
mod desktop_react;
mod operations;
mod history;
mod windows_ops;
mod probes;
mod notifier_receipt;
mod notices;
mod stream;
mod devices;
mod device_files;
mod desktop;
mod network;
mod public_ingress;
mod public_device_registry;
mod entry;
mod mobile_peer;
mod trusted_access;
mod session_cache;
#[cfg(test)] mod session_http_tests;
use session_cache::SessionCache;
mod vscreen;
mod zte_native;
mod dav_path_policy;
mod dav_registry;
mod dav_mounts;
mod archive;
mod flutter_preview;
mod resident;
mod codex_proxy_intent;
mod codex_proxy_admin;
mod public_proxy_funnel;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Form, Path as RoutePath, State},
    http::{HeaderMap, Method, StatusCode, header},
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

const PORT: u16 = 29446;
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
    scope:network::Scope, root:PathBuf, assets:PathBuf, page:String, auth:Option<Auth>, flutter_home:bool, passwordless:bool, 
    sessions:Mutex<SessionCache>, limits:Mutex<Attempt>,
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
    authenticated_for(a,h,true).await
}
async fn authenticated_for(a:&App,h:&HeaderMap,touch:bool)->bool{
    let Some(token)=cookie_value(h,"__Host-wd-rust") else{return false};
    a.sessions.lock().await.authenticate(&token,Instant::now(),touch)
}
async fn issue_session(a:&App,replace:Option<&str>,confirmed:bool)->String{
    let mut sessions=a.sessions.lock().await;
    if let Some(old)=replace{sessions.remove(old);}
    sessions.issue(Instant::now(),SESSION_LIFE,confirmed)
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
    if a.passwordless {return StatusCode::GONE.into_response()}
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
    if !tokio::task::spawn_blocking(move||check.auth.as_ref().is_some_and(|auth|auth_ok(auth,&f.password,&f.username))).await.unwrap_or(false){
        return (StatusCode::UNAUTHORIZED,"账号或密码不正确").into_response()
    }
    a.limits.lock().await.count=0;
    let old=cookie_value(&h,"__Host-wd-rust");
    let t=issue_session(&a,old.as_deref(),true).await;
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
    let Some(mime)=asset_mime(&name)else{return StatusCode::NOT_FOUND.into_response()};
    let Ok(path)=tokio::fs::canonicalize(a.assets.join(&name)).await else{return StatusCode::NOT_FOUND.into_response()};
    if !path.starts_with(&a.assets)||path.parent()!=Some(a.assets.as_path()){return StatusCode::NOT_FOUND.into_response()}
    let Ok(meta)=tokio::fs::metadata(&path).await else{return StatusCode::NOT_FOUND.into_response()};
    if !meta.is_file()||meta.len()>8_000_000{return StatusCode::NOT_FOUND.into_response()}
    match tokio::fs::read(path).await{
        Ok(b)=> ([(header::CONTENT_TYPE,mime),(header::CACHE_CONTROL,if name=="theme-init.js"{"no-cache"}else{"private, max-age=604800, immutable"})],b).into_response(),
        Err(_)=>StatusCode::NOT_FOUND.into_response(),
    }
}
async fn release_info(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    ([(header::CACHE_CONTROL,"no-store")],Json(release_history::payload(&a.root))).into_response()
}
async fn snapshot(State(a):State<Shared>,h:HeaderMap,messaging:Option<wd_messaging_rust::routes::Adapter>,receiver_control:bool)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    let mut state=a.snapshot.read().await.clone();let (legacy,operations)=a.ops.snapshot_operations().await;state["operation"]=legacy;state["operations"]=operations;state["controls"]=json!(a.ops.allowed());
    if a.ops.windows_enabled(){if let Some(root)=a.ops.proxy_root(){
        use codex_proxy_intent::State as P;
        let proxy=a.ops.proxy_state(&root).await;
        if let Some(row)=state["services"].as_array_mut().and_then(|rows|rows.iter_mut().find(|row|row["id"]=="codex-proxy")){
            let (status,detail)=match proxy{
                P::Running=>("healthy","Proxy health confirmed"),
                P::Stopped=>("stopped","Proxy is intentionally stopped"),
                P::Abnormal=>("degraded","Proxy health or supervisor unavailable"),
            };
            row["status"]=json!(status);
            row["detail"]=json!(detail);
            if proxy!=P::Abnormal {if let Some(ids)=state["controls"].as_array_mut(){ids.push(json!("codex-proxy"));}}
        }
    }}
    if let Some(messaging)=messaging.as_ref(){
        let readiness=messaging.console_storage_ready().await;
        let paused=receiver_control&&messaging.transfer_paused().await;
        if let Some(rows)=state["services"].as_array_mut(){
            if let Some(receiver)=rows.iter_mut().find(|r|r["id"]=="receiver"){
                *receiver=message_receiver_status(readiness);
                if readiness==Some(true)&&paused{receiver["status"]=json!("stopped");receiver["label"]=json!("Transfer paused");receiver["detail"]=json!("New transfers paused; saved history remains available");}
            }
        }
        if !receiver_control||readiness!=Some(true){if let Some(controls)=state["controls"].as_array_mut(){controls.retain(|x|x!="receiver");}}
    }
    if let Some(rows)=state["services"].as_array_mut(){
        let mounts=["webdav-c","webdav-d"].map(|id|rows.iter().find(|row|row["id"]==id).and_then(|row|row["status"].as_str()));
        if mounts.iter().all(Option::is_some){
            let status=if mounts.iter().any(|x|matches!(x,Some("degraded"|"error"|"failed"|"crashed"))){"degraded"}
                else if mounts.iter().all(|x|matches!(x,Some("stopped"|"disabled"|"inactive"))){"stopped"}
                else if mounts.iter().any(|x|matches!(x,Some("healthy"|"running"))){"healthy"}else{"unknown"};
            rows.push(json!({"id":"webdav","name":"WebDAV","status":status,"label":""}));
        }
    }
    if zte_native::enabled(&a.root) { if let Some(rows)=state["services"].as_array_mut(){if let Some(row)=rows.iter_mut().find(|r|r["id"]=="obs-camera"){row["mode"]=json!("zte-native");}} if let Some(ids)=state["controls"].as_array_mut(){ids.retain(|id|id!="obs-camera"&&id!="relay");} } Json(state).into_response()
}
fn message_receiver_status(ready:Option<bool>)->Value{
    let (status,label,detail)=match ready{
        Some(true)=>("healthy","Big 消息接口就绪","当前 Rust 消息接口和存储可用；不以旧接收端口判断，也不代表 Flip 2 已推送。"),
        Some(false)=>("degraded","消息存储检查失败","当前消息接口已挂载，但无法验证消息存储。"),
        None=>("unknown","消息存储本次未确认","本次未能取得存储检查结果；未测试手机通知投递。")
    };
    json!({"id":"receiver","name":"Big 与 Flip 2 互通","status":status,"label":label,"detail":detail})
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
// WD owns this service catalog; independent third-party Windows apps are not service records.
const OWNED_SERVICE_IDS:[&str;8]=["webdav-c","webdav-d","receiver","relay","obs-camera","obs-desktop","obs-notifier","codex-proxy"];
fn owned_service_id(id:&str)->bool{OWNED_SERVICE_IDS.contains(&id)}
fn owned_history_id(id:&str)->bool{owned_service_id(id)||id=="webdav"}
fn normalize_catalog(mut c:Catalog)->Option<Catalog>{
    c.services.retain(|s|owned_service_id(&s.id));
    validate(&c).then_some(c)
}
fn read_catalog(root:&Path)->Option<Catalog>{
    normalize_catalog(read_json::<Catalog>(&root.join("data/config.json")).ok()?)
}
fn validate(c:&Catalog)->bool{
    if c.services.len()>100{return false}
    let mut by=HashMap::new();
    for s in &c.services {
        if !owned_service_id(&s.id)||!valid_id(&s.id)||s.name.trim().is_empty()||s.name.chars().count()>64||by.insert(&s.id,s).is_some(){return false}
        if fixed(&s.id).is_none()&&!resident::registered(&s.id)&&s.id!="obs-notifier"&&!s.port.is_some_and(|p|p>=1024&&p!=PORT&&p!=28446){return false}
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
    if s.id=="relay" {if let Some((status,label,detail))=zte_native::relay_health(root).await{return v(status,label,detail)}}
    if s.id=="obs-notifier"{
      let observed=match notifier_receipt::read(root){Some(x)=>Some(x),None=>probes::notifier_live(root).await};
      let stored=probes::notifier_state(root);
      let state=match (observed.as_deref(),stored.as_deref()){
          (Some("absent"),Some("waiting"))=>Some("waiting"),
          (Some(a),_)=>Some(a),
          (None,b)=>b,
      };
      return match state{
      Some("absent")=>v("degraded","进程未运行","Big 未找到预期的 OBS Notifier 进程"),
      Some("disconnected")=>v("degraded","未连接 OBS","Notifier 进程在运行，但没有连上桌面 OBS"),
      Some("obs_unavailable")=>v("degraded","OBS 通道不可用","未找到桌面 OBS 的 WebSocket 监听"),
      Some("unverified")=>v("degraded","无法验证","Big 未能验证 Notifier 进程、OBS 或连接状态"),

      Some("connected")=>v("healthy","\u{5df2}\u{8fde}\u{63a5}","Notifier \u{81ea}\u{8eab}\u{65e5}\u{5fd7}\u{4e0e}\u{5f53}\u{524d}\u{8fde}\u{63a5}\u{5747}\u{786e}\u{8ba4}"),
      Some("held")=>v("stopped","\u{624b}\u{52a8}\u{5173}\u{95ed}","\u{4fdd}\u{6301}\u{5173}\u{95ed}\u{ff1b}\u{5f00}\u{542f}\u{540e}\u{6062}\u{590d}\u{8ddf}\u{968f}"),
      Some("waiting")=>v("stopped","\u{968f}\u{5f55}\u{5c4f}\u{505c}\u{6b62}","\u{5f55}\u{5c4f}\u{5f00}\u{59cb}\u{540e}\u{81ea}\u{52a8}\u{8ddf}\u{968f}"),
      Some("pending"|"stopping")=>v("unknown","\u{6b63}\u{5728}\u{68c0}\u{67e5}","\u{5f55}\u{5c4f}\u{4e0d}\u{53d7}\u{5f71}\u{54cd}"),
      Some("unconfirmed")=>v("unknown","\u{8fde}\u{63a5}\u{672a}\u{786e}\u{8ba4}","\u{672c}\u{5730}\u{901a}\u{9053}\u{5df2}\u{5efa}\u{7acb}\u{ff0c}\u{7f3a}\u{5c11} Notifier \u{63e1}\u{624b}\u{8bc1}\u{636e}\u{ff0c}\u{4e0d}\u{76f2}\u{76ee}\u{91cd}\u{542f}"),
      Some("mismatch")=>v("degraded","Credential mismatch","Restart Notifier to refresh its desktop OBS credentials"),
      Some("retries")=>v("degraded","Retry limit reached","Restart Notifier or wait for desktop OBS to restart"),
      Some("blocked")=>v("degraded","\u{4efb}\u{52a1}\u{5df2}\u{7981}\u{7528}","\u{53ef}\u{624b}\u{52a8}\u{5f00}\u{542f}\u{4ee5}\u{6062}\u{590d}\u{8ddf}\u{968f}"),
      _=>v("unknown","\u{72b6}\u{6001}\u{672a}\u{786e}\u{8ba4}","\u{5c1a}\u{672a}\u{53d6}\u{5f97}\u{6709}\u{6548}\u{5065}\u{5eb7}\u{8bb0}\u{5f55}"),
    }}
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
      if !owned_history_id(id){continue}
      let mut stmt=txn.prepare_cached("SELECT status FROM history WHERE id=?1 AND status NOT LIKE 'action\\_%' ESCAPE '\\' ORDER BY at DESC,rowid DESC LIMIT 1")?;
      let old=stmt.query_row([id],|r|r.get::<_,String>(0));
      if !old.is_ok_and(|v|v==status){txn.execute("INSERT INTO history(at,id,status) VALUES (?1,?2,?3)",(t,id,status))?;}
     }
    }
    if t/5000%720==0{txn.execute("DELETE FROM history WHERE at < ?1",[t.saturating_sub(90*86400000)])?;}
    txn.commit()
}
async fn collect(root:&Path)->Value{
    let catalog=read_catalog(root);
    let metrics=native_metrics::current();
    let (services,error)=match catalog{
        Some(c)=>(futures_util::future::join_all(c.services.iter().map(|s|row(root,s))).await,None),
        None=>(Vec::new(),Some("无法读取服务配置")),
    };
    json!({"at":now(),"services":services,"error":error,"operation":null,"controls":[],"resources":metrics})
}
fn router(a:Shared, ingress:network::Scope, messaging:Option<wd_messaging_rust::routes::Adapter>)->Router{
    let enabled=std::env::var("WD_FLIP2_TRANSFER_CONTROL").ok().as_deref()==Some("1");
    router_with_receiver_control(a,ingress,messaging,enabled)
}
fn router_with_receiver_control(a:Shared,ingress:network::Scope,messaging:Option<wd_messaging_rust::routes::Adapter>,receiver_control:bool)->Router{
    let mobile_session_app=a.clone();
    let home_state=a.clone();
    let browser_state=a.clone();
    let app_port=matches!(ingress.port,28447|29447); let react_state=a.clone(); let react_asset_state=a.clone();let web_react_state=a.clone();
    let snapshot_messaging=messaging.clone();
    let action_messaging=messaging.clone();
    let router=Router::new()
        .route("/wd",get({
            let wd_state=web_react_state.clone();
            move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap,method:Method|{
                let a=wd_state.clone();async move{
                    if !a.passwordless{return axum::response::Redirect::temporary("/").into_response()}
                    trusted_access::open_web_react(&a,&h,peer,app_port,method==Method::HEAD).await
                }
            }
        }))
        .route("/wd/",get(||async{axum::response::Redirect::temporary("/wd")}))
        .route("/",get(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap|{
            let a=home_state.clone(); async move {
                if a.passwordless {axum::response::Redirect::temporary("/wd").into_response()}
                else {home(State(a),h).await}
            }
        })).route("/login",post(login)).route("/logout",post(logout))
        .route("/web/",get(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap,method:Method|{
            let a=browser_state.clone(); async move {
                if a.passwordless {trusted_access::open(&a,&h,peer,app_port,method==Method::HEAD).await}
                else {flutter_preview::browser(State(a),h).await}
            }
        }))
        .route("/desktop-react/",get(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap,method:Method|{
            let a=react_state.clone(); async move {
                if !a.passwordless{return StatusCode::NOT_FOUND.into_response()}
                trusted_access::open_desktop_react(&a,&h,peer,app_port,method==Method::HEAD).await
            }
        }))
        .route("/desktop-react/assets/{name}",get(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap,axum::extract::Path(name):axum::extract::Path<String>|{
            let a=react_asset_state.clone(); async move {
                if !a.passwordless||!app_port||!peer.ip().is_loopback(){return StatusCode::NOT_FOUND.into_response()}
                desktop_react::asset(&a,&h,&name,false).await
            }
        }))
        .route("/react/",get(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap,method:Method|{
            let a=web_react_state.clone();async move{
              if !a.passwordless{return StatusCode::NOT_FOUND.into_response()}
              trusted_access::open_web_react(&a,&h,peer,app_port,method==Method::HEAD).await
            }
        }))
        .route("/react/assets/{name}",get(|State(a):State<Shared>,h:HeaderMap,axum::extract::Path(name):axum::extract::Path<String>|async move {
              if !a.passwordless{return StatusCode::NOT_FOUND.into_response()}
              desktop_react::asset(&a,&h,&name,true).await
        }))
        .route("/wd-login.css",get(||async{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("bundled_login.css"))}))
        .route("/flutter-preview/",get(flutter_preview::home))
        .route("/flutter-preview/{*name}",get(flutter_preview::asset))
        .route("/console-ui/assets/{name}",get(asset)).route("/api/status",get(move |s:State<Shared>,h:HeaderMap|snapshot(s,h,snapshot_messaging.clone(),receiver_control)))
        .route("/api/release",get(release_info)).route("/api/wd/v1/admin/windows-banners",get(notices::get_banners).put(notices::set_banners)).route("/api/services/receiver/notices",get(notices::inbox)).route("/api/history",get(history::history)).route("/api/resources/history",get(history::history_resources)).route("/api/resources/current",get(history::current_resources))
         .merge(dav_fixture_routes())
        .route("/api/webdav/mounts",get(dav_mounts::list))
        .route("/api/webdav/mounts/{op}",post(dav_mounts::change).layer(DefaultBodyLimit::max(8192)))
        .route("/api/codex-proxy/admin",get(codex_proxy_admin::status))
        .route("/api/codex-proxy/admin/{op}",post(move |State(a):State<Shared>,
            axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,
            h:HeaderMap,axum::extract::Path(op):axum::extract::Path<String>,Form(f):Form<codex_proxy_admin::Mutation>|
            codex_proxy_admin::mutate(a,peer,ingress.port,h,op,f)).layer(DefaultBodyLimit::max(18000)))
        .route("/api/services/{id}/action",post(move |s:State<Shared>,p:axum::extract::Path<String>,h:HeaderMap,f:axum::extract::Form<operations::Input>|operations::action(s,p,h,f,action_messaging.clone(),receiver_control)))
        .route("/api/fixture/operations",get(operations::fixture_history))
        .route("/api/device-files/{device}/{op}",get(device_files::get).post(device_files::post))
        .route("/api/flip/virtual/state",get(vscreen::state))
        .route("/api/flip/virtual/frame",get(vscreen::frame))
        .route("/api/flip/virtual/check",post(vscreen::check))
        .route("/api/flip/virtual/start",post(vscreen::start))
        .route("/api/flip/virtual/close",post(vscreen::close))
        .route("/api/{device}/shell",post(devices::post_line).layer(DefaultBodyLimit::max(13000)))
        .route("/api/{device}/{*op}",get(devices::get).post(devices::post))
        .route("/api/services/obs-camera/native/status",get(zte_native::status))
        .route("/api/services/obs-camera/native/control",post(zte_native::control))
        .route("/api/services/obs-camera/native/archive",get(zte_native::archive_list))
        .route("/api/services/obs-camera/native/archive/{id}",get(zte_native::archive_play))
        .route("/api/services/obs-camera/native/directory",post(zte_native::directory))
        .route("/api/services/obs-camera/native/live/{name}",get(zte_native::file))
        .route("/api/services/relay/player",get(stream::camera))
        .route("/api/windows/query",post(desktop::query))
        .route("/api/services/{id}/window",post(desktop::window))
        .route("/api/services/{id}/directory",post(desktop::folder))
        .route("/api/services/obs-desktop/live/status",get(stream::status))
        .route("/api/services/obs-desktop/live/control",post(stream::control))
        .route("/api/services/obs-desktop/live/{name}",get(stream::file))
        .fallback(unported).with_state(a);
    let router=if let Some(messaging)=messaging{
        let mobile=messaging.clone();
        let session_app=mobile_session_app.clone();
        router.route("/api/wd/v1/mobile-console-session",post(move |axum::extract::ConnectInfo(peer):axum::extract::ConnectInfo<SocketAddr>,h:HeaderMap|{
            let mobile=mobile.clone();let a=session_app.clone();
            async move {
                if let Err(status)=mobile.verify_mobile_console(peer.ip(),&h).await{return status.into_response()}
                let t=issue_session(&a,None,true).await;
                (StatusCode::NO_CONTENT,[(header::SET_COOKIE,cookie("__Host-wd-rust",&t,28800))]).into_response()
            }
        })).merge(messaging.router())
    }else{router};
    router.layer(DefaultBodyLimit::max(1024)).layer(middleware::from_fn_with_state(ingress,desktop_managed::gate)).layer(middleware::from_fn_with_state(ingress,network::protect))
}
#[tokio::main]
async fn main()->Result<(),Box<dyn Error+Send+Sync>>{
    rustls::crypto::ring::default_provider().install_default().map_err(|_|"TLS provider already initialized")?;
    let root=std::fs::canonicalize(std::env::args_os().nth(1).ok_or("Usage: watching-dot <console dir> <cert.pem> <key.pem> [preview-auth.json]")?)?;
    let cert=std::env::args_os().nth(2).ok_or("Certificate required")?;
    let key=std::env::args_os().nth(3).ok_or("Private key required")?;
    let auth_override=std::env::args_os().nth(4).map(PathBuf::from);
    let simulated=std::env::args().nth(5).as_deref()==Some("--fixture-operations");
    let flutter_home=auth_override.as_deref()==Some(Path::new("--production"))||std::env::args().skip(5).any(|arg|arg=="--flutter-home");
    if flutter_home && !flutter_preview::validate_home(&root).await{return Err("Flutter assets unavailable or invalid".into())}
    if simulated&&auth_override.is_none(){return Err("Fixture mode requires explicit test credentials".into())}
    let production=auth_override.as_deref()==Some(Path::new("--production"));
    if !network::configure_public(&root)||!devices::configure_public(&root){return Err("Invalid public ingress/device configuration".into())}
    let serve_enabled=entry::configure_owner(&root,production);
    let managed_mode=std::env::args().skip(5).any(|a|a=="--desktop-managed");
    // In managed mode reserve real listeners before any data store/metrics/control startup.
    // Never attach to an occupied listener or mutate its owner's files.
    let mut reserved=if managed_mode {
        let ports=if production {[28446,28447,28450]}else{[29446,29447,29450]};
        let mut listeners=Vec::new();
        for (i,port) in ports.into_iter().enumerate(){
            let ip=if production&&i==0{network::listen_public()}else{Ipv4Addr::LOCALHOST};
            let s=std::net::TcpListener::bind(SocketAddr::from((ip,port)))?;
            s.set_nonblocking(true)?;listeners.push(Some(s));
        }
        Some(listeners)
    }else{None};
    let windows=production||auth_override.as_deref()==Some(Path::new("--windows-operations"));
    if production&&std::fs::read_to_string(root.join("rust-backend/release-approved.txt")).ok().as_deref()!=Some("WD-RUST-PARITY-20261214\n"){return Err("Production gate: release has not passed parity acceptance".into())}
    if windows&&simulated{return Err("Conflicting control modes".into())}
    let auth_file=auth_override.filter(|_|!windows).unwrap_or_else(||root.join("data/auth.json"));
    let passwordless=production||(simulated && std::env::args().any(|s|s=="--fixture-trusted-access"));
    let auth:Option<Auth>=if passwordless {None} else{Some(read_json(&auth_file)?)};
    if auth.as_ref().is_some_and(|a|a.username.is_empty()||a.salt.is_empty()||!hex::decode(&a.hash).is_ok_and(|h|h.len()==64)){return Err("Invalid account file".into())}
    let ui=root.join(if production{"frontend/.zte-candidate"}else{"frontend/dist"});
    let bundled=cfg!(feature="bundled-web") && flutter_home;
    let assets=if bundled {root.join("frontend-unused")} else {std::fs::canonicalize(ui.join("assets"))?};
    let page=if bundled {include_str!("bundled_login.html").to_owned()} else {std::fs::read_to_string(ui.join("index.html"))?};
    if !page.contains("{{FORM_TOKEN}}")||!bundled&&!page.contains("data-view=\"dashboard\""){return Err("Invalid Vue build".into())}
    let ops=operations::Queue::new(simulated);
    let scope=network::Scope{port:if production{28446}else{PORT},private:production};
    let a=Arc::new(App {scope,root,assets,page,auth,flutter_home,passwordless,sessions:Mutex::new(SessionCache::default()),
        limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
        snapshot:RwLock::new(json!({"at":null,"services":[],"controls":[]})),ops:Arc::new(ops),devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default()});
    if production { native_metrics::start(a.root.clone()); }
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
    let addr=SocketAddr::from((if production{network::listen_public()}else{Ipv4Addr::LOCALHOST},scope.port));
    println!("Watching Dot Rust preview at https://{addr}/");
    let local_scope=network::Scope{port:if production{28447}else{29447},private:false};
    let receiver_control=(production&&bundled)||std::env::var("WD_FLIP2_TRANSFER_CONTROL").ok().as_deref()==Some("1");
    let messaging=if (production&&bundled)||std::env::args().skip(5).any(|arg|arg=="--with-messaging") {
        let db=a.root.join("data/wd-message-center.sqlite3");
        if db.symlink_metadata().is_ok_and(|info|!info.is_file()||info.file_type().is_symlink()) {
            return Err("Invalid WD messaging storage".into())
        }
        let conn=rusqlite::Connection::open(&db)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        let store=wd_messaging_rust::Store::new(conn).map_err(|_|"WD messaging storage unavailable")?;
        let browser=a.clone();
        let login_app=a.clone();
        let adapter=wd_messaging_rust::routes::Adapter::new(
            store,
            Arc::new(move|ip,h|entry::from_serve(h,SocketAddr::new(ip,0))||(scope.peer(ip)&&scope.host(h))||(bundled&&local_scope.peer(ip)&&local_scope.host(h))),
            Arc::new(move|h,mutates|{
                let shared=browser.clone();
                Box::pin(async move{authenticated(&shared,&h).await && (!mutates||
                    h.get("x-wd-csrf").and_then(|v|v.to_str().ok()).is_some_and(|token|csrf(&h,token)))})
            }),
        );
        let adapter=if receiver_control {
            adapter.with_durable_transfer_state().map_err(|_|"WD transfer state unavailable")?
        }else{adapter};
        let adapter=if production {
            // Public installation registration is owner-provisioned offline. No legacy device,
            // pairing code or anonymous mobile grant is enabled. Reload each request so deletion
            // or replacement of the config invalidates the old token/proof immediately.
            let registration=a.root.join("data/public-enrollment.json");
            let active=registration.clone();
            let adapter=adapter.with_mobile_peer(Arc::new(|_,_|Box::pin(async{false})),Arc::new(|_|false));
            adapter.with_parallel_phone(Arc::new(move|ip,id,proof|{
                let result=network::enrolled_source(ip).then(||mobile_peer::NextInstallation::load_public(&registration))
                    .flatten().and_then(|r|r.verify_proof(&id,&proof));
                Box::pin(async move{result})
            }),Arc::new(move|ip,id,digest|
                ip.is_none_or(network::enrolled_source)&&mobile_peer::NextInstallation::load_public(&active).is_some_and(|r|r.matches(id,digest))))
        }else{adapter};
        let native_login_enabled=!passwordless&&std::env::args().skip(5).any(|v|v=="--with-device-login");
        Some(if passwordless{adapter.without_manual_pairing()}else if native_login_enabled{adapter.with_credentials(Arc::new(move|username,password|{
            let shared=login_app.clone();
            Box::pin(async move{
                let _guard=shared.login_slot.try_lock().map_err(|_|StatusCode::TOO_MANY_REQUESTS)?;
                let a=shared.clone();
                tokio::task::spawn_blocking(move||a.auth.as_ref().is_some_and(|auth|auth_ok(auth,&password,&username))).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)
            })
        }))}else{adapter})
    }else{None};
    // Explicit isolated development opt-in only. Production remains disabled.
    let direct_enabled=!production && simulated && managed_mode
        && std::env::args().skip(5).any(|s|s=="--direct-fixture");
    // Clipboard uses separate, ephemeral two-sided consent; direct file transport remains fixture-only.
    let messaging=if direct_enabled {messaging.map(|m|m.with_direct().with_clipboard_sync())}
        else if production {messaging.map(|m|m.with_clipboard_sync())} else {messaging};
    let web_server=if let Some(r)=reserved.as_mut(){axum_server::from_tcp(r[0].take().unwrap())?}else{axum_server::bind(addr)};
    let web = web_server.acceptor(entry::Entry::new(tls.clone(),scope,a.clone())).serve(router_with_receiver_control(a.clone(),scope,messaging.clone(),receiver_control).into_make_service_with_connect_info::<SocketAddr>());
    let proxy_scope=network::Scope{port:if production{28450}else{29450},private:false};
    let reserved_proxy=reserved.as_mut().and_then(|r|r[2].take()); let proxy=async {if serve_enabled {let listener=if let Some(s)=reserved_proxy{tokio::net::TcpListener::from_std(s)?}else{tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST,proxy_scope.port)).await?};axum::serve(listener,router_with_receiver_control(a.clone(),proxy_scope,messaging.clone(),receiver_control).into_make_service_with_connect_info::<SocketAddr>()).await}else{std::future::pending::<std::io::Result<()>>().await}};
    let managed=desktop_managed::start(if direct_enabled {messaging.clone()} else {None});
    let run=async {
        if bundled {
            let local_addr=SocketAddr::from((Ipv4Addr::LOCALHOST,local_scope.port));
            let local_socket=if let Some(s)=reserved.as_mut().and_then(|r|r[1].take()){s}else{std::net::TcpListener::bind(local_addr)?};
            local_socket.set_nonblocking(true)?;
            let app=axum_server::from_tcp_rustls(local_socket,tls)?.serve(router_with_receiver_control(a.clone(),local_scope,messaging.clone(),receiver_control).into_make_service_with_connect_info::<SocketAddr>());
            tokio::try_join!(web,app,proxy)?;
        } else {tokio::try_join!(web,proxy)?;}
        Ok::<(),std::io::Error>(())
    };
    if let Some(rx)=managed {tokio::select!{r=run=>r?,_=rx=>{}}}else{run.await?}
    Ok(())
}
#[cfg(test)]
mod tests{
    #[tokio::test]
    #[ignore = "requires the enrolled ZTE device; reads sealed-file metadata only"]
    async fn archive_http_real_device() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let root = std::env::temp_dir().join(format!("wd-archive-http-{}", random_token()));
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data/zte-native.json"), json!({
            "active":true, "ops_token":"fixture_token_not_used_0000000001", "media_path":"fixture_only"
        }).to_string()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let scope=network::Scope {port:addr.port(),private:false};
        let token=random_token();
        let sessions=SessionCache::from_expirations(HashMap::from([(token.clone(), Instant::now()+Duration::from_secs(150))]));
        let a=Arc::new(App {
            scope,root:root.clone(),assets:root.clone(),page:String::new(),auth:None,flutter_home:false,passwordless:true,
            sessions:Mutex::new(sessions),limits:Mutex::new(Attempt{count:0,until:Instant::now()}),
            login_slot:Mutex::new(()),snapshot:RwLock::new(Value::Null),ops:Arc::new(operations::Queue::new(false)),
            devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default(),
        });
        let serve=tokio::spawn(async move {
            axum::serve(listener,router(a,scope,None).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
        });
        async fn request(addr:SocketAddr, cookie:Option<&str>, site:&str)->String{
            let mut s=tokio::net::TcpStream::connect(addr).await.unwrap();
            let mut req=format!("GET /api/services/obs-camera/native/archive HTTP/1.0\r\nHost: {addr}\r\nSec-Fetch-Site: {site}\r\nConnection: close\r\n");
            if let Some(c)=cookie {req.push_str(&format!("Cookie: __Host-wd-rust={c}\r\n"));}
            req.push_str("\r\n");
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out=String::new();
            tokio::time::timeout(Duration::from_secs(6),s.read_to_string(&mut out)).await.unwrap().unwrap();
            out
        }
        assert_eq!(request(addr,None,"same-origin").await.split_whitespace().nth(1),Some("401"));
        assert_eq!(request(addr,Some(&token),"cross-site").await.split_whitespace().nth(1),Some("403"));
        let mut data=None;
        for _ in 0..44{
            let reply=request(addr,Some(&token),"same-origin").await;
            match reply.split_whitespace().nth(1){
                Some("200")=>{
                    let (headers,body)=reply.split_once("\r\n\r\n").unwrap();
                    assert!(headers.to_ascii_lowercase().contains("cache-control: no-store"));
                    data=Some(serde_json::from_str::<Value>(body).unwrap());break
                }
                Some("503")=>tokio::time::sleep(Duration::from_millis(250)).await,
                code=>panic!("unexpected archive status: {code:?}"),
            }
        }
        let data=data.expect("device archive did not become available");
        let count=data["count"].as_u64().unwrap();
        let rows=data["entries"].as_array().unwrap();
        assert!(count>0 && rows.len() as u64==count.min(240));
        assert!(rows.iter().all(|r|r.as_object().is_some_and(|o|o.len()<=3 && o.keys().all(|key|matches!(key.as_str(),"start"|"bytes"|"playbackId")))&&r["bytes"].as_u64().is_some_and(|n|n>0)));
        assert!(rows.windows(2).all(|w|w[0]["start"].as_str()>=w[1]["start"].as_str()));
        let id=rows[0]["playbackId"].as_str().expect("playback ID");
        let path=format!("/api/services/obs-camera/native/archive/{id}");
        async fn clip_request(addr:SocketAddr,method:&str,path:&str,headers:&str)->String{
            let mut s=tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(format!("{method} {path} HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n{headers}\r\n").as_bytes()).await.unwrap();
            let mut out=String::new();
            tokio::time::timeout(Duration::from_secs(8),s.read_to_string(&mut out)).await.unwrap().unwrap();
            out
        }
        let signed=format!("Cookie: __Host-wd-rust={token}\r\n");
        let seek=format!("{signed}Range: bytes=4-7\r\n");
        assert_eq!(clip_request(addr,"GET",&path,"Range: bytes=4-7\r\n").await.split_whitespace().nth(1),Some("401"));
        assert_eq!(clip_request(addr,"GET",&path,&format!("{seek}Sec-Fetch-Site: cross-site\r\n")).await.split_whitespace().nth(1),Some("403"));
        assert_eq!(clip_request(addr,"GET",&path,&signed).await.split_whitespace().nth(1),Some("416"));
        let head=clip_request(addr,"HEAD",&path,&signed).await;
        assert_eq!(head.split_whitespace().nth(1),Some("200"));
        assert!(head.to_ascii_lowercase().contains("accept-ranges: bytes"));
        let response=clip_request(addr,"GET",&path,&seek).await;
        assert_eq!(response.split_whitespace().nth(1),Some("206"));
        let (headers,body)=response.split_once("\r\n\r\n").unwrap();
        assert!(headers.to_ascii_lowercase().contains("content-range: bytes 4-7/"));
        assert!(headers.to_ascii_lowercase().contains("private, no-store"));
        assert_eq!(body,"ftyp");
        println!("Archive route checks passed; {count} total clips, {} returned.",rows.len());
        if let Some(web)=std::env::var_os("WD_BROWSER_ARCHIVE_FIXTURE") {
            let result=tokio::task::spawn_blocking(move || {
                #[cfg(windows)]
                use std::os::windows::process::CommandExt;
                let mut node=std::process::Command::new("node");
                #[cfg(windows)]
                node.creation_flags(0x08000000);
                node.current_dir(web).arg("playback-real.mjs")
                    .env("WD_BROWSER_ARCHIVE_PORT",addr.port().to_string())
                    .env("WD_BROWSER_ARCHIVE_SESSION",token)
                    .output().unwrap()
            }).await.unwrap();
            println!("{}",String::from_utf8_lossy(&result.stdout));
            assert!(result.status.success(),"browser test failed: {}",String::from_utf8_lossy(&result.stderr));
        }
        serve.abort();
        std::fs::remove_file(root.join("data/zte-native.json")).unwrap();
        std::fs::remove_dir(root.join("data")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[tokio::test]
    async fn proxy_http_lifecycle_isolated() {
        use tokio::io::{AsyncReadExt,AsyncWriteExt};
        let root=std::env::temp_dir().join(format!("wd-proxy-http-{}",random_token()));
        std::fs::create_dir(&root).unwrap();
        let marker=root.join("proxy.supervisor");
        std::fs::write(&marker,now().to_string()).unwrap();
        let service=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port=service.local_addr().unwrap().port();
        let fixture_root=root.clone();
        let node_fixture=std::env::var_os("WD_PROXY_NODE_FIXTURE");
        struct TestChild(std::process::Child);
        impl Drop for TestChild {
            fn drop(&mut self){ let _=self.0.kill(); let _=self.0.wait(); }
        }
        let mut external=node_fixture.map(|fixture|{
            #[cfg(windows)]
            use std::os::windows::process::CommandExt;
            let mut node=std::process::Command::new("node");
            #[cfg(windows)]
            node.creation_flags(0x08000000);
            TestChild(node.arg(fixture).arg(&root).arg(port.to_string()).spawn().unwrap())
        });
        let worker=if external.is_some(){drop(service);None}else{Some(tokio::spawn(async move {
            let mut server=Some(service);
            let mut restart=None;
            let mut start_after=0;
            loop{
                let generation=std::fs::read_to_string(fixture_root.join("proxy.restart")).ok();
                if generation!=restart{
                    restart=generation;
                    server=None;
                    start_after=now()+900;
                }
                if fixture_root.join("proxy.paused").exists(){server=None;}
                else if server.is_none()&&now()>=start_after{server=tokio::net::TcpListener::bind(("127.0.0.1",port)).await.ok();}
                if let Some(listener)=&server{
                    if let Ok(Ok((mut sock,_)))=tokio::time::timeout(Duration::from_millis(60),listener.accept()).await{
                        tokio::spawn(async move{
                            let mut bytes=[0;512];
                            let _=sock.read(&mut bytes).await;
                            let _=sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                        });
                    }
                }else{tokio::time::sleep(Duration::from_millis(60)).await;}
            }
        }))};
        if external.is_some(){
            tokio::time::timeout(Duration::from_secs(5),async{
                while tokio::net::TcpStream::connect(("127.0.0.1",port)).await.is_err(){tokio::time::sleep(Duration::from_millis(60)).await;}
            }).await.unwrap();
        }
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr=listener.local_addr().unwrap();
        let scope=network::Scope{port:addr.port(),private:false};
        let session=random_token();
        let form=random_token();
        let app=Arc::new(App{
            scope,root:root.clone(),assets:root.clone(),page:String::new(),auth:None,flutter_home:false,passwordless:true,
            sessions:Mutex::new(SessionCache::from_expirations(HashMap::from([(session.clone(),Instant::now()+Duration::from_secs(60))]))),
            limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
            snapshot:RwLock::new(json!({"at":now(),"services":[{"id":"codex-proxy","name":"Codex Proxy","status":"healthy"}]})),
            ops:Arc::new(operations::Queue::for_proxy_fixture(root.clone(),port)),
            devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default(),
        });
        let queue=app.ops.clone();
        let web=tokio::spawn(async move{
            axum::serve(listener,router(app,scope,None).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
        });
        async fn post(addr:SocketAddr,session:Option<&str>,form:&str,action:&str,site:&str)->u16{
            let body=format!("action={action}&form_token={form}");
            let cookie=session.map(|s|format!("Cookie: __Host-wd-rust={s}; __Host-wd-rust-form={form}\r\n")).unwrap_or_default();
            let req=format!("POST /api/services/codex-proxy/action HTTP/1.0\r\nHost: {addr}\r\nSec-Fetch-Site: {site}\r\n{cookie}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            let mut connection=tokio::net::TcpStream::connect(addr).await.unwrap();
            connection.write_all(req.as_bytes()).await.unwrap();
            let mut response=String::new();
            tokio::time::timeout(Duration::from_secs(8),connection.read_to_string(&mut response)).await.unwrap().unwrap();
            response.split_whitespace().nth(1).unwrap().parse().unwrap()
        }
        async fn done(queue:&operations::Queue){
            tokio::time::timeout(Duration::from_secs(5),async{
                loop{
                    match queue.current().await["state"].as_str(){
                        Some("done")=>break,
                        Some("error")=>panic!("proxy did not verify"),
                        _=>tokio::time::sleep(Duration::from_millis(80)).await,
                    }
                }
            }).await.unwrap();
        }
        assert_eq!(post(addr,None,&form,"stop","same-origin").await,401);
        assert_eq!(post(addr,Some(&session),&form,"stop","cross-site").await,403);
        assert_eq!(post(addr,Some(&session),&form,"start","same-origin").await,409);
        for (action,state) in [("stop",codex_proxy_intent::State::Stopped),("start",codex_proxy_intent::State::Running),("restart",codex_proxy_intent::State::Running)]{
            assert_eq!(post(addr,Some(&session),&form,action,"same-origin").await,202,"{action}");
            done(&queue).await;
            assert_eq!(queue.proxy_state(&root).await,state);
        }
        web.abort();if let Some(worker)=worker{worker.abort();}
        if let Some(child)=external.as_mut(){
            std::fs::write(root.join("fixture.exit"),b"exit").unwrap();
            assert!(child.0.wait().unwrap().success());
            std::fs::remove_file(root.join("fixture.exit")).unwrap();
        }
        for file in ["proxy.supervisor","proxy.restart"]{std::fs::remove_file(root.join(file)).unwrap();}
        if node_fixture_cleanup(&root) {std::fs::remove_file(root.join("proxy.restarted")).unwrap();}
        fn node_fixture_cleanup(root:&std::path::Path)->bool {root.join("proxy.restarted").is_file()}
        std::fs::remove_dir(root).unwrap();
    }

    use super::*;
    #[tokio::test]
    async fn flip2_lifecycle_runs_through_console_endpoint(){
        use tokio::io::{AsyncReadExt,AsyncWriteExt};
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr=listener.local_addr().unwrap();
        let scope=network::Scope{port:addr.port(),private:false};
        let session=random_token();
        let form=random_token();
        let db=wd_messaging_rust::Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let messaging=wd_messaging_rust::routes::Adapter::new(db,Arc::new(|ip,_|ip.is_loopback()),Arc::new(|_,_|Box::pin(async{false})));
        let root=std::env::temp_dir();
        let app=Arc::new(App{
            scope,root:root.clone(),assets:root,page:String::new(),auth:None,flutter_home:false,passwordless:true,
            sessions:Mutex::new(SessionCache::from_expirations(HashMap::from([(session.clone(),Instant::now()+Duration::from_secs(60))]))),
            limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
            snapshot:RwLock::new(json!({"at":now(),"services":[{"id":"receiver","status":"unknown"}]})),
            ops:Arc::new(operations::Queue::new(true)),
            devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default(),
        });
        let api=router_with_receiver_control(app,scope,Some(messaging.clone()),true);
        let web=tokio::spawn(async move{
            axum::serve(listener,api.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
        });
        async fn req(addr:SocketAddr,session:Option<&str>,form:&str,action:Option<&str>,site:&str)->(u16,String){
            let body=action.map(|a|format!("action={a}&form_token={form}")).unwrap_or_default();
            let cookie=session.map(|s|format!("Cookie: __Host-wd-rust={s}; __Host-wd-rust-form={form}\r\n")).unwrap_or_default();
            let endpoint=if action.is_some(){"POST /api/services/receiver/action"}else{"GET /api/status"};
            let wire=format!("{endpoint} HTTP/1.0\r\nHost: {addr}\r\nSec-Fetch-Site: {site}\r\n{cookie}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            let mut sock=tokio::net::TcpStream::connect(addr).await.unwrap();
            sock.write_all(wire.as_bytes()).await.unwrap();
            let mut reply=String::new();
            tokio::time::timeout(Duration::from_secs(5),sock.read_to_string(&mut reply)).await.unwrap().unwrap();
            (reply.split_whitespace().nth(1).unwrap().parse().unwrap(),reply.split_once("\r\n\r\n").unwrap().1.to_owned())
        }
        assert_eq!(req(addr,None,&form,Some("stop"),"same-origin").await.0,401);
        assert_eq!(req(addr,Some(&session),&form,Some("stop"),"cross-site").await.0,403);
        assert_eq!(req(addr,Some(&session),&form,Some("start"),"same-origin").await.0,409);
        for (action,state,paused) in [("stop","stopped",true),("start","healthy",false),("restart","healthy",false)] {
            assert_eq!(req(addr,Some(&session),&form,Some(action),"same-origin").await.0,202);
            tokio::time::timeout(Duration::from_secs(5),async{
                loop {
                    let (code,body)=req(addr,Some(&session),&form,None,"same-origin").await;
                    assert_eq!(code,200);
                    let snap:Value=serde_json::from_str(&body).unwrap();
                    assert!(snap["controls"].as_array().unwrap().contains(&json!("receiver")));
                    match snap["operation"]["state"].as_str(){
                        Some("done")=>{assert_eq!(snap["services"][0]["status"],state);break;}
                        Some("error")=>panic!("transfer did not settle"),
                        _=>tokio::time::sleep(Duration::from_millis(30)).await,
                    }
                }
            }).await.unwrap();
            assert_eq!(messaging.transfer_paused().await,paused);
        }
        web.abort();
    }

    #[test]fn tokens_are_scoped(){let t=random_token();assert!(token_valid(&t));assert!(cookie("__Host-wd-rust",&t,1).contains("Secure; HttpOnly; SameSite=Strict"));assert!(!token_valid("known")); }
    #[test]fn rejects_paths(){assert!(asset_mime("FlipTools-B4oPFl7z.js").is_some());for p in ["../escape.js","a/../x.css","a..x.js","a\\x.js","home.html"]{assert!(asset_mime(p).is_none());}}
    #[test]fn modern_message_status_distinguishes_readiness(){
        assert_eq!(message_receiver_status(Some(true))["status"],"healthy");
        assert_eq!(message_receiver_status(Some(false))["status"],"degraded");
        assert_eq!(message_receiver_status(None)["status"],"unknown");
        assert_eq!(message_receiver_status(Some(true))["id"],"receiver");
    }
    #[test]fn self_owned_catalog_rejects_old_registry_without_dropping_owned(){
       let c:Catalog=serde_json::from_value(json!({"services":[{"id":"receiver","name":"Receiver"},{"id":"ssh","name":"SSH"},{"id":"tailscale","name":"Tailscale"},{"id":"easytier","name":"EasyTier"},{"id":"piulink","name":"PiuLink"},{"id":"unregistered","name":"Other","port":12345}]})).unwrap();assert!(!validate(&c));
       let clean=normalize_catalog(c).unwrap();assert_eq!(clean.services.len(),1);assert_eq!(clean.services[0].id,"receiver");
       assert!(owned_history_id("webdav"));assert!(!owned_history_id("ssh"));assert!(!owned_history_id("unregistered"));
    }
    #[test]fn rejects_cyclic_config(){let c:Catalog=serde_json::from_value(json!({"services":[{"id":"one","name":"one","parentId":"two","port":1234},{"id":"two","name":"two","parentId":"one","port":1235}]})).unwrap();assert!(!validate(&c));}
    #[test]fn rejects_wrong_host_and_origin(){let mut h=HeaderMap::new();h.insert(header::HOST,axum::http::HeaderValue::from_static("127.0.0.1:29446"));
        assert!(host_allowed(&h));h.insert(header::ORIGIN,axum::http::HeaderValue::from_static("null"));assert!(!same_origin(&h));h.insert("sec-fetch-site",axum::http::HeaderValue::from_static("same-origin"));assert!(same_origin(&h));h.insert("sec-fetch-site",axum::http::HeaderValue::from_static("cross-site"));assert!(!same_origin(&h));h.insert(header::HOST,axum::http::HeaderValue::from_static("example.com:29446"));assert!(!host_allowed(&h));}
}

#[cfg(any(test,feature="dav-fixture"))]
mod dav_transport;

#[cfg(any(test,feature="dav-fixture"))]
mod dav_workers;


fn dav_fixture_routes()->Router<Shared>{
 let router=Router::new();
 #[cfg(feature="dav-fixture")]
 let router=router.route("/api/webdav/mounts/{id}/contents",get(dav_mounts::contents)).route("/api/webdav/mounts/{id}/download",get(dav_mounts::download));
 router
}

