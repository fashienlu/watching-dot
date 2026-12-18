use serde_json::{json, Value, Map};
use std::{collections::{BTreeMap, BTreeSet}, io::{Write, BufRead, BufReader}, process::{Command, Stdio, Child, ChildStdin}, sync::mpsc::{self,Receiver}, time::{Duration,Instant}, os::windows::process::CommandExt};
const NO_WINDOW:u32=0x08000000;
const ROLES:[(&str,u16,&str,bool);7]=[
 ("webdav-c",18443,"/bigwebdav/rclone.exe",false),
 ("webdav-d",18444,"/bigwebdav/rclone.exe",false),
 ("receiver",8443,"/nodejs/node.exe",false),
 ("relay",48888,"/obs-dual-capture/camera-live/mediamtx.exe",false),
 ("obs-desktop",28615,"/obs-dual-capture/desktop/bin/64bit/obs64.exe",true),
 ("obs-camera",28616,"/obs-dual-capture/camera/bin/64bit/obs64.exe",true),
 ("obs-notifier",0,"/obsnotifier/obsnotifier.exe",false)];
type Res<T>=Result<T,Box<dyn std::error::Error>>;
struct Rpc{child:Child,input:ChildStdin,output:Receiver<Value>,seq:u64}
impl Drop for Rpc{fn drop(&mut self){let _=self.child.kill(); let _=self.child.wait();}}
impl Rpc{
 fn start(program:&str,args:&[String])->Res<Self>{
   let mut child=Command::new(program).args(args).creation_flags(NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
   let input=child.stdin.take().unwrap(); let stdout=child.stdout.take().unwrap();
   let (tx,output)=mpsc::sync_channel(256);
   std::thread::spawn(move||{for line in BufReader::new(stdout).lines().map_while(Result::ok){if let Ok(v)=serde_json::from_str(&line){if tx.send(v).is_err(){break;}}}});
   let mut s=Self{child,input,output,seq:0};
   let id=s.send("initialize",json!({"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"Big service metrics","version":"1"}}))?;
   let mut r=s.answers(vec![id])?;
   if r.remove(&id).flatten().is_none(){return Err("MCP initialize rejected".into())}
   writeln!(s.input,"{}",json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
   std::thread::sleep(Duration::from_millis(500)); Ok(s)
 }
 fn send(&mut self,method:&str,params:Value)->Res<u64>{self.seq+=1;writeln!(self.input,"{}",json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params}))?;Ok(self.seq)}
 fn tool(&mut self,name:&str,args:Value)->Res<u64>{self.send("tools/call",json!({"name":name,"arguments":args}))}
 fn answers(&self,ids:Vec<u64>)->Res<BTreeMap<u64,Option<Value>>>{
    let mut pending:BTreeSet<_>=ids.into_iter().collect(); let mut out=BTreeMap::new();
    let end=Instant::now()+Duration::from_millis(3500);
    while !pending.is_empty(){
      let Ok(v)=self.output.recv_timeout(end.saturating_duration_since(Instant::now())) else {break};
      let Some(id)=v["id"].as_u64() else {continue}; if !pending.remove(&id){continue}
            if std::env::var_os("ARGUS_SAFE_DIAGNOSTICS").is_some()&&(v.get("error").is_some()||v["result"]["isError"]==true){
        let t=format!("{} {}",v["error"]["message"].as_str().unwrap_or(""),v["result"]["content"][0]["text"].as_str().unwrap_or("")).to_ascii_lowercase();
        let tags=["elevation","authentication","unauthorized","policy","authorized","request","window","process","socket","metric","snapshot","sample","registry","key","parameter","access","not running","warming","capability","session","api","instance","owner","active","service","desktop","feature","denied","permission","unavailable","not ready","collector","panic","not found","missing","invalid","argument","unsupported","timeout","privileged","shared memory","ipc","pipe","unknown","waiting","disabled","could not","failed"].into_iter().filter(|x|t.contains(x)).collect::<Vec<_>>();
        eprintln!("MCP error id={} code={} tags={:?} textChars={}",id,v["error"]["code"].as_i64().unwrap_or(0),tags,t.len()); if t.contains("same windows user")&&t.contains("sandbox"){eprintln!("Argus rejected the client trust or session context; no policy changes attempted.");}
      }
      let r=v.get("result").filter(|r|r.get("isError").and_then(Value::as_bool)!=Some(true)).cloned();
      out.insert(id,r);
    } Ok(out)
 }
}
fn decode(v:Option<Value>)->Option<Value>{
 let v=v?; if let Some(s)=v.get("structuredContent").filter(|x|!x.is_null()){return Some(s.clone())}
 let t=v["content"].as_array()?.iter().find(|x|x["type"]=="text")?["text"].as_str()?;
 serde_json::from_str(t).ok()
}
fn ports(raw:&str)->BTreeMap<u16,BTreeSet<u64>>{
 let mut found=BTreeMap::<_,BTreeSet<_>>::new();
 for l in raw.lines(){let a:Vec<_>=l.split_whitespace().collect(); if a.len()<5||a[0]!="TCP"||a[3]!="LISTENING"{continue}
 if let (Some(p),Ok(pid))=(a[1].rsplit_once(':').and_then(|(_,x)|x.parse::<u16>().ok()),a[4].parse::<u64>()){found.entry(p).or_default().insert(pid);}}
 found
}
fn num(v:&Value)->Option<f64>{v.as_f64().filter(|x|x.is_finite()&&*x>=0.)}
fn merge(rows:&[&Value],field:&str)->Option<f64>{let n:Option<Vec<_>>=rows.iter().map(|x|num(&x[field])).collect(); Some((n?.into_iter().sum::<f64>()*100.).round()/100.)}
fn accepted(id:&str,path:&str,suffix:&str,runtime:Option<&str>)->bool{
 let normalize=|s:&str|s.replace('\\',"/").to_ascii_lowercase();
 let normal=normalize(path);
 normal.ends_with(suffix)||(id=="receiver"&&runtime.is_some_and(|v|normal==normalize(v)))
}
fn collect(r:&mut Rpc,ports:&BTreeMap<u16,BTreeSet<u64>>,notifier:u64,now:u64,runtime:Option<&str>)->Res<Value>{
 let ov=r.tool("get_overview",json!({}))?;
  let sample=r.answers(vec![ov])?.remove(&ov).ok_or("overview timed out, closed, or malformed outer JSON")?.ok_or("overview tool provided an error")?;
 let overview=decode(Some(sample.clone())).ok_or_else(||{
   let details=sample["content"].as_array().and_then(|x|x.iter().find(|x|x["type"]=="text")).and_then(|x|x["text"].as_str()).and_then(|x|serde_json::from_str::<Value>(x).err());
   format!("overview body failed JSON decode (text parse result: {:?})",details)
 })?;
 let age=num(&overview["sampleAgeSeconds"]).filter(|&n|n<=12.).ok_or("overview stale")?;
 let list=r.tool("list_processes",json!({"nameContains":"obs-ffmpeg-mux","limit":24}))?;
 let prim:Vec<_>=ROLES.iter().map(|(id,port,..)|if *id=="obs-notifier"{notifier}else{ports.get(port).filter(|s|s.len()==1).and_then(|s|s.first()).copied().unwrap_or(0)}).collect();
 let mut ix=BTreeMap::new();
 for pid in prim.iter().copied().filter(|&n|n>0).collect::<BTreeSet<_>>(){ix.insert(pid,r.tool("get_process",json!({"pid":pid}))?);}
 let mut batch=vec![list];batch.extend(ix.values().copied());
 let mut answers=r.answers(batch)?;
 let ls=decode(answers.remove(&list).flatten()).unwrap_or(Value::Null);
 let listing:Vec<_>=ls["processes"].as_array().into_iter().flatten().filter(|m|m["name"].as_str().is_some_and(|s|s.to_ascii_lowercase().ends_with("obs-ffmpeg-mux.exe"))).filter_map(|m|m["pid"].as_u64()).collect();
 let want_extra=ROLES.iter().zip(&prim).any(|((_,_,suffix,mux),pid)|*mux&&ix.get(pid).and_then(|id|decode(answers.get(id).cloned().flatten())).is_some_and(|p|p["pid"].as_u64()==Some(*pid)&&p["path"].as_str().is_some_and(|s|s.replace('\\',"/").to_ascii_lowercase().ends_with(suffix))));
 let mut extra=vec![];
 if want_extra {for &pid in &listing {if let std::collections::btree_map::Entry::Vacant(e)=ix.entry(pid){let id=r.tool("get_process",json!({"pid":pid}))?;e.insert(id);extra.push(id);}}}
 answers.extend(r.answers(extra)?);
 let procs:BTreeMap<_,_>=ix.into_iter().filter_map(|(pid,id)|dec(answers.remove(&id).flatten()).map(|v|(pid,v))).collect();
 let mut services=Map::new();let mut series=Map::new();
 let values=|p:&Value,gpu:bool|json!({"cpu":num(&p["cpuPercent"]),"memMiB":num(&p["privateMemoryMiB"]),"gpu":if gpu{num(&p["gpuPercent"])}else{None}});
 for ((id,_,suffix,mux),pid) in ROLES.into_iter().zip(prim){
   let Some(p)=procs.get(&pid) else {continue};
   if p["pid"].as_u64()!=Some(pid)||!p["path"].as_str().is_some_and(|s|accepted(id,s,suffix,runtime)){continue}
   let mut children:Vec<_>=if mux{listing.iter().filter_map(|x|procs.get(x)).filter(|x|x["pid"].as_u64()!=Some(pid)&&x["parent"]["pid"].as_u64()==Some(pid)).collect()}else{vec![]};
   let mut members=vec![p];members.extend(&children);
   let gpu=if mux{num(&p["gpuPercent"])}else{None};let eng=if mux{p["gpuEngine"].as_str()}else{None};
   services.insert(id.into(),json!({"cpu":merge(&members,"cpuPercent"),"memMiB":merge(&members,"privateMemoryMiB"),"gpu":gpu,"gpuEngine":eng,"processes":members.len()}));
   series.insert(format!("{id}:main"),values(p,mux));children.sort_by_key(|x|x["pid"].as_u64());
   for (i,c) in children.into_iter().enumerate(){series.insert(format!("{id}:mux{}",i+1),values(c,false));}
 }
 Ok(json!({"source":"Argus","status":"ready","at":now.saturating_sub((age*1000.).round() as u64),"_age":(age*1000.).round() as u64,"cadenceMs":10000,"services":services,"series":series}))
}
fn dec(v:Option<Value>)->Option<Value>{decode(v)}
fn fixture_path(path:&str)->Res<std::path::PathBuf>{
 let p=std::fs::canonicalize(path)?; let cwd=std::fs::canonicalize(std::env::current_dir()?)?;
 if !p.starts_with(cwd.join("fixtures"))||!p.is_file(){return Err("fixture path outside isolated directory".into())} Ok(p)
}
fn publish(path:&std::path::Path,state:&Value,wall:u64,prior:&mut Option<String>,pruned:&mut u64,db:&rusqlite::Connection)->Res<()>{
 let mut snapshot=state.clone();let series=snapshot.as_object_mut().unwrap().remove("series");
 let serialized=serde_json::to_string(&snapshot)?;
 if prior.as_ref()==Some(&serialized){return Ok(())}
 let dest=path.join("argus-live.json"); let tmp=path.join(format!("argus-live.json.{}.next",std::process::id()));
 {
   let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp)?;
   f.write_all(serialized.as_bytes())?;
 }
 let ren=std::fs::rename(&tmp,dest); if ren.is_err(){let _=std::fs::remove_file(&tmp);}ren?;
 *prior=Some(serialized);
 if let Some((at,s))=state["at"].as_u64().zip(series.filter(|s|s.as_object().is_some_and(|m|!m.is_empty()))).filter(|_|state["status"]=="ready"){
   let _=(||->Res<()>{ db.execute("INSERT OR IGNORE INTO resource_samples(at,series) VALUES(?1,?2)",rusqlite::params![at,serde_json::to_string(&s)?])?;
     if wall>*pruned+1_800_000 {db.execute("DELETE FROM resource_samples WHERE at<?1",[wall.saturating_sub(86_400_000)])?;*pruned=wall;} Ok(())
   })();
 }
 Ok(())
}
fn fixture_publish(state:&Value,now:u64)->Res<Value>{
 let cwd=std::fs::canonicalize(std::env::current_dir()?)?;
 let path=cwd.join("build-tmp").join(format!("oracle-{}",std::process::id()));
 let parent=std::fs::canonicalize(cwd.join("build-tmp"))?;
 if parent!=cwd.join("build-tmp"){return Err("redirected fixture output".into())}
 std::fs::create_dir(&path)?;
 let db=rusqlite::Connection::open(path.join("argus-resource-history.sqlite"))?;
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=2000; CREATE TABLE IF NOT EXISTS resource_samples(at INTEGER PRIMARY KEY, series TEXT NOT NULL);")?;
 db.execute("INSERT INTO resource_samples(at,series) VALUES(?1,'{}')",[now.saturating_sub(86_400_001)])?;
 let mut prior=None;let mut pruned=0;
 publish(&path,&json!({"source":"Argus","status":"loading","at":null,"cadenceMs":10000,"services":{}}),now,&mut prior,&mut pruned,&db)?;
 publish(&path,state,now,&mut prior,&mut pruned,&db)?;
 publish(&path,state,now,&mut prior,&mut pruned,&db)?;
 let published:Value=serde_json::from_str(&std::fs::read_to_string(path.join("argus-live.json"))?)?;
 let rows=db.prepare("SELECT at,series FROM resource_samples ORDER BY at")?.query_map([],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?;
 let mut history=vec![];for (at,s) in rows{history.push(json!({"at":at,"series":serde_json::from_str::<Value>(&s)?}));}
 Ok(json!({"snapshot":published,"history":history}))
}

fn absolute_path(value:std::ffi::OsString)->Option<std::path::PathBuf>{
 let path=std::path::PathBuf::from(value);
 path.is_absolute().then_some(path)
}
fn configured_path(key:&str)->Option<std::path::PathBuf>{
 absolute_path(std::env::var_os(key)?)
}
fn receiver_runtime()->Option<String>{
 configured_path("WATCHING_DOT_ARGUS_RECEIVER_EXE")?.into_os_string().into_string().ok()
}
#[test]
fn argus_path_configuration_rejects_relative_paths(){
 assert!(absolute_path("notifier.pid".into()).is_none());
 assert!(absolute_path(r"C:relative\notifier.pid".into()).is_none());
 assert!(absolute_path(r"C:\Example\notifier.pid".into()).is_some());
}
fn open_db(path:&std::path::Path)->Res<rusqlite::Connection>{
 let db=rusqlite::Connection::open(path.join("argus-resource-history.sqlite"))?;
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=2000; CREATE TABLE IF NOT EXISTS resource_samples(at INTEGER PRIMARY KEY, series TEXT NOT NULL);")?;Ok(db)
}
fn state_of(status:&str)->Value{json!({"source":"Argus","status":status,"at":null,"cadenceMs":10000,"services":{}})}
fn clock()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64}
fn exact_dir(path:&std::path::Path)->Res<std::path::PathBuf>{
 use std::os::windows::fs::MetadataExt;
 let m=std::fs::symlink_metadata(path)?;
 if !m.is_dir()||m.file_attributes()&0x400!=0{return Err("refusing redirected output directory".into())}
 Ok(std::fs::canonicalize(path)?)
}
fn output_guard(path:&std::path::Path)->Res<()>{
 use std::os::windows::fs::MetadataExt;
 for n in ["argus-live.json","argus-resource-history.sqlite","argus-resource-history.sqlite-wal","argus-resource-history.sqlite-shm","argus-rust.lock"]{
   let p=path.join(n);
   match std::fs::symlink_metadata(&p){
     Ok(m) if !m.is_file()||m.file_attributes()&0x400!=0=>return Err("refusing redirected output file".into()),
     Ok(_)=>{if std::fs::canonicalize(&p)?!=p{return Err("non-canonical output file".into())}},
     Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
     Err(e)=>return Err(e.into()),
   }
 }
 Ok(())
}
fn port_table(exe:&str)->Res<String>{
 use std::io::Read;
 let mut p=Command::new(exe).args(["-ano","-p","tcp"]).creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
 let mut read=p.stdout.take().unwrap();
 let task=std::thread::spawn(move||{let mut t=Vec::new();read.by_ref().take(1024*1024+1).read_to_end(&mut t).map(|_|t)});
 let until=Instant::now()+Duration::from_millis(3200);
 loop {
  match p.try_wait()? {
   Some(s) if s.success()=>break,
   Some(_)=>return Err("netstat exited unsuccessfully".into()),
   None if Instant::now()>=until=>{let _=p.kill();let _=p.wait();return Err("netstat timeout".into())},
   None=>std::thread::sleep(Duration::from_millis(25)),
  }
 }
 let t=task.join().map_err(|_|"netstat stdout reader panicked")??;
 if t.len()>1024*1024{return Err("netstat output exceeds old wrapper limit".into())}
 Ok(String::from_utf8_lossy(&t).into_owned())
}
enum Input{Vendor,Mock{program:String,script:String,net:String,pid:u64}}
impl Input{
 fn start(&self)->Res<Rpc>{match self{
 Self::Mock{program,script,..}=>Rpc::start(program,&[script.clone()]),
 Self::Vendor=>Rpc::start(r"C:\Program Files\Argus\argus.exe",&["--mcp".into()]),
 }}
 fn lookup(&self)->Res<(BTreeMap<u16,BTreeSet<u64>>,u64)>{ match self{
  Self::Mock{net,pid,..}=>Ok((ports(net),*pid)),
  Self::Vendor=>{
   let pid=configured_path("WATCHING_DOT_ARGUS_NOTIFIER_PID").and_then(|p|std::fs::read_to_string(p).ok()).and_then(|s|s.trim().parse().ok()).unwrap_or(0);
   let text=port_table(r"C:\Windows\System32\netstat.exe")?;Ok((ports(&text),pid))
  }
 }}
}
fn run_loop(path:&std::path::Path,input:Input,finish:Option<u64>,scale:u64)->Res<()>{
 use std::os::windows::fs::OpenOptionsExt;
 output_guard(path)?;
 let _lease=std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(path.join("argus-rust.lock"))?;
 let db=open_db(path)?;
 let mut state=state_of("loading");let mut prior=None;let mut pruned=0;
 let evidence=finish.is_some(); let (tasks,requests)=mpsc::channel::<()>();
 let (replies,results)=mpsc::channel::<Value>();
 let worker=std::thread::spawn(move||{
  let mut rpc=None;
  while requests.recv().is_ok(){
   let mut r=(||->Res<Value>{
    if rpc.is_none(){rpc=Some(input.start().map_err(|e|format!("Argus startup: {e}"))?);}
    let (table,pid)=input.lookup().map_err(|e|format!("PID enumeration: {e}"))?;
    let runtime=receiver_runtime(); collect(rpc.as_mut().unwrap(),&table,pid,0,runtime.as_deref())
   })();
   let x=if let Ok(ref mut result)=r{
      // A virtual timestamp of zero is used only to carry age until publication.
      let age=result["_age"].as_u64().unwrap_or(0);result.as_object_mut().unwrap().remove("_age");result["at"]=json!(clock().saturating_sub(age));result.clone()
   }else{
      if evidence{if let Err(e)=&r{eprintln!("{e}");}} rpc=None;state_of("unavailable")
   };
   if replies.send(x).is_err(){break;}
  }
 });
 let mut times=time_fixture::Times::default();let mut initial=Some(1_500);
 let mut next_collect=10_000;let mut next_publish=0;
 let origin=Instant::now();let mut ready=0u64;let mut unavailable=0u64;let mut attempts=vec![];
 let flow=(||->Res<()>{
  loop {
   let elapsed=(origin.elapsed().as_millis() as u64).saturating_mul(scale);
   if let Ok(value)=results.try_recv(){ let ok=value["status"]=="ready";times.finish(elapsed,ok);if ok{ready+=1;}else{unavailable+=1;}state=value; }
   if elapsed>=next_publish {
    publish(path,&state,clock(),&mut prior,&mut pruned,&db)?;
    next_publish=(elapsed/1200+1)*1200;
   }
   if finish.is_some_and(|stop|elapsed>=stop){break;}
   let one=initial.is_some_and(|x|elapsed>=x);
   if one {initial=None;}
   let scheduled=elapsed>=next_collect;
   if scheduled {next_collect=(elapsed/10_000+1)*10_000;}
   if (one||scheduled)&&times.may_begin(elapsed){if evidence{attempts.push(elapsed);}tasks.send(())?;}
   std::thread::sleep(Duration::from_millis(10));
  }
  Ok(())
 })();
 drop(tasks);drop(results);let _=worker.join();
 flow?;
 if evidence{
   let rows:i64=db.query_row("SELECT count(*) FROM resource_samples",[],|r|r.get(0))?;
   let roles:Vec<_>=state["services"].as_object().into_iter().flatten().map(|(k,_)|k).collect();
   println!("{}",json!({"ready":ready,"unavailable":unavailable,"attemptsMs":attempts,"lastStatus":state["status"],"roles":roles,"historyRows":rows,"lastAgeMs":state["at"].as_u64().map(|t|clock().saturating_sub(t))}));
 }
 Ok(())
}
fn loop_entry(a:&[String])->Res<bool>{
 if a.first().is_some_and(|s|s=="--run-standalone"){
  if a.len()!=1{return Err("standalone output path is fixed".into());}
  let configured=configured_path("WATCHING_DOT_ARGUS_PROJECT_DIR").ok_or("configure the absolute Watching Dot project directory")?; let project=exact_dir(&configured)?;
  let path=exact_dir(&project.join("data"))?;
  if path!=project.join("data"){return Err("standalone data directory mismatch".into())}
  // The old Node worker does not use the native lock. The deployment must stop it first.
  run_loop(&path,Input::Vendor,None,1)?;return Ok(true)
 }
 let mock=a.first().is_some_and(|s|s=="--fixture-loop");
 let shadow=a.first().is_some_and(|s|s=="--shadow-three");
 if !shadow&&!mock{return Ok(false)}
 if (shadow&&a.len()!=2)||(mock&&a.len()!=7){return Err("wrong isolated loop arguments".into());}
 let leaf=&a[1];
 if !leaf.starts_with("loop-")||!leaf.chars().all(|c|c.is_ascii_lowercase()||c.is_ascii_digit()||c=='-'){return Err("invalid isolated output name".into());}
 let cwd=exact_dir(&std::env::current_dir()?)?;
 let parent=exact_dir(&cwd.join("build-tmp"))?;
 if parent!=cwd.join("build-tmp"){return Err("redirected build-tmp".into());}
 let dest=parent.join(leaf);
 match std::fs::create_dir(&dest){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.into())}
 if exact_dir(&dest)?!=dest{return Err("redirected isolated output".into());}
 let (input,end,scale)=if shadow{(Input::Vendor,27_000,1)}else{
   let mp=fixture_path(&a[3])?; let mp=mp.to_string_lossy();
   let script=mp.strip_prefix(r"\\?\").unwrap_or(&mp).to_string();
   (Input::Mock{program:a[2].clone(),script,net:std::fs::read_to_string(fixture_path(&a[4])?)?,pid:a[5].parse()?},a[6].parse::<u64>()?,4)
 };
 run_loop(&dest,input,Some(end),scale)?;Ok(true)
}

fn main()->Res<()>{
 let a:Vec<_>=std::env::args().skip(1).collect(); if loop_entry(&a)?{return Ok(())}
 if !(a.len()==6||(a.len()==7&&a[6]=="--recognize-runtime-rust"))||a[0]!="--fixture-once"{return Err("isolated collector: use --fixture-once <node> <mock> <netstat> <notifier-pid> <time>".into())}
 let mp=fixture_path(&a[2])?;let mp=mp.to_string_lossy();let script=mp.strip_prefix(r"\\?\").unwrap_or(&mp).to_string(); let mut rpc=Rpc::start(&a[1],&[script])?;
 let net=std::fs::read_to_string(fixture_path(&a[3])?)?;
 let now=a[5].parse()?; let pid=a[4].parse()?;
 let runtime=a.get(6).and_then(|_|receiver_runtime());
 let mut state=collect(&mut rpc,&ports(&net),pid,now,runtime.as_deref()).unwrap_or_else(|_|json!({"source":"Argus","status":"unavailable","at":null,"cadenceMs":10000,"services":{},"series":{}}));
 state.as_object_mut().unwrap().remove("_age");let result=fixture_publish(&state,now)?; println!("{}",json!({"state":state,"out":result}));Ok(())
}
mod time_fixture {

#[derive(Default)]
pub struct Times{failed_until:u64,active:bool}
impl Times {
 pub fn may_begin(&mut self,elapsed:u64)->bool{
   if self.active||elapsed<self.failed_until{return false;}
   self.active=true;true
 }
 pub fn finish(&mut self,elapsed:u64,ok:bool){
   self.active=false;if !ok{self.failed_until=elapsed.saturating_add(20_000);}
 }
}
#[cfg(test)]
fn until_last(first:u64,interval:u64,elapsed:u64)->Option<u64>{
 if elapsed<first{return None;} Some(first+(elapsed-first)/interval*interval)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn intervals_and_backoff(){
  assert_eq!(until_last(1_500,10_000,1_499),None);
  assert_eq!(until_last(10_000,10_000,22_000),Some(20_000));
  assert_eq!(until_last(0,1_200,10_000),Some(9_600));
  let mut s=Times::default();
  assert!(s.may_begin(1_500));assert!(!s.may_begin(10_000));s.finish(12_000,false);
  assert!(!s.may_begin(20_000));assert!(!s.may_begin(30_000));assert!(s.may_begin(40_000));
  s.finish(41_000,true);assert!(s.may_begin(50_000));
 }
}

}