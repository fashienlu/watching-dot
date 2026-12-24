//! Exact router over an ephemeral private loopback TCP listener. No live service, database or identity.
use super::*;
use tokio::io::{AsyncReadExt,AsyncWriteExt};
use wd_messaging_rust::{Store,routes::Adapter};

fn fixture(scope:network::Scope,passwordless:bool,auth:Option<Auth>)->Shared{
    Arc::new(App{scope,root:PathBuf::new(),assets:PathBuf::new(),page:"fixture".into(),auth,flutter_home:false,passwordless,
        sessions:Mutex::new(SessionCache::default()),limits:Mutex::new(Attempt{count:0,until:Instant::now()}),
        login_slot:Mutex::new(()),snapshot:RwLock::new(Value::Null),ops:Arc::new(operations::Queue::new(false)),
        devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default()})
}
async fn serve(a:Shared,scope:network::Scope,mobile:Option<Adapter>)->(SocketAddr,tokio::task::JoinHandle<()>){
    let l=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr=l.local_addr().unwrap();
    let task=tokio::spawn(async move{
        axum::serve(l,router_with_receiver_control(a,scope,mobile,false).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap()
    });
    (addr,task)
}
async fn request(addr:SocketAddr,method:&str,path:&str,host:&str,headers:&str,body:&str)->String{
    let mut s=tokio::net::TcpStream::connect(addr).await.unwrap();
    let message=format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",body.len());
    s.write_all(message.as_bytes()).await.unwrap();
    let mut bytes=Vec::new();
    tokio::time::timeout(Duration::from_secs(5),s.read_to_end(&mut bytes)).await.unwrap().unwrap();
    String::from_utf8(bytes).unwrap()
}
fn code(reply:&str)->&str{reply.split_whitespace().nth(1).unwrap()}
fn session(reply:&str)->Option<String>{
    reply.split("\r\n\r\n").next()?.lines().find_map(|line|{
        let (name,value)=line.split_once(':')?;
        if !name.eq_ignore_ascii_case("set-cookie"){return None}
        value.trim().strip_prefix("__Host-wd-rust=")?.split(';').next().map(str::to_owned)
    })
}
fn cookies(reply:&str)->bool{reply.split("\r\n\r\n").next().unwrap().to_ascii_lowercase().contains("set-cookie:")}
const HOST:&str="127.0.0.1:19447";
const ASSET:&str="/react/assets/watchdog-icon.svg";
fn auth_header(token:&str)->String{format!("Cookie: __Host-wd-rust={token}\r\n")}
fn mobile_fixture()->(Adapter,String){
    const ID:&str="synthetic-device-session-fixture";
    let mut st=Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let t=st.login_device(ID,(now()/1000) as i64).unwrap().token;
    let a=Adapter::new(st,Arc::new(|ip,h|ip.is_loopback()&&h.get("host").is_some_and(|v|v==HOST)),
        Arc::new(|_,_|Box::pin(async{false})))
        .with_mobile_peer(Arc::new(|ip,id|Box::pin(async move{ip.is_loopback()&&id==ID})),Arc::new(|id|id==ID));
    (a,t)
}
#[tokio::test]
async fn exact_router_trusted_get_head_and_mobile_pressure(){
    let scope=network::Scope{port:19447,private:false};
    let a=fixture(scope,true,None);
    let (adapter,mobile_token)=mobile_fixture();
    let (addr,task)=serve(a.clone(),scope,Some(adapter)).await;
    assert_eq!(code(&request(addr,"GET","/wd",HOST,"Origin: https://outside.example\r\nSec-Fetch-Site: cross-site\r\n","").await),"403");
    assert_eq!(code(&request(addr,"GET","/wd","foreign.invalid:19447","","").await),"421");
    for _ in 0..96{
        let r=request(addr,"HEAD","/wd",HOST,"","").await;
        assert_eq!(code(&r),"200");assert!(!cookies(&r));
    }
    assert_eq!(a.sessions.lock().await.len(),0);
    let main=request(addr,"GET","/wd",HOST,"","").await;
    assert_eq!(code(&main),"200");
    let kept=session(&main).unwrap();
    assert_eq!(code(&request(addr,"GET",ASSET,HOST,&auth_header(&kept),"").await),"200");
    let first_unused=session(&request(addr,"GET","/wd",HOST,"","").await).unwrap();
    for _ in 0..150{
        let r=request(addr,"GET","/wd",HOST,"","").await;
        assert_eq!(code(&r),"200");assert!(session(&r).is_some());
        assert!(a.sessions.lock().await.len()<=64);
    }
    assert_eq!(a.sessions.lock().await.len(),64);
    assert_eq!(code(&request(addr,"GET",ASSET,HOST,&auth_header(&first_unused),"").await),"401");
    assert_eq!(code(&request(addr,"GET",ASSET,HOST,&auth_header(&kept),"").await),"200");
    let csrf_bad=request(addr,"POST","/logout",HOST,&format!("{}Content-Type: application/x-www-form-urlencoded\r\n",auth_header(&kept)),"form_token=wrong").await;
    assert_eq!(code(&csrf_bad),"403");
    let native=format!("Authorization: Bearer {mobile_token}\r\n");
    assert_eq!(code(&request(addr,"POST","/api/wd/v1/mobile-console-session",HOST,"Origin: https://outside.example\r\n","").await),"403");
    assert_eq!(code(&request(addr,"POST","/api/wd/v1/mobile-console-session",HOST,"Authorization: Bearer invalid\r\n","").await),"401");
    for _ in 0..7{
        let r=request(addr,"POST","/api/wd/v1/mobile-console-session",HOST,&native,"").await;
        assert_eq!(code(&r),"204");let token=session(&r).unwrap();
        assert_eq!(code(&request(addr,"GET",ASSET,HOST,&auth_header(&token),"").await),"200");
        assert_eq!(a.sessions.lock().await.len(),64);
    }
    // Existing native anti-abuse budget stays intact; saturation no longer causes 503.
    assert_eq!(code(&request(addr,"POST","/api/wd/v1/mobile-console-session",HOST,&native,"").await),"429");
    assert_eq!(code(&request(addr,"GET",ASSET,HOST,&auth_header(&kept),"").await),"200");
    task.abort();
    // Separate synthetic adapter instances mimic distinct rate windows without changing
    // the production 8/min per-peer limit. Same shared console cache, exact verified POST.
    for _ in 0..9{
        let (adapter,t)=mobile_fixture();let (addr,task)=serve(a.clone(),scope,Some(adapter)).await;
        for _ in 0..8{
            let r=request(addr,"POST","/api/wd/v1/mobile-console-session",HOST,&format!("Authorization: Bearer {t}\r\n"),"").await;
            assert_eq!(code(&r),"204");
            assert_eq!(a.sessions.lock().await.len(),64);
        }
        task.abort();
    }
    assert_eq!(a.sessions.lock().await.len(),64);
    println!("96 real HEAD + 150 trusted GET + 79 verified native HTTP POST; bounded 64, old token rejected, current session preserved, CSRF/origin/host and native 429 preserved.");
}
#[tokio::test]
async fn password_login_full_cache_still_checks_credentials_and_csrf(){
    let scope=network::Scope{port:19447,private:false};
    let salt="fixture-salt";let password="fixture-password";
    let mut hash=[0u8;64];let params=Params::new(14,8,1,64).unwrap();
    scrypt(password.as_bytes(),salt.as_bytes(),&params,&mut hash).unwrap();
    let a=fixture(scope,false,Some(Auth{username:"fixture".into(),salt:salt.into(),hash:hex::encode(hash)}));
    {
        let mut cache=a.sessions.lock().await;
        for _ in 0..64{cache.issue(Instant::now(),SESSION_LIFE,false);}
    }
    let (addr,task)=serve(a.clone(),scope,None).await;
    let form=random_token();let headers=format!("Content-Type: application/x-www-form-urlencoded\r\nCookie: __Host-wd-rust-form={form}\r\n");
    let bad_body=format!("username=fixture&password=wrong&form_token={form}");
    assert_eq!(code(&request(addr,"POST","/login",HOST,&headers,&bad_body).await),"401");
    let good_body=format!("username=fixture&password={password}&form_token={form}");
    assert_eq!(code(&request(addr,"POST","/login",HOST,"Content-Type: application/x-www-form-urlencoded\r\n",&good_body).await),"403");
    let r=request(addr,"POST","/login",HOST,&headers,&good_body).await;
    assert_eq!(code(&r),"303");assert!(session(&r).is_some());assert_eq!(a.sessions.lock().await.len(),64);
    task.abort();
}
#[tokio::test]
#[ignore="independent process required for synthetic Serve owner OnceLock; run explicitly"]
async fn exact_magicdns_serve_ingress_does_not_exhaust_session_cache(){
    let root=std::env::temp_dir().join(format!("wd-session-serve-fixture-{}",random_token()));
    let data=root.join("data");std::fs::create_dir_all(&data).unwrap();
    let owner_file=data.join("wd-serve-owner.txt");
    std::fs::write(&owner_file,"fixture-owner@example.invalid").unwrap();
    assert!(entry::configure_owner(&root,true));
    let scope=network::Scope{port:19450,private:true};let a=fixture(scope,true,None);
    let (addr,task)=serve(a.clone(),scope,None).await;
    let headers="tailscale-user-login: fixture-owner@example.invalid\r\nx-forwarded-proto: https\r\nx-forwarded-for: 100.65.1.2\r\n";
    let wrong="tailscale-user-login: wrong-owner@example.invalid\r\nx-forwarded-proto: https\r\nx-forwarded-for: 100.65.1.2\r\n";
    assert_eq!(code(&request(addr,"GET","/wd",entry::DNS,wrong,"").await),"403");
    assert_eq!(code(&request(addr,"HEAD","/wd",entry::DNS,"","").await),"403");
    for _ in 0..96{
        let r=request(addr,"HEAD","/wd",entry::DNS,headers,"").await;
        assert_eq!(code(&r),"200");assert!(!cookies(&r));
    }
    assert_eq!(a.sessions.lock().await.len(),0);
    let primary=session(&request(addr,"GET","/wd",entry::DNS,headers,"").await).unwrap();
    let h=format!("{headers}{}",auth_header(&primary));
    assert_eq!(code(&request(addr,"GET",ASSET,entry::DNS,&h,"").await),"200");
    for _ in 0..120{
        let r=request(addr,"GET","/wd",entry::DNS,headers,"").await;
        assert_eq!(code(&r),"200");assert!(session(&r).is_some());
    }
    assert_eq!(a.sessions.lock().await.len(),64);
    assert_eq!(code(&request(addr,"GET",ASSET,entry::DNS,&h,"").await),"200");
    task.abort();
    std::fs::remove_file(owner_file).unwrap();std::fs::remove_dir(data).unwrap();std::fs::remove_dir(root).unwrap();
    println!("Exact Serve ingress over real loopback HTTP with synthetic pinned owner: 96 HEAD no cookie, 120 GET no 503, cap64, active cookie retained, spoofed/missing owner rejected.");
}
