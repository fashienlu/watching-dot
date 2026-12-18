
use crate::{open_app,router,safety,tls,toast,network,jsonl};
use std::{env,fs,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,Instant}};
const APPROVAL_CONTENT:&str="MIXFLIP-RUST-NATIVE-SWAP-APPROVED-v1";
fn managed_dir(base:&Path,child:&str)->std::io::Result<PathBuf>{
    let p=base.join(child);safety::directory(base,&p,false)?;Ok(p)
}

fn normal_local_path(p:&Path)->Result<String,Box<dyn std::error::Error+Send+Sync>>{
    let raw=p.to_str().ok_or("non-Unicode Windows path")?;
    let plain=raw.strip_prefix(r"\\?\").unwrap_or(raw);
    let bytes=plain.as_bytes();
    // Hand PowerShell the ordinary spelling of the *same* already canonical local drive path.
    // Pass no execution-policy override; AuthorizationManager must perform its usual checks.
    if bytes.len()<4||!bytes[0].is_ascii_alphabetic()||bytes[1]!=b':'||bytes[2]!=b'\\'||
       plain[3..].contains(':')||plain.contains('/')||
       Path::new(plain).canonicalize()?!=p{
        return Err("normal Windows path is not the same verified path".into())
    }
    Ok(plain.to_owned())
}

fn acl(project:&Path,inbox:&Path)->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    // Verify only, never use -Initialize. This is the exact established ACL policy.
    let script=project.join("scripts/big-notice-v2/New-V2Inbox.ps1");
    let launch_path=script.canonicalize()?;
    if launch_path!=script{return Err("untrusted ACL checker path".into())}
    let mut cmd=Command::new("pwsh.exe");
    cmd.args(["-NoLogo","-NoProfile","-NonInteractive","-File"]).arg(normal_local_path(&script)?).arg("-Inbox")
       .arg(normal_local_path(inbox)?)
       .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    #[cfg(windows)]{use std::os::windows::process::CommandExt;cmd.creation_flags(0x0800_0000);}
    let mut child=cmd.spawn()?;
    let start=Instant::now();
    while child.try_wait()?.is_none(){
       if start.elapsed()>Duration::from_secs(16){let _=child.kill();let _=child.wait();return Err("ACL checker timeout".into())}
       std::thread::sleep(Duration::from_millis(80));
    }
    let out=child.wait_with_output()?;
    if !out.status.success()||String::from_utf8(out.stdout)?.trim()!="V2_PRIVATE_INBOX_ACL_VERIFIED"{return Err("existing private inbox ACL proof failed".into())}
    Ok(())
}
pub(crate) async fn start()->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    // This approval file is NOT created by builds or fixtures. Leave managed mode blocked until a reviewed cutover.
    let here=PathBuf::from(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let gate=here.join("production-swap.approved");
    safety::identity(&gate,1).map_err(|_|"managed private mode not approved")?;
    if fs::read_to_string(&gate)?.trim()!=APPROVAL_CONTENT{return Err("managed private mode not approved".into())}
    if env::var("MIXFLIP_NOTICE_BIND").as_deref()!=Ok("main-private")||
       env::var("MIXFLIP_NOTICE_PORT").as_deref()!=Ok("8443")||env::var("MIXFLIP_V2_FORWARD").as_deref()!=Ok("all")||
       !matches!(env::var("MIXFLIP_V2_BANNERS").as_deref(),Ok("quiet"|"desktop"))||env::var("MIXFLIP_V2_RETENTION_DAYS").as_deref()!=Ok("30")||
       env::var("MIXFLIP_NOTICE_TOAST").as_deref()!=Ok("kde"){return Err("configuration not identical to Big's current private deployment".into())}
    let root=here.parent().and_then(Path::parent).ok_or("missing source project")?;
    let ai=root.parent().ok_or("missing project parent")?;
    if root.file_name().and_then(|x|x.to_str())!=Some("MixFlip-Companion"){return Err("unexpected project directory".into())}
    let inbox=managed_dir(ai,"MixFlip-Inbox")?;
    if PathBuf::from(env::var_os("MIXFLIP_V2_INBOX").ok_or("missing inbox")?).canonicalize()?!=inbox{return Err("foreign inbox configuration".into())}
    // Fail closed if an accidental second service would contend for current private receiver.
    let free=std::net::TcpListener::bind("127.0.0.1:8443").map_err(|_|"production receiver listener still exists")?;
    acl(root,&inbox)?;
    let local=PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("missing local user application directory")?).canonicalize()?;
    let state=managed_dir(&local,"MixFlip.Notices")?;
    let keys=managed_dir(&state,"keys")?;
    let [token,cert,key]=["pair.token","big.cert.pem","big.key.pem"].map(|x|keys.join(x));
    for (k,p) in [("MIXFLIP_NOTICE_TOKEN_FILE",&token),("MIXFLIP_NOTICE_CERT_FILE",&cert),("MIXFLIP_NOTICE_KEY_FILE",&key)]{
      safety::identity(p,1)?;
      if PathBuf::from(env::var_os(k).ok_or("missing secure path")?).canonicalize()?!=*p{return Err("unexpected secure path".into())}
    }
    let config=tls(&cert,&key).await?;
    let history=local.join("Microsoft/Windows/Notifications/wpndatabase.db");
    let v2_desktop=env::var("MIXFLIP_V2_BANNERS").as_deref()==Ok("desktop");
    let app=open_app(&token,&state.join("receipts.sqlite3"),&inbox,toast::Mode::Kde{history},v2_desktop)?;
    jsonl::start(app.clone());
    let router=router(app.clone());
    drop(free);
    network::serve(app,router,config,8443,false).await
}


pub(crate) async fn managed_fixture(dir:&str,port:&str)->Result<(),Box<dyn std::error::Error+Send+Sync>>{
    let here=PathBuf::from(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let workspace=here.join("build-tmp").canonicalize()?;
    let base=PathBuf::from(dir).canonicalize()?;
    if base.parent()!=Some(&workspace)||!base.file_name().and_then(|b|b.to_str()).is_some_and(|b|b.starts_with("mixflip-managed-fixture-"))||
       !base.join("MANAGED-FIXTURE-ONLY").is_file(){return Err("isolation directory was not explicitly provisioned".into())}
    let port=port.parse::<u16>()?;
    if !(21950..=22250).contains(&port){return Err("unapproved managed fixture port".into())}
    let root=here.parent().and_then(Path::parent).ok_or("missing source project")?;
    let inbox=managed_dir(&base,"fixture-inbox")?;
    acl(root,&inbox)?;
    let cert=base.join("fixture-cert.pem");let key=base.join("fixture-key.pem");
    let cfg=tls(&cert,&key).await?;

    let shadow=base.join("APPDATA-STORAGE-SHADOW");
    let v1=if shadow.is_file(){
        let local=PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("missing local user application directory")?).canonicalize()?;
        let ticket=base.file_name().and_then(|n|n.to_str()).and_then(|n|n.strip_prefix("mixflip-managed-fixture-"))
         .filter(|v|v.len()==7&&v.bytes().all(|b|b.is_ascii_hexdigit())).ok_or("invalid appdata shadow fixture ID")?;
        let dir=managed_dir(&local,&format!("MixFlip-Receiver-Synthetic-{ticket}"))?;
        if !dir.join("SYNTHETIC-V1-ONLY").is_file(){return Err("not a synthetic V1 receipt directory".into())}
        acl(root,&dir)?;
        dir.join("receipts.sqlite3")
    }else{base.join("fixture-receipts.sqlite3")};
    let app=open_app(&base.join("fixture-token.txt"),&v1,&inbox,toast::Mode::Disabled,false)?;
    jsonl::start(app.clone());
    let router=router(app.clone());
    network::serve(app,router,cfg,port,true).await
}
