use serde::Deserialize;
use serde_json::{Value,json};
use std::{fs::File,io::Read,os::windows::fs::MetadataExt,path::Path,time::{SystemTime,UNIX_EPOCH}};

const URL:&str="https://wd-example.invalid:8443/codex/v1";
const MAX:usize=4096;
const FILE:&str="codex-proxy-funnel-receipt.json";

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Receipt{
    schema:u32, enabled:bool, url:String, gateway_port:u16, verified_at_unix_ms:u64,
    api_unauth_status:u16, admin_denied:bool, private443_unchanged:bool,
}

fn parse(data:&[u8],now:u64)->Option<u64>{
    if data.len()>MAX{return None}
    let r:Receipt=serde_json::from_slice(data).ok()?;
    (r.schema==1&&r.enabled&&r.url==URL&&r.gateway_port==18453&&r.api_unauth_status==401&&
        r.admin_denied&&r.private443_unchanged&&r.verified_at_unix_ms>=1_700_000_000_000&&
        r.verified_at_unix_ms<=now.saturating_add(60_000)).then_some(r.verified_at_unix_ms)
}
fn trusted_receipt(root:&Path)->Option<Vec<u8>>{
    let root=root.canonicalize().ok()?;
    let data=root.join("data");
    let m=std::fs::symlink_metadata(&data).ok()?;
    if !m.is_dir()||m.file_attributes()&0x400!=0||data.canonicalize().ok()?!=data{return None}
    let path=data.join(FILE);
    let m=std::fs::symlink_metadata(&path).ok()?;
    if !m.is_file()||m.file_attributes()&0x400!=0||m.len()>MAX as u64||path.canonicalize().ok()?!=path{return None}
    let mut bytes=Vec::new(); File::open(path).ok()?.take((MAX+1) as u64).read_to_end(&mut bytes).ok()?;
    (bytes.len()<=MAX).then_some(bytes)
}
pub(crate) fn snapshot(root:&Path)->Value{
    let checked=trusted_receipt(root).and_then(|b|parse(&b,SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis().try_into().ok()?));
    if let Some(verified_at)=checked {json!({"configured":true,"url":URL,"verifiedAtUnixMs":verified_at,"isRealtime":false})}
    else {json!({"configured":false,"isRealtime":false})}
}
#[cfg(test)]
mod tests{
    use super::*;
    const NOW:u64=1_798_005_000_000;
    fn good()->Value{json!({"schema":1,"enabled":true,"url":URL,"gatewayPort":18453,"verifiedAtUnixMs":NOW,
      "apiUnauthStatus":401,"adminDenied":true,"private443Unchanged":true})}
    fn check(v:Value)->Option<u64>{parse(&serde_json::to_vec(&v).unwrap(),NOW)}
    #[test]
    fn only_exact_verified_public_config(){
        assert_eq!(check(good()),Some(NOW));
        for (k,v) in [("schema",json!(2)),("enabled",json!(false)),("url",json!("https://wd-example.invalid/codex/v1")),
          ("gatewayPort",json!(18452)),("apiUnauthStatus",json!(200)),("adminDenied",json!(false)),("private443Unchanged",json!(false)),
          ("verifiedAtUnixMs",json!(NOW+61_000)),("verifiedAtUnixMs",json!(0)),("key",json!("should-never-be-here"))]{
            let mut bad=good();bad[k]=v;assert_eq!(check(bad),None,"{k}");
        }
        assert!(parse(&vec![b' ';MAX+1],NOW).is_none());
    }
    #[test]
    fn reads_real_fixture_and_hides_after_removal(){
        let p=std::env::temp_dir().join(format!("wd-funnel-receipt-fixture-{}",std::process::id()));
        std::fs::create_dir_all(p.join("data")).unwrap();
        let file=p.join("data").join(FILE);
        let mut v=good();
        let now:u64=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis().try_into().unwrap();
        v["verifiedAtUnixMs"]=json!(now);
        std::fs::write(&file,serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(snapshot(&p),json!({"configured":true,"url":URL,"verifiedAtUnixMs":now,"isRealtime":false}));
        v["adminDenied"]=json!(false);
        std::fs::write(&file,serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(snapshot(&p),json!({"configured":false,"isRealtime":false}));
        std::fs::remove_file(file).unwrap();
        assert_eq!(snapshot(&p),json!({"configured":false,"isRealtime":false}));
        std::fs::remove_dir(p.join("data")).unwrap();std::fs::remove_dir(p).unwrap();
    }
    #[test]
    fn unavailable_receipt_never_exposes_url(){
        let p=std::env::temp_dir().join(format!("wd-funnel-receipt-missing-{}",std::process::id()));
        assert_eq!(snapshot(&p),json!({"configured":false,"isRealtime":false}));
    }
}

