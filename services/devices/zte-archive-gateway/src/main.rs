use axum::{
    Json, Router, body::{Body, Bytes, to_bytes}, extract::{ConnectInfo, Path, State},
    http::{HeaderMap, Method, StatusCode, header}, response::{IntoResponse, Response},
    routing::{any, get, post},
};
use axum_server::tls_rustls::RustlsConfig;
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet, fs::{self, File, OpenOptions}, io::{Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr}, path::{Path as FsPath, PathBuf},
    sync::{Arc, Mutex}, time::{SystemTime, UNIX_EPOCH}
};
use subtle::ConstantTimeEq;

const CHUNK: usize = 4 * 1024 * 1024;
const MAX: u64 = 1400 * 1024 * 1024;
const RESERVE: u64 = 5 * 1024 * 1024 * 1024;
const HEARTBEAT: u64 = 20_000;
const LEASE: u64 = 18_000;
type Shared = Arc<Gateway>;
type Result<T> = std::result::Result<T, HttpError>;

#[derive(Debug)]
struct HttpError(u16, &'static str);
impl IntoResponse for HttpError{
    fn into_response(self)->Response{
        answer(self.0,json!({"error":self.1}))
    }
}
fn answer(code:u16,v:Value)->Response{
    (StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
     [(header::CACHE_CONTROL,"no-store")],Json(v)).into_response()
}
fn err(code:u16,msg:&'static str)->HttpError{HttpError(code,msg)}
fn ioerr(e: std::io::Error)->HttpError{eprintln!("archive I/O: {:?} {:?}",e.kind(),e.raw_os_error());err(500,"archive_io_failed")}
fn millis()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Config{
    host:Ipv4Addr, port:u16, ops_port:u16, archive_root:PathBuf, key:PathBuf, cert:PathBuf,
    device_token:String, ops_token:String, device_peer:Option<Ipv4Addr>,
}
fn valid_token(s:&str)->bool {
    (32..=128).contains(&s.len())&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'))
}
fn allowed_bind(addr:Ipv4Addr)->bool{
    matches!(addr.octets(),[127,0,0,1]|[192,168,3,100]|[192,168,3,17]|[10,1,1,1]|[100,117,125,75])
}
fn canonical_archive(input:&FsPath)->std::result::Result<PathBuf,Box<dyn std::error::Error>>{
    if !input.is_absolute()||input.components().any(|p|matches!(p,std::path::Component::CurDir|std::path::Component::ParentDir))
        {return Err("archive must be a dedicated, absolute path".into())}
    #[cfg(windows)]
    if input.components().count()<3||!input.to_string_lossy().to_ascii_lowercase().starts_with(r"d:\"){
        return Err("archive must be a dedicated directory on D".into());
    }
    #[cfg(not(windows))]
    return Err("the Big gateway is configured exclusively for Windows D:".into());
    #[cfg(windows)]
    {
        fs::create_dir_all(input)?;
        let canonical=fs::canonicalize(input)?;
        let label=canonical.to_string_lossy();
        let checked=label.strip_prefix(r"\\?\").unwrap_or(&label);
        if !checked.eq_ignore_ascii_case(&input.to_string_lossy())||fs::symlink_metadata(input)?.file_type().is_symlink(){
            return Err("archive path resolves outside the configured D directory".into());
        }
        Ok(input.to_path_buf())
    }
}
#[cfg(windows)]
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(dir:*const u16, avail:*mut u64, total:*mut u64, free:*mut u64)->i32;
    fn CreateFileW(name:*const u16,access:u32,share:u32,attrs:*const std::ffi::c_void,disposition:u32,flags:u32,template:isize)->isize;
    fn CloseHandle(handle:isize)->i32;
}
#[cfg(windows)]
fn available(path:&FsPath)->Result<u64>{
    use std::os::windows::ffi::OsStrExt;
    let dir:Vec<u16>=path.as_os_str().encode_wide().chain([0]).collect();
    let mut avail:u64=0;
    if unsafe{GetDiskFreeSpaceExW(dir.as_ptr(),&mut avail,std::ptr::null_mut(),std::ptr::null_mut())}==0{
        return Err(err(500,"archive_free_space_unavailable"));
    }
    Ok(avail)
}
#[cfg(not(windows))]
fn available(_: &FsPath)->Result<u64>{Err(err(500,"not_windows"))}

#[derive(Clone,Serialize,Deserialize)]
#[serde(rename_all="kebab-case")]
enum Phase{Off,Starting,Recording,Cooling,WaitingSafe,Error}
#[derive(Clone,Copy,Serialize,Deserialize,PartialEq)]
#[serde(rename_all="lowercase")]
enum Action{Start,Stop,Restart}
#[derive(Clone,Copy,Serialize,Deserialize)]
#[serde(rename_all="lowercase")]
enum Outcome{Accepted,Failed,Expired}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MobileAck{id:String,outcome:Outcome}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckIn{phase:Phase,enabled:bool,temp:Option<f64>,thermal:Option<u8>,queued:u32,ack:Option<MobileAck>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
struct Telemetry{phase:Phase,enabled:bool,temp:Option<f64>,thermal:Option<u8>,queued:u32,last_seen:u64}
#[derive(Clone,Serialize)]
struct Command{id:String,action:Action,expires:u64}
#[derive(Serialize)]
struct Receipt{id:String,action:Action,outcome:Outcome,at:u64}
#[derive(Default)]
struct Control{telemetry:Option<Telemetry>,pending:Option<Command>,receipt:Option<Receipt>}
impl Control{
    fn roll(&mut self,now:u64){
        if self.pending.as_ref().is_some_and(|p|now>=p.expires){
            if let Some(p)=self.pending.take(){self.receipt=Some(Receipt{id:p.id,action:p.action,outcome:Outcome::Expired,at:now})}
        }
    }
    fn online(&self,now:u64)->bool{
        self.telemetry.as_ref().is_some_and(|s|now.saturating_sub(s.last_seen)<=HEARTBEAT)
    }
}

struct Gateway{
    cfg:Config,control:Mutex<Control>, uploads:Mutex<HashSet<String>>,
}
impl Gateway{
    fn authenticate(&self,h:&HeaderMap,peer:SocketAddr,ops:bool)->Result<()>{
        let loopback=IpAddr::V4(Ipv4Addr::LOCALHOST);
        if h.contains_key(header::ORIGIN)||h.contains_key("sec-fetch-site"){return Err(err(403,"browser_not_allowed"))}
        if ops&&peer.ip()!=loopback||!ops&&self.cfg.device_peer.is_some_and(|ip|IpAddr::V4(ip)!=peer.ip()){
            return Err(err(401,"unauthorized"))
        }
        let expect=if ops{&self.cfg.ops_token}else{&self.cfg.device_token};
        let got=h.get(header::AUTHORIZATION).and_then(|v|v.to_str().ok()).and_then(|v|v.strip_prefix("Bearer ")).unwrap_or("");
        if expect.as_bytes().ct_eq(got.as_bytes()).into(){Ok(())}else{Err(err(401,"unauthorized"))}
    }
    fn reserve(s:Shared,hash:&str)->Result<ArchiveGuard>{
        let mut lock=s.uploads.lock().unwrap();
        if lock.len()>=2||!lock.insert(hash.to_owned()){return Err(err(423,"archive_busy"))}
        drop(lock);
        Ok(ArchiveGuard{s,hash:hash.to_owned()})
    }
}
struct ArchiveGuard{s:Shared,hash:String}
impl Drop for ArchiveGuard{fn drop(&mut self){self.s.uploads.lock().unwrap().remove(&self.hash);}}

fn length(h:&HeaderMap)->Result<usize>{
    h.get(header::CONTENT_LENGTH).and_then(|s|s.to_str().ok()).and_then(|s|s.parse::<usize>().ok())
        .ok_or_else(||err(411,"content_length_required"))
}
async fn read_body(h:&HeaderMap,body:Body,limit:usize)->Result<Bytes>{
    let count=length(h)?;
    if count>limit{return Err(err(413,"invalid_body_length"))}
    let bytes=tokio::time::timeout(std::time::Duration::from_secs(28),to_bytes(body,limit)).await
        .map_err(|_|err(408,"body_timeout"))?.map_err(|_|err(400,"incomplete_body"))?;
    if bytes.len()!=count{return Err(err(400,"incomplete_body"))}
    Ok(bytes)
}
async fn read_json<T:serde::de::DeserializeOwned>(h:&HeaderMap,body:Body)->Result<T>{
    let b=read_body(h,body,8192).await?;
    serde_json::from_slice(&b).map_err(|_|err(400,"bad_json"))
}
async fn checkin(State(s):State<Shared>,ConnectInfo(peer):ConnectInfo<SocketAddr>,h:HeaderMap,body:Body)->Result<Response>{
    s.authenticate(&h,peer,false)?;
    let v:CheckIn=read_json(&h,body).await?;
    if v.temp.is_some_and(|t|!( -30.0..=80.0).contains(&t))||v.thermal.is_some_and(|t|t>6)||v.queued>100_000{
        return Err(err(400,"bad_telemetry"));
    }
    let now=millis();
    let mut ct=s.control.lock().unwrap();ct.roll(now);
    if let Some(ack)=v.ack{
        if !matches!(ack.outcome,Outcome::Expired)&&ct.pending.as_ref().is_some_and(|p|p.id==ack.id){
            if let Some(p)=ct.pending.take(){
                ct.receipt=Some(Receipt{id:p.id,action:p.action,outcome:ack.outcome,at:now});
            }
        }
    }
    ct.telemetry=Some(Telemetry{phase:v.phase,enabled:v.enabled,temp:v.temp,thermal:v.thermal,queued:v.queued,last_seen:now});
    Ok(answer(200,json!({"command":ct.pending})))
}
async fn ops_state(State(s):State<Shared>,ConnectInfo(peer):ConnectInfo<SocketAddr>,h:HeaderMap)->Result<Response>{
    s.authenticate(&h,peer,true)?;
    let now=millis();let mut ct=s.control.lock().unwrap();ct.roll(now);
    Ok(answer(200,json!({"online":ct.online(now),"telemetry":ct.telemetry,"pending":ct.pending,"receipt":ct.receipt})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpsRequest{action:Action}
async fn ops_action(State(s):State<Shared>,ConnectInfo(peer):ConnectInfo<SocketAddr>,h:HeaderMap,body:Body)->Result<Response>{
    s.authenticate(&h,peer,true)?;
    let OpsRequest{action}=read_json(&h,body).await?;
    let now=millis();let mut ct=s.control.lock().unwrap();ct.roll(now);
    if !ct.online(now){return Err(err(409,"phone_not_armed_or_offline"))}
    if ct.pending.is_some()&&action!=Action::Stop{return Err(err(409,"command_already_pending"))}
    let mut bytes=[0u8;16];OsRng.fill_bytes(&mut bytes);
    let key=hex::encode(bytes);
    let id=format!("{}-{}-{}-{}-{}",&key[..8],&key[8..12],&key[12..16],&key[16..20],&key[20..]);
    let command=Command{id,action,expires:now+LEASE};
    ct.pending=Some(command.clone());
    Ok(answer(202,json!(command)))
}

enum ArchiveMethod{Get,Put{offset:u64,chunk:Bytes},Commit}
fn size(p:&FsPath)->Result<Option<u64>>{
    match fs::symlink_metadata(p){
        Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>Ok(Some(m.len())),
        Ok(_)=>Err(err(409,"unexpected_archive_entry")),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>{eprintln!("archive metadata: {:?}",e.raw_os_error());Err(ioerr(e))},
    }
}
fn ack(sha:&str,offset:u64,confirmed:bool)->Response{answer(200,json!({"sha256":sha,"offset":offset,"confirmed":confirmed}))}
fn archive_sync(dir:&FsPath,sha:&str,total:u64,op:ArchiveMethod)->Result<Response>{
    let final_path=dir.join(format!("zte-{sha}.mp4"));let temp=dir.join(format!("zte-{sha}.part"));
    if let Some(full)=size(&final_path)?{
        if full!=total{return Err(err(409,"archive_size_conflict"))}
        return Ok(ack(sha,total,true))
    }
    let local=size(&temp)?.unwrap_or(0);
    if local>total{return Err(err(409,"archive_size_conflict"))}
    match op{
        ArchiveMethod::Get=>Ok(ack(sha,local,false)),
        ArchiveMethod::Put{offset,chunk}=>{
            let n=chunk.len() as u64;
            if offset!=local{return Ok(ack(sha,local,false))}
            if offset==0&&chunk.get(4..8)!=Some(b"ftyp"){return Err(err(400,"invalid_mp4"))}
            if available(dir)?<RESERVE+n{return Err(err(507,"archive_disk_reserve"))}
            let mut file=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&temp).map_err(|e|{eprintln!("archive open: {:?}",e.raw_os_error());ioerr(e)})?;
            if file.metadata().map_err(ioerr)?.len()!=local{return Err(err(409,"offset_changed"))}
            let save=(||->std::io::Result<()>{
                file.seek(SeekFrom::Start(local))?;file.write_all(&chunk)?;file.sync_all()
            })();
            if let Err(e)=save{eprintln!("archive write: {:?}",e.raw_os_error());let _=file.set_len(local);return Err(ioerr(e))}
            Ok(ack(sha,local+n,false))
        },
        ArchiveMethod::Commit=>{
            if local!=total{return Err(err(409,"archive_incomplete"))}
            let mut file=File::open(&temp).map_err(ioerr)?;
            let mut hasher=Sha256::new();let mut b=vec![0u8;256*1024];
            loop {let n=file.read(&mut b).map_err(ioerr)?;if n==0{break}hasher.update(&b[..n]);}
            drop(file);
            if hex::encode(hasher.finalize())!=sha{fs::remove_file(&temp).map_err(ioerr)?;return Err(err(422,"checksum_mismatch"))}
            fs::rename(&temp,&final_path).map_err(ioerr)?;
            Ok(ack(sha,total,true))
        }
    }
}
async fn dispatch_archive(s:Shared,peer:SocketAddr,h:HeaderMap,sha:String,total:u64,method:Method,body:Body,commit:bool)->Result<Response>{
    s.authenticate(&h,peer,false)?;
    if sha.len()!=64||!sha.bytes().all(|x|x.is_ascii_digit()||(b'a'..=b'f').contains(&x))||!(128..=MAX).contains(&total){
        return Err(err(400,"invalid_archive_identity"))
    }
    let lock=Gateway::reserve(s.clone(),&sha)?;
    let work=match (method,commit){
        (Method::GET,false)=>ArchiveMethod::Get,
        (Method::POST,true)=>ArchiveMethod::Commit,
        (Method::PUT,false)=>{
            let at:u64=h.get("x-segment-offset").and_then(|s|s.to_str().ok()).and_then(|s|s.parse().ok())
                .ok_or_else(||err(400,"invalid_offset"))?;
            let n=length(&h)?;
            if n==0||n>CHUNK||at.checked_add(n as u64).is_none_or(|end|end>total){return Err(err(400,"bad_offset_or_size"))}
            ArchiveMethod::Put{offset:at,chunk:read_body(&h,body,CHUNK).await?}
        },
        _=>return Err(err(405,"method_not_allowed"))
    };
    tokio::task::spawn_blocking(move||{let _lock=lock;archive_sync(&s.cfg.archive_root,&sha,total,work)})
        .await.map_err(|_|err(500,"archive_worker_failed"))?
}
async fn archive(State(s):State<Shared>,ConnectInfo(peer):ConnectInfo<SocketAddr>,Path((sha,total)):Path<(String,u64)>,method:Method,h:HeaderMap,body:Body)->Result<Response>{
    dispatch_archive(s,peer,h,sha,total,method,body,false).await
}
async fn commit(State(s):State<Shared>,ConnectInfo(peer):ConnectInfo<SocketAddr>,Path((sha,total)):Path<(String,u64)>,method:Method,h:HeaderMap,body:Body)->Result<Response>{
    dispatch_archive(s,peer,h,sha,total,method,body,true).await
}

#[cfg(windows)]
fn diagnose_open(dir:&FsPath,nonce:&str){
    use std::os::windows::ffi::OsStrExt;
    for (name,read) in [("std-write",false),("std-rw",true)] {
        let p=dir.join(format!(".zte-gateway-probe-{nonce}-{name}.part"));
        match OpenOptions::new().read(read).write(true).create_new(true).open(&p) {
            Ok(f)=>{drop(f); println!("{name}: success; cleanup={:?}",fs::remove_file(&p).is_ok());},
            Err(e)=>println!("{name}: {:?} {:?}",e.kind(),e.raw_os_error()),
        }
    }
    for (name,access) in [("win32-write",0x40000000),("win32-rw",0xC0000000)] {
        let p=dir.join(format!(".zte-gateway-probe-{nonce}-{name}.part"));
        let wide:Vec<u16>=p.as_os_str().encode_wide().chain([0]).collect();
        let handle=unsafe{CreateFileW(wide.as_ptr(),access,7,std::ptr::null(),1,0x80,0)};
        if handle != -1 {
            unsafe{CloseHandle(handle)};
            println!("{name}: success; cleanup={:?}",fs::remove_file(&p).is_ok());
        } else {
            let e=std::io::Error::last_os_error();
            println!("{name}: {:?} {:?}",e.kind(),e.raw_os_error());
        }
    }
}

fn preflight(dir:&FsPath)->std::result::Result<(),Box<dyn std::error::Error>>{
    if available(dir).map_err(|_|"disk free-space check failed")?<RESERVE+1024{return Err("D archive reserve is too low".into())}
    let mut bytes=[0u8;16];OsRng.fill_bytes(&mut bytes);
    let unique=hex::encode(bytes);
    #[cfg(windows)]
    diagnose_open(dir,&unique);
    let pending=dir.join(format!(".zte-gateway-probe-{unique}.part"));
    let checked=dir.join(format!(".zte-gateway-probe-{unique}.verified"));
    let mut f=OpenOptions::new().create_new(true).read(true).write(true).open(&pending)
        .map_err(|e|format!("D archive create probe: {e}"))?;
    let result=(||->std::io::Result<()>{
        f.write_all(b"ZTE archive preflight")?;f.sync_all()?;drop(f);
        fs::rename(&pending,&checked)?;
        if fs::read(&checked)?!=b"ZTE archive preflight"{return Err(std::io::Error::other("probe read does not match"))}
        fs::remove_file(&checked)
    })();
    if let Err(e)=result{
        for own in [&pending,&checked]{let _=fs::remove_file(own);}
        return Err(format!("D archive write/read/rename probe: {e}").into());
    }
    println!("Verified: native gateway can create, sync, rename and read the dedicated D archive.");
    Ok(())
}

#[tokio::main]
async fn main()->std::result::Result<(),Box<dyn std::error::Error>>{
    let mut args=std::env::args_os().skip(1);
    let config=args.next().ok_or("private configuration path required")?;
    let only_preflight=match args.next() {
        None=>false,
        Some(a) if a=="--preflight"=>true,
        Some(_)=>return Err("unknown argument".into()),
    };
    if args.next().is_some(){return Err("unexpected extra argument".into())}
    let mut cfg:Config=serde_json::from_slice(&fs::read(config)?)?;
    if !allowed_bind(cfg.host)||cfg.port<1024||cfg.ops_port<1024||cfg.ops_port==cfg.port||
       !valid_token(&cfg.device_token)||!valid_token(&cfg.ops_token)||cfg.device_token==cfg.ops_token{
        return Err("invalid private listener or token configuration".into())
    }
    cfg.archive_root=canonical_archive(&cfg.archive_root).map_err(|e|format!("archive preflight: {e}"))?;
    rustls::crypto::ring::default_provider().install_default().map_err(|_|"TLS provider unavailable")?;
    let tls=RustlsConfig::from_pem_file(&cfg.cert,&cfg.key).await.map_err(|e|format!("TLS files: {e}"))?;
    if only_preflight{return preflight(&cfg.archive_root);}
    let public_addr=SocketAddr::from((cfg.host,cfg.port));
    let internal_addr=SocketAddr::from((Ipv4Addr::LOCALHOST,cfg.ops_port));
    let device_socket=std::net::TcpListener::bind(public_addr).map_err(|e|format!("device listener: {e}"))?;
    device_socket.set_nonblocking(true)?;
    let internal_socket=tokio::net::TcpListener::bind(internal_addr).await.map_err(|e|format!("ops listener: {e}"))?;
    let state=Arc::new(Gateway{cfg,control:Mutex::new(Control::default()),uploads:Mutex::new(HashSet::new())});
    let phone=Router::new().route("/device/v1/state",post(checkin))
        .route("/device/v1/archive/{sha}/{total}",any(archive))
        .route("/device/v1/archive/{sha}/{total}/commit",post(commit)).with_state(state.clone());
    let ops=Router::new().route("/ops/v1/state",get(ops_state)).route("/ops/v1/action",post(ops_action)).with_state(state);
    println!("ZTE private archive/control gateway listening");
    let edge=axum_server::from_tcp_rustls(device_socket,tls)?.serve(phone.into_make_service_with_connect_info::<SocketAddr>());
    let local=axum::serve(internal_socket,ops.into_make_service_with_connect_info::<SocketAddr>());
    tokio::select!{r=edge=>r?,r=local=>r?}
    Ok(())
}