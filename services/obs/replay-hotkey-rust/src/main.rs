#![windows_subsystem = "windows"]

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{env, fs::{self, OpenOptions}, io::{self, Write}, net::TcpStream, os::windows::fs::MetadataExt, path::{Component, Path, PathBuf}, sync::atomic::{AtomicBool, Ordering}, thread, time::{Duration, SystemTime, UNIX_EPOCH}};
use tungstenite::{Message, WebSocket};

const ID: usize = 873;
const MODIFIERS: u32 = 0x4007;
const VK_S: u32 = 0x53;
const WM_HOTKEY: u32 = 0x0312;
const REPARSE: u32 = 0x400;
static BUSY: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Default)]
struct Msg { hwnd: isize, message: u32, wparam: usize, lparam: isize, time: u32, x: i32, y: i32, private: u32 }

#[link(name="user32")]
unsafe extern "system" {
    fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, key: u32) -> i32;
    fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
}

#[link(name="kernel32")]
unsafe extern "system" {
    fn ProcessIdToSessionId(pid: u32, session_id: *mut u32) -> i32;
}

fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
fn now() -> u64 { ms(SystemTime::now()) }

fn timestamp(t: u64) -> String {
    // Gregorian civil date from epoch days; preserves the UTC sortable log prefix.
    let days = (t / 86_400_000) as i64 + 719_468;
    let era = days / 146_097;
    let doe = days % 146_097;
    let yoe = (doe - doe/1460 + doe/36524 - doe/146096)/365;
    let y = yoe + era*400;
    let doy = doe - (365*yoe + yoe/4 - yoe/100);
    let mp = (5*doy + 2)/153;
    let d = doy - (153*mp + 2)/5 + 1;
    let m = mp + if mp < 10 {3} else {-9};
    let y = y + i64::from(m <= 2);
    let h = t/3_600_000%24;
    let min = t/60_000%60;
    let sec = t/1000%60;
    let frac = t%1000;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}.{frac:03}0000Z")
}

fn log(root: &Path, text: &str) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Ok(_guard) = LOCK.lock() {
        let file = root.join("hotkey.log");
        if fs::metadata(&file).is_ok_and(|m| m.len() > 196_608) { let _ = fs::write(&file, []); }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) {
            let _ = writeln!(f, "{} {}", timestamp(now()), text);
        }
    }
}
fn approved_run(s: &str) -> bool {
    s.len() == 24 && s.bytes().zip(b"0000-00-00T00-00-00-000Z").all(|(a,b)| if *b == b'0' { a.is_ascii_digit() } else { a == *b })
}
fn approved_name(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    let Some(rest) = s.strip_prefix("replay") else {return false};
    let separators = |c: char| matches!(c, ' '|'_'|'-');
    if !rest.starts_with(separators) {return false}
    let Some(body) = rest.trim_start_matches(separators).strip_prefix("desktop-").and_then(|x| x.strip_suffix(".mkv")) else {return false};
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit() || matches!(b,b'_'|b'-'))
}
fn exact_dir(dir: &Path) -> bool {
    let raw = dir.to_string_lossy().replace('/' , "\\");
    dir.is_absolute() && fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.file_attributes() & REPARSE == 0) &&
        fs::canonicalize(dir).is_ok_and(|real| {
            let r = real.to_string_lossy();
            r.strip_prefix(r"\\?\").unwrap_or(&r).eq_ignore_ascii_case(&raw)
        })
}
fn under(path: &Path, root: &Path) -> Option<Vec<String>> {
    let mut paths = path.components();
    for r in root.components() {
        let p = paths.next()?;
        if !p.as_os_str().to_string_lossy().eq_ignore_ascii_case(&r.as_os_str().to_string_lossy()) {return None}
    }
    paths.map(|p| if let Component::Normal(s)=p {Some(s.to_string_lossy().into_owned())} else {None}).collect()
}
fn safe_directory(path: &Path, managed: &Path) -> bool {
    under(path, &managed.join(".recorder-staging")).is_some_and(|s| s.len()==2 && approved_run(&s[0]) && s[1].eq_ignore_ascii_case("Desktop")) && exact_dir(path)
}
fn recent(path: &Path, legacy_root: &Path, managed: &Path, at: u64) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()).filter(|s| approved_name(s)) else {return false};
    let check = |p: &Path| fs::metadata(p).is_ok_and(|f| f.is_file() && f.len()>0 && f.modified().is_ok_and(|t| (at.saturating_sub(650)..=now()+200).contains(&ms(t))));
    if check(&managed.join("Desktop").join("Replay").join(name)) {return true}
    let permitted = under(path, &legacy_root.join("staging")).is_some_and(|x| !x.is_empty()) ||
        under(path, &managed.join(".recorder-staging")).is_some_and(|x| x.len()==3 && approved_run(&x[0]) && x[1].eq_ignore_ascii_case("Desktop"));
    permitted && check(path)
}

type AnyError = Box<dyn std::error::Error + Send + Sync>;
fn bad(msg: &'static str) -> AnyError { io::Error::other(msg).into() }
fn hash(s:&str) -> String { STANDARD.encode(Sha256::digest(s.as_bytes())) }
fn emit(ws:&mut WebSocket<TcpStream>, value:Value) -> Result<(),AnyError> { ws.send(Message::Text(value.to_string().into()))?; Ok(()) }
fn read(ws:&mut WebSocket<TcpStream>, deadline:u64) -> Result<Value,AnyError> {
    loop {
        let left=deadline.saturating_sub(now());
        if left==0 {return Err(bad("deadline"))}
        ws.get_mut().set_read_timeout(Some(Duration::from_millis(left)))?;
        match ws.read()? {
            Message::Text(s)=>return Ok(serde_json::from_str(&s)?),
            Message::Close(_)=>return Err(bad("closed")),
            _=>{}
        }
    }
}
struct Obs { ws: WebSocket<TcpStream>, deadline:u64, id:u32 }
impl Obs {
    fn connect(addr: std::net::SocketAddr, secret:&str, deadline:u64) -> Result<Self,AnyError> {
        if !addr.ip().is_loopback(){return Err(bad("nonlocal OBS"))}
        let stream=TcpStream::connect_timeout(&addr,Duration::from_millis(1500))?;
        stream.set_read_timeout(Some(Duration::from_millis(1500)))?;
        stream.set_write_timeout(Some(Duration::from_millis(1500)))?;
        let (mut ws,_)=tungstenite::client(format!("ws://{addr}"),stream).map_err(|_| bad("websocket handshake"))?;
        let hello=read(&mut ws,deadline)?;
        if hello["op"] != 0 {return Err(bad("unexpected greeting"))}
        let auth=&hello["d"]["authentication"];
        let salt=auth["salt"].as_str().ok_or_else(||bad("salt missing"))?;
        let challenge=auth["challenge"].as_str().ok_or_else(||bad("challenge missing"))?;
        let response=hash(&format!("{}{challenge}",hash(&format!("{secret}{salt}"))));
        emit(&mut ws,json!({"op":1,"d":{"rpcVersion":1,"eventSubscriptions":0,"authentication":response}}))?;
        if read(&mut ws,deadline)?["op"] != 2 {return Err(bad("authentication rejected"))}
        Ok(Self{ws,deadline,id:0})
    }
    fn request(&mut self, kind:&str)->Result<Value,AnyError>{
        self.id+=1;
        let id=self.id.to_string();
        emit(&mut self.ws,json!({"op":6,"d":{"requestType":kind,"requestId":id}}))?;
        loop {
            let m=read(&mut self.ws,self.deadline)?;
            let d=&m["d"];
            if m["op"]==7 && d["requestId"]==id {
                if d["requestStatus"]["result"]!=true {return Err(bad("OBS rejected request"))}
                return Ok(d["responseData"].clone())
            }
        }
    }
    fn current(&mut self)->Result<String,AnyError>{
        Ok(self.request("GetLastReplayBufferReplay")?["savedReplayPath"].as_str().unwrap_or_default().to_owned())
    }
}

fn handle(obs:&mut Obs, at:u64, root:&Path, managed:&Path)->Result<&'static str,AnyError>{
    if obs.request("GetReplayBufferStatus")?["outputActive"] != true {return Ok("buffer-off")}
    let before=obs.current()?;
    if recent(Path::new(&before),root,managed,at){return Ok("already-saved")}
    thread::sleep(Duration::from_millis((at+1300).saturating_sub(now())));
    let after=obs.current()?;
    if recent(Path::new(&after),root,managed,at) || (!after.is_empty() && !before.is_empty() && after!=before) {return Ok("already-saved")}
    let dir=obs.request("GetRecordDirectory")?;
    if !dir["recordDirectory"].as_str().is_some_and(|x|safe_directory(Path::new(x),managed)) {return Ok("save-not-confirmed")}
    obs.request("SaveReplayBuffer")?;
    for _ in 0..12 {
        thread::sleep(Duration::from_millis(250));
        let after=obs.current()?;
        if !after.is_empty() && after!=before && recent(Path::new(&after),root,managed,at) {return Ok("saved")}
    }
    Ok("save-not-confirmed")
}

fn dispatch(at:u64, root:&Path)->&'static str{
    if !(now().saturating_sub(5000)..=now()+500).contains(&at) {return "save-not-confirmed"}
    let Some(project)=root.parent() else {return "handler-unavailable"};
    let cfg=project.join("Desktop/config/obs-studio/plugin_config/obs-websocket/config.json");
    let Some(cfg)=fs::read_to_string(cfg).ok().and_then(|x| serde_json::from_str::<Value>(&x).ok()) else {return "obs-unavailable"};
    if cfg["server_port"]!=28615 || cfg["auth_required"]!=true {return "obs-unavailable"}
    let Some(secret)=cfg["server_password"].as_str().filter(|x| !x.is_empty()) else {return "obs-unavailable"};
    match Obs::connect("127.0.0.1:28615".parse().unwrap(),secret,now()+10_000){
        Ok(mut obs)=>handle(&mut obs,at,project,Path::new(r"D:\OBS_Replay\Managed")).unwrap_or("save-not-confirmed"),
        Err(_)=>"obs-unavailable",
    }
}

struct BusyGuard;
impl Drop for BusyGuard { fn drop(&mut self) { BUSY.store(false,Ordering::Release) } }

fn run(root:PathBuf, fixture:bool)->i32{
    // Fixture selects a different key and has no path to the production dispatcher.
    let key=if fixture {0x87} else {VK_S}; // F24 instead of S
    if unsafe{RegisterHotKey(0,ID as i32,MODIFIERS,key)}==0 {
        log(&root,&format!("registration-failed-{}",io::Error::last_os_error().raw_os_error().unwrap_or(0)));
        return 3
    }
    let pid=std::process::id();
    let mut session=0;
    unsafe {ProcessIdToSessionId(pid,&mut session)};
    log(&root,&format!("registered pid={pid} session={session}"));
    let code=loop {
        let mut m=Msg::default();
        let result=unsafe{GetMessageW(&mut m,0,0,0)};
        if result<=0 {break if result==0 {0} else {1}}
        if m.message!=WM_HOTKEY || m.wparam!=ID || BUSY.swap(true,Ordering::AcqRel) {continue}
        let at=now();
        log(&root,"hotkey");
        if fixture {log(&root,"fixture-only"); break 0}
        let root=root.clone();
        if thread::Builder::new().spawn(move||{
            let _guard=BusyGuard;
            log(&root,dispatch(at,&root));
        }).is_err() { BUSY.store(false,Ordering::Release); }
    };
    unsafe{UnregisterHotKey(0,ID as i32)};
    code
}

fn main(){
    let args:Vec<_>=env::args_os().skip(1).collect();
    let root=env::current_exe().ok().and_then(|p|p.parent().map(Path::to_owned));
    let Some(root)=root else {std::process::exit(2)};
    let (root,fixture)=match args.as_slice(){
        []=>(root,false),
        [flag,path] if flag=="--fixture"=>{
            let dir=PathBuf::from(path);
            if !exact_dir(&dir) || fs::read_to_string(dir.join("fixture-only.flag")).as_deref().ok()!=Some("REPLAY-HOTKEY-FIXTURE") {std::process::exit(2)}
            (dir,true)
        },
        _=>std::process::exit(2),
    };
    std::process::exit(run(root,fixture))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn rules(){
        assert!(approved_run("2026-12-14T11-00-00-000Z"));
        assert!(!approved_run("2026-12-14T11:00:00.000Z"));
        assert!(approved_name("Replay Desktop-2026-12-14_11-00-00.mkv"));
        assert!(!approved_name("Replay Camera-2026-12-14_11-00-00.mkv"));
        assert!(!approved_name("ReplayDesktop-2026-12-14_11-00-00.mkv"));
        assert_eq!(timestamp(0),"1970-01-01T00:00:00.0000000Z");
        assert!(under(Path::new(r"d:\obs_replay\managed\Desktop"),Path::new(r"D:\OBS_REPLAY\Managed")).is_some());
    }
}

#[cfg(test)]
mod protocol_tests {
    use super::*;
    use std::net::TcpListener;

    fn run_fake(buffer: bool) {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();
        // Never run the fake on the application's configured OBS port.
        assert_ne!(addr.port(),28615);
        let server=thread::spawn(move||{
            let (stream,_)=listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut ws=tungstenite::accept(stream).unwrap();
            emit(&mut ws,json!({"op":0,"d":{"authentication":{"salt":"fake-salt","challenge":"fake-challenge"}}})).unwrap();
            let deadline=now()+5_000;
            let p=read(&mut ws,deadline).unwrap();
            assert_eq!(p["op"],1);
            assert_eq!(p["d"]["authentication"],hash(&format!("{}fake-challenge",hash("fake-passwordfake-salt"))));
            emit(&mut ws,json!({"op":2,"d":{}})).unwrap();
            let kinds=if buffer { &["GetReplayBufferStatus","GetLastReplayBufferReplay","GetLastReplayBufferReplay","GetRecordDirectory"][..] } else { &["GetReplayBufferStatus"][..] };
            for kind in kinds {
                let m=read(&mut ws,deadline).unwrap();
                assert_eq!(m["d"]["requestType"],*kind);
                let payload=match *kind {
                    "GetReplayBufferStatus"=>json!({"outputActive":buffer}),
                    "GetRecordDirectory"=>json!({"recordDirectory":"C:/Not-A-Fixture-Recording-Path"}),
                    _=>json!({}),
                };
                emit(&mut ws,json!({"op":7,"d":{"requestId": m["d"]["requestId"],"requestStatus":{"result":true},"responseData":payload}})).unwrap();
            }
            // A closed client is acceptable; any additional RPC is not.
            assert!(read(&mut ws,deadline).is_err());
        });
        let mut obs=Obs::connect(addr,"fake-password",now()+5_000).unwrap();
        let path=Path::new(r"C:\WatchingDot-Not-A-Real-Path");
        let result=handle(&mut obs, now().saturating_sub(1400), path, path).unwrap();
        assert_eq!(result,if buffer {"save-not-confirmed"}else{"buffer-off"});
        drop(obs);
        server.join().unwrap();
    }
    #[test] fn authenticated_fixture_rejects_out_of_scope_directory(){run_fake(true)}
    #[test] fn authenticated_fixture_replay_buffer_off(){run_fake(false)}
}
