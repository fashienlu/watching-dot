// Included inside routes::direct. Discovery is authenticated WD rendezvous,
// never a trust decision based on a broadcast. Lock order: db, tickets, keys, hosts.
use serde_json::Value as HostValue;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    certificate: String,
    port: u16,
    addresses: Vec<std::net::Ipv4Addr>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Download {
    name: String,
    bytes: u64,
    sha256: String,
    manifest: String,
}
struct Host {
    session: String,
    pin: String,
    digest: Vec<u8>,
    expires: i64,
    endpoint: Endpoint,
    offer: Option<Download>,
}
fn private_address(addr: &std::net::Ipv4Addr) -> bool {
    matches!(addr.octets(), [192,168,3,1..=254] | [100,64..=127,_,_])
}
impl Host {
    fn matches(&self, session:&str, digest:&[u8], at:i64) -> bool {
        self.session==session && self.digest==digest && self.expires>at
    }
    fn allows_download(&self, intent:&Intent) -> bool {
        self.offer.as_ref().is_some_and(|o|o.manifest==intent.manifest &&
            o.bytes==intent.bytes && intent.entries==1)
    }
}
impl Adapter {
    // Only reachable from the managed pipe. A host certificate may be published
    // for a live independently selected WD device, never for an anonymous peer.
    pub fn direct_host_command(&self, action:&str, device:&str, session:&str, pin:&str, data:HostValue)
        ->Result<HostValue,StatusCode> {
        use sha2::{Digest,Sha256};
        let bad=StatusCode::BAD_REQUEST;
        let denied=StatusCode::FORBIDDEN;
        let busy=StatusCode::SERVICE_UNAVAILABLE;
        if !logical_device(device) || !fp(pin) || session.len()!=64 ||
            !session.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()) {return Err(bad)}
        let broker=self.direct.as_ref().ok_or(StatusCode::NOT_FOUND)?;
        let db=self.db.lock().map_err(|_|busy)?;
        let mut tickets=broker.0.lock().map_err(|_|busy)?;
        let mut keys=broker.1.lock().map_err(|_|busy)?;
        let mut hosts=broker.2.lock().map_err(|_|busy)?;
        let at=now()?;
        if action=="withdraw" {
            if !data.is_null() || !hosts.get(device).is_some_and(|h|h.session==session && h.pin==pin){return Err(denied)}
            hosts.remove(device);
            keys.remove(device);
            tickets.retain(|t|t.device!=device);
            return Ok(HostValue::Null)
        }
        let (digest,scopes,expiry):(Vec<u8>,i64,i64)=db.0.query_row(
            "SELECT digest,scopes,expires FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & ?3)!=0",
            rusqlite::params![device,at,FILE_READ|FILE_WRITE],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
        ).map_err(|_|denied)?;
        if action=="publish" {
            let mut endpoint:Endpoint=serde_json::from_value(data).map_err(|_|bad)?;
            if endpoint.port<1024 || !(1..=8).contains(&endpoint.addresses.len()) ||
                !endpoint.addresses.iter().all(private_address) || endpoint.certificate.len()>2732 {return Err(bad)}
            let der=base64::engine::general_purpose::STANDARD.decode(&endpoint.certificate).map_err(|_|bad)?;
            if !(128..=2048).contains(&der.len()) || hex::encode_upper(Sha256::digest(&der))!=pin {return Err(bad)}
            // The native peers parse the X.509 leaf, prove possession, check
            // validity and independently compute the pair binding during mTLS.
            endpoint.addresses.sort_by_key(|ip|ip.octets()[0]==100);
            let unique:BTreeSet<_>=endpoint.addresses.iter().collect();
            if unique.len()!=endpoint.addresses.len(){return Err(bad)}
            hosts.retain(|_,h|h.expires>at);
            if hosts.contains_key(device) || hosts.values().any(|h|h.session==session){return Err(StatusCode::CONFLICT)}
            if hosts.len()>=16{return Err(StatusCode::TOO_MANY_REQUESTS)}
            tickets.retain(|t|t.device!=device);
            keys.remove(device);
            hosts.insert(device.to_owned(),Host{session:session.into(),pin:pin.into(),digest,
                expires:expiry.min(at+3600),endpoint,offer:None});
            return Ok(HostValue::Null)
        }
        let host=hosts.get_mut(device).ok_or(denied)?;
        if !host.matches(session,&digest,at) || host.pin!=pin {return Err(denied)}
        let key=keys.get(device).filter(|k|k.expires>at && k.digest==digest && k.proposal.session==session);
        if let Some(k)=key {
            Self::verify_parallel_grant(&db,k.peer,device,self.parallel.as_ref().map(|p|&p.1))?;
        }
        match action {
            "inspect" if data.is_null()=>Ok(key.map_or(HostValue::Null,|k|json!({
                "device":device,"nonce":k.nonce,"certificate":k.proposal.certificate,
                "binding":k.proposal.binding,"active":k.active,"expires":k.expires
            }))),
            "offer" if key.is_some_and(|k|k.active) && scopes&FILE_READ!=0=>{
                let offer:Option<Download>=serde_json::from_value(data).map_err(|_|bad)?;
                if let Some(o)=&offer {
                    if !fp(&o.manifest) || !fp(&o.sha256) || o.bytes>64u64<<30 ||
                        o.name.trim()!=o.name || o.name.is_empty() || o.name.len()>720 || o.name.ends_with('.') ||
                        o.name.chars().any(|c|c.is_control() || r#"\/:*?"<>|"#.contains(c) ||
                            matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {return Err(bad)}
                }
                tickets.retain(|t|t.device!=device || t.intent.upload);
                host.offer=offer;
                Ok(HostValue::Null)
            }
            _=>Err(denied),
        }
    }
}

fn discover(db:&Store,a:&Adapter,ip:IpAddr,token:&str,at:i64)->Result<Response,StatusCode>{
    let device=Store::who(&db.0,token,0,at).map_err(status)?;
    Adapter::verify_parallel_grant(db,ip,&device,a.parallel.as_ref().map(|v|&v.1))?;
    let read=Store::who(&db.0,token,FILE_READ,at).is_ok();
    if !read {Store::who(&db.0,token,FILE_WRITE,at).map_err(status)?;}
    let b=a.direct.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let keys=b.1.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let hosts=b.2.lock().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let host=hosts.get(&device).filter(|h|h.expires>at && h.digest==crate::hash(token))
        .ok_or(StatusCode::NOT_FOUND)?;
    let active=keys.get(&device).is_some_and(|k|k.active && k.expires>at &&
        k.proposal.session==host.session && k.digest==host.digest);
    let offer=if read && active {host.offer.as_ref()} else {None};
    Ok(Json(json!({"device":device,"session":host.session,"expires":host.expires,
        "certificate":host.endpoint.certificate,"port":host.endpoint.port,
        "addresses":host.endpoint.addresses,"offer":offer})).into_response())
}
