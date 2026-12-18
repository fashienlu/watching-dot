#![cfg(windows)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
use serde_json::{json,Value};
use std::{env,fs::{self,File,OpenOptions},io::{self,BufRead,BufReader},path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH},collections::BTreeSet};
use std::os::windows::fs::{MetadataExt,OpenOptionsExt};
const ROOT:&str=r"C:\WATCHING_DOT_LOCAL\obs-dual-capture";
const DAY:i64=86_400_000;
const HOURS8:i64=28_800_000;
const MINUTE:i64=60_000;
const BOUND:i64=14*1440;
const REPARSE:u32=0x400;
const OPEN_REPARSE_POINT:u32=0x0020_0000;
const MAX_LOG_BYTES:u64=128*1024*1024;
fn bad(msg:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,msg)}
fn now_ms()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64}
fn days(y:i64,m:i64,d:i64)->i64{
 let y=y-if m<=2{1}else{0};let era=y.div_euclid(400);let yoe=y-era*400;let mp=m+if m>2{-3}else{9};
 let doy=(153*mp+2)/5+d-1;let doe=yoe*365+yoe/4-yoe/100+doy;era*146097+doe-719468
}
fn civil(day:i64)->(i64,i64,i64){
 let z=day+719468;let era=z.div_euclid(146097);let doe=z-era*146097;
 let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;let y=yoe+era*400;
 let doy=doe-(365*yoe+yoe/4-yoe/100);let mp=(5*doy+2)/153;
 let d=doy-(153*mp+2)/5+1;let m=mp+if mp<10{3}else{-9};
 (y+if m<=2{1}else{0},m,d)
}
fn day(t:i64)->String{let (y,m,d)=civil((t+HOURS8).div_euclid(DAY));format!("{y:04}-{m:02}-{d:02}")}
fn at(t:i64)->String{
 let (y,m,d)=civil(t.div_euclid(DAY));let rem=t.rem_euclid(DAY);
 let h=rem/3_600_000;let mi=rem/60_000%60;let s=rem/1000%60;let msec=rem%1000;
 format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{msec:03}Z")
}
fn parse(s:&str)->Option<i64>{
 let b=s.as_bytes(); let n=|a:usize,z:usize|->Option<i64>{let c=b.get(a..z)?;if c.iter().all(u8::is_ascii_digit){std::str::from_utf8(c).ok()?.parse().ok()}else{None}};
 if b.get(4)!=Some(&b'-')||b.get(7)!=Some(&b'-'){return None}
 let (y,m,d)=(n(0,4)?,n(5,7)?,n(8,10)?);if !(1..=12).contains(&m)||!(1..=31).contains(&d){return None}
 let day=days(y,m,d);
 if b.len()==10{return Some(day*DAY)}
 if !matches!(b.get(10),Some(b'T'|b't'|b' '))||b.get(13)!=Some(&b':'){return None}
 let h=n(11,13)?;let mins=n(14,16)?;
 let (sec,mut k)=if b.get(16)==Some(&b':'){(n(17,19)?,19)}else{(0,16)};
 if h>24||mins>59||sec>59{return None}
 let mut ms=0;
 if b.get(k)==Some(&b'.'){
  k+=1;let start=k;
  while b.get(k).is_some_and(u8::is_ascii_digit){if k-start<3{ms=ms*10+i64::from(b[k]-b'0');}k+=1;}
  if k==start{return None} for _ in (k-start)..3{ms*=10;}
 }
 if h==24&&(mins!=0||sec!=0||ms!=0){return None}
 let tz=match b.get(k){
  Some(b'Z'|b'z') if k+1==b.len()=>0,
  Some(sign @ (b'+'|b'-'))=>{
  let hh=n(k+1,k+3)?;let start=k+3+usize::from(b.get(k+3)==Some(&b':'));
  let mm=n(start,start+2)?;if start+2!=b.len()||hh>23||mm>59{return None}
  (hh*60+mm)*if *sign==b'-'{-1}else{1}
  },_=>return None
 };
 Some(day*DAY+((h*60+mins-tz)*60+sec)*1000+ms)
}
fn verify_dir(d:&Path)->io::Result<PathBuf>{
 let m=fs::symlink_metadata(d)?;
 if !m.is_dir()||m.file_attributes()&REPARSE!=0{return Err(bad("refusing linked audit directory"))}
 let absolute=d.canonicalize()?;
 if !same(d,&absolute){return Err(bad("audit directory redirected"))}Ok(absolute)
}
fn same(a:&Path,b:&Path)->bool{
 let a=a.to_string_lossy();let b=b.to_string_lossy();a.strip_prefix(r"\\?\").unwrap_or(&a).eq_ignore_ascii_case(b.strip_prefix(r"\\?\").unwrap_or(&b))
}
fn file(p:&Path)->io::Result<Option<File>>{
 let m=match fs::symlink_metadata(p){Ok(m)=>m,Err(e)if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e)};
 if !m.is_file()||m.file_attributes()&REPARSE!=0||m.len()>MAX_LOG_BYTES{return Err(bad("audit segment is redirected, invalid or excessive"))}
 let f=OpenOptions::new().read(true).share_mode(7).custom_flags(OPEN_REPARSE_POINT).open(p)?;
 let meta=f.metadata()?;
 if !meta.is_file()||meta.file_attributes()&REPARSE!=0||!same(p,&p.canonicalize()?){return Err(bad("audit segment changed during open"))}
 Ok(Some(f))
}
fn read_rows(folder:&Path,minutes:i64,now:i64)->io::Result<Vec<Value>>{
 let from=now-minutes*MINUTE;
 let mut days=BTreeSet::from([day(from),day(now)]);
 for i in 0..(minutes+1439)/1440{days.insert(day(now-i*DAY));}
 let mut out=vec![];
 for date in days{
  let Some(f)=file(&folder.join(format!("{date}.jsonl")))? else {continue};
  for l in BufReader::new(f).split(b'\n'){
   let l=l?;if l.len()>64*1024{continue}
   let Ok(r)=serde_json::from_slice::<Value>(&l) else {continue};
   if r["at"].as_str().and_then(parse).is_some_and(|t|t>=from&&t<=now){out.push(r);}
  }
 }
 out.sort_by(|a,b|a["at"].as_str().cmp(&b["at"].as_str()));Ok(out)
}
fn summarize(rows:Vec<Value>,minutes:i64,now:i64)->Value{
 let samples:Vec<_>=rows.iter().filter(|x|x["kind"]=="sample").collect();
 let ts:Vec<f64>=samples.iter().filter_map(|x|x["batteryC"].as_f64()).collect();
 let events:Vec<_>=rows.iter().filter(|x|x["kind"]!="sample"&&x["kind"]!="state_change").collect();
 let count=|kind:&str,class:Option<&str>|events.iter().filter(|x|x["kind"]==kind&&class.is_none_or(|c|x["class"]==c)).count();
 let first=samples.first().and_then(|x|x["at"].as_str());
 let last=samples.last().and_then(|x|x["at"].as_str());
 let coverage=if samples.len()>1{((parse(last.unwrap()).unwrap()-parse(first.unwrap()).unwrap())+500).div_euclid(1000)}else{0};
 let temp=if ts.is_empty(){Value::Null}else{
  let mean=(ts.iter().sum::<f64>()/ts.len() as f64*10.+0.5).floor()/10.;
  json!({"min":ts.iter().copied().fold(f64::INFINITY,f64::min),"max":ts.iter().copied().fold(f64::NEG_INFINITY,f64::max),"mean":mean,"latest":ts.last()})
 };
 json!({"minutes":minutes,"start":at(now-minutes*MINUTE),"end":at(now),"firstSample":first,"lastSample":last,"coverageSpanSeconds":coverage,"samples":samples.len(),"validBatterySamples":ts.len(),"missingBatterySamples":samples.len()-ts.len(),"temperatureC":temp,
  "heatTrips":count("protection_triggered",Some("heat_protection")),"telemetryFailsafeTrips":count("protection_triggered",Some("telemetry_failsafe")),"startupWaits":count("startup_wait",None),"captureRestorations":count("capture_resumed",None),"events":events})
}
fn guard_fixture(p:&Path)->io::Result<PathBuf>{
 let base=verify_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp"))?;
 let p=verify_dir(p)?;
 if p.parent()!=Some(base.as_path())||!p.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with("audit-fixture-")){return Err(bad("fixture outside test directory"))}
 Ok(p)
}

const START:[&str;3]=["waiting for safe camera startup","startup thermal severity","waiting for valid temperature"];
const PROTECTED:[&str;4]=["battery temperature limit","android thermal severity","fast temperature rise","temperature telemetry unavailable"];
const KNOWN:[&str;6]=["starting","active","cooldown","waiting_phone","retrying","paused"];
fn num(v:&Value)->Value{v.as_f64().map_or(Value::Null, |n|json!(n))}
fn reason(v:&Value)->Option<&str>{v.as_str().filter(|x|START.contains(x)||PROTECTED.contains(x)||*x=="camera stream disconnected")}
fn snapshot(s:&Value,now:i64)->Value{
 let age=s["ts"].as_str().and_then(parse).map(|t|now-t);
 if !age.is_some_and(|x|(-5000..=15000).contains(&x)){
  return json!({"state":"telemetry_stale","reason":null,"recording":null,"camera":null,"batteryC":null,"androidThermal":null})
 }
 let state=s["state"].as_str().filter(|x|KNOWN.contains(x)).unwrap_or("unknown");
 let camera=(state!="unknown").then_some(state=="active");
 json!({"state":state,"reason":reason(&s["reason"]),"recording":s["recording"].as_bool(),"camera":camera,"batteryC":num(&s["batteryC"]),"androidThermal":num(&s["thermal"]),"statusAt":s["ts"]})
}
fn alarms(a:&Value)->Option<Value>{
 let why=reason(&a["why"]).filter(|x|PROTECTED.contains(x))?;
 parse(a["at"].as_str()?)?;
 Some(json!({"triggeredAt":a["at"],"reason":why,"batteryC":num(&a["batteryC"]),"androidThermal":num(&a["thermal"]),"riseC":num(&a["rise"]),"class":if why=="temperature telemetry unavailable"{"telemetry_failsafe"}else{"heat_protection"}}))
}
fn classify(b:&Value,n:&Value)->Vec<&'static str>{
 let start=|s:&Value|s["reason"].as_str().is_some_and(|x|START.contains(&x));
 let mut a=vec![];
 if ["state","reason","recording","camera"].iter().any(|k|b[*k]!=n[*k]){a.push("state_change")}
 if start(n)&&!start(b){a.push(if b.is_null(){"startup_wait_observed"}else{"startup_wait"})}
 if n["camera"]==true&&b["camera"]==false{a.push("capture_resumed")}
 else if n["camera"]==false&&b["camera"]==true{a.push("capture_unavailable")}
 if n["state"]=="telemetry_stale"&&b["state"]!="telemetry_stale"{a.push("telemetry_gap")}
 if n["camera"]==true&&n["batteryC"].as_f64().is_none()&&b["batteryC"].as_f64().is_some(){a.push("temperature_missing")}
 a
}
fn status_fixture(input:&Value)->Value {
 let now=input["now"].as_i64().unwrap_or_default();
 let n=snapshot(&input["source"],now);
 json!({"events":classify(&input["before"],&n),"snapshot":n,"alarm":alarms(&input["flag"])})
}

fn run()->io::Result<()>{
 let args:Vec<_>=env::args().skip(1).collect();
 if args.len()==2&&args[0]=="--fixture-status"{
  let dir=guard_fixture(Path::new(&args[1]))?;
  let f=file(&dir.join("states.json"))?.ok_or_else(||bad("missing synthetic states"))?;
  let rows:Vec<Value>=serde_json::from_reader(f)?;
  println!("{}",json!(rows.iter().map(status_fixture).collect::<Vec<_>>()));
  return Ok(())
 }
 let fixed=match args.first().map(String::as_str){
  Some("--report") if args.len()<=2=>(verify_dir(Path::new(ROOT))?,now_ms()),
  Some("--read-only-compare") if args.len()==3=>(verify_dir(Path::new(ROOT))?,args[2].parse().map_err(|_|bad("invalid frozen timestamp"))?),
  Some("--fixture-report") if args.len()==4=>(guard_fixture(Path::new(&args[2]))?,args[3].parse().map_err(|_|bad("invalid fixture timestamp"))?),
  _=>return Err(bad("supported entry point is --report [minutes], never --monitor"))
 };
 let minutes=args.get(1).map_or(Ok(30),|x|x.parse()).map_err(|_|bad("invalid report interval"))?;
 if !(1..=BOUND).contains(&minutes){return Err(bad("report interval must be 1 to 20160 minutes"))}
 let dir=verify_dir(&fixed.0.join("monitor-audit"))?;
 println!("{}",serde_json::to_string_pretty(&summarize(read_rows(&dir,minutes,fixed.1)?,minutes,fixed.1))?);
 Ok(())
}
fn main(){if let Err(e)=run(){eprintln!("{e}");std::process::exit(1)}}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn timestamps(){let t=parse("2026-12-14T08:01:02.500+08:00").unwrap();assert_eq!(at(t),"2026-12-14T00:01:02.500Z");assert_eq!(day(parse("2026-12-13T16:00:00Z").unwrap()),"2026-12-14"); assert_eq!(at(parse("2000-02-29T23:59:59Z").unwrap()),"2000-02-29T23:59:59.000Z");}
}
