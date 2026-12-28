use super::{devices,now};
use serde_json::{Value,json};
use std::{fs,os::windows::fs::MetadataExt,path::Path,sync::Mutex};
const META:&str=r#"test "$(getprop persist.sys.timezone)" = Asia/Shanghai || exit 2
run-as wd.monitor.edge sh -c '
cd files || exit 2
test -d segments && test ! -L segments || exit 2
find segments -maxdepth 1 -type f -name "*.mp4" -exec stat -c "%n %s" {} + || exit 2
echo DONE
'"#;
fn start(n:&str)->Option<String>{
 if n.len()!=28||!n.is_ascii()||!n.ends_with(".mp4")||&n[8..9]!="-"||&n[15..16]!="-"||!n[16..24].bytes().all(|b|b.is_ascii_hexdigit()){return None}
 let number=|a,b|n.get(a..b).filter(|s|s.bytes().all(|b|b.is_ascii_digit()))?.parse::<usize>().ok();
 let y=number(0,4)?;let m=number(4,6)?;let d=number(6,8)?;
 if !(2020..2100).contains(&y)||d==0||d>*[0,31,28+usize::from(y%4==0),31,30,31,30,31,31,30,31,30,31].get(m)?||number(9,11)?>23||number(11,13)?>59||number(13,15)?>59{return None}
 Some(format!("{}-{}-{} {}:{}:{}",&n[..4],&n[4..6],&n[6..8],&n[9..11],&n[11..13],&n[13..15]))
}
#[path="archive_ranges.rs"] mod ranges;

fn clip_command(name:&str,size:u64,span:&ranges::Span)->Option<String>{
 start(name)?;
 if span.start>span.end || span.end>=size || span.len()>ranges::CHUNK {return None}
 Some(format!(r#"run-as wd.monitor.edge sh -c '
cd files || exit 2
test -d segments && test ! -L segments || exit 2
f=segments/{name}
test -f "$f" && test ! -L "$f" || exit 2
exec 3< "$f" || exit 2
test "$(toybox stat -L -c %s /proc/$$/fd/3)" = {size} || exit 2
exec toybox dd bs=65536 iflag=skip_bytes,count_bytes skip={} count={} <&3 2>/dev/null
'"#,span.start,span.len()))
}
fn clip_bytes(name:&str,size:u64,span:&ranges::Span)->Option<Vec<u8>>{
 let script=clip_command(name,size,span)?;
 let len=usize::try_from(span.len()).ok()?;
 let bytes=devices::read_zte_archive_bytes(&script,len)?;
 (bytes.len()==len).then_some(bytes)
}
fn phone(text:&str)->Option<Vec<(String,u64)>>{
 let mut rows=vec![];
 for l in text.lines(){
  if l=="DONE"{return Some(rows)}
  let mut parts=l.split_whitespace();
  let n=parts.next()?.strip_prefix("segments/")?;
  let size=parts.next()?.parse::<u64>().ok()?;
  if parts.next().is_some(){return None}
  if size>0{if let Some(t)=start(n){rows.push((t,size))}}
 }
 None
}
fn phone_view(mut rows:Vec<(String,u64)>)->Value {
 rows.sort_unstable_by(|a,b|b.cmp(a));
 let count=rows.len();
 let start=rows.last().map(|(time,_)|time);
 let entries=rows.iter().take(240).map(|(time,bytes)|json!({"start":time,"bytes":bytes})).collect::<Vec<_>>();
 json!({"count":count,"start":start,"entries":entries})
}
#[derive(Default)]struct Cache{at:u64,running:bool,data:Value}
static CACHE:std::sync::LazyLock<Mutex<Cache>>=std::sync::LazyLock::new(Default::default);
fn clip_id(time:&str,size:u64)->String {
 use sha2::{Digest,Sha256};
 hex::encode(Sha256::digest(format!("{time}:{size}").as_bytes()))
}
fn scan()->Value{
 let found=(||{
  let text=String::from_utf8(devices::read_zte_archive(META)?).ok()?;
  let mut phone=phone_view(phone(&text)?);
  let mut by_id=std::collections::HashMap::new();
  let mut duplicates=std::collections::HashSet::new();
  for line in text.lines().take_while(|l|*l!="DONE"){
    let Some((name,length))=line.split_once(' ')else{continue};
    let Some(name)=name.strip_prefix("segments/")else{continue};
    let Some(time)=start(name)else{continue};
    let Ok(size)=length.parse::<u64>()else{continue};
    if size==0{continue}
    let id=clip_id(&time,size);
    if by_id.insert(id.clone(),name).is_some(){duplicates.insert(id);}
  }
  let mut clips=serde_json::Map::new();
  for row in phone["entries"].as_array_mut()?{
   let id=clip_id(row["start"].as_str()?,row["bytes"].as_u64()?);
   if !duplicates.contains(&id){
    if let Some(name)=by_id.get(&id){
      clips.insert(id.clone(),json!({"name":name,"bytes":row["bytes"]}));
      row["playbackId"]=json!(id);
    }
   }
  }
  Some((phone,clips))
 })();
 match found{
  Some((phone,clips))=>json!({"at":now(),"phone":phone,"clips":clips}),
  None=>json!({"at":now(),"phone":null}),
 }
}

pub(crate) fn clip(id:&str)->Option<(String,u64)> {
 if id.len()!=64||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return None}
 let s=snapshot();
 let at=s["at"].as_u64()?;
 let current=now();
 if at>current||current.saturating_sub(at)>90_000{return None}
 let entry=s["clips"].get(id)?;
 Some((entry["name"].as_str()?.to_string(),entry["bytes"].as_u64()?))
}
pub(crate) fn clip_plan(size:u64,range:Option<&str>)->Option<ranges::Span>{ranges::plan(size,range)}
pub(crate) fn read_clip(name:&str,size:u64,span:&ranges::Span)->Option<Vec<u8>>{clip_bytes(name,size,span)}
fn snapshot()->Value{
 let mut c=CACHE.lock().unwrap();
 if !c.running&&(now()<c.at||now().saturating_sub(c.at)>=60000){
 c.running=true;
 tokio::task::spawn_blocking(move||{
 let result=std::panic::catch_unwind(scan).unwrap_or_default();
 let mut c=CACHE.lock().unwrap();
 c.data=result;c.at=now();c.running=false;
 });
 }
 c.data.clone()
}
pub fn cached()->Value {
 let s=snapshot();
 let phone=&s["phone"];
 json!({"at":s["at"],"phone":if phone.is_object(){json!({"count":phone["count"],"start":phone["start"]})}else{Value::Null}})
}
pub fn listing()->Option<Value>{
 let s=snapshot();
 let at=s["at"].as_u64()?;
 let current=now();
 if at>current||current.saturating_sub(at)>90_000||!s["phone"].is_object(){return None}
 Some(json!({"at":at,"count":s["phone"]["count"],"entries":s["phone"]["entries"]}))
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn clip_command_only_allows_sealed_files_and_in_bounds_ranges(){
  let s=ranges::Span{start:0,end:15};
  for n in ["../a.mp4","20261214-155040-659360b8.partial","20261214-155040-659360;8.mp4"] {
   assert!(clip_command(n,100,&s).is_none());
  }
  assert!(clip_command("20261214-155040-659360b8.mp4",15,&s).is_none());
  assert!(clip_command("20261214-155040-659360b8.mp4",16,&s).is_some());
 }
 #[test]#[ignore="requires the enrolled ZTE; reads one MP4 header, no footage rendered"]fn real_clip_header(){
  let text=String::from_utf8(devices::read_zte_archive(META).unwrap()).unwrap();
  let (name,size)=text.lines().filter_map(|l|{
   let (name,size)=l.split_once(' ')?;
   let n=name.strip_prefix("segments/")?;
   start(n)?;
   let length=size.parse::<u64>().ok()?;
   (length>32).then_some((n,length))
  }).max().expect("no finalized clip");
  let s=ranges::plan(size,Some("bytes=0-15")).unwrap();
  let data=clip_bytes(name,size,&s).expect("failed to read exact video header");
  assert_eq!(&data[4..8],b"ftyp");
  // A seeker can read a non-zero offset without staging the video file.
  let s=ranges::plan(size,Some("bytes=4-7")).unwrap();
  assert_eq!(clip_bytes(name,size,&s).unwrap(),b"ftyp");
 }
 #[test]fn closed_only(){
 assert_eq!(start("20261214-155040-659360b8.mp4").unwrap(),"2026-12-14 15:50:40");
 assert!(start("20260229-155040-659360b8.mp4").is_none());
 assert!(start("20261214-155040-659360b8.partial").is_none());
 assert!(phone("").is_none());
 assert_eq!(phone("DONE\n").unwrap().len(),0);
 let rows="segments/20261214-235959-659360b8.mp4 100\nsegments/20261215-000001-659360b8.mp4 150\nDONE";
 assert_eq!(phone(rows).unwrap().into_iter().min().unwrap().0,"2026-12-14 23:59:59");
 assert_eq!(phone(rows.split_once('\n').unwrap().1).unwrap()[0].0,"2026-12-15 00:00:01");
 }
 #[test]fn list_is_bounded_and_newest_first(){
  let mut rows=(1..=241).map(|i|(format!("time-{i:03}"),i)).collect::<Vec<_>>();
  rows.reverse();
  let v=phone_view(rows);
  assert_eq!(v["count"],241);
  assert_eq!(v["entries"].as_array().unwrap().len(),240);
  assert_eq!(v["entries"][0]["start"],"time-241");
  assert_eq!(v["start"],"time-001");
 }
 #[test]#[ignore]fn read_metadata(){let v=scan();println!("{}",v);assert!(v["phone"]["count"].is_number())}
}

fn desktop_start(n:&str)->Option<String>{
    let t=n.strip_prefix("Desktop-")?.strip_suffix(".mkv")?;
    if t.len()!=19||!t.is_ascii()||&t[4..5]!="-"||&t[7..8]!="-"||&t[10..11]!="_"||&t[13..14]!="-"||&t[16..17]!="-" {return None}
    let normalized=format!("{}{}{}-{}{}{}-00000000.mp4",&t[..4],&t[5..7],&t[8..10],&t[11..13],&t[14..16],&t[17..19]);
    start(&normalized)
}
fn desktop_at(root:&Path)->Option<(usize,Option<String>)>{
    use std::os::windows::fs::OpenOptionsExt;
    if fs::symlink_metadata(root).ok()?.file_attributes()&0x400!=0{return None}
    let mut count=0;
    let mut earliest:Option<String>=None;
    for e in fs::read_dir(root).ok()? {
        let e=e.ok()?;
        let Some(t)=e.file_name().to_str().and_then(desktop_start) else{continue};
        let m=fs::symlink_metadata(e.path()).ok()?;
        if !m.is_file()||m.len()==0||m.file_attributes()&0x400!=0{continue}
        // Do not open contents; deny sharing writes to exclude the current OBS recording.
        if fs::OpenOptions::new().read(true).share_mode(1|4).open(e.path()).is_err(){continue}
        count+=1;
        if earliest.as_ref().is_none_or(|prev|&t<prev){earliest=Some(t)}
    }
    Some((count,earliest))
}
pub fn desktop()->Value{json!({"desktop":null})}
#[test]
fn desktop_retention_requires_recorder_filename(){
    assert_eq!(desktop_start("Desktop-2026-12-15_20-55-49.mkv").as_deref(),Some("2026-12-15 20:55:49"));
    assert!(desktop_start("Desktop-2026-02-29_20-55-49.mkv").is_none());
    assert!(desktop_start("Desktop-2026-12-15_20-55-49.partial").is_none());
}