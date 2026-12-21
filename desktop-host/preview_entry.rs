use std::io::{BufRead,Write};
use wd_messaging_rust::routes::Adapter;
type Gate = Arc<RwLock<bool>>;
const DESKTOP_PORT:u16=29468;
const URL:&str="https://127.0.0.1:29468/";

fn mobile(path:&str)->bool {
    matches!(path,"/api/wd/v1/pair"|"/api/wd/v1/device-login"|"/api/wd/v1/device-connect")
       || path.starts_with("/api/wd/v1/device/")
}
async fn gate(State(enabled):State<Gate>,req:axum::extract::Request,next:middleware::Next)->Response {
    if mobile(req.uri().path()){return next.run(req).await}
    // Drain previously admitted browser requests before acknowledging revocation.
    let guard=enabled.read().await;
    if !*guard{return (StatusCode::FORBIDDEN,[("x-wd-console","disabled")]).into_response()}
    timeout(Duration::from_secs(6),next.run(req)).await.unwrap_or_else(|_|StatusCode::REQUEST_TIMEOUT.into_response())
}
#[derive(Clone)]
struct Preview{app:Shared,adapter:Adapter,enabled:Gate}
async fn directory(State(p):State<Preview>,h:HeaderMap)->Response {
    if authenticated(&p.app,&h).await {desktop_react::render(&p.app,&h,true).await}
    else{home(State(p.app),h).await}
}
async fn web_status(State(p):State<Preview>,h:HeaderMap)->Response {
    if !authenticated(&p.app,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    Json(p.app.ops.preview_snapshot(&p.adapter).await).into_response()
}
#[derive(Deserialize)]
struct CommandForm{action:operations::Action,form_token:String}
async fn control(State(p):State<Preview>,RoutePath(id):RoutePath<String>,h:HeaderMap,Form(f):Form<CommandForm>)->Response{
    if !authenticated(&p.app,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
    match p.app.ops.clone().preview_action(&id,f.action,p.adapter).await{
        Ok(v)=>(StatusCode::ACCEPTED,Json(v)).into_response(),Err(s)=>s.into_response()
    }
}
fn preview_router(p:Preview)->Router{
    let a=p.app.clone();
    let browser=Router::new()
        .route("/",get(directory))
        .route("/api/status",get(web_status))
        .route("/api/services/{id}/action",post(control))
        .route("/assets/{name}",get(|State(p):State<Preview>,h:HeaderMap,RoutePath(name):RoutePath<String>|async move{
            desktop_react::asset(&p.app,&h,&name,true).await
        }))
        .route("/wd-login.css",get(||async{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("bundled_login.css"))}))
        .with_state(p.clone())
        .merge(Router::new().route("/login",post(login)).route("/logout",post(logout))
          .route("/api/resources/history",get(history::history_resources))
          .route("/api/resources/current",get(history::current_resources)).with_state(a.clone()))
        .layer(DefaultBodyLimit::max(4096));
    browser.merge(p.adapter.router())
        .layer(middleware::from_fn_with_state(p.enabled,gate))
        .layer(middleware::from_fn_with_state(a.scope,network::protect))
}
async fn dispatch(p:&Preview,q:&Value,password:&str)->Value{
    let mut reveal=false;
    match q["op"].as_str(){
        Some("status")=>{},
        Some("web") if q["enabled"].is_boolean()=>{
            let mut g=p.enabled.write().await;
            *g=q["enabled"]==true;
            if !*g{p.app.sessions.lock().await.clear()}else{reveal=true}
        },
        Some("action")=>{
            let Ok(action)=serde_json::from_value(q["action"].clone()) else{return json!({"ok":false,"error":"操作无效"})};
            if p.app.ops.clone().preview_action(q["id"].as_str().unwrap_or(""),action,p.adapter.clone()).await.is_err(){
                return json!({"ok":false,"error":"操作不可用，请刷新状态后重试"})
            }
            for _ in 0..80 {
                if p.app.ops.current().await["state"]!="working"{break}
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            if p.app.ops.current().await["state"]!="done"{return json!({"ok":false,"error":"未确认操作结果"})}
        },
        _=>return json!({"ok":false,"error":"无效请求"})
    }
    let mut reply=json!({"ok":true,"web":*p.enabled.read().await,"url":URL,
      "snapshot":p.app.ops.preview_snapshot(&p.adapter).await});
    if reveal{reply["user"]=json!("preview");reply["password"]=json!(password)}
    reply
}
fn reply(v:Value)->std::io::Result<()> {
    let mut out=std::io::stdout().lock();
    writeln!(out,"{v}")?;
    out.flush()
}
#[tokio::main]
async fn main()->Result<(),Box<dyn Error+Send+Sync>>{
    if std::env::args().nth(1).as_deref()!=Some("--desktop-preview"){return Err("Desktop preview only".into())}
    rustls::crypto::ring::default_provider().install_default().map_err(|_|"TLS provider")?;
    let mut lines=std::io::stdin().lock().lines();
    let first:Value=serde_json::from_str(&lines.next().ok_or("Missing init")??)?;
    if first["op"]!="init"{return Err("Missing init".into())}
    let decode=|k:&str|STANDARD.decode(first[k].as_str().unwrap_or(""));
    let tls=RustlsConfig::from_der(vec![decode("cert")?],decode("key")?).await?;
    drop(first);
    let listener=std::net::TcpListener::bind((Ipv4Addr::LOCALHOST,DESKTOP_PORT))?;
    listener.set_nonblocking(true)?;
    let salt=random_token();
    let password=random_token();
    let mut digest=[0u8;64];
    scrypt(password.as_bytes(),salt.as_bytes(),&Params::new(14,8,1,64).unwrap(),&mut digest).unwrap();
    let auth=Auth{username:"preview".into(),salt,hash:hex::encode(digest)};
    let scope=network::Scope{port:DESKTOP_PORT,private:false};
    let root=PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?).join("WatchingDot-Spatial-Preview");
    std::fs::create_dir_all(root.join("data"))?;
    let catalog=root.join("data/config.json");
    if !catalog.exists(){
        let mut file=std::fs::File::create_new(catalog)?;
        file.write_all(br#"{"services":[{"id":"obs-desktop","name":"Desktop","port":29480},{"id":"receiver","name":"Messages","port":29481}]}"#)?;
    }
    let db=rusqlite::Connection::open(root.join("data/preview.sqlite3"))?;
    let store=wd_messaging_rust::Store::new(db).map_err(|_|"Preview store")?;
    let app=Arc::new(App{scope,root,assets:PathBuf::new(),page:include_str!("bundled_login.html").into(),
       auth:Some(auth),flutter_home:false,passwordless:false,sessions:Mutex::new(HashMap::new()),
       limits:Mutex::new(Attempt{count:0,until:Instant::now()}),login_slot:Mutex::new(()),
       snapshot:RwLock::new(Value::Null),ops:Arc::new(operations::Queue::new(true)),
       devices:devices::DeviceState::default(),virtual_view:vscreen::Virtual::default()});
    let browser=app.clone();
    let adapter=Adapter::new(store,Arc::new(move|ip,h|scope.peer(ip)&&scope.host(h)),
       Arc::new(move |h,mutates|{let a=browser.clone();Box::pin(async move{
         authenticated(&a,&h).await&&(!mutates||h.get("x-wd-csrf").and_then(|v|v.to_str().ok()).is_some_and(|t|csrf(&h,t)))
       })})).with_durable_transfer_state().map_err(|_|"Transfer state")?;
    let p=Preview{app,adapter,enabled:Arc::new(RwLock::new(false))};
    let service=preview_router(p.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let server=tokio::spawn(async move{axum_server::from_tcp_rustls(listener,tls)?.serve(service).await});
    reply(dispatch(&p,&json!({"op":"status"}),&password).await)?;
    for line in lines{
        let q:Value=serde_json::from_str(&line?)?;
        if q["op"]=="exit"{reply(json!({"ok":true}))?;break}
        if server.is_finished(){return Err("Listener stopped".into())}
        reply(dispatch(&p,&q,&password).await)?;
    }
    server.abort();
    Ok(())
}
