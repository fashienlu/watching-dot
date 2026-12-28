// Included in routes::direct. All state is local to this managed launch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    certificate:String, binding:String, session:String,
    #[serde(default)] revoke:bool,
    nonce:Option<String>,
}
struct Registration {
    nonce:String, digest:Vec<u8>, peer:IpAddr, proposal:Proposal,
    expires:i64, active:bool,
}
fn fp(s:&str)->bool {
    s.len()==64 && s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'A'..=b'F'))
}
impl Adapter {
    // Only the inherited managed pipe invokes this. A bearer can propose but never activate.
    pub fn direct_registration(&self,nonce:&str,device:&str,binding:&str,enable:bool)->Result<(),StatusCode>{
        let b=self.direct.as_ref().ok_or(StatusCode::NOT_FOUND)?;
        let db=self.db.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut tickets=b.0.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut keys=b.1.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut hosts=b.2.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let k=keys.get_mut(device).ok_or(StatusCode::FORBIDDEN)?;
        if k.nonce!=nonce || k.proposal.binding!=binding{return Err(StatusCode::FORBIDDEN)}
        if enable {
            let at=now()?;
            let host=hosts.get(device).ok_or(StatusCode::FORBIDDEN)?;
            if !host.matches(&k.proposal.session,&k.digest,at){return Err(StatusCode::FORBIDDEN)}
            if k.active || k.expires<=at{return Err(StatusCode::CONFLICT)}
            let live:bool=db.0.query_row(
                "SELECT EXISTS(SELECT 1 FROM wd_devices WHERE id=?1 AND digest=?2 AND revoked=0 AND expires>?3 AND (scopes & ?4)!=0)",
                rusqlite::params![device,k.digest,at,FILE_READ|FILE_WRITE],|r|r.get(0)
            ).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
            if !live{return Err(StatusCode::FORBIDDEN)}
            Self::verify_parallel_grant(&db,k.peer,device,self.parallel.as_ref().map(|p|&p.1))?;
            k.active=true;
            k.expires=host.expires.min(at+3600);
        }else{
            keys.remove(device);
            hosts.remove(device);
        }
        tickets.retain(|t|t.device!=device);
        Ok(())
    }
}
fn propose(db:&Store,a:&Adapter,ip:IpAddr,token:&str,p:Proposal,at:i64,tickets:&mut Vec<Ticket>)->Result<Response,StatusCode>{
    if !fp(&p.certificate)||!fp(&p.binding){return Err(StatusCode::BAD_REQUEST)}
    let device=Store::who(&db.0,token,0,at).map_err(status)?;
    if Store::who(&db.0,token,FILE_READ,at).is_err(){
        Store::who(&db.0,token,FILE_WRITE,at).map_err(status)?;
    }
    Adapter::verify_parallel_grant(db,ip,&device,a.parallel.as_ref().map(|v|&v.1))?;
    let b=a.direct.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let mut keys=b.1.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    keys.retain(|_,k|k.expires>at);
    let digest=crate::hash(token);
    let mut hosts=b.2.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let host=hosts.get(&device).ok_or(StatusCode::FORBIDDEN)?;
    if !host.matches(&p.session,&digest,at){return Err(StatusCode::FORBIDDEN)}
    if p.revoke {
        let k=keys.get(&device).ok_or(StatusCode::FORBIDDEN)?;
        if k.digest!=digest || k.proposal.session!=p.session || p.nonce.as_ref()!=Some(&k.nonce) ||
            k.proposal.binding!=p.binding || k.proposal.certificate!=p.certificate {
            return Err(StatusCode::FORBIDDEN)
        }
        keys.remove(&device);
        hosts.remove(&device);
        tickets.retain(|t|t.device!=device);
        return Ok(Json(json!({"device":device,"nonce":p.nonce,"binding":p.binding,
            "active":false,"expires":0,"revoked":true})).into_response())
    }
    if p.nonce.is_some(){return Err(StatusCode::BAD_REQUEST)}
    if let Some(k)=keys.get(&device){
        if k.digest!=digest || k.proposal.session!=p.session || k.proposal.certificate!=p.certificate || k.proposal.binding!=p.binding {
            return Err(StatusCode::CONFLICT)
        }
    }else{
        if keys.len()>=16{return Err(StatusCode::TOO_MANY_REQUESTS)}
        keys.insert(device.clone(),Registration{nonce:crate::random().map_err(status)?,digest,peer:ip,proposal:p,expires:host.expires.min(at+120),active:false});
    }
    let k=&keys[&device];
    Ok(Json(json!({"device":device,"nonce":k.nonce,"binding":k.proposal.binding,"active":k.active,"expires":k.expires})).into_response())
}
