// Shared in-memory control plane. No credentials or paths are included in replies.
use super::*;
use serde::Serialize;

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all="camelCase")]
pub struct Intent {
    pub upload: bool, // relative to the enrolled mobile device
    pub manifest: String,
    pub certificate: String,
    pub bytes: u64,
    pub entries: u32,
}

impl Intent {
    fn valid(&self) -> bool {
        self.bytes <= 64u64<<30 && (1..=4096).contains(&self.entries) &&
        [&self.manifest,&self.certificate].iter().all(|x| x.len()==64 &&
            x.bytes().all(|c| c.is_ascii_digit() || matches!(c,b'A'..=b'F')))
    }
    fn scope(&self) -> i64 { if self.upload {FILE_WRITE} else {FILE_READ} }
}

#[derive(Clone,Serialize)]
pub struct Ticket {
    pub id:String, pub device:String, pub intent:Intent, pub expires:i64, pub approved:bool,
    #[serde(skip)] digest:Vec<u8>,
    #[serde(skip)] ip:IpAddr,
    #[serde(skip)] claimed:bool,
    #[serde(skip)] registration:String,
    #[serde(skip)] binding:String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {id:String, device:String, intent:Intent, allow:bool}

#[derive(Default)]
pub struct Broker(Mutex<Vec<Ticket>>,Mutex<HashMap<String,Registration>>,Mutex<HashMap<String,Host>>);
include!("direct_host.rs");
include!("binding.rs");

fn current(db:&Store,a:&Adapter,t:&Ticket,now:i64)->Result<(),StatusCode>{
    {
        let keys=a.direct.as_ref().ok_or(StatusCode::FORBIDDEN)?.1.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let k=keys.get(&t.device).ok_or(StatusCode::FORBIDDEN)?;
        if !k.active || k.expires<=now || k.digest!=t.digest || k.proposal.certificate!=t.intent.certificate ||
            k.nonce!=t.registration || k.proposal.binding!=t.binding {return Err(StatusCode::FORBIDDEN)}
        let hosts=a.direct.as_ref().ok_or(StatusCode::FORBIDDEN)?.2.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let host=hosts.get(&t.device).ok_or(StatusCode::FORBIDDEN)?;
        if !host.matches(&k.proposal.session,&t.digest,now) ||
           !t.intent.upload && !host.allows_download(&t.intent) {return Err(StatusCode::FORBIDDEN)}
    }
    let ok:bool=db.0.query_row(
        "SELECT EXISTS(SELECT 1 FROM wd_devices WHERE id=?1 AND digest=?2 AND revoked=0 AND expires>?3 AND (scopes & ?4)=?4)",
        rusqlite::params![t.device,t.digest,now,t.intent.scope()],|r|r.get(0)
    ).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    if !ok || now>=t.expires {return Err(StatusCode::FORBIDDEN)}
    Adapter::verify_parallel_grant(db,t.ip,&t.device,a.parallel.as_ref().map(|p|&p.1))?;
    Ok(())
}

impl Adapter {
    pub fn with_direct(mut self)->Self{ self.direct=Some(Arc::new(Broker::default()));self }
    pub fn claim_direct(&self,id:&str,peer_cert:&str,binding:&str)->Result<DirectLease,StatusCode> {
        let hold=self.transfer_paused.clone().try_read_owned().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        if *hold{return Err(StatusCode::SERVICE_UNAVAILABLE)}
        let ticket=self.direct_check(id,peer_cert,Some(binding))?;
        Ok(DirectLease{host:self.clone(),ticket,_hold:hold})
    }
    // Only a trusted local host may claim. Never expose this method over HTTP.
    // Pass the peer certificate digest from validated mTLS, not a request header.
    fn direct_check(&self,id:&str,peer_cert:&str,begin:Option<&str>)->Result<Ticket,StatusCode>{
        let db=self.db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut list=self.direct.as_ref().ok_or(StatusCode::NOT_FOUND)?.0.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let t=list.iter_mut().find(|t|t.id==id).ok_or(StatusCode::NOT_FOUND)?;
        if !t.approved || t.claimed==begin.is_some() || begin.is_some_and(|b|b!=t.binding.as_str()) || t.intent.certificate!=peer_cert {return Err(StatusCode::FORBIDDEN)}
        current(&db,self,t,now()?)?;
        t.claimed=true;
        Ok(t.clone())
    }
}

pub struct DirectLease {
    host:Adapter, ticket:Ticket, _hold:OwnedRwLockReadGuard<bool>,
}
impl DirectLease {
    pub fn check(&self)->Result<Ticket,StatusCode>{
        self.host.direct_check(&self.ticket.id,&self.ticket.intent.certificate,None)
    }
}
impl Drop for DirectLease {
    fn drop(&mut self) {
        if let Some(b)=&self.host.direct {
            if let Ok(mut list)=b.0.lock(){list.retain(|t|t.id!=self.ticket.id);}
        }
    }
}

pub(super) async fn handle(a:Adapter,ip:IpAddr,auth:Option<String>,req:Request<Body>)->Result<Response,StatusCode>{
    let broker=a.direct.clone().ok_or(StatusCode::NOT_FOUND)?;
    let post=*req.method()==Method::POST;
    if !post && *req.method()!=Method::GET{return Err(StatusCode::METHOD_NOT_ALLOWED)}
    let device=auth.is_some();
    if req.uri().query().is_some(){return Err(StatusCode::BAD_REQUEST)}
    let discovery=req.uri().path()=="/api/wd/v1/device/direct-host";
    if discovery && (post || !device){return Err(StatusCode::FORBIDDEN)}
    let enrolling=req.uri().path()=="/api/wd/v1/device/direct-key";
    if enrolling && (!post || !device){return Err(StatusCode::FORBIDDEN)}
    let body=if post{Some(tokio::time::timeout(std::time::Duration::from_secs(5),data(req,2048,"application/json")).await
        .map_err(|_|StatusCode::REQUEST_TIMEOUT)??)}else{None};
    tokio::task::spawn_blocking(move||{
        let db=a.db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut list=broker.0.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let at=now()?;
        list.retain(|t|t.expires>at);
        let actor=auth.as_ref().map(|token|Store::who(&db.0,token,0,at).map_err(status)).transpose()?;
        if discovery {
            return discover(&db,&a,ip,auth.as_deref().ok_or(StatusCode::UNAUTHORIZED)?,at)
        }
        if !post {
            let rows:Vec<_>=list.iter().filter(|t|actor.as_ref().is_none_or(|id|id==&t.device) && current(&db,&a,t,at).is_ok()).collect();
            return Ok(Json(json!({"tickets":rows})).into_response())
        }
        let data=body.ok_or(StatusCode::BAD_REQUEST)?;
        if device {
            if enrolling {
                let p:Proposal=serde_json::from_slice(&data).map_err(|_|StatusCode::BAD_REQUEST)?;
                return propose(&db,&a,ip,auth.as_deref().ok_or(StatusCode::UNAUTHORIZED)?,p,at,&mut list)
            }
            let intent:Intent=serde_json::from_slice(&data).map_err(|_|StatusCode::BAD_REQUEST)?;
            if !intent.valid(){return Err(StatusCode::BAD_REQUEST)}
            let token=auth.ok_or(StatusCode::UNAUTHORIZED)?;
            let id=Store::who(&db.0,&token,intent.scope(),at).map_err(status)?;
            if list.len()>=16 || list.iter().filter(|t|t.device==id).count()>=4{return Err(StatusCode::TOO_MANY_REQUESTS)}
            let (registration,binding)=broker.1.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
                .get(&id).map(|k|(k.nonce.clone(),k.proposal.binding.clone())).ok_or(StatusCode::FORBIDDEN)?;
            let t=Ticket{registration,binding,id:crate::random().map_err(status)?,device:id,intent,expires:at+300,approved:false,
                ip,digest:crate::hash(&token),claimed:false};
            current(&db,&a,&t,at)?;
            let reply=Json(json!({"ticket":t}));list.push(t);
            Ok((StatusCode::CREATED,reply).into_response())
        } else {
            let d:Decision=serde_json::from_slice(&data).map_err(|_|StatusCode::BAD_REQUEST)?;
            let pos=list.iter().position(|t|t.id==d.id && t.device==d.device && t.intent==d.intent).ok_or(StatusCode::CONFLICT)?;
            if d.allow {
                let t=&mut list[pos];
                if t.approved{return Err(StatusCode::CONFLICT)}
                current(&db,&a,t,at)?;t.approved=true;
            }else{list.remove(pos);}
            Ok(Json(json!({"accepted":true})).into_response())
        }
    }).await.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?
}
