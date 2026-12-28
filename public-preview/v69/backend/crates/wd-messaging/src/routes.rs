#[path="direct.rs"] pub mod direct;
#[path="clipboard_sync.rs"] mod clipboard_sync;
use axum::{
    Router, body::{Body,to_bytes}, extract::{ConnectInfo,State}, http::{HeaderMap,HeaderValue,Method,Request,StatusCode,header},
    response::{IntoResponse,Response}, routing::any, Json
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD,Engine};
use serde::Deserialize;
use serde_json::json;
use std::{collections::{BTreeSet,HashMap},future::Future,net::{IpAddr,SocketAddr},pin::Pin,sync::{Arc,Mutex},time::{Instant,SystemTime,UNIX_EPOCH}};
use tokio::sync::{Semaphore,RwLock,OwnedRwLockReadGuard};
use crate::{Store,Error,Input,FileInput,MAX_FILE,READ,MESSAGE,NOTICE,FILTER,FILE_READ,FILE_WRITE};

type PeerHost=Arc<dyn Fn(IpAddr,&HeaderMap)->bool+Send+Sync>;
type Credentials=Arc<dyn Fn(String,String)->Pin<Box<dyn Future<Output=Result<bool,StatusCode>>+Send>>+Send+Sync>;
type MobileDevice=Arc<dyn Fn(&str)->bool+Send+Sync>;
type MobilePeer=Arc<dyn Fn(IpAddr,String)->Pin<Box<dyn Future<Output=bool>+Send>>+Send+Sync>;
type ParallelPeer=Arc<dyn Fn(IpAddr,String,String)->Pin<Box<dyn Future<Output=Option<String>>+Send>>+Send+Sync>;
// Production requests always pass Some(socket peer); None is admin list presentation only.
type ParallelActive=Arc<dyn Fn(Option<IpAddr>,&str,&str)->bool+Send+Sync>;
type Admin=Arc<dyn Fn(HeaderMap,bool)->Pin<Box<dyn Future<Output=bool>+Send>>+Send+Sync>;

#[derive(Clone)]
pub struct Adapter {
    clipboard_sync:Option<Arc<clipboard_sync::Registry>>,
    direct:Option<Arc<direct::Broker>>,
    changes:tokio::sync::watch::Sender<()>, waits:Arc<Semaphore>,
    db:Arc<Mutex<Store>>, network:PeerHost, browser:Admin,
    transfer_paused:Arc<RwLock<bool>>,
    durable_transfer:bool,
    throttle:Arc<Mutex<(Instant,HashMap<Lane,u16>)>>, slots:Arc<Semaphore>, credentials:Option<Credentials>, manual_pairing:bool, mobile_peer:Option<MobilePeer>, mobile_device:Option<MobileDevice>, parallel:Option<(ParallelPeer,ParallelActive)>, auto_clipboard:Option<Arc<crate::auto_clipboard::AutoClipboard>>,
}
#[derive(Copy,Clone,Eq,PartialEq,Hash)]
enum Lane { Pair, App, Admin, Peer(IpAddr,bool) }

impl Adapter {
    /// network: existing peer+Host/authority scope, never forwarded IP/Host.
    /// browser: existing authenticated session; on mutations additionally verify
    /// existing csrf(headers, unique X-WD-CSRF value). No CORS layer may wrap this router.
    pub fn new(store:Store,network:PeerHost,browser:Admin)->Self {
        Self{clipboard_sync:None,direct:None,changes:tokio::sync::watch::channel(()).0, waits:Arc::new(Semaphore::new(12)),db:Arc::new(Mutex::new(store)),transfer_paused:Arc::new(RwLock::new(false)),durable_transfer:false,network,browser,throttle:Arc::new(Mutex::new((Instant::now(),HashMap::new()))),slots:Arc::new(Semaphore::new(4)),credentials:None,manual_pairing:true,mobile_peer:None,mobile_device:None,parallel:None,auto_clipboard:None}
    }
    /// Read only schema readiness; do not read any message or device record.
    pub async fn console_storage_ready(&self)->Option<bool>{
        let db=self.db.clone();
        tokio::time::timeout(std::time::Duration::from_millis(550),tokio::task::spawn_blocking(move||{
            use std::sync::TryLockError;
            match db.try_lock(){
                Ok(db)=>Some(db.0.prepare("SELECT seq FROM wd_events LIMIT 0").is_ok()),
                Err(TryLockError::WouldBlock)=>None,
                Err(TryLockError::Poisoned(_))=>Some(false),
            }
        })).await.ok()?.ok().flatten()
    }
    /// Wait for already admitted operations before changing transfer availability.
    /// This does not modify stored data, credentials, or Windows banner preferences.
    pub async fn transfer_paused(&self)->bool{*self.transfer_paused.read().await}
    pub fn with_durable_transfer_state(mut self)->crate::Result<Self>{
        let paused={
            let db=self.db.lock().map_err(|_|Error::Storage)?;
            db.0.execute_batch("CREATE TABLE IF NOT EXISTS wd_transfer_intent(
                singleton INTEGER PRIMARY KEY CHECK(singleton=1),paused INTEGER NOT NULL CHECK(paused IN (0,1)));
                INSERT OR IGNORE INTO wd_transfer_intent(singleton,paused) VALUES(1,0);")?;
            db.0.query_row("SELECT paused FROM wd_transfer_intent WHERE singleton=1",[],|row|row.get::<_,bool>(0))?
        };
        self.transfer_paused=Arc::new(RwLock::new(paused));
        self.durable_transfer=true;
        Ok(self)
    }
    pub async fn set_transfer_paused(&self,paused:bool)->Result<(),StatusCode>{
        let mut guard=tokio::time::timeout(std::time::Duration::from_secs(25),self.transfer_paused.clone().write_owned())
            .await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let result=if self.durable_transfer{
            let db=self.db.clone();
            tokio::task::spawn_blocking(move||{
                let db=db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
                if db.0.execute("UPDATE wd_transfer_intent SET paused=?1 WHERE singleton=1",[paused])
                    .map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?!=1{return Err(StatusCode::SERVICE_UNAVAILABLE)}
                *guard=paused;
                Ok(())
            }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
        }else{*guard=paused;Ok(())};
        if result.is_ok(){self.changes.send_replace(());} result
    }
    /// Drain in-flight requests for a restart without persisting a temporary stop.
    pub async fn restart_transfer(&self)->Result<(),StatusCode>{
        let guard=tokio::time::timeout(std::time::Duration::from_secs(25),self.transfer_paused.write())
            .await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        if *guard{return Err(StatusCode::CONFLICT)}
        Ok(())
    }
    async fn admit_transfer(&self,path:&str,method:&Method)
        ->Result<Option<OwnedRwLockReadGuard<bool>>,StatusCode>{
        if !is_transfer(path,method){return Ok(None)}
        let guard=self.transfer_paused.clone().try_read_owned().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        if *guard {return Err(StatusCode::SERVICE_UNAVAILABLE)}
        Ok(Some(guard))
    }
    pub fn without_manual_pairing(mut self)->Self{self.manual_pairing=false;self}
    pub fn with_credentials(mut self,credentials:Credentials)->Self{self.credentials=Some(credentials);self}
    pub fn with_mobile_peer(mut self, verifier:MobilePeer, enrolled:MobileDevice)->Self{
        self.mobile_peer=Some(verifier);self.mobile_device=Some(enrolled);self
    }
    pub fn with_parallel_phone(mut self,verify:ParallelPeer,active:ParallelActive)->Self{
        self.parallel=Some((verify,active));self
    }
    fn verify_parallel_grant(db:&Store,ip:IpAddr,id:&str,active:Option<&ParallelActive>)->Result<bool,StatusCode>{
        let digest=Store::parallel_installation(&db.0,id).map_err(status)?;
        match digest {
            Some(digest) if active.is_some_and(|a|a(Some(ip),id,&digest)) => Ok(true),
            Some(_) => Err(StatusCode::FORBIDDEN),
            None => Ok(false),
        }
    }
    pub async fn verify_mobile_console(&self,peer:IpAddr,h:&HeaderMap)->Result<(),StatusCode>{
        if !native(h) || !(self.network)(peer,h){return Err(StatusCode::FORBIDDEN)}
        self.reserve(peer,Lane::Pair)?;
        let verify=self.mobile_device.as_ref().ok_or(StatusCode::NOT_FOUND)?;
        let token=bearer(h).ok_or(StatusCode::UNAUTHORIZED)?;
        let db=self.db.clone();
        let t=now()?;
        let active=self.parallel.as_ref().map(|p|p.1.clone());
        let (id,parallel)=tokio::task::spawn_blocking(move||{
            let db=db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
            let id=Store::who(&db.0,&token,crate::ALL,t).map_err(status)?;
            let parallel=Self::verify_parallel_grant(&db,peer,&id,active.as_ref())?;
            Ok::<_,StatusCode>((id,parallel))
        }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)??;
        if !parallel&&!verify(&id){return Err(StatusCode::FORBIDDEN)}
        Ok(())
    }
    pub fn with_auto_clipboard(mut self,device:String,secret:&str,host:String)->Self{
        self.auto_clipboard=crate::auto_clipboard::AutoClipboard::new(device,secret,host).map(Arc::new);
        self
    }
    pub fn router(self)->Router {
        // The wildcard only claims the v1 namespace. Unknown method/path is rejected inside.
        Router::new().route("/api/wd/v1/{*path}",any(dispatch)).with_state(self)
    }
    fn reserve(&self,ip:IpAddr,lane:Lane)->Result<(),StatusCode> {
        let mut budget=self.throttle.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        if budget.0.elapsed().as_secs()>=60 {*budget=(Instant::now(),HashMap::new())}
        let peer=Lane::Peer(ip,lane==Lane::Pair);
        let (total,local)=match lane {Lane::Pair=>(32,8),Lane::App=>(900,360),_=>(600,360)};
        if budget.1.get(&lane).copied().unwrap_or(0)>=total || budget.1.get(&peer).copied().unwrap_or(0)>=local ||
            (budget.1.len()>=1024 && !budget.1.contains_key(&peer)) {return Err(StatusCode::TOO_MANY_REQUESTS)}
        *budget.1.entry(lane).or_default()+=1;
        *budget.1.entry(peer).or_default()+=1;
        Ok(())
    }
}
fn is_transfer(path:&str,method:&Method)->bool{
    match (method,path.split('/').collect::<Vec<_>>().as_slice()){
        (&Method::GET|&Method::POST,["device","events"|"clipboard"|"clipboard-content"] |
            ["local","clipboard-content"] | ["admin","devices",_,"clipboard"|"clipboard-content"])=>true,
        (&Method::POST,["device","files"]|["admin","devices",_,"events"|"files"])=>true,
        (&Method::GET,["device","files",_])=>true,
        _=>false
    }
}
fn one<'a>(h:&'a HeaderMap,name:&str)->Option<&'a str> {
    let mut values=h.get_all(name).iter();
    let s=values.next()?.to_str().ok()?;
    if values.next().is_some(){None}else{Some(s)}
}
fn browser_origin(h:&HeaderMap)->bool {
    if h.contains_key("sec-fetch-site") && !matches!(one(h,"sec-fetch-site"),Some("same-origin"|"none")) {return false}
    !h.contains_key("origin") || one(h,"origin").zip(one(h,"host")).is_some_and(|(origin,host)|origin==format!("https://{host}"))
}
fn native(h:&HeaderMap)->bool {
    !["origin","cookie","sec-fetch-site","access-control-request-method"].iter().any(|k|h.contains_key(*k))
}
fn bearer(h:&HeaderMap)->Option<String> {
    let s=one(h,"authorization")?.strip_prefix("Bearer ")?;
    (s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit())).then(||s.into())
}
fn now()->Result<i64,StatusCode>{
    SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?.as_secs().try_into().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)
}
fn safe(mut response:Response)->Response {
    let h=response.headers_mut();
    h.insert(header::CACHE_CONTROL,HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options",HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy",HeaderValue::from_static("no-referrer"));
    h.insert("content-security-policy",HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; sandbox"));
    response
}
fn status(e:Error)->StatusCode{
    match e {
        Error::Unauthorized=>StatusCode::UNAUTHORIZED, Error::Forbidden=>StatusCode::FORBIDDEN,
        Error::Invalid=>StatusCode::BAD_REQUEST, Error::Conflict|Error::Stale=>StatusCode::CONFLICT,
        Error::Full=>StatusCode::INSUFFICIENT_STORAGE, Error::Storage=>StatusCode::SERVICE_UNAVAILABLE,
        Error::NotFound=>StatusCode::NOT_FOUND,
    }
}
fn generic(s:StatusCode)->Response {
    let mut r=(s,Json(json!({"error":s.as_u16()}))).into_response();
    if s==StatusCode::TOO_MANY_REQUESTS {r.headers_mut().insert("retry-after",HeaderValue::from_static("60"));}
    r
}
async fn data(req:Request<Body>,max:usize,content:&str)->Result<axum::body::Bytes,StatusCode>{
    let ct=one(req.headers(),"content-type").ok_or(StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
    if !ct.split(';').next().is_some_and(|v|v.trim().eq_ignore_ascii_case(content)) {return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
    if req.headers().contains_key("content-encoding") {return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
    to_bytes(req.into_body(),max).await.map_err(|_|StatusCode::PAYLOAD_TOO_LARGE)
}
async fn parse<T:serde::de::DeserializeOwned>(req:Request<Body>,max:usize)->Result<T,StatusCode>{
    serde_json::from_slice(&data(req,max,"application/json").await?).map_err(|_|StatusCode::BAD_REQUEST)
}
fn encode(mut r:Response)->Response {
    r.headers_mut().insert(header::CONTENT_TYPE,HeaderValue::from_static("application/octet-stream"));
    r.headers_mut().insert(header::CONTENT_DISPOSITION,HeaderValue::from_static("attachment; filename=\"wd-download.bin\""));
    r
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {invite:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceLogin {username:String,password:String,device:Option<String>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceConnect {device:String, #[serde(rename="enrollmentProof")] enrollment_proof:Option<String>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Invite {device:Option<String>,scopes:Vec<String>,ttl_seconds:i64}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyEdit {rev:i64,hidden:BTreeSet<String>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipboardInput {text:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct DeviceEvent { id:String,kind:crate::Kind,body:String,app:Option<String>,title:Option<String>,published_at:Option<i64>,notification_type:Option<String>,capture:Option<crate::capture::Capture> }
enum Op {
    DevicePost(String,DeviceEvent),
    Clipboard(Option<String>,Option<String>,Option<String>),
    Pair(Pair), Login(String,Option<String>), Invite(Invite), Revoke(String),
    Devices, Read(Option<String>,i64,u16,Option<Option<bool>>), Post(Option<String>,Option<String>,Input),
    Policy(Option<String>), Edit(Option<String>,PolicyEdit),
    Upload(Option<String>,Option<String>,FileInput,axum::body::Bytes),
    Download(Option<String>,String)
}
fn page(s:Option<&str>)->Result<(i64,u16),StatusCode> {
    let (mut after,mut limit)=(None,None);
    for item in s.unwrap_or("").split('&').filter(|x|!x.is_empty()) {
        let (key,v)=item.split_once('=').ok_or(StatusCode::BAD_REQUEST)?;
        match key {"after" if after.is_none()=>after=v.parse::<i64>().ok().filter(|v|*v>=0),
            "limit" if limit.is_none()=>limit=v.parse::<u16>().ok().filter(|v|(1..=100).contains(v)),
            _=>return Err(StatusCode::BAD_REQUEST)}
        if (key=="after"&&after.is_none()) || (key=="limit"&&limit.is_none()){return Err(StatusCode::BAD_REQUEST)}
    }
    Ok((after.unwrap_or(0),limit.unwrap_or(50)))
}
fn history_query(auth:Option<String>,query:&str)->Result<Op,StatusCode>{
    let mut before=None;
    let mut size=None;
    let mut notices=None;
    for part in query.split('&'){
        let (key,value)=part.split_once('=').ok_or(StatusCode::BAD_REQUEST)?;
        match key {
            "before" if before.is_none()=>before=Some(value.parse::<i64>().ok().filter(|n|*n>=0).ok_or(StatusCode::BAD_REQUEST)?),
            "limit" if size.is_none()=>size=Some(value.parse::<u16>().ok().filter(|n|(1..=100).contains(n)).ok_or(StatusCode::BAD_REQUEST)?),
            "view" if notices.is_none()=>notices=Some(match value {"notices"=>true,"chat"=>false,_=>return Err(StatusCode::BAD_REQUEST)}),
            _=>return Err(StatusCode::BAD_REQUEST)
        }
    }
    Ok(Op::Read(auth,before.ok_or(StatusCode::BAD_REQUEST)?,size.unwrap_or(50),Some(notices)))
}
fn logical_device(s:&str)->bool { s.len()==32 && s.bytes().all(|b|b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) }
fn scopes(incoming:&[String])->Result<i64,Error>{
    if !(1..=6).contains(&incoming.len()) {return Err(Error::Invalid)}
    let mut scopes=0;
    for name in incoming {
        let scope=match name.as_str(){"events:read"=>READ,"message:write"=>MESSAGE,"notification:write"=>NOTICE,"filter:write"=>FILTER,"file:read"=>FILE_READ,"file:write"=>FILE_WRITE,_=>return Err(Error::Invalid)};
        if scopes&scope!=0 {return Err(Error::Invalid)}
        scopes|=scope;
    }
    Ok(scopes)
}
fn wire_scopes(scopes:i64)->Vec<&'static str>{
    [(READ,"events:read"),(MESSAGE,"message:write"),(NOTICE,"notification:write"),(FILTER,"filter:write"),(FILE_READ,"file:read"),(FILE_WRITE,"file:write")]
      .into_iter().filter_map(|(bit,name)|(scopes&bit!=0).then_some(name)).collect()
}
fn run(db:&mut Store,op:Op,now:i64,phone_label:Option<&MobileDevice>,parallel:Option<&ParallelActive>)->Result<Response,Error>{
    Ok(match op {
      Op::Clipboard(token,peer,text)=>{
        let sent=text.is_some();
        let clip=db.clipboard(token.as_deref(),peer.as_deref(),text,now)?;
        if sent{StatusCode::NO_CONTENT.into_response()}else{Json(json!({"clipboard":clip})).into_response()}
      }
      Op::Login(id,parallel)=>{let r=db.login_installation(&id,parallel.as_deref(),now)?;Json(json!({"token":r.token,"device":r.device,"scopes":wire_scopes(r.scopes),"expiresAt":r.expires_at})).into_response()}
      Op::Pair(p)=>{ let r=db.pair(&p.invite,now)?; Json(json!({"token":r.token,"device":r.device,"scopes":wire_scopes(r.scopes),"expiresAt":r.expires_at})).into_response() }
      Op::Invite(i)=>{
        let device=match i.device { Some(id)=>id, None=>crate::random()?[..32].to_string() };
        if !logical_device(&device) {return Err(Error::Invalid)}
        let invite=db.invite(&device,scopes(&i.scopes)?,i.ttl_seconds,now)?;
        (StatusCode::CREATED,Json(json!({"invite":invite,"device":device,"expiresAt":now.saturating_add(300)}))).into_response()
      }
      Op::Revoke(id)=>{db.revoke(&id)?;StatusCode::NO_CONTENT.into_response()}
      Op::Devices=>{
        let devices=db.devices(now)?.into_iter().map(|(id,status,expires_at)| {
          let mut out=json!({"id":id,"status":status,"expiresAt":expires_at});
          let pinned=Store::parallel_installation(&db.0,&id)?;
          if phone_label.is_some_and(|is_phone|is_phone(&id)) { out["label"]=json!("MIX Flip 2"); }
          if let Some(digest)=pinned {
              out["label"]=json!("MIX Flip 2 (React Native)");
              if status=="paired"&&!parallel.is_some_and(|p|p(None,&id,&digest)){out["status"]=json!("blocked");}
          }
          Ok(out)
        }).collect::<Result<Vec<_>,Error>>()?;
        Json(json!({"devices":devices})).into_response()
      }
      Op::Read(auth,after,n,history)=>{
        let admin=auth.is_none();
        let (events,older)=match (auth,history) {
            (ref token,Some(view))=>db.older_page(token.as_deref(),now,after,n,view)?,
            (None,None)=>(db.read_big(after,n)?,false),
            (Some(t),None)=>(db.read_device(&t,after,n,now)?,false),
        };
        let next=events.last().map_or(after,|v|v.seq);
        let mut page=json!({"events":events,"nextAfter":next});
        if history.is_some(){page["hasOlder"]=json!(older);}
        if admin {
            let mut stmt=db.0.prepare_cached("SELECT title,published,category FROM wd_notice_meta WHERE seq=?1")?;
            for (e,v) in events.iter().zip(page["events"].as_array_mut().unwrap()){
                if e.input.kind!=crate::Kind::Notification{continue}
                let mut rows=stmt.query([e.seq])?;
                crate::capture::enrich(&db.0,e,v)?;
                if let Some(row)=rows.next()?{
                    v["title"]=json!(row.get::<_,String>(0)?);
                    v["publishedAt"]=json!(row.get::<_,i64>(1)?);
                    v["notificationType"]=json!(row.get::<_,String>(2)?);
                }
            }
        }
        Json(page).into_response()
      }
      Op::DevicePost(t,i)=>{
        let meta=match(i.title,i.published_at,i.notification_type){
           (None,None,None)=>None,(Some(title),Some(at),Some(category))=>Some((title,at,category)),_=>return Err(Error::Invalid)
        };
        let input=Input{id:i.id,kind:i.kind,app:i.app,body:i.body};
        Json(db.post_with_meta(&t,&input,now,meta,i.capture)?).into_response()
      }
      Op::Post(Some(t),_,i)=>Json(db.post_device(&t,&i,now)?).into_response(),
      Op::Post(None,Some(id),i)=>Json(db.post_big(&id,&i,now)?).into_response(),
      Op::Policy(Some(t))=>Json(db.policy_device(&t,now)?).into_response(),
      Op::Policy(None)=>Json(db.policy_big()?).into_response(),
      Op::Edit(Some(t),p)=>Json(db.update_device(&t,p.rev,p.hidden,now)?).into_response(),
      Op::Edit(None,p)=>Json(db.update_big(p.rev,p.hidden)?).into_response(),
      Op::Upload(Some(t),_,f,b)=>Json(db.file_device(&t,&f,&b,now)?).into_response(),
      Op::Upload(None,Some(id),f,b)=>Json(db.file_big(&id,&f,&b,now)?).into_response(),
      Op::Download(auth,id)=>{
        let (_,bytes)=if let Some(t)=auth {db.download_device(&t,&id,now)?}else{db.download_big(&id)?};
        encode(Body::from(bytes).into_response())
      }
      _=>return Err(Error::Invalid)
    })
}
async fn dispatch(State(a):State<Adapter>,req:Request<Body>)->Response {
    let notify=(req.method()!=Method::GET).then(||a.changes.clone());
    let response=safe(dispatch_inner(a,req).await.unwrap_or_else(generic));
    if response.status().is_success(){if let Some(tx)=notify{tx.send_replace(());}}
    response
}
async fn dispatch_inner(a:Adapter,req:Request<Body>)->Result<Response,StatusCode> {
    let ip=req.extensions().get::<ConnectInfo<SocketAddr>>().map(|v|v.0.ip()).ok_or(StatusCode::FORBIDDEN)?;
    if !(a.network)(ip,req.headers()){return Err(StatusCode::FORBIDDEN)}
    let path=req.uri().path().strip_prefix("/api/wd/v1/").ok_or(StatusCode::NOT_FOUND)?.to_owned();
    let method=req.method().clone();
    if path=="local/clipboard-content" || (path=="device/clipboard-content" && a.clipboard_sync.is_none()){
        return auto_clipboard_request(a,ip,path.starts_with("local/"),req).await
    }
    let lane=match path.split('/').next().unwrap_or_default() {
        "admin"=>Lane::Admin,"device"=>Lane::App,"pair"|"device-login"|"device-connect" if matches!(path.as_str(),"pair"|"device-login"|"device-connect")=>Lane::Pair,_=>return Err(StatusCode::NOT_FOUND)
    };
    a.reserve(ip,lane)?;
    let auth=match lane {
      Lane::Admin=>{
        let mutation=method!=Method::GET;
        if !browser_origin(req.headers())||req.headers().contains_key("authorization") ||
          (mutation && one(req.headers(),"x-wd-csrf").filter(|v|!v.is_empty()&&v.len()<=128).is_none()) {return Err(StatusCode::FORBIDDEN)}
        if !(a.browser)(req.headers().clone(),mutation).await {return Err(StatusCode::UNAUTHORIZED)}
        None
      }
      Lane::App=>{
        if !native(req.headers()){return Err(StatusCode::FORBIDDEN)}
        Some(bearer(req.headers()).ok_or(StatusCode::UNAUTHORIZED)?)
      }
      Lane::Pair=>{
        if !native(req.headers())||req.headers().contains_key("authorization"){return Err(StatusCode::FORBIDDEN)}
        None
      }
      _=>return Err(StatusCode::NOT_FOUND)
    };
    let permit=a.slots.clone().try_acquire_owned().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    if let Some(token)=auth.as_ref() {
        let token=token.clone();
        let db=a.db.clone();
        let t=now()?;
        let active=a.parallel.as_ref().map(|p|p.1.clone());
        let wanted=if method==Method::POST && path=="device/files" {FILE_WRITE} else {0};
        tokio::task::spawn_blocking(move||{
            let db=db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
            let id=Store::who(&db.0,&token,wanted,t).map_err(status)?;
            Adapter::verify_parallel_grant(&db,ip,&id,active.as_ref()).map(|_|())
        }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)??;
    }
    if let Some((peer,control))=clipboard_sync::route(&path) {
        return clipboard_sync::handle(&a,ip,auth,peer,control,req).await;
    }
    if matches!(path.as_str(),"device/direct"|"admin/direct"|"device/direct-key"|"device/direct-host") {
        return direct::handle(a,ip,auth,req).await;
    }
    if path=="device/wake" && method==Method::GET {
        let token=auth.ok_or(StatusCode::UNAUTHORIZED)?;
        let (after,_)=page(req.uri().query())?;
        let _wait=a.waits.clone().try_acquire_owned().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut changes=a.changes.subscribe();
        drop(permit);
        let pending=||{
            let a=&a;
            let db=a.db.clone();
            let token=token.clone();
            let active=a.parallel.as_ref().map(|p|p.1.clone());
            async move {
                let guard=a.admit_transfer("device/events",&Method::GET).await?;
                tokio::task::spawn_blocking(move||{
                    let _guard=guard;
                    let mut db=db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
                    let t=now()?;
                    let id=Store::who(&db.0,&token,READ,t).map_err(status)?;
                    Adapter::verify_parallel_grant(&db,ip,&id,active.as_ref())?;
                    Ok::<bool,StatusCode>(!db.read_device(&token,after,1,t).map_err(status)?.is_empty())
                }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
            }
        };
        let until=tokio::time::Instant::now()+std::time::Duration::from_secs(23);
        while !pending().await? {
            if tokio::time::timeout_at(until,changes.changed()).await.is_err(){
                return Ok(StatusCode::NO_CONTENT.into_response())
            }
        }
        return Ok(StatusCode::OK.into_response())
    }
    let transfer=a.admit_transfer(&path,&method).await?;
    // Hard deadline covers uploads without allowing half-open requests to retain slots indefinitely.
    let op=if path=="device-connect"{
        if method!=Method::POST{return Err(StatusCode::METHOD_NOT_ALLOWED)}
        let verify=a.mobile_peer.as_ref().ok_or(StatusCode::NOT_FOUND)?;
        let request:DeviceConnect=tokio::time::timeout(std::time::Duration::from_secs(8),parse(req,1024)).await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??;
        if !logical_device(&request.device){return Err(StatusCode::BAD_REQUEST)}
        let grant=if let Some(proof)=request.enrollment_proof {
            let (verify,_)=a.parallel.as_ref().ok_or(StatusCode::FORBIDDEN)?;
            Some(verify(ip,request.device.clone(),proof).await.ok_or(StatusCode::FORBIDDEN)?)
        }else{
            if !verify(ip,request.device.clone()).await{return Err(StatusCode::FORBIDDEN)}
            None
        };
        Op::Login(request.device,grant)
    }else if path=="device-login"{
        if method!=Method::POST{return Err(StatusCode::METHOD_NOT_ALLOWED)}
        let check=a.credentials.as_ref().ok_or(if a.manual_pairing{StatusCode::NOT_FOUND}else{StatusCode::GONE})?;
        let request:DeviceLogin=tokio::time::timeout(std::time::Duration::from_secs(8),parse(req,4096)).await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??;
        let id=match request.device{Some(x) if logical_device(&x)=>x,Some(_)=>return Err(StatusCode::BAD_REQUEST),None=>crate::random().map_err(status)?[..32].to_owned()};
        if request.username.is_empty()||request.username.len()>128||request.password.is_empty()||request.password.len()>128{return Err(StatusCode::UNAUTHORIZED)}
        if !(check)(request.username,request.password).await?{return Err(StatusCode::UNAUTHORIZED)}
        Op::Login(id,None)
    }else{
        if (!a.manual_pairing||a.credentials.is_some())&&matches!(path.as_str(),"admin/pairing"|"pair"){return Err(StatusCode::GONE)}
        tokio::time::timeout(body_deadline(&path,&method),decode_op(req,&path,method,auth)).await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??
    };
    let t=now()?;
    tokio::task::spawn_blocking(move||{
        let _permit=permit;
        let _transfer=transfer;
        let mut db=a.db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        run(&mut db,op,t,a.mobile_device.as_ref(),a.parallel.as_ref().map(|p|&p.1)).map_err(status)
    }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
}
async fn auto_clipboard_request(a:Adapter,ip:IpAddr,local:bool,req:Request<Body>)->Result<Response,StatusCode>{
    let bridge=a.auto_clipboard.clone().ok_or(StatusCode::NOT_FOUND)?;
    if !native(req.headers()){return Err(StatusCode::FORBIDDEN)}
    if !matches!(*req.method(),Method::GET|Method::POST){return Err(StatusCode::METHOD_NOT_ALLOWED)}
    let after=match req.uri().query(){
        None=>None,
        Some(value) if *req.method()==Method::GET=>{
            let id=value.strip_prefix("after=").ok_or(StatusCode::BAD_REQUEST)?;
            if id.len()!=64 || !id.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f')){return Err(StatusCode::BAD_REQUEST)}
            Some(id.to_owned())
        }
        _=>return Err(StatusCode::BAD_REQUEST),
    };
    if local && (!ip.is_loopback() || one(req.headers(),"host")!=Some(bridge.local_host())){
        return Err(StatusCode::FORBIDDEN)
    }
    a.reserve(ip,Lane::App)?;
    let token=bearer(req.headers()).ok_or(StatusCode::UNAUTHORIZED)?;
    let needed=if *req.method()==Method::POST {if local{READ}else{MESSAGE}} else if local{MESSAGE}else{READ};
    if local&&!bridge.local_token(&token){return Err(StatusCode::UNAUTHORIZED)}
    let authorize={
        let db=a.db.clone();let bridge=bridge.clone();
        move||{
            let db=db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
            let clock=now()?;
            if local {
                let enrolled=db.0.query_row("SELECT 1 FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & ?3)=?3",
                    rusqlite::params![bridge.device(),clock,needed],|r|r.get::<_,i64>(0));
                if !matches!(enrolled,Ok(1)){return Err(StatusCode::FORBIDDEN)}
            }else if Store::who(&db.0,&token,needed,clock).map_err(status)?!=bridge.device(){
                return Err(StatusCode::FORBIDDEN)
            }
            Ok::<_,StatusCode>(())
        }
    };
    let permit=a.slots.clone().try_acquire_owned().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    tokio::task::spawn_blocking(authorize).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)??;
    let clipboard_route=if local{"local/clipboard-content"}else{"device/clipboard-content"};
    let transfer=a.admit_transfer(clipboard_route,req.method()).await?;
    if *req.method()==Method::GET {
        let clip=bridge.receive(local,now()?).map_err(status)?.filter(|item|Some(item.id.as_str())!=after.as_deref());
        #[derive(serde::Serialize)]
        struct Reply<'a>{clipboard:Option<&'a crate::auto_clipboard::ClipboardContent>}
        return Ok(Json(Reply{clipboard:clip.as_deref()}).into_response())
    }
    let input:crate::auto_clipboard::ClipboardInput=tokio::time::timeout(
        std::time::Duration::from_secs(20),parse(req,crate::auto_clipboard::MAX_WIRE)).await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??;
    let clean=bridge.clone();
    let id=tokio::task::spawn_blocking(move|| {
        let _permit=permit;
        let _transfer=transfer;
        clean.send(local,input,now()?).map_err(status)
    }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)??;
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(crate::auto_clipboard::TTL as u64)).await;
        let _=bridge.purge(local,&id);
    });
    Ok(StatusCode::NO_CONTENT.into_response())
}
// Byte-body receive only: remain below the existing 25s transfer pause/drain
// wait; do not change authentication, transfer guard, storage, or other routes.
fn body_deadline(path:&str,method:&Method)->std::time::Duration{
    let file=*method==Method::POST && (path=="device/files" ||
        matches!(path.split('/').collect::<Vec<_>>().as_slice(),["admin","devices",id,"files"] if logical_device(id)));
    std::time::Duration::from_secs(if file{20}else{12})
}
async fn decode_op(req:Request<Body>,path:&str,method:Method,auth:Option<String>)->Result<Op,StatusCode>{
    let p=path.split('/').collect::<Vec<_>>();
    Ok(match (method,p.as_slice()) {
        (Method::POST,["pair"])=>Op::Pair(parse(req,1024).await?),
        (Method::POST,["admin","pairing"])=>Op::Invite(parse(req,4096).await?),
        (Method::GET,["admin","devices"]) if req.uri().query().is_none()=>Op::Devices,
        (Method::DELETE,["admin","devices",id]) if logical_device(id)=>Op::Revoke(id.to_string()),
        (Method::GET,["device","clipboard"]) if req.uri().query().is_none()=>Op::Clipboard(auth,None,None),
        (Method::POST,["device","clipboard"]) if req.uri().query().is_none()=>Op::Clipboard(auth,None,Some(parse::<ClipboardInput>(req,100_000).await?.text)),
        (Method::GET,["admin","devices",id,"clipboard"]) if logical_device(id) && req.uri().query().is_none()=>Op::Clipboard(None,Some(id.to_string()),None),
        (Method::POST,["admin","devices",id,"clipboard"]) if logical_device(id) && req.uri().query().is_none()=>Op::Clipboard(None,Some(id.to_string()),Some(parse::<ClipboardInput>(req,100_000).await?.text)),
        (Method::GET,["admin"|"device","events"]) if req.uri().query().is_some_and(|q|q.split('&').any(|p|p.starts_with("before=")))=>history_query(auth,req.uri().query().unwrap_or(""))?,
        (Method::GET,["admin"|"device","events"])=>{let (after,n)=page(req.uri().query())?;Op::Read(auth,after,n,None)}
        (Method::POST,["device","events"])=>Op::DevicePost(auth.ok_or(StatusCode::UNAUTHORIZED)?,parse(req,100_000).await?),
        (Method::POST,["admin","devices",id,"events"]) if logical_device(id)=>Op::Post(None,Some(id.to_string()),parse(req,100_000).await?),
        (Method::GET,["admin"|"device","display-policy"])=>Op::Policy(auth),
        (Method::PUT,["admin"|"device","display-policy"])=>Op::Edit(auth,parse(req,64*1024).await?),
        (Method::POST,["device","files"])=>{let (meta,body)=upload(req).await?;Op::Upload(auth,None,meta,body)}
        (Method::POST,["admin","devices",id,"files"]) if logical_device(id)=>{let (meta,body)=upload(req).await?;Op::Upload(None,Some(id.to_string()),meta,body)}
        (Method::GET,["admin"|"device","files",id])=>Op::Download(auth,id.to_string()),
        _=>return Err(StatusCode::NOT_FOUND)
    })
}
async fn upload(req:Request<Body>)->Result<(FileInput,axum::body::Bytes),StatusCode>{
    let b64=one(req.headers(),"x-wd-file-meta").filter(|s|s.len()<=2048).ok_or(StatusCode::BAD_REQUEST)?;
    let meta:FileInput=URL_SAFE_NO_PAD.decode(b64).ok().and_then(|b|serde_json::from_slice(&b).ok()).ok_or(StatusCode::BAD_REQUEST)?;
    if meta.size==0 || meta.size as usize>MAX_FILE {return Err(StatusCode::PAYLOAD_TOO_LARGE)}
    let bytes=data(req,meta.size as usize,"application/octet-stream").await?;
    Ok((meta,bytes))
}



#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    use sha2::{Digest,Sha256};
    use serde_json::Value;
    const HOST:&str="127.0.0.1:18446";
    include!("clipboard_sync_tests.rs");
    #[tokio::test]
    async fn direct_requires_device_scope_owner_cert_and_live_pairing(){
        let a=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|ip,h|ip.is_loopback()&&one(h,"host")==Some(HOST)),
            Arc::new(|h,w|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&(!w||one(&h,"x-wd-csrf")==Some("fixture-csrf"))}))).with_direct();
        let r=a.clone().router();
        let (dev,token)=enroll(&r,&["events:read","file:write"]).await;
        let (_,other)=enroll(&r,&["events:read"]).await;
        let cert="A".repeat(64);
        let intent=json!({"manifest":"B".repeat(64),"certificate":cert,"bytes":9437184,"entries":1,"upload":true});
        hit(&r,request(Method::POST,"device/direct",&other,intent.to_string()),StatusCode::FORBIDDEN).await;
        hit(&r,request(Method::POST,"device/direct",&token,intent.to_string()),StatusCode::FORBIDDEN).await;
        let binding="D".repeat(64);
        let session="f".repeat(64);
        let der=vec![0x11;512]; // synthetic bytes; real X.509 checks run in native peers
        let pin=hex::encode_upper(Sha256::digest(&der));
        let mut endpoint=json!({"certificate":base64::engine::general_purpose::STANDARD.encode(&der),
            "addresses":["100.64.0.2","192.168.3.18"],"port":49153});
        let proposal=json!({"certificate":cert,"binding":binding,"session":session});
        hit(&r,request(Method::POST,"device/direct-key",&token,proposal.to_string()),StatusCode::FORBIDDEN).await;
        assert!(a.direct_host_command("publish",&dev,&session,&cert,endpoint.clone()).is_err());
        endpoint["addresses"][0]=json!("203.0.113.1");
        assert!(a.direct_host_command("publish",&dev,&session,&pin,endpoint.clone()).is_err());
        endpoint["addresses"][0]=json!("100.64.0.2");
        a.direct_host_command("publish",&dev,&session,&pin,endpoint.clone()).unwrap();
        assert!(a.direct_host_command("publish",&dev,&session,&pin,endpoint.clone()).is_err());
        let host=payload(hit(&r,request(Method::GET,"device/direct-host",&token,""),StatusCode::OK).await).await;
        assert_eq!(host["addresses"],json!(["192.168.3.18","100.64.0.2"]));
        hit(&r,request(Method::GET,"device/direct-host",&other,""),StatusCode::FORBIDDEN).await;
        let mut stale=proposal.clone();
        stale["session"]=json!("c".repeat(64));
        hit(&r,request(Method::POST,"device/direct-key",&token,stale.to_string()),StatusCode::FORBIDDEN).await;
        let receipt=payload(hit(&r,request(Method::POST,"device/direct-key",&token,proposal.to_string()),StatusCode::OK).await).await;
        let nonce=receipt["nonce"].as_str().unwrap();
        assert!(a.direct_registration(nonce,&dev,"wrong",true).is_err());
        a.direct_registration(nonce,&dev,&binding,true).unwrap();
        assert!(a.direct_registration(nonce,&dev,&binding,true).is_err());
        let inspected=a.direct_host_command("inspect",&dev,&session,&pin,Value::Null).unwrap();
        assert_eq!(inspected["nonce"],nonce);
        assert_eq!(inspected["active"],true);
        hit(&r,request(Method::POST,"device/direct-key",&token,json!({"certificate":cert,"binding":"E".repeat(64),"session":session}).to_string()),StatusCode::CONFLICT).await;
        let offer=payload(hit(&r,request(Method::POST,"device/direct",&token,intent.to_string()),StatusCode::CREATED).await).await;
        let id=offer["ticket"]["id"].as_str().unwrap();
        assert_eq!(offer["ticket"]["device"],dev);
        assert!(a.claim_direct(id,&cert,&binding).is_err());
        let rows=payload(hit(&r,request(Method::GET,"device/direct",&other,""),StatusCode::OK).await).await;
        assert_eq!(rows["tickets"],json!([]));
        let mut allow=json!({"id":id,"device":dev,"intent":intent,"allow":true});
        hit(&r,request(Method::POST,"admin/direct","admin",allow.to_string()),StatusCode::OK).await;
        assert!(a.claim_direct(id,&"C".repeat(64),&binding).is_err());
        assert!(a.claim_direct(id,&cert,"wrong").is_err());
        let lease=a.claim_direct(id,&cert,&binding).unwrap();
        assert!(lease.check().is_ok() && a.claim_direct(id,&cert,&binding).is_err());
        allow["allow"]=json!(false);
        hit(&r,request(Method::POST,"admin/direct","admin",allow.to_string()),StatusCode::OK).await;
        assert!(lease.check().is_err());
        a.direct_registration(nonce,&dev,&binding,false).unwrap();
        assert!(a.direct_registration(nonce,&dev,&binding,true).is_err());
        hit(&r,request(Method::GET,"device/direct-host",&token,""),StatusCode::NOT_FOUND).await;
        let next="a".repeat(64);
        a.direct_host_command("publish",&dev,&next,&pin,endpoint).unwrap();
        hit(&r,request(Method::POST,"device/direct-key",&token,proposal.to_string()),StatusCode::FORBIDDEN).await;
        let mut fresh=proposal.clone();
        fresh["session"]=json!(next);
        let second=payload(hit(&r,request(Method::POST,"device/direct-key",&token,fresh.to_string()),StatusCode::OK).await).await;
        fresh["revoke"]=json!(true);
        fresh["nonce"]=json!(nonce);
        hit(&r,request(Method::POST,"device/direct-key",&token,fresh.to_string()),StatusCode::FORBIDDEN).await;
        fresh["nonce"]=second["nonce"].clone();
        hit(&r,request(Method::POST,"device/direct-key",&token,fresh.to_string()),StatusCode::OK).await;
        hit(&r,request(Method::POST,"device/direct-key",&token,fresh.to_string()),StatusCode::FORBIDDEN).await;
        hit(&r,request(Method::POST,"device/direct",&token,intent.to_string()),StatusCode::FORBIDDEN).await;
    }
    fn make()->Router{
        Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|ip,h|ip.is_loopback()&&one(h,"host")==Some(HOST)),
            Arc::new(|h,write|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&(!write||one(&h,"x-wd-csrf")==Some("fixture-csrf"))}))).router()
    }
    fn request(method:Method,path:&str,mode:&str,body:impl Into<Body>)->Request<Body>{
        let mut req=Request::builder().method(method).uri(format!("/api/wd/v1/{path}")).header("host",HOST).header("content-type","application/json");
        if mode=="admin" {req=req.header("cookie","fixture-session=local").header("x-wd-csrf","fixture-csrf").header("origin",format!("https://{HOST}"))}
        else if mode!="pair" {req=req.header("authorization",format!("Bearer {mode}"))}
        let mut req=req.body(body.into()).unwrap();
        req.extensions_mut().insert(ConnectInfo("127.0.0.1:43210".parse::<SocketAddr>().unwrap()));
        req
    }
    async fn hit(router:&Router,req:Request<Body>,expect:StatusCode)->Response {
        let r=router.clone().oneshot(req).await.unwrap();
        assert_eq!(r.status(),expect);
        assert_eq!(r.headers().get("cache-control").unwrap(),"no-store");
        assert!(!r.headers().contains_key("access-control-allow-origin"));
        r
    }
    async fn payload(r:Response)->Value {serde_json::from_slice(&to_bytes(r.into_body(),1024*1024).await.unwrap()).unwrap()}
    async fn enroll(router:&Router,scopes:&[&str])->(String,String){
        let r=hit(router,request(Method::POST,"admin/pairing","admin",json!({"scopes":scopes,"ttlSeconds":600}).to_string()),StatusCode::CREATED).await;
        let invite=payload(r).await;
        let body=json!({"invite":invite["invite"]}).to_string();
        let paired=payload(hit(router,request(Method::POST,"pair","pair",body.clone()),StatusCode::OK).await).await;
        hit(router,request(Method::POST,"pair","pair",body),StatusCode::UNAUTHORIZED).await;
        (paired["device"].as_str().unwrap().to_string(),paired["token"].as_str().unwrap().to_string())
    }

    fn file_req(path:&str,token:&str,id:&str,expected:&[u8],body:Body)->Request<Body>{
        let meta=URL_SAFE_NO_PAD.encode(json!({"id":id,"name":"synthetic.bin","size":expected.len(),"sha256":hex::encode(Sha256::digest(expected))}).to_string());
        let mut r=request(Method::POST,path,token,body);
        r.headers_mut().insert("content-type","application/octet-stream".parse().unwrap());
        r.headers_mut().insert("x-wd-file-meta",meta.parse().unwrap());
        r
    }
    fn slow_body(bytes:Vec<u8>)->Body{
        Body::from_stream(futures_util::stream::unfold((bytes,0usize),|(bytes,offset)|async move{
            if offset>=bytes.len(){return None}
            tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
            let end=(offset+1024*1024).min(bytes.len());
            let chunk=axum::body::Bytes::copy_from_slice(&bytes[offset..end]);
            Some((Ok::<_,std::io::Error>(chunk),(bytes,end)))
        }))
    }
    #[tokio::test]
    async fn attachment_slow_body_old_deadline_fails_new_route_succeeds_once(){
        let router=make(); let (device,token)=enroll(&router,&["events:read","file:read","file:write"]).await;
        let binary=vec![43;MAX_FILE];let sha=hex::encode(Sha256::digest(&binary));
        let old=file_req("device/files",&token,"old-deadline",&binary,slow_body(binary.clone()));
        let new=file_req("device/files",&token,"slow-deadline",&binary,slow_body(binary.clone()));
        let start=tokio::time::Instant::now();
        let (baseline,reply)=tokio::join!(
            tokio::time::timeout(std::time::Duration::from_secs(12),decode_op(old,"device/files",Method::POST,Some(token.clone()))),
            router.clone().oneshot(new));
        assert!(baseline.is_err(),"old 12s body deadline must expire");
        let response=reply.unwrap();assert_eq!(response.status(),StatusCode::OK);
        let e=payload(response).await;
        assert_eq!(e["source"],device);assert_eq!(e["attachment"]["size"],MAX_FILE);assert_eq!(e["attachment"]["sha256"],sha);
        let again=payload(hit(&router,file_req("device/files",&token,"slow-deadline",&binary,Body::from(binary.clone())),StatusCode::OK).await).await;
        assert_eq!(again,e,"same ID and exact payload stays a single event");
        let download=hit(&router,request(Method::GET,&format!("admin/files/{}",e["attachment"]["file_id"].as_str().unwrap()),"admin",""),StatusCode::OK).await;
        assert_eq!(to_bytes(download.into_body(),MAX_FILE).await.unwrap().as_ref(),binary.as_slice());
        assert!(start.elapsed()>=std::time::Duration::from_secs(12));
        println!("old 12s receive expired; new exact route received {}B and verified SHA in {}ms",MAX_FILE,start.elapsed().as_millis());
    }
    #[tokio::test]
    async fn attachment_timeout_releases_slot_and_read_guard_then_retry_succeeds(){
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|ip,h|ip.is_loopback()&&one(h,"host")==Some(HOST)),
            Arc::new(|h,write|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&(!write||one(&h,"x-wd-csrf")==Some("fixture-csrf"))})));
        let router=adapter.clone().router();
        let (_,token)=enroll(&router,&["events:read","file:write"]).await;
        let binary=vec![71;MAX_FILE];
        let pending=Body::from_stream(futures_util::stream::pending::<Result<axum::body::Bytes,std::io::Error>>());
        let req=file_req("device/files",&token,"stalled-file",&binary,pending);
        let task=tokio::spawn(router.clone().oneshot(req));
        for _ in 0..50{
            if adapter.slots.available_permits()==3{break}
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(adapter.slots.available_permits(),3);
        assert!(tokio::time::timeout(std::time::Duration::from_millis(100),adapter.set_transfer_paused(true)).await.is_err());
        let reply=task.await.unwrap().unwrap();assert_eq!(reply.status(),StatusCode::REQUEST_TIMEOUT);
        assert_eq!(adapter.slots.available_permits(),4);
        tokio::time::timeout(std::time::Duration::from_secs(1),adapter.set_transfer_paused(true)).await.unwrap().unwrap();
        adapter.set_transfer_paused(false).await.unwrap();
        let count:i64=adapter.db.lock().unwrap().0.query_row("SELECT count(*) FROM wd_files",[],|r|r.get(0)).unwrap();assert_eq!(count,0);
        hit(&router,file_req("device/files",&token,"stalled-file",&binary,Body::from(binary.clone())),StatusCode::OK).await;
        let count:i64=adapter.db.lock().unwrap().0.query_row("SELECT count(*) FROM wd_files",[],|r|r.get(0)).unwrap();assert_eq!(count,1);
    }
    #[tokio::test]
    async fn ordinary_body_deadline_stays_12_seconds_and_file_bounds_remain(){
        assert_eq!(body_deadline("device/events",&Method::POST).as_secs(),12);
        assert_eq!(body_deadline("device/files",&Method::GET).as_secs(),12);
        assert_eq!(body_deadline("device/files/extra",&Method::POST).as_secs(),12);
        assert_eq!(body_deadline("device/files",&Method::POST).as_secs(),20);
        let router=make();
        let (device,token)=enroll(&router,&["events:read","file:write","message:write"]).await;
        assert_eq!(body_deadline(&format!("admin/devices/{device}/files"),&Method::POST).as_secs(),20);
        let binary=vec![19;MAX_FILE];
        hit(&router,file_req("device/files",&token,"trunc",&binary,Body::from(vec![19;MAX_FILE-1])),StatusCode::BAD_REQUEST).await;
        let too_large=vec![19;MAX_FILE+1];
        hit(&router,file_req("device/files",&token,"oversize",&too_large,Body::from(too_large.clone())),StatusCode::PAYLOAD_TOO_LARGE).await;
        let body=Body::from_stream(futures_util::stream::once(async{
            tokio::time::sleep(std::time::Duration::from_secs(13)).await;
            Ok::<_,std::io::Error>(axum::body::Bytes::from_static(br#"{"id":"slow-text","kind":"text","body":"synthetic"}"#))
        }));
        hit(&router,request(Method::POST,"device/events",&token,body),StatusCode::REQUEST_TIMEOUT).await;
        let events=payload(hit(&router,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        assert!(events["events"].as_array().unwrap().is_empty());
    }
    #[tokio::test]
    async fn durable_pause_survives_database_reopen_and_failed_write(){
        let path=std::env::temp_dir().join(format!("wd-transfer-intent-{}.sqlite",crate::random().unwrap()));
        let open=||{
            let db=Store::new(rusqlite::Connection::open(&path).unwrap()).unwrap();
            Adapter::new(db,Arc::new(|_,_|true),Arc::new(|_,_|Box::pin(async{false})))
                .with_durable_transfer_state().unwrap()
        };
        let first=open();
        assert!(!first.transfer_paused().await);
        first.restart_transfer().await.unwrap();
        first.set_transfer_paused(true).await.unwrap();
        drop(first);
        let resumed=open();
        assert!(resumed.transfer_paused().await);
        assert!(matches!(resumed.admit_transfer("device/events",&Method::POST).await,Err(StatusCode::SERVICE_UNAVAILABLE)));
        assert_eq!(resumed.restart_transfer().await,Err(StatusCode::CONFLICT));
        resumed.db.lock().unwrap().0.execute_batch("PRAGMA query_only=ON;").unwrap();
        assert_eq!(resumed.set_transfer_paused(false).await,Err(StatusCode::SERVICE_UNAVAILABLE));
        assert!(resumed.transfer_paused().await);
        resumed.db.lock().unwrap().0.execute_batch("PRAGMA query_only=OFF;").unwrap();
        resumed.set_transfer_paused(false).await.unwrap();
        drop(resumed);
        let last=open();
        assert!(!last.transfer_paused().await);
        assert!(last.admit_transfer("device/events",&Method::POST).await.unwrap().is_some());
        drop(last);
        std::fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn capture_revision_replay_and_icon_bounds(){
        use base64::{Engine,engine::general_purpose::STANDARD};
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,_|true),Arc::new(|_,_|Box::pin(async {true})));
        let r=adapter.router();
        let (_,phone)=enroll(&r,&["events:read","notification:write"]).await;
        let icon=STANDARD.encode([37u8;4096]);
        let mut e=json!({"id":"n1","kind":"notification","app":"sample.qa","title":"synthetic","body":"same","publishedAt":1700000000,"notificationType":"消息","capture":{"key":"a".repeat(64),"version":1,"state":"posted","appVersion":8,"rgba32":icon,"appLabel":"Fixture App"}});
        let post=|e:&Value|request(Method::POST,"device/events",&phone,e.to_string());
        for _ in 0..2{hit(&r,post(&e),StatusCode::OK).await;}
        e["id"]=json!("other");
        hit(&r,post(&e),StatusCode::CONFLICT).await;
        for (rev,state) in [(2,"updated"),(3,"removed")] {
            e["id"]=json!(format!("n{rev}")); e["capture"]["version"]=json!(rev);
            e["capture"]["state"]=json!(state); e["capture"]["rgba32"]=Value::Null;
            hit(&r,post(&e),StatusCode::OK).await;
        }
        e["id"]=json!("n4");e["capture"]["key"]=json!("b".repeat(64));e["capture"]["version"]=json!(1);
        e["capture"]["state"]=json!("posted");
        for size in [4095,4097,5000]{
            e["capture"]["rgba32"]=json!(STANDARD.encode(vec![0;size]));
            hit(&r,post(&e),StatusCode::BAD_REQUEST).await;
        }
        e["capture"]["rgba32"]=json!(icon);
        hit(&r,post(&e),StatusCode::OK).await;
        let page=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        let rows=page["events"].as_array().unwrap();
        assert_eq!(rows.len(),4);
        assert_eq!(rows[1]["capture"]["rgba32"],icon);
        assert_eq!(rows[1]["capture"]["appLabel"],"Fixture App");
        assert_eq!(rows[2]["capture"]["state"],"removed");
        assert_ne!(rows[3]["capture"]["key"],rows[0]["capture"]["key"]);
    }
    #[tokio::test]
    async fn historical_notice_label_is_scoped_to_sender(){
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,_|true),Arc::new(|_,_|Box::pin(async {true})));
        let r=adapter.router();
        let (_,phone)=enroll(&r,&["events:read","notification:write"]).await;
        let (_,other)=enroll(&r,&["events:read","notification:write"]).await;
        let legacy=json!({"id":"legacy","kind":"notification","app":"sample.qa","body":"fixture"});
        for token in [&phone,&other]{
            hit(&r,request(Method::POST,"device/events",token,legacy.to_string()),StatusCode::OK).await;
        }
        let modern=json!({"id":"known","kind":"notification","app":"sample.qa","title":"fixture","body":"fixture","publishedAt":1700000000,"notificationType":"fixture","capture":{"key":"a".repeat(64),"version":1,"state":"posted","appLabel":"Verified fixture name"}});
        hit(&r,request(Method::POST,"device/events",&phone,modern.to_string()),StatusCode::OK).await;
        let page=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        let rows=page["events"].as_array().unwrap();
        assert_eq!(rows.len(),3);
        assert_eq!(rows[0]["appLabel"],"Verified fixture name");
        assert!(rows[1].get("appLabel").is_none());
        assert_eq!(rows[2]["capture"]["appLabel"],"Verified fixture name");
    }
    #[tokio::test]
    async fn original_notice_fields_retry_and_legacy_history(){
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,_|true),Arc::new(|_,_|Box::pin(async {true})));
        let r=adapter.router();
        let (_,phone)=enroll(&r,&["events:read","notification:write"]).await;
        let mut event=json!({"id":"qa-meta","kind":"notification","app":"example.qa","title":"original","body":"alpha","publishedAt":1700000000,"notificationType":"msg"});
        for code in [StatusCode::OK,StatusCode::OK]{
            hit(&r,request(Method::POST,"device/events",&phone,event.to_string()),code).await;
        }
        event["title"]=json!("altered");
        hit(&r,request(Method::POST,"device/events",&phone,event.to_string()),StatusCode::CONFLICT).await;
        hit(&r,request(Method::POST,"device/events",&phone,r#"{"id":"legacy","kind":"notification","app":"example.qa","body":"old"}"#),StatusCode::OK).await;
        let page=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        let rows=page["events"].as_array().unwrap();
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0]["title"],"original");
        assert_eq!(rows[0]["publishedAt"],1700000000);
        assert_eq!(rows[0]["notificationType"],"msg");
        assert_eq!(rows[0]["body"],"alpha");
        assert!(rows[1].get("title").is_none());
    }
    #[tokio::test]
    async fn authenticated_wait_releases_slots_and_observes_pause_and_revoke(){
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,_|true),Arc::new(|h,write|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&(!write||one(&h,"x-wd-csrf")==Some("fixture-csrf"))})));
        let r=adapter.clone().router();
        let (device,phone)=enroll(&r,&["events:read","message:write"]).await;
        let admin=format!("admin/devices/{device}");
        let wait=|after:i64|{
            let req=request(Method::GET,&format!("device/wake?after={after}"),&phone,"");
            tokio::spawn(r.clone().oneshot(req))
        };
        let ready=||async {
            tokio::time::timeout(std::time::Duration::from_secs(1),async{
                while adapter.changes.receiver_count()==0 {tokio::task::yield_now().await;}
                assert_eq!(adapter.slots.available_permits(),4);
            }).await.unwrap()
        };
        let task=wait(0);
        ready().await;
        let event=payload(hit(&r,request(Method::POST,&format!("{admin}/events"),"admin",r#"{"id":"wake-event","kind":"text","body":"ping"}"#),StatusCode::OK).await).await;
        assert_eq!(task.await.unwrap().unwrap().status(),StatusCode::OK);
        let seq=event["seq"].as_i64().unwrap();
        assert_eq!(wait(0).await.unwrap().unwrap().status(),StatusCode::OK);
        let task=wait(seq);
        ready().await;
        adapter.set_transfer_paused(true).await.unwrap();
        assert_eq!(task.await.unwrap().unwrap().status(),StatusCode::SERVICE_UNAVAILABLE);
        adapter.set_transfer_paused(false).await.unwrap();
        let task=wait(seq);
        ready().await;
        hit(&r,request(Method::DELETE,&admin,"admin",""),StatusCode::NO_CONTENT).await;
        assert_eq!(task.await.unwrap().unwrap().status(),StatusCode::UNAUTHORIZED);
        assert_eq!(adapter.waits.available_permits(),12);
    }
    #[tokio::test]
    async fn transfer_pause_preserves_history_and_allows_same_id_to_retry() {
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,_|true),
            Arc::new(|h,write|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&(!write||one(&h,"x-wd-csrf")==Some("fixture-csrf"))})));
        let r=adapter.clone().router();
        let (device,phone)=enroll(&r,&["events:read","message:write","file:write","notification:write"]).await;
        let first=r#"{"id":"before-pause","kind":"text","body":"first"}"#;
        let queued=r#"{"id":"during-pause","kind":"notification","body":"queued","app":"fixture.app"}"#;
        hit(&r,request(Method::POST,"device/events",&phone,first),StatusCode::OK).await;
        let held=adapter.admit_transfer("device/events",&Method::POST).await.unwrap().unwrap();
        assert!(tokio::time::timeout(std::time::Duration::from_millis(10),adapter.set_transfer_paused(true)).await.is_err());
        drop(held);
        adapter.set_transfer_paused(true).await.unwrap();
        let admin=format!("admin/devices/{device}");
        let mut missing_csrf=request(Method::POST,&format!("{admin}/events"),"admin",queued);
        missing_csrf.headers_mut().remove("x-wd-csrf");
        hit(&r,missing_csrf,StatusCode::FORBIDDEN).await;
        hit(&r,request(Method::POST,"device/events",&"a".repeat(64),queued),StatusCode::UNAUTHORIZED).await;
        for ((method,path),body) in [
            ((Method::POST,"device/events"),queued),
            ((Method::GET,"device/events"),""),
            ((Method::POST,"device/files"),""),
            ((Method::POST,"device/clipboard"),r#"{"text":"temporary"}"#),
        ]{
            hit(&r,request(method,path,&phone,body),StatusCode::SERVICE_UNAVAILABLE).await;
        }
        hit(&r,request(Method::POST,&format!("{admin}/events"),"admin",first),StatusCode::SERVICE_UNAVAILABLE).await;
        let history=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        assert_eq!(history["events"].as_array().unwrap().len(),1);
        adapter.set_transfer_paused(false).await.unwrap();
        let first=payload(hit(&r,request(Method::POST,"device/events",&phone,queued),StatusCode::OK).await).await;
        let second=payload(hit(&r,request(Method::POST,"device/events",&phone,queued),StatusCode::OK).await).await;
        assert_eq!(first["seq"],second["seq"]);
        let history=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        assert_eq!(history["events"].as_array().unwrap().len(),2);
    }
    #[tokio::test]
    async fn automatic_clipboard_enforces_both_identities_and_cursor(){
        let device="0123456789abcdef0123456789abcdef";
        let mut db=Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let enrolled=db.login_device(device,now().unwrap()).unwrap().token;
        let other=db.login_device("1123456789abcdef0123456789abcdef",now().unwrap()).unwrap().token;
        let big_token="a".repeat(64);
        let router=Adapter::new(db,Arc::new(|_,_|true),Arc::new(|_,_|Box::pin(async{false})))
            .with_auto_clipboard(device.into(),&big_token,"127.0.0.1:18447".into()).router();
        let local=|method,path,token,body|{
            let mut r=request(method,path,token,body);
            r.headers_mut().insert("host","127.0.0.1:18447".parse().unwrap());r
        };
        let payload_body=r#"{"kind":"file","name":"report.txt","mime":"text/plain","bytes":"dGVzdA=="}"#;
        let path_big="local/clipboard-content";
        let path_phone="device/clipboard-content";
        hit(&router,request(Method::POST,path_big,&big_token,payload_body),StatusCode::FORBIDDEN).await;
        let mut remote=local(Method::POST,path_big,&big_token,payload_body);
        remote.extensions_mut().insert(ConnectInfo("100.80.1.2:49111".parse::<SocketAddr>().unwrap()));
        hit(&router,remote,StatusCode::FORBIDDEN).await;
        hit(&router,local(Method::POST,path_big,&enrolled,payload_body),StatusCode::UNAUTHORIZED).await;
        hit(&router,request(Method::POST,path_phone,&other,payload_body),StatusCode::FORBIDDEN).await;
        hit(&router,local(Method::POST,path_big,&big_token,payload_body),StatusCode::NO_CONTENT).await;
        let phone=payload(hit(&router,request(Method::GET,path_phone,&enrolled,""),StatusCode::OK).await).await;
        assert_eq!(phone["clipboard"]["bytes"],"dGVzdA==");
        let query=format!("{path_phone}?after={}",phone["clipboard"]["id"].as_str().unwrap());
        let unchanged=payload(hit(&router,request(Method::GET,&query,&enrolled,""),StatusCode::OK).await).await;
        assert!(unchanged["clipboard"].is_null());
        hit(&router,request(Method::POST,path_phone,&enrolled,r#"{"kind":"text","mime":"text/plain","bytes":"d29ya3M="}"#),StatusCode::NO_CONTENT).await;
        let big=payload(hit(&router,local(Method::GET,path_big,&big_token,""),StatusCode::OK).await).await;
        assert_eq!(big["clipboard"]["kind"],"text");
        assert_eq!(big["clipboard"]["bytes"],"d29ya3M=");
        let mut browser=local(Method::GET,path_big,&big_token,"");
        browser.headers_mut().insert("origin","https://127.0.0.1:18447".parse().unwrap());
        hit(&router,browser,StatusCode::FORBIDDEN).await;
    }
    #[tokio::test]
    async fn passwordless_requires_enrollment_not_merely_mesh_access() {
        let id="0123456789abcdef0123456789abcdef";
        let phone:IpAddr="100.100.1.2".parse().unwrap();
        let adapter=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|_,h|one(h,"host")==Some(HOST)),Arc::new(|_,_|Box::pin(async{false})))
            .with_mobile_peer(Arc::new(move|p,d|Box::pin(async move{p==phone&&d==id})),Arc::new(move|d|d==id));
        let router=adapter.clone().router();
        let body=json!({"device":id}).to_string();
        hit(&router,request(Method::POST,"device-connect","pair",body.clone()),StatusCode::FORBIDDEN).await;
        let mut wrong=request(Method::POST,"device-connect","pair",json!({"device":"1123456789abcdef0123456789abcdef"}).to_string());
        wrong.extensions_mut().insert(ConnectInfo("100.100.1.2:43210".parse::<SocketAddr>().unwrap()));
        hit(&router,wrong,StatusCode::FORBIDDEN).await;
        assert_eq!(adapter.verify_mobile_console(phone,&request(Method::POST,"mobile-console-session","pair","").headers()).await,Err(StatusCode::UNAUTHORIZED));
        let mut req=request(Method::POST,"device-connect","pair",body);
        req.extensions_mut().insert(ConnectInfo("100.100.1.2:43210".parse::<SocketAddr>().unwrap()));
        let paired=payload(hit(&router,req,StatusCode::OK).await).await;
        let token=paired["token"].as_str().unwrap();
        let req=request(Method::POST,"mobile-console-session",token,"");
        for ip in ["192.168.3.55","10.1.1.2","100.100.1.3"] {
            assert_eq!(adapter.verify_mobile_console(ip.parse().unwrap(),req.headers()).await,Ok(()));
        }
        let wrong=adapter.db.lock().unwrap().login_device("1123456789abcdef0123456789abcdef",now().unwrap()).unwrap();
        let req_wrong=request(Method::POST,"mobile-console-session",&wrong.token,"");
        assert_eq!(adapter.verify_mobile_console(phone,req_wrong.headers()).await,Err(StatusCode::FORBIDDEN));
        assert_eq!(adapter.verify_mobile_console(phone,req.headers()).await,Ok(()));
    }
    #[tokio::test]
    async fn parallel_phone_has_separate_grant_and_rejects_removed_or_replaced_pin() {
        const OLD:&str="0123456789abcdef0123456789abcdef";
        const NEXT:&str="1123456789abcdef0123456789abcdef";
        const WRONG:&str="2123456789abcdef0123456789abcdef";
        const PROOF:&str="synthetic-proof-for-route-test-only";
        const PIN:&str="synthetic-digest";
        let phone:IpAddr="100.100.1.2".parse().unwrap();
        let make_adapter=||Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
            Arc::new(|ip,h|one(h,"host")==Some(HOST)
                && matches!(ip,IpAddr::V4(v) if matches!(v.octets(),[127,0,0,1]|[10,1,1,_]|[100,64..=127,_,_]))),
            Arc::new(|_,_|Box::pin(async{true})))
            .without_manual_pairing()
            .with_mobile_peer(Arc::new(move|ip,id|Box::pin(async move{ip==phone&&id==OLD})),Arc::new(|id|id==OLD));
        let legacy_only=make_adapter();
        let both=legacy_only.clone().with_parallel_phone(
            Arc::new(move|ip,id,proof|Box::pin(async move{(ip==phone&&id==NEXT&&proof==PROOF).then(||PIN.to_owned())})),
            Arc::new(move|ip,id,digest|ip.is_none_or(|source|source==phone)&&id==NEXT&&digest==PIN));
        let router=both.clone().router();
        let connect=|device:&str,proof:Option<&str>,addr:&str|{
            let mut input=json!({"device":device});
            if let Some(proof)=proof{input["enrollmentProof"]=json!(proof);}
            let mut r=request(Method::POST,"device-connect","pair",input.to_string());
            r.extensions_mut().insert(ConnectInfo(addr.parse::<SocketAddr>().unwrap()));
            r
        };
        let phone_addr="100.100.1.2:40321";
        let old=payload(hit(&router,connect(OLD,None,phone_addr),StatusCode::OK).await).await;
        hit(&router,connect(NEXT,None,phone_addr),StatusCode::FORBIDDEN).await;
        hit(&router,connect(OLD,Some(PROOF),phone_addr),StatusCode::FORBIDDEN).await;
        hit(&router,connect(NEXT,Some("not the proof"),phone_addr),StatusCode::FORBIDDEN).await;
        hit(&router,connect(WRONG,Some(PROOF),phone_addr),StatusCode::FORBIDDEN).await;
        hit(&router,connect(NEXT,Some(PROOF),"10.1.1.2:40321"),StatusCode::FORBIDDEN).await;
        hit(&router,connect(NEXT,Some(PROOF),"8.8.8.8:40321"),StatusCode::FORBIDDEN).await;
        let mut wrong_authority=connect(NEXT,Some(PROOF),phone_addr);
        wrong_authority.headers_mut().insert(header::HOST,HeaderValue::from_static("127.0.0.1:18447"));
        hit(&router,wrong_authority,StatusCode::FORBIDDEN).await;
        let mut spoofed=connect(NEXT,Some(PROOF),"100.100.1.3:40321");
        spoofed.headers_mut().insert("x-forwarded-for",HeaderValue::from_static("100.100.1.2"));
        hit(&router,spoofed,StatusCode::FORBIDDEN).await;
        let next=payload(hit(&router,connect(NEXT,Some(PROOF),phone_addr),StatusCode::OK).await).await;
        let ot=old["token"].as_str().unwrap();
        let nt=next["token"].as_str().unwrap();
        assert_ne!(ot,nt);
        assert_ne!(old["device"],next["device"]);
        {
            let mut db=both.db.lock().unwrap();
            let now=now().unwrap();
            let input=Input{id:"parallel-event".into(),kind:crate::Kind::Text,body:"fixture only".into(),app:None};
            db.post_big(NEXT,&input,now).unwrap();
            assert!(db.read_device(ot,0,10,now).unwrap().is_empty());
            assert_eq!(db.read_device(nt,0,10,now).unwrap()[0].target,NEXT);
        }
        let op_from=|token:&str,addr:&str|{
            let mut req=request(Method::GET,"device/events",token,"");
            req.extensions_mut().insert(ConnectInfo(addr.parse::<SocketAddr>().unwrap()));
            req
        };
        let op=|token:&str|op_from(token,phone_addr);
        hit(&router,op_from(nt,"10.1.1.2:40321"),StatusCode::FORBIDDEN).await;
        hit(&router,op_from(nt,"127.0.0.1:40321"),StatusCode::FORBIDDEN).await;
        hit(&router,op_from(nt,"8.8.8.8:40321"),StatusCode::FORBIDDEN).await;
        hit(&router,op_from(nt,"100.100.1.3:40321"),StatusCode::FORBIDDEN).await;
        assert_eq!(both.verify_mobile_console("10.1.1.2".parse().unwrap(),op(nt).headers()).await,Err(StatusCode::FORBIDDEN));
        hit(&router,op(ot),StatusCode::OK).await;
        hit(&router,op(nt),StatusCode::OK).await;
        assert_eq!(both.verify_mobile_console(phone,op(nt).headers()).await,Ok(()));
        hit(&legacy_only.clone().router(),op(nt),StatusCode::FORBIDDEN).await;
        hit(&legacy_only.clone().router(),op(ot),StatusCode::OK).await;
        let invalid_pin=legacy_only.clone().with_parallel_phone(Arc::new(|_,_,_|Box::pin(async{None})),Arc::new(|_,_,_|false));
        hit(&invalid_pin.router(),op(nt),StatusCode::FORBIDDEN).await;
        let mut db=both.db.lock().unwrap();
        let time=now().unwrap();
        assert!(matches!(db.login_device(NEXT,time),Err(Error::Forbidden)));
        assert!(matches!(db.login_installation(NEXT,Some("other digest"),time),Err(Error::Forbidden)));
        assert!(matches!(db.login_installation(OLD,Some(PIN),time),Err(Error::Conflict)));
        assert!(matches!(db.login_installation(WRONG,Some(PIN),time),Err(Error::Conflict)));
    }
    #[tokio::test]
    async fn clipboard_exchange_is_scoped_and_never_enters_history() {
        let r=make();
        let (device,phone)=enroll(&r,&["events:read","message:write"]).await;
        let (_,wrong)=enroll(&r,&["events:read"]).await;
        let admin=format!("admin/devices/{device}/clipboard");
        let outgoing=json!({"text":"  Big \n示例  "}).to_string();
        let mut missing_csrf=request(Method::POST,&admin,"admin",outgoing.clone());
        missing_csrf.headers_mut().remove("x-wd-csrf");
        hit(&r,missing_csrf,StatusCode::FORBIDDEN).await;
        hit(&r,request(Method::POST,&admin,"admin",outgoing),StatusCode::NO_CONTENT).await;
        let from_big=payload(hit(&r,request(Method::GET,"device/clipboard",&phone,""),StatusCode::OK).await).await;
        assert_eq!(from_big["clipboard"]["text"],"  Big \n示例  ");
        let other=payload(hit(&r,request(Method::GET,"device/clipboard",&wrong,""),StatusCode::OK).await).await;
        assert!(other["clipboard"].is_null());
        let reply=json!({"text":"phone clipboard"}).to_string();
        hit(&r,request(Method::POST,"device/clipboard",&wrong,reply.clone()),StatusCode::FORBIDDEN).await;
        hit(&r,request(Method::POST,"device/clipboard",&phone,reply),StatusCode::NO_CONTENT).await;
        let from_phone=payload(hit(&r,request(Method::GET,&admin,"admin",""),StatusCode::OK).await).await;
        assert_eq!(from_phone["clipboard"]["text"],"phone clipboard");
        let history=payload(hit(&r,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        assert_eq!(history["events"].as_array().unwrap().len(),0);
        hit(&r,request(Method::DELETE,&format!("admin/devices/{device}"),"admin",""),StatusCode::NO_CONTENT).await;
        hit(&r,request(Method::GET,"device/clipboard",&phone,""),StatusCode::UNAUTHORIZED).await;
    }
    #[test]
    fn clipboard_expires_at_exact_boundary_without_sqlite_history() {
        let mut store=Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
        let d=store.login_device("phone",1234).unwrap();
        store.clipboard(None,Some(&d.device),Some("expires".into()),1234).unwrap();
        assert!(store.clipboard(Some(&d.token),None,None,1833).unwrap().is_some());
        assert!(store.clipboard(Some(&d.token),None,None,1834).unwrap().is_none());
        assert!(store.read_big(0,10).unwrap().is_empty());
    }
    #[tokio::test]
    async fn browser_boundaries_and_inbound_text() {
        let router=make();
        let (_,phone)=enroll(&router,&["events:read","message:write"]).await;
        let mut r=request(Method::POST,"admin/pairing","admin","{}");
        r.headers_mut().remove("x-wd-csrf");hit(&router,r,StatusCode::FORBIDDEN).await;
        let mut r=request(Method::GET,"admin/events","admin","");
        r.headers_mut().insert("origin","https://invalid.example".parse().unwrap());hit(&router,r,StatusCode::FORBIDDEN).await;
        hit(&router,request(Method::GET,"admin/events",&phone,""),StatusCode::FORBIDDEN).await;
        let mut r=request(Method::GET,"device/events",&phone,"");
        r.headers_mut().insert("cookie","fixture-session=local".parse().unwrap());hit(&router,r,StatusCode::FORBIDDEN).await;
        let mut r=request(Method::GET,"admin/events","admin","");
        r.extensions_mut().insert(ConnectInfo("203.0.113.9:43210".parse::<SocketAddr>().unwrap()));hit(&router,r,StatusCode::FORBIDDEN).await;
        let text=r#"{"id":"draft-01","kind":"text","body":"synthetic test"}"#;
        let sent=payload(hit(&router,request(Method::POST,"device/events",&phone,text),StatusCode::OK).await).await;
        let again=payload(hit(&router,request(Method::POST,"device/events",&phone,text),StatusCode::OK).await).await;
        assert_eq!(sent,again);
        let list=payload(hit(&router,request(Method::GET,"admin/events?after=0&limit=3","admin",""),StatusCode::OK).await).await;
        assert_eq!(list["events"][0],sent);
    }
    #[tokio::test]
    async fn bounded_admin_history() {
        let router=make();
        let (_,phone)=enroll(&router,&["message:write","events:read"]).await;
        for i in 1..=5 {
            let text=json!({"id":format!("cursor-{i}"),"kind":"text","body":"fixture"}).to_string();
            hit(&router,request(Method::POST,"device/events",&phone,text.to_string()),StatusCode::OK).await;
        }
        let mut cursor=0;
        for (ids,more) in [(vec![4,5],true),(vec![2,3],true),(vec![1],false)]{
            let path=format!("admin/events?before={cursor}&limit=2&view=chat");
            let got=payload(hit(&router,request(Method::GET,&path,"admin",""),StatusCode::OK).await).await;
            assert_eq!(got["hasOlder"],more);
            let rows=got["events"].as_array().unwrap();
            assert_eq!(rows.iter().map(|e|e["seq"].as_i64().unwrap()).collect::<Vec<_>>(),ids);
            cursor=rows[0]["seq"].as_i64().unwrap();
        }
        let empty=payload(hit(&router,request(Method::GET,"admin/events?before=0&view=notices","admin",""),StatusCode::OK).await).await;
        assert_eq!(empty["events"],json!([]));
        for query in ["before=0&after=1","before=-1","before=0&before=2","before=0&limit=101","before=0&view=bad"] {
            hit(&router,request(Method::GET,&format!("admin/events?{query}"),"admin",""),StatusCode::BAD_REQUEST).await;
        }
        let page=payload(hit(&router,request(Method::GET,"device/events?before=0&limit=1",&phone,""),StatusCode::OK).await).await;
        assert_eq!(page["events"][0]["seq"],5);
        let (_,other)=enroll(&router,&["events:read"]).await;
        let isolated=payload(hit(&router,request(Method::GET,"device/events?before=0",&other,""),StatusCode::OK).await).await;
        assert_eq!(isolated["events"],json!([]));
        hit(&router,request(Method::GET,"admin/events?before=0",&phone,""),StatusCode::FORBIDDEN).await;
    }
    #[tokio::test]
    async fn file_limit_8_mib_in_both_http_directions() {
        let router=make();
        let (device,phone)=enroll(&router,&["events:read","file:read","file:write"]).await;
        let (_,other)=enroll(&router,&["events:read","file:read"]).await;
        assert_eq!(MAX_FILE,8_388_608);
        let binary=vec![41;MAX_FILE];
        let check=|upload_path:&str,mode:&str,id:&str,body:Vec<u8>|{
            let meta=URL_SAFE_NO_PAD.encode(json!({"id":id,"name":"fixture.bin","size":body.len(),"sha256":hex::encode(Sha256::digest(&body))}).to_string());
            let mut req=request(Method::POST,upload_path,mode,body);
            req.headers_mut().insert("content-type","application/octet-stream".parse().unwrap());
            req.headers_mut().insert("x-wd-file-meta",meta.parse().unwrap());req
        };
        for (path,writer,reader,download_path,id) in [
            ("device/files".to_owned(),phone.as_str(),"admin","admin/files","up"),
            (format!("admin/devices/{device}/files"),"admin",phone.as_str(),"device/files","down")
        ] {
            hit(&router,check(&path,writer,"overflow",vec![0;MAX_FILE+1]),StatusCode::PAYLOAD_TOO_LARGE).await;
            let e=payload(hit(&router,check(&path,writer,id,binary.clone()),StatusCode::OK).await).await;
            let file_id=e["attachment"]["file_id"].as_str().unwrap();
            let response=hit(&router,request(Method::GET,&format!("{download_path}/{file_id}"),reader,""),StatusCode::OK).await;
            assert_eq!(to_bytes(response.into_body(),MAX_FILE).await.unwrap().as_ref(),binary.as_slice());
            hit(&router,request(Method::GET,&format!("device/files/{file_id}"),&other,""),StatusCode::NOT_FOUND).await;
        }
    }
    #[tokio::test]
    async fn policy_notification_and_blob_flow() {
        let router=make();
        let (device,phone)=enroll(&router,&["events:read","notification:write","file:read","file:write"]).await;
        let (_,other)=enroll(&router,&["events:read","file:read"]).await;
        hit(&router,request(Method::PUT,"admin/display-policy","admin",r#"{"rev":0,"hidden":["synthetic.app"]}"#),StatusCode::OK).await;
        hit(&router,request(Method::PUT,"admin/display-policy","admin",r#"{"rev":0,"hidden":[]}"#),StatusCode::CONFLICT).await;
        hit(&router,request(Method::PUT,"device/display-policy",&phone,r#"{"rev":1,"hidden":[]}"#),StatusCode::FORBIDDEN).await;
        hit(&router,request(Method::POST,"device/events",&phone,r#"{"id":"nt","kind":"notification","body":"synthetic","app":"synthetic.app"}"#),StatusCode::OK).await;
        let list=payload(hit(&router,request(Method::GET,"admin/events","admin",""),StatusCode::OK).await).await;
        assert_eq!(list["events"][0]["app"],"synthetic.app");
        let binary=b"fixture";
        let meta=URL_SAFE_NO_PAD.encode(json!({"id":"wd-file","name":"file.bin","size":binary.len(),"sha256":hex::encode(Sha256::digest(binary))}).to_string());
        let upload=|body:&'static [u8]|{
            let mut req=request(Method::POST,&format!("admin/devices/{device}/files"),"admin",body);
            req.headers_mut().insert("content-type","application/octet-stream".parse().unwrap());
            req.headers_mut().insert("x-wd-file-meta",meta.parse().unwrap());req
        };
        hit(&router,upload(b"fixture longer"),StatusCode::PAYLOAD_TOO_LARGE).await;
        let e=payload(hit(&router,upload(binary),StatusCode::OK).await).await;
        let path=format!("device/files/{}",e["attachment"]["file_id"].as_str().unwrap());
        let download=hit(&router,request(Method::GET,&path,&phone,""),StatusCode::OK).await;
        assert_eq!(download.headers().get("content-disposition").unwrap(),"attachment; filename=\"wd-download.bin\"");
        assert_eq!(to_bytes(download.into_body(),32).await.unwrap().as_ref(),binary);
        hit(&router,request(Method::GET,&path,&other,""),StatusCode::NOT_FOUND).await;
    }
    #[tokio::test]
    async fn pair_rate_limit_and_missing_peer() {
        let router=make();
        for _ in 0..8 {
            hit(&router,request(Method::POST,"pair","pair",r#"{"invite":"fake"}"#),StatusCode::UNAUTHORIZED).await;
        }
        hit(&router,request(Method::POST,"pair","pair",r#"{"invite":"fake"}"#),StatusCode::TOO_MANY_REQUESTS).await;
        let mut r=request(Method::GET,"admin/display-policy","admin","");
        r.extensions_mut().clear();
        hit(&router,r,StatusCode::FORBIDDEN).await;
    }
}

