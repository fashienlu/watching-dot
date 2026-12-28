#[tokio::test]
async fn clipboard_sync_requires_two_live_consents_and_rejects_echo_replay() {
    let a=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
        Arc::new(|ip,h|ip.is_loopback()&&one(h,"host")==Some(HOST)),
        Arc::new(|h,w|Box::pin(async move{one(&h,"cookie")==Some("fixture-session=local")&&
            (!w||one(&h,"x-wd-csrf")==Some("fixture-csrf"))}))).with_clipboard_sync();
    let r=a.clone().router();
    let (id,phone)=enroll(&r,&["events:read","message:write"]).await;
    let (second,other)=enroll(&r,&["events:read","message:write"]).await;
    let (_,reader)=enroll(&r,&["events:read"]).await;
    let control=format!("admin/devices/{id}/clipboard-sync");
    let desk=format!("admin/devices/{id}/clipboard-content");
    let mobile="device/clipboard-content";
    let toggle=|path:&str,user:&str,on:bool|request(Method::POST,path,user,json!({"enabled":on}).to_string());
    hit(&r,toggle("device/clipboard-sync",&reader,true),StatusCode::FORBIDDEN).await;
    let waiting=payload(hit(&r,toggle(&control,"admin",true),StatusCode::OK).await).await;
    assert_eq!(waiting["ready"],false);
    assert!(waiting["session"].is_null());
    hit(&r,toggle(&format!("admin/devices/{second}/clipboard-sync"),"admin",true),StatusCode::CONFLICT).await;
    let state=payload(hit(&r,toggle("device/clipboard-sync",&phone,true),StatusCode::OK).await).await;
    let session=state["session"].as_str().unwrap();
    let wire=|path:&str,user:&str,value:Option<Value>|{
        let mut q=request(if value.is_some(){Method::POST}else{Method::GET},path,user,
            value.map(|v|v.to_string()).unwrap_or_default());
        q.headers_mut().insert("x-wd-clip-session",session.parse().unwrap());
        q
    };
    hit(&r,wire(mobile,&other,None),StatusCode::FORBIDDEN).await;
    hit(&r,request(Method::GET,&desk,"admin",""),StatusCode::FORBIDDEN).await;
    for (from,sender,to,receiver,origin,mut data) in [
        (desk.as_str(),"admin",mobile,phone.as_str(),"desktop",json!({"kind":"text","mime":"text/plain","bytes":"dGVzdA=="})),
        (mobile,phone.as_str(),desk.as_str(),"admin",id.as_str(),json!({"kind":"image","mime":"image/png",
         "bytes":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="}))
    ] {
        hit(&r,wire(from,sender,Some(data.clone())),StatusCode::NO_CONTENT).await;
        let prior=payload(hit(&r,wire(from,sender,None),StatusCode::OK).await).await;
        let got=payload(hit(&r,wire(to,receiver,None),StatusCode::OK).await).await;
        let item=&got["clipboard"];
        assert_eq!(item["origin"],origin);
        assert_eq!(item["bytes"],data["bytes"]);
        let after=format!("{to}?after={}",item["id"].as_str().unwrap());
        assert!(payload(hit(&r,wire(&after,receiver,None),StatusCode::OK).await).await["clipboard"].is_null());
        data["receivedId"]=item["id"].clone();
        hit(&r,wire(to,receiver,Some(data.clone())),StatusCode::NO_CONTENT).await;
        assert_eq!(payload(hit(&r,wire(from,sender,None),StatusCode::OK).await).await,prior);
        data["receivedId"]=json!("0".repeat(64));
        hit(&r,wire(to,receiver,Some(data)),StatusCode::BAD_REQUEST).await;
    }
    hit(&r,toggle(&control,"admin",false),StatusCode::OK).await;
    hit(&r,wire(mobile,&phone,None),StatusCode::FORBIDDEN).await;
    let renewed=payload(hit(&r,toggle(&control,"admin",true),StatusCode::OK).await).await;
    assert_ne!(renewed["session"],session);
    hit(&r,wire(&desk,"admin",None),StatusCode::FORBIDDEN).await;
    hit(&r,request(Method::DELETE,&format!("admin/devices/{id}"),"admin",""),StatusCode::NO_CONTENT).await;
    hit(&r,request(Method::GET,&control,"admin",""),StatusCode::FORBIDDEN).await;
}

#[tokio::test]
async fn public_clipboard_uses_local_owner_explicit_enrollment_and_live_revocation() {
    const ID:&str="1123456789abcdef0123456789abcdef";
    const PROOF:&str="synthetic-proof-for-route-test-only";
    const PIN:&str="synthetic-digest";
    let phone:IpAddr="100.100.1.2".parse().unwrap();
    let active=Arc::new(std::sync::atomic::AtomicBool::new(true));
    let check=active.clone();
    let a=Adapter::new(Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap(),
        Arc::new(move|ip,h|(ip.is_loopback()||ip==phone)&&one(h,"host")==Some(HOST)),
        Arc::new(|h,w|Box::pin(async move{
            one(&h,"cookie")==Some("fixture-session=local")&&
            (!w||one(&h,"x-wd-csrf")==Some("fixture-csrf"))
        })))
        .without_manual_pairing()
        .with_mobile_peer(Arc::new(|_,_|Box::pin(async{false})),Arc::new(|_|false))
        .with_parallel_phone(
            Arc::new(move|ip,id,proof|Box::pin(async move{(ip==phone&&id==ID&&proof==PROOF).then(||PIN.to_owned())})),
            Arc::new(move|ip,id,digest|check.load(std::sync::atomic::Ordering::SeqCst)&&ip.is_none_or(|source|source==phone)&&id==ID&&digest==PIN))
        .with_clipboard_sync();
    let r=a.router();
    let remote=|method,path:&str,user:&str,body:String|{
        let mut req=request(method,path,user,body);
        req.extensions_mut().insert(ConnectInfo("100.100.1.2:40321".parse::<SocketAddr>().unwrap()));
        req
    };
    let input=json!({"device":ID,"enrollmentProof":PROOF}).to_string();
    let enrolled=payload(hit(&r,remote(Method::POST,"device-connect","pair",input),StatusCode::OK).await).await;
    let token=enrolled["token"].as_str().unwrap();
    let id=enrolled["device"].as_str().unwrap();
    let control=format!("admin/devices/{id}/clipboard-sync");
    let desk=format!("admin/devices/{id}/clipboard-content");
    let enable=json!({"enabled":true}).to_string();
    hit(&r,remote(Method::POST,&control,"admin",enable.clone()),StatusCode::FORBIDDEN).await;
    for header in ["forwarded","x-forwarded-for","x-forwarded-host","x-forwarded-proto","tailscale-user-login"] {
        let mut req=request(Method::POST,&control,"admin",enable.clone());
        req.headers_mut().insert(header,"synthetic-forwarded".parse().unwrap());
        hit(&r,req,StatusCode::FORBIDDEN).await;
    }
    let state=payload(hit(&r,remote(Method::POST,"device/clipboard-sync",token,enable.clone()),StatusCode::OK).await).await;
    assert_eq!(state["ready"],false);
    let state=payload(hit(&r,request(Method::POST,&control,"admin",enable),StatusCode::OK).await).await;
    assert_eq!(state["ready"],true);
    assert_eq!(state["idempotentSend"],true);
    let session=state["session"].as_str().unwrap();
    let wire=|method,path:&str,user:&str,body:String,is_remote:bool|{
        let mut req=if is_remote {remote(method,path,user,body)}else{request(method,path,user,body)};
        req.headers_mut().insert("x-wd-clip-session",session.parse().unwrap());
        req
    };
    let data=json!({"kind":"text","mime":"text/plain","bytes":"dGVzdA==","sendId":"a".repeat(32)}).to_string();
    let one=hit(&r,wire(Method::POST,&desk,"admin",data.clone(),false),StatusCode::NO_CONTENT).await;
    let receipt=one.headers()["x-wd-clip-receipt"].clone();
    let retry=hit(&r,wire(Method::POST,&desk,"admin",data.clone(),false),StatusCode::NO_CONTENT).await;
    assert_eq!(receipt,retry.headers()["x-wd-clip-receipt"]);
    let item=payload(hit(&r,wire(Method::GET,"device/clipboard-content",token,String::new(),true),StatusCode::OK).await).await;
    assert_eq!(item["clipboard"]["bytes"],"dGVzdA==");
    hit(&r,wire(Method::GET,&desk,"admin",String::new(),true),StatusCode::FORBIDDEN).await;
    active.store(false,std::sync::atomic::Ordering::SeqCst);
    hit(&r,wire(Method::GET,"device/clipboard-content",token,String::new(),true),StatusCode::FORBIDDEN).await;
    hit(&r,wire(Method::GET,&desk,"admin",String::new(),false),StatusCode::FORBIDDEN).await;
}
