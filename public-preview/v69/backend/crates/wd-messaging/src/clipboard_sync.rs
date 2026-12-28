//! Ephemeral consent for the existing in-memory WD clipboard. Neither endpoint
//! contributes clipboard content until both sides have opted into the same pair.
use super::*;
use crate::auto_clipboard::{AutoClipboard, ClipboardContent, ClipboardInput, MAX_WIRE, TTL};

const IDLE:i64=90;
#[derive(Default)]
pub(super) struct Registry(Mutex<HashMap<String,PairState>>);
struct PairState {
    lifetime:Arc<()>,
    digest:Vec<u8>, owner:Option<Vec<u8>>, desktop_until:i64,
    phone_until:i64, phone_ip:Option<IpAddr>, channel:Option<(String,Arc<AutoClipboard>)>,
}
impl PairState {
    fn expire(&mut self, at:i64) {
        if self.desktop_until<=at {self.owner=None;}
        if self.phone_until<=at {self.phone_ip=None;}
        if self.owner.is_none() || self.phone_ip.is_none() {self.channel=None;}
    }
    fn enabled(&self, owner:&Option<Vec<u8>>) -> bool {
        match owner { Some(id)=>self.owner.as_ref()==Some(id), None=>self.phone_ip.is_some() }
    }
}

impl Adapter {
    pub fn with_clipboard_sync(mut self)->Self{
        self.clipboard_sync=Some(Arc::new(Registry::default()));
        self
    }
}

pub(super) fn route(path:&str)->Option<(Option<String>,bool)> {
    let parts:Vec<_>=path.split('/').collect();
    let (peer,kind)=match parts.as_slice(){
        ["device",kind]=>(None,*kind),
        ["admin","devices",id,kind] if logical_device(id)=>(Some((*id).to_owned()),*kind),
        _=>return None,
    };
    match kind {"clipboard-sync"=>Some((peer,true)), "clipboard-content"=>Some((peer,false)), _=>None}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle { enabled:bool }

fn cursor(query:Option<&str>)->Result<Option<String>,StatusCode>{
    let Some(q)=query else{return Ok(None)};
    let id=q.strip_prefix("after=").ok_or(StatusCode::BAD_REQUEST)?;
    if id.len()!=64 || !id.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()){
        return Err(StatusCode::BAD_REQUEST)
    }
    Ok(Some(id.to_owned()))
}

pub(super) async fn handle(a:&Adapter,ip:IpAddr,auth:Option<String>,peer:Option<String>,
    control:bool,req:Request<Body>)->Result<Response,StatusCode>{
    let registry=a.clipboard_sync.clone().ok_or(StatusCode::NOT_FOUND)?;
    let post=match *req.method(){Method::POST=>true,Method::GET=>false,_=>return Err(StatusCode::METHOD_NOT_ALLOWED)};
    let local=peer.is_some();
    // Clipboard desktop consent is local-only, never through an authenticated remote Web proxy.
    if local && (!ip.is_loopback() || ["forwarded","x-forwarded-for","x-forwarded-host","x-forwarded-proto","tailscale-user-login"].iter().any(|h|req.headers().contains_key(*h))) {return Err(StatusCode::FORBIDDEN)}
    if local!=auth.is_none(){return Err(StatusCode::FORBIDDEN)}
    // Browser/desktop session and CSRF have already been authenticated by dispatch.
    let owner=if local {
        let cookie=one(req.headers(),"cookie").ok_or(StatusCode::UNAUTHORIZED)?;
        let session=cookie.split(';').map(str::trim).find(|s|s.starts_with("__Host-wd-rust=")).unwrap_or(cookie);
        Some(crate::hash(session))
    }else{None};
    if (control||post) && req.uri().query().is_some(){return Err(StatusCode::BAD_REQUEST)}
    let after=cursor(req.uri().query())?;
    let session=one(req.headers(),"x-wd-clip-session").map(str::to_owned);
    if !control && session.as_ref().is_none_or(|s|s.len()!=64){return Err(StatusCode::FORBIDDEN)}
    let _hold=if control {None}else{a.admit_transfer("device/clipboard-content",req.method()).await?};
    let mut toggle=None;
    let mut content=None;
    if post {
        if control {
            toggle=Some(tokio::time::timeout(std::time::Duration::from_secs(5),parse::<Toggle>(req,128))
                .await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??.enabled);
        } else {
            let input=tokio::time::timeout(std::time::Duration::from_secs(20),parse::<ClipboardInput>(req,MAX_WIRE))
                .await.map_err(|_|StatusCode::REQUEST_TIMEOUT)??;
            if !input.for_sync(){return Err(StatusCode::BAD_REQUEST)}
            content=Some(input);
        }
    }
    let a=a.clone();
    tokio::task::spawn_blocking(move||{
        let _hold=_hold;
        let denied=StatusCode::FORBIDDEN;
        let busy=StatusCode::SERVICE_UNAVAILABLE;
        let db=a.db.lock().map_err(|_|busy)?;
        let at=now()?;
        let device=match (peer,auth){
            (Some(id),None)=>id,
            (None,Some(token))=>{
                let id=Store::who(&db.0,&token,READ|MESSAGE,at).map_err(status)?;
                Adapter::verify_parallel_grant(&db,ip,&id,a.parallel.as_ref().map(|p|&p.1))?;
                id
            }
            _=>return Err(denied),
        };
        let mut rows=registry.0.lock().map_err(|_|busy)?;
        rows.retain(|_,p|{p.expire(at);p.owner.is_some() || p.phone_ip.is_some()});
        let digest:Vec<u8>=db.0.query_row(
            "SELECT digest FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & ?3)=?3",
            rusqlite::params![device,at,READ|MESSAGE],|r|r.get(0)
        ).map_err(|_|{rows.remove(&device);denied})?;
        if rows.get(&device).is_some_and(|p|p.digest!=digest){rows.remove(&device);}
        if let Some(p)=rows.get(&device) {
            if local && p.owner.is_some() && p.owner!=owner {return Err(StatusCode::CONFLICT)}
            if let Some(source)=p.phone_ip {
                if Adapter::verify_parallel_grant(&db,source,&device,a.parallel.as_ref().map(|v|&v.1)).is_err(){
                    rows.remove(&device);return Err(denied)
                }
            }
        }
        if toggle==Some(true) {
            if local && rows.iter().any(|(id,p)|id!=&device && p.owner==owner){return Err(StatusCode::CONFLICT)}
            if rows.len()>=16 && !rows.contains_key(&device){return Err(StatusCode::TOO_MANY_REQUESTS)}
            if !rows.contains_key(&device) {
                // One bounded idle timer per selected device. No background polling.
                let weak=Arc::downgrade(&registry);
                let key=device.clone();
                let lifetime=Arc::new(());
                let stamp=Arc::downgrade(&lifetime);
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(IDLE as u64)).await;
                        let Some(registry)=weak.upgrade() else{break};
                        let Ok(mut rows)=registry.0.lock() else{break};
                        let Some(p)=rows.get_mut(&key) else{break};
                        if !stamp.ptr_eq(&Arc::downgrade(&p.lifetime)) {break}
                        p.expire(now().unwrap_or(i64::MAX));
                        if p.owner.is_none() && p.phone_ip.is_none(){rows.remove(&key);break}
                    }
                });
                rows.insert(device.clone(),PairState{lifetime,digest,owner:None,desktop_until:0,
                    phone_until:0,phone_ip:None,channel:None});
            }
        }
        let Some(p)=rows.get_mut(&device) else{
            if !control{return Err(denied)}
            return Ok(Json(json!({"device":device,"enabled":false,"ready":false,"session":null,"idempotentSend":true})).into_response())
        };
        if toggle==Some(false) {
            if local{p.owner=None;}else{p.phone_ip=None;}
            p.channel=None;
        }
        if !control && (!p.enabled(&owner) || p.channel.as_ref().map(|c|&c.0)!=session.as_ref()){return Err(denied)}
        if toggle==Some(true) || p.enabled(&owner) {
            if local{p.owner=owner.clone();p.desktop_until=at+IDLE;}
            else{p.phone_ip=Some(ip);p.phone_until=at+IDLE;}
        }
        if p.owner.is_some() && p.phone_ip.is_some() && p.channel.is_none() {
            p.channel=Some((crate::random().map_err(status)?,Arc::new(AutoClipboard::paired(device.clone()))));
        }
        if control {
            return Ok(Json(json!({"device":device,"enabled":p.enabled(&owner),
                "ready":p.channel.is_some(),"session":p.channel.as_ref().map(|c|&c.0),"idempotentSend":true})).into_response())
        }
        let bridge=p.channel.as_ref().ok_or(denied)?.1.clone();
        if let Some(input)=content {
            let id=bridge.send(local,input,at).map_err(status)?;
            let weak=Arc::downgrade(&bridge);
            let purge_id=id.clone();
            tokio::spawn(async move{
                tokio::time::sleep(std::time::Duration::from_secs(TTL as u64)).await;
                if let Some(b)=weak.upgrade(){let _=b.purge(local,&purge_id);}
            });
            let mut response=StatusCode::NO_CONTENT.into_response();
            response.headers_mut().insert("x-wd-clip-receipt",id.parse().map_err(|_|busy)?);
            Ok(response)
        }else{
            let item=bridge.receive(local,at).map_err(status)?.filter(|v|Some(&v.id)!=after.as_ref());
            drop(rows);drop(db);
            #[derive(serde::Serialize)]
            struct Reply<'a>{clipboard:Option<&'a ClipboardContent>}
            Ok(Json(Reply{clipboard:item.as_deref()}).into_response())
        }
    }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
}
