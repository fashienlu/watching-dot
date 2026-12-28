use serde_json::{Value,json};
use std::path::Path;
pub const CURRENT:&str="v33.24";
const HISTORY:&str=include_str!("release-history.json");
fn valid_version(v:&str)->bool{
    let parts:Vec<_>=v.strip_prefix('v').unwrap_or("").split('.').collect();
    (1..=4).contains(&parts.len())&&parts.iter().all(|s|!s.is_empty()&&s.len()<=6&&s.bytes().all(|b|b.is_ascii_digit()))
}
fn published(root:&Path,version:&str)->Option<String>{
    if !valid_version(version){return None}
    let path=root.join("data").join(format!("wd-web-release-{version}.json"));
    let raw=std::fs::metadata(&path).ok().filter(|m|m.len()<=1024).and_then(|_|std::fs::read_to_string(&path).ok())?;
    let v:Value=serde_json::from_str(&raw).ok()?;
    if v["version"]!=version{return None}
    let t=v["publishedAt"].as_str()?;
    let b=t.as_bytes();
    if b.len()!=25||!t.ends_with("+08:00")||[4,7,10,13,16].iter().any(|&i|b[i]!=match i{4|7=>b'-',10=>b'T',_=>b':'})||b[..19].iter().enumerate().any(|(i,b)|![4,7,10,13,16].contains(&i)&&!b.is_ascii_digit()){return None}
    let part=|a:usize,z:usize|t[a..z].parse::<u32>().ok();
    let year=part(0,4)?;let month=part(5,7)?;let day=part(8,10)?;
    if year<2000||!(1..=12).contains(&month)||day==0{return None}
    let feb=if year%4==0&&(year%100!=0||year%400==0){29}else{28};
    let max=match month{2=>feb,4|6|9|11=>30,_=>31};
    if day>max||part(11,13)?>23||part(14,16)?>59||part(17,19)?>59{return None}
    Some(t.to_owned())
}
pub fn payload(root:&Path)->Value{
    let mut entries:Vec<Value>=serde_json::from_str(HISTORY).expect("valid embedded release history");
    for row in &mut entries{
        let p=row["version"].as_str().and_then(|v|published(root,v));
        if let Some(ref at)=p{row["date"]=json!(format!("{} {}（北京时间）",&at[..10],&at[11..19]));}
        row["publishedAt"]=json!(p);
    }
    json!({"version":CURRENT,"publishedAt":published(root,CURRENT),"notes":entries})
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn release_history_contract(){
  let r=std::env::temp_dir().join(format!("wd-release-contract-{}",std::process::id()));
  std::fs::create_dir_all(r.join("data")).unwrap();
  let path=r.join(format!("data/wd-web-release-{CURRENT}.json"));
  std::fs::write(&path,json!({"version":CURRENT,"publishedAt":"2026-12-23T18:51:21+08:00"}).to_string()).unwrap();
  let v=payload(&r);assert_eq!(v["publishedAt"],"2026-12-23T18:51:21+08:00");assert_eq!(v["notes"][0]["publishedAt"],v["publishedAt"]);
  let rows=v["notes"].as_array().unwrap();let versions:std::collections::HashSet<_>=rows.iter().map(|r|r["version"].as_str().unwrap()).collect();assert_eq!(versions.len(),rows.len());assert!(versions.contains("v33.6"));
  std::fs::write(&path,json!({"version":CURRENT,"publishedAt":"2026-02-31T18:51:21+08:00"}).to_string()).unwrap();assert!(payload(&r)["publishedAt"].is_null());assert!(published(&r,"../escape").is_none());
  std::fs::remove_file(path).unwrap();let _=std::fs::remove_dir(r.join("data"));let _=std::fs::remove_dir(r);
 }
}


