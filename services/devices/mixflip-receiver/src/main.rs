
use axum::{Router,body::{Body,to_bytes},extract::{Request,State},http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response},routing::post,Json};
use rusqlite::{Connection,OptionalExtension,TransactionBehavior,params};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{env,fs,net::{Ipv4Addr,SocketAddr},path::{Path,PathBuf},sync::{Arc,Mutex},time::{Duration,SystemTime,UNIX_EPOCH}};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

mod events;
mod safety;
mod jsonl;
mod files;
mod network;
mod toast;
mod production;
mod startup;
const CAP:usize=4096;
const RETENTION:i64=7*24*60*60*1000;
type Shared=Arc<App>;
struct App{ token:[u8;43], db:Mutex<Connection>, rate:Mutex<(i64,u32)>, requests:Semaphore, events:events::Events,files:files::Files,toast:toast::Mode }
impl App{
    fn authorized(&self,headers:&HeaderMap)->bool{
        get(headers,header::AUTHORIZATION).and_then(|s|s.strip_prefix("Bearer ")).filter(|s|token_valid(s))
            .is_some_and(|v|bool::from(self.token.as_slice().ct_eq(v.as_bytes())))
    }
}
fn token_valid(s:&str)->bool{s.len()==43&&s.bytes().all(|c| c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'))}
fn notice_id(s:&str)->bool{(16..=96).contains(&s.len())&&s.as_bytes()[0].is_ascii_alphanumeric()&&s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'.'|b'_'|b'-'))}
fn valid_text(s:&str,max:usize)->bool{!s.trim_matches(|c:char| c.is_whitespace()||c=='\u{feff}').is_empty()&&s.chars().count()<=max&&!s.chars().any(|c|matches!(c,'\u{0}'..='\u{8}'|'\u{b}'..='\u{1f}'|'\u{7f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))}
fn respond(status:StatusCode,body:Value)->Response{([(header::CACHE_CONTROL,"no-store"),(header::CONTENT_TYPE,"application/json; charset=utf-8")],(status,Json(body))).into_response()}
fn err(status:StatusCode,code:&str)->Response{respond(status,json!({"error":code}))}
fn get(h:&HeaderMap,k:header::HeaderName)->Option<&str>{let mut values=h.get_all(k).iter();let value=values.next()?.to_str().ok()?;if values.next().is_some(){None}else{Some(value)}}
fn content_type(h:&HeaderMap)->bool{
    let Some(raw)=get(h,header::CONTENT_TYPE) else{return false};
    if raw.eq_ignore_ascii_case("application/json"){return true}
    raw.split_once(';').is_some_and(|(a,b)|a.trim_end_matches(char::is_whitespace).eq_ignore_ascii_case("application/json")&&b.trim_start_matches(char::is_whitespace).eq_ignore_ascii_case("charset=utf-8"))
}
fn now()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64}
fn reserve_receipt(app:&App,id:&str,digest:&str,millis:i64)->rusqlite::Result<Option<(StatusCode,Value)>>{
    let mut conn=app.db.lock().map_err(|_|rusqlite::Error::InvalidQuery)?;
    let tx=conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM notices WHERE created < ? AND toast != 'pending'",[millis-RETENTION])?;
    let existing=tx.query_row("SELECT digest,toast FROM notices WHERE id=?",[id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))).optional()?;
    let out=match existing{
        Some((hash,toast)) if hash==digest=>Some((StatusCode::OK,json!({"id":id,"receipt":"duplicate","toast":toast}))),
        Some(_)=>Some((StatusCode::CONFLICT,json!({"error":"id_conflict"}))),
        None if tx.query_row("SELECT count(*) FROM notices",[],|row|row.get::<_,usize>(0))?>=CAP=>Some((StatusCode::SERVICE_UNAVAILABLE,json!({"error":"receipt_store_full"}))),
        None=>{
            // Reserve before any external side effect; stale pending becomes unknown at startup.
            tx.execute("INSERT INTO notices(id,digest,created,toast) VALUES (?,?,?,'pending')",params![id,digest,millis])?;
            None
        }
    };
    tx.commit()?;Ok(out)
}
async fn receive(State(app):State<Shared>,req:Request<Body>)->Response{
    // Node's listener matches the exact request target, not a query-suffixed URL.
    if req.uri().query().is_some(){return err(StatusCode::NOT_FOUND,"not_found")}
    let headers=req.headers();
    if !app.authorized(headers){return err(StatusCode::UNAUTHORIZED,"unauthorized")}
    if !content_type(headers){return err(StatusCode::UNSUPPORTED_MEDIA_TYPE,"json_required")}
    let Some(len)=get(headers,header::CONTENT_LENGTH).filter(|s|!s.is_empty()&&s.len()<=4&&s.bytes().all(|c|c.is_ascii_digit())).and_then(|s|s.parse::<usize>().ok()).filter(|n|*n>0) else{return err(StatusCode::LENGTH_REQUIRED,"content_length_required")};
    if len>CAP{return err(StatusCode::PAYLOAD_TOO_LARGE,"request_too_large")}
    let millis=now();
    let retry={
        let Ok(mut r)=app.rate.lock() else{return err(StatusCode::INTERNAL_SERVER_ERROR,"receiver_error")};
        if millis-r.0>60_000{*r=(millis,0)}
        r.1=r.1.saturating_add(1);
        (r.1>8).then(||((60_000-(millis-r.0)+999)/1000).max(1))
    };
    if let Some(seconds)=retry{let mut r=err(StatusCode::TOO_MANY_REQUESTS,"rate_limited");r.headers_mut().insert(header::RETRY_AFTER,seconds.to_string().parse().unwrap());return r}
    let Ok(_permit)=app.requests.try_acquire() else{return err(StatusCode::SERVICE_UNAVAILABLE,"busy")};
    let bytes=match tokio::time::timeout(Duration::from_secs(7),to_bytes(req.into_body(),len)).await{
      Ok(Ok(b)) if b.len()==len=>b,Ok(Ok(_))=>return err(StatusCode::BAD_REQUEST,"incomplete"),
      Ok(Err(e)) if std::error::Error::source(&e).is_some_and(|e|e.to_string().contains("length limit"))=>return err(StatusCode::PAYLOAD_TOO_LARGE,"request_too_large"),
      _=>return err(StatusCode::BAD_REQUEST,"incomplete")
    };
    let Ok(v)=serde_json::from_slice::<Value>(&bytes) else{return err(StatusCode::BAD_REQUEST,"invalid_json")};
    let parsed=v.as_object().filter(|o|o.len()==3).and_then(|o|Some((o.get("id")?.as_str()?,o.get("title")?.as_str()?,o.get("body")?.as_str()?)));
    let Some((id,title,body))=parsed.filter(|(id,t,b)|notice_id(id)&&valid_text(t,96)&&valid_text(b,512)) else{return err(StatusCode::BAD_REQUEST,"invalid_notice")};
    let digest=hex::encode(Sha256::digest(serde_json::to_vec(&[title,body]).unwrap()));
    let id=id.to_owned();let title=title.to_owned();let body=body.to_owned();
    let data=Arc::clone(&app);
    match tokio::task::spawn_blocking(move||{
        if let Some(r)=reserve_receipt(&data,&id,&digest,millis)?{return Ok::<_,rusqlite::Error>(r)}
        let mut outcome=data.toast.clone().dispatch(&id,&title,&body);
        if data.db.lock().ok().is_none_or(|db|db.execute("UPDATE notices SET toast=? WHERE id=? AND toast='pending'",params![outcome,id]).is_err()){
            outcome="unknown"
        }
        Ok((StatusCode::CREATED,json!({"id":id,"receipt":"accepted","toast":outcome})))
    }).await{
      Ok(Ok((s,b)))=>respond(s,b),_=>err(StatusCode::INTERNAL_SERVER_ERROR,"receiver_error")
    }
}
fn fixture_path(root:&Path,name:&str)->PathBuf{root.join(name)}

fn router(app:Shared)->Router{
    Router::new()
      .route("/v2/files",axum::routing::any(files::receive))
      .route("/v2/uploads",axum::routing::any(files::receive))
      .route("/v2/uploads/{id}",axum::routing::any(files::receive))
      .route("/v2/uploads/{id}/complete",axum::routing::any(files::receive))
      .route("/v2/events",axum::routing::any(events::receive))
      .route("/v1/notices",post(receive).fallback(||async{err(StatusCode::NOT_FOUND,"not_found")}))
      .fallback(||async{err(StatusCode::NOT_FOUND,"not_found")}).with_state(app)
}
fn open_app(token:&Path,v1_db:&Path,inbox:&Path,toast:toast::Mode,v2_desktop:bool)->Result<Shared,Box<dyn std::error::Error+Send+Sync>>{
    safety::identity(token,1)?;
    let b=fs::read_to_string(token)?;
    let b=b.trim();
    if !token_valid(b){return Err("invalid receiver token".into())}

    // Take the same dedicated instance lock as Node before opening or recovering V2 storage.
    let files=files::Files::setup(inbox)?;
    let events=events::Events::open(inbox,v2_desktop)?;
    { files.schema(&mut *events.db.lock().unwrap())?; }

    const STORE:&str="v1-receipts";
    let db=startup::open(STORE,v1_db)?;
    startup::batch(&db,STORE,&[
       ("PRAGMA journal_mode=WAL","PRAGMA journal_mode=WAL"),
       ("PRAGMA synchronous=FULL","PRAGMA synchronous=FULL"),
       ("PRAGMA busy_timeout=2000","PRAGMA busy_timeout=2000"),
       ("CREATE TABLE notices","CREATE TABLE IF NOT EXISTS notices (id TEXT PRIMARY KEY, digest TEXT NOT NULL, created INTEGER NOT NULL, toast TEXT NOT NULL)"),
       ("CREATE INDEX by_created","CREATE INDEX IF NOT EXISTS by_created ON notices(created)"),
       ("UPDATE stale pending toast","UPDATE notices SET toast='unknown' WHERE toast='pending'"),
    ])?;

    Ok(Arc::new(App{token:b.as_bytes().try_into()?,db:Mutex::new(db),rate:Mutex::new((0,0)),requests:Semaphore::new(16),events,files,toast}))
}
async fn tls(cert:&Path,key:&Path)->Result<axum_server::tls_rustls::RustlsConfig,Box<dyn std::error::Error+Send+Sync>>{
    safety::identity(cert,1)?;safety::identity(key,1)?;
    #[allow(deprecated)] // Matches the already deployed Watching Dot Rust toolchain/provider.
    let _=rustls::crypto::ring::default_provider().install_default();
    Ok(axum_server::tls_rustls::RustlsConfig::from_pem_file(cert,key).await?)
}
#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    let args:Vec<String>=env::args().skip(1).collect();
    if args==["--check-verified-interfaces"] {return network::read_only_validate().await}
    if args==["--managed-private"] {return production::start().await}
    if args.len()==3&&args[0]=="--managed-fixture"{return production::managed_fixture(&args[1],&args[2]).await}
    if args.len()!=3||!matches!(args[0].as_str(),"--fixture-dir"|"--fixture-private"){return Err("usage: --fixture-dir|--fixture-private <isolated fixture directory> <loopback port>".into())}
    let root=PathBuf::from(&args[1]).canonicalize()?;
    if !root.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("mixflip-rust-fixture-"))||!fixture_path(&root,"FIXTURE-ONLY").is_file(){
        return Err("not an isolated fixture directory".into())
    }
    let port=args[2].parse::<u16>()?;
    if port<=1024||matches!(port,8443|49190|18446){return Err("reserved or production port".into())}
    let cert=fixture_path(&root,"fixture-cert.pem");let key=fixture_path(&root,"fixture-key.pem");
    let config=tls(&cert,&key).await?;
    let inbox=fixture_path(&root,"fixture-inbox");
    safety::directory(&root,&inbox,true)?;
    let app=open_app(&fixture_path(&root,"fixture-token.txt"),&fixture_path(&root,"fixture-receipts.sqlite3"),&inbox,toast::Mode::Disabled,false)?;
    jsonl::start(app.clone());
    let router=router(app.clone());
    if args[0]=="--fixture-private"{return network::serve(app,router,config,port,true).await}
    let bind=SocketAddr::from((Ipv4Addr::LOCALHOST,port));
    axum_server::bind_rustls(bind,config).serve(router.into_make_service()).await?;
    Ok(())
}
