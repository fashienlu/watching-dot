use std::{collections::HashMap,path::{Path,PathBuf},ptr::null_mut,sync::RwLock,time::Duration};
use serde_json::{Value,json};
use windows_sys::Win32::{System::{Performance::*,SystemInformation::{GlobalMemoryStatusEx,MEMORYSTATUSEX}},NetworkManagement::IpHelper::{GetExtendedTcpTable,TCP_TABLE_OWNER_PID_LISTENER,MIB_TCPROW_OWNER_PID}};
use crate::{now,read_catalog,fixed};
static CACHE:RwLock<Option<(u64,Value,String)>>=RwLock::new(None);
pub fn current()->Value{
    CACHE.read().ok().and_then(|g|g.as_ref().filter(|(t,_,_)|now().abs_diff(*t)<30000).map(|(_,s,_)|s.clone())).unwrap_or_else(||json!({"status":"unavailable"}))
}
pub fn latest()->Option<(i64,String)>{
    CACHE.read().ok()?.as_ref().filter(|(t,_,_)|now().abs_diff(*t)<30000).map(|(t,_,s)|(*t as i64,s.clone()))
}
// pdh.h exposes this flag as a macro outside the generated Win32 metadata.
const PDH_FMT_NOCAP100:u32=0x8000;
const COUNTERS:[&str;8]=[
    r"\Processor(_Total)\% Processor Time",r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",r"\PhysicalDisk(_Total)\Disk Write Bytes/sec",
    r"\Network Interface(*)\Bytes Received/sec",r"\Network Interface(*)\Bytes Sent/sec",

    r"\GPU Engine(*)\Utilization Percentage",r"\GPU Process Memory(*)\Dedicated Usage",
    r"\GPU Adapter Memory(*)\Dedicated Usage"
];
struct Counters { query:PDH_HQUERY, counters:[PDH_HCOUNTER;COUNTERS.len()], last:HashMap<u32,(u64,u64,std::time::Instant)> }
impl Drop for Counters {fn drop(&mut self){unsafe{PdhCloseQuery(self.query);}}}
impl Counters{
    fn open()->Option<Self>{
        let mut q=null_mut();
        unsafe{if PdhOpenQueryW(null_mut(),0,&mut q)!=0{return None}}
        let mut c=Self{query:q,counters:[null_mut();COUNTERS.len()],last:HashMap::new()};
        for (i,path) in COUNTERS.iter().enumerate(){
            let name=path.encode_utf16().chain([0]).collect::<Vec<_>>();
            unsafe{if PdhAddEnglishCounterW(q,name.as_ptr(),0,&mut c.counters[i])!=0{c.counters[i]=null_mut()}}
        }
        Some(c)
    }
    fn scalar(&self,n:usize)->Option<f64>{
        let mut v=PDH_FMT_COUNTERVALUE::default();
        let h=self.counters[n];if h.is_null(){return None}
        unsafe{if PdhGetFormattedCounterValue(h,PDH_FMT_DOUBLE,null_mut(),&mut v)!=0{return None}}
        value(&v)
    }
    fn array(&self,n:usize)->HashMap<String,f64>{
        let mut m=HashMap::new();let h=self.counters[n];if h.is_null(){return m}
        let mut len=0;let mut count=0;
        // PDH returns a single buffer of records followed by UTF-16 names.
        unsafe{
            PdhGetFormattedCounterArrayW(h,PDH_FMT_DOUBLE,&mut len,&mut count,null_mut());
            if !(1..=8_388_608).contains(&len){return m}
            let mut buf=vec![0u64;(len as usize).div_ceil(8)];
            let ptr=buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(h,PDH_FMT_DOUBLE|PDH_FMT_NOCAP100,&mut len,&mut count,ptr)!=0{return m}
            let end=ptr as usize+buf.len()*8;
            if count as usize*size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()>buf.len()*8{return m}
            for x in std::slice::from_raw_parts(ptr,count as usize){
                let p=x.szName as usize;
                if p<ptr as usize || p>=end || p%2!=0{continue}
                let w=std::slice::from_raw_parts(x.szName,((end-p)/2).min(1024));
                if let (Some(l),Some(v))=(w.iter().position(|&u|u==0),value(&x.FmtValue)){m.insert(String::from_utf16_lossy(&w[..l]),v);}
            }
        }
        m
    }
    fn sample(&mut self,ports:&HashMap<u16,String>)->Option<(Value,Value)>{
        if unsafe{PdhCollectQueryData(self.query)}!=0{return None}
        let mut sys=json!({});
        for (i,k) in ["cpu","diskReadKiBps","diskWriteKiBps"].iter().enumerate(){
            if let Some(n)=self.scalar(i){sys[*k]=json!(if i==0{n}else{n/1024.})}
        }
        let mut mem=MEMORYSTATUSEX::default();mem.dwLength=size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe{GlobalMemoryStatusEx(&mut mem)}!=0{sys["memMiB"]=json!(mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys) as f64/1048576.);sys["totalMiB"]=json!(mem.ullTotalPhys as f64/1048576.);}
        for (i,k) in [(3,"netRxKiBps"),(4,"netTxKiBps")]{
            let a=self.array(i);if !a.is_empty(){sys[k]=json!(a.values().sum::<f64>()/1024.)}
        }
        let mut next=HashMap::new();
        let cores=std::thread::available_parallelism().ok()?.get() as f64;
        let mut engines:HashMap<String,f64>=HashMap::new();
        let mut gpu:HashMap<u32,f64>=HashMap::new();
        for (name,v) in self.array(5){
            if let Some((pid,engine))=gpu_instance(&name){
                *engines.entry(engine.into()).or_default()+=v;
                let peak=gpu.entry(pid).or_default();*peak=peak.max(v);
            }
        }
        if let Some(peak)=engines.values().copied().reduce(f64::max){sys["gpu"]=json!(peak.min(100.))}
        if let Some(mib)=adapter_mib(self.array(7)){sys["vramMiB"]=json!(mib)}
        let mut vram:HashMap<u32,f64>=HashMap::new();
        for (name,v) in self.array(6){if let Some((pid,_))=gpu_instance(&name){*vram.entry(pid).or_default()+=v/1048576.}}
        let mut owners=listen();let mut wanted=vec![(std::process::id(),"wd-shared".to_string())];
        for (port,id) in ports{if let Some(pid)=owners.remove(port).filter(|p|*p>0){wanted.push((pid,id.clone()));}}
        let mut svc=json!({});let mut series=json!({"system:main":sys.clone()});
        for (pid,id) in wanted {
            let Some((born,total,rss))=process(pid)else{continue};
            let mark=std::time::Instant::now();
            let mut row=json!({"processes":1});
            if let Some((old,base,at))=self.last.get(&pid){
                let elapsed=mark.duration_since(*at).as_secs_f64();
                if born==*old&&total>=*base&&elapsed>0.0{
                    row["cpu"]=json!(((total-*base) as f64/100000.0/elapsed/cores).min(100.0));
                }
            }
            next.insert(pid,(born,total,mark));
            if let Some(bytes)=rss{row["memMiB"]=json!(bytes as f64/1048576.0)}
            if let Some(v)=gpu.get(&pid){row["gpu"]=json!(v.min(100.))}
            if let Some(v)=vram.get(&pid){row["vramMiB"]=json!(v)}
            series[format!("{id}:main")]=row.clone();svc[id]=row;
        }
        self.last=next;
        let t=now();
        Some((json!({"source":"windows-native","status":"ready","at":t,"cadenceMs":10000,"services":svc,"system":sys}),series))
    }
}
use windows_sys::Win32::{Foundation::{CloseHandle,FILETIME,HANDLE},System::Threading::{OpenProcess,GetProcessTimes,PROCESS_QUERY_LIMITED_INFORMATION}};
#[repr(C)]
#[derive(Default)]
struct MemoryCounters{cb:u32,faults:u32,peak:usize,working_set:usize,other:[usize;6]}
#[link(name="kernel32")]
unsafe extern "system"{
    fn K32GetProcessMemoryInfo(process:HANDLE,out:*mut MemoryCounters,size:u32)->i32;
}
fn ticks(t:FILETIME)->u64{(u64::from(t.dwHighDateTime)<<32)|u64::from(t.dwLowDateTime)}
fn process(pid:u32)->Option<(u64,u64,Option<usize>)>{
    unsafe{
        let handle=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid);
        if handle.is_null(){return None}
        let [mut birth,mut exit,mut kernel,mut user]=[FILETIME::default();4];
        let ok=GetProcessTimes(handle,&mut birth,&mut exit,&mut kernel,&mut user);
        let mut mem=MemoryCounters::default();mem.cb=size_of::<MemoryCounters>() as u32;
        let size=mem.cb;
        let read=K32GetProcessMemoryInfo(handle,&mut mem,size);
        CloseHandle(handle);
        if ok==0||ticks(exit)!=0{return None}
        Some((ticks(birth),ticks(kernel)+ticks(user),(read!=0).then_some(mem.working_set)))
    }
}
// Adapter counters are gauges. Process counters can count shared allocations repeatedly.
fn adapter_mib(samples: HashMap<String, f64>) -> Option<f64> {
    fn identity(name: &str) -> Option<(u32,u32,u32)> {
        let lower = name.to_ascii_lowercase();
        let name = match lower.split_once('#') {
            Some((base, suffix)) => { suffix.parse::<u32>().ok()?; base },
            None => &lower,
        };
        let (luid, physical) = name.strip_prefix("luid_0x")?.split_once("_phys_")?;
        let (hi, lo) = luid.split_once("_0x")?;
        if hi.len()!=8 || lo.len()!=8 || !hi.bytes().chain(lo.bytes()).all(|c|c.is_ascii_hexdigit())
            || !physical.bytes().all(|c|c.is_ascii_digit()) { return None }
        Some((u32::from_str_radix(hi,16).ok()?, u32::from_str_radix(lo,16).ok()?, physical.parse().ok()?))
    }
    let mut unique = HashMap::new();
    for (name, bytes) in samples {
        if !bytes.is_finite() || bytes < 0.0 { continue }
        if let Some(key) = identity(&name) {
            unique.entry(key).and_modify(|v: &mut f64| *v = v.max(bytes)).or_insert(bytes);
        }
    }
    unique.into_values().reduce(|a,b|a+b).filter(|v|v.is_finite()).map(|bytes|bytes/1_048_576.0)
}
fn gpu_instance(s:&str)->Option<(u32,&str)>{let (pid,part)=s.strip_prefix("pid_")?.split_once('_')?;Some((pid.parse().ok()?,part))}
fn value(x:&PDH_FMT_COUNTERVALUE)->Option<f64>{let n=unsafe{x.Anonymous.doubleValue};(x.CStatus<=1&&n.is_finite()&&n>=0.).then_some(n)}
fn listen()->HashMap<u16,u32>{
    let mut result=HashMap::new();let mut size=0;
    unsafe{
        GetExtendedTcpTable(null_mut(),&mut size,0,2,TCP_TABLE_OWNER_PID_LISTENER,0);
        if !(4..=4194304).contains(&size){return result}
        let mut data=vec![0u32;(size as usize).div_ceil(4)];
        if GetExtendedTcpTable(data.as_mut_ptr().cast(),&mut size,0,2,TCP_TABLE_OWNER_PID_LISTENER,0)!=0{return result}
        let count=data[0] as usize;
        if count*size_of::<MIB_TCPROW_OWNER_PID>()>data.len()*4-4{return result}
        for r in std::slice::from_raw_parts(data.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(),count){
            result.entry(u16::from_be(r.dwLocalPort as u16)).and_modify(|pid|if *pid!=r.dwOwningPid{*pid=0}).or_insert(r.dwOwningPid);
        }
    }
    result
}
fn history(path:&Path,t:u64,series:&str)->rusqlite::Result<()>{
    let db=rusqlite::Connection::open(path)?;
    db.busy_timeout(Duration::from_millis(300))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS resource_samples(at INTEGER PRIMARY KEY,series TEXT NOT NULL);CREATE TABLE IF NOT EXISTS wd_sample_times(at INTEGER PRIMARY KEY);")?;
    let tx=db.unchecked_transaction()?;
    if tx.execute("INSERT OR IGNORE INTO resource_samples VALUES(?1,?2)",rusqlite::params![t,series])?==1{
        tx.execute("INSERT INTO wd_sample_times VALUES(?1)",[t])?;
    }
    let cutoff=t.saturating_sub(86_400_000);
    tx.execute("DELETE FROM resource_samples WHERE at IN(SELECT at FROM wd_sample_times WHERE at<?1)",[cutoff])?;
    tx.execute("DELETE FROM wd_sample_times WHERE at<?1",[cutoff])?;tx.commit()
}
pub fn start(root:PathBuf){
    std::thread::spawn(move||{
        let Some(mut c)=Counters::open()else{return};
        loop {
            let mut ports=HashMap::new();
            if let Some(cat)=read_catalog(&root){
                for s in cat.services{let port=if s.id=="obs-camera"&&super::zte_native::enabled(&root){Some(48961)}else if s.id=="codex-proxy"{Some(super::codex_proxy_admin::BUSINESS_PORT)}else{fixed(&s.id).or(s.port)};if let Some(p)=port{ports.insert(p,s.id);}}
            }
            if let Some((v,series))=c.sample(&ports){
                let t=now();let raw=series.to_string();
                if let Ok(mut w)=CACHE.write(){*w=Some((t,v,raw.clone()))}
                if history(&root.join("data/argus-resource-history.sqlite"),t,&raw).is_err(){eprintln!("WD native resource sample not persisted")}
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    });
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn adapter_identity_and_missing(){
    let a="luid_0x00000000_0x000109DF_phys_0";
    let sample=|xs:&[(&str,f64)]|adapter_mib(xs.iter().map(|(n,v)|(n.to_string(),*v)).collect());
    assert_eq!(sample(&[]),None);
    assert_eq!(sample(&[("_Total",99.),("pid_7_luid_0x00000000_0x000109DF_phys_0",42.),("unknown",1.),(a,f64::NAN)]),None);
    assert_eq!(sample(&[(a,-1.)]),None);
    assert_eq!(sample(&[(a,0.)]),Some(0.));
    assert_eq!(sample(&[(a,1048576.),("LUID_0X00000000_0X000109df_PHYS_0#1",1048576.),
        ("luid_0x00000000_0x000109df_phys_1",2097152.),("luid_0x00000000_0x00013431_phys_0",0.),
        ("luid_0x00000001_0x000109df_phys_0",4194304.)]),Some(7.));
 }
 #[test]fn adapter_history_roundtrip(){
    let path=std::env::temp_dir().join(format!("wd-adapter-test-{}.sqlite",std::process::id()));
    assert!(!path.exists());
    let mut c=Counters::open().unwrap();
    let ports=HashMap::new();
    let _=c.sample(&ports);
    std::thread::sleep(Duration::from_millis(1250));
    let (live,series)=c.sample(&ports).unwrap();
    let sys=&live["system"];
    assert_eq!(sys,&series["system:main"]);
    let t=now();
    history(&path,t,&series.to_string()).unwrap();
    let db=rusqlite::Connection::open(&path).unwrap();
    let stored:String=db.query_row("SELECT series FROM resource_samples WHERE at=?1",[t],|r|r.get(0)).unwrap();
    assert_eq!(stored,series.to_string());
    println!("system:main persisted={sys}");
    c.counters[7]=null_mut();
    let (missing,rows)=c.sample(&ports).unwrap();
    assert!(missing["system"].get("vramMiB").is_none() && rows["system:main"].get("vramMiB").is_none());
    assert!(rows["system:main"]["memMiB"].is_number());
    drop(db);std::fs::remove_file(path).unwrap();
 }
 #[test]fn windows_sample(){
    let mut c=Counters::open().unwrap();let mut ports=HashMap::new();ports.insert(18451,"codex-proxy".to_owned());
    println!("proxy listener mapped={}",listen().contains_key(&18451));let _=c.sample(&ports);std::thread::sleep(Duration::from_millis(1250));
    let (s,v)=c.sample(&ports).unwrap();println!("system={} wd={} proxy={}",s["system"],v["wd-shared:main"],v["codex-proxy:main"]);
    assert!(s["system"]["cpu"].is_number()&&s["system"]["memMiB"].is_number()&&v["wd-shared:main"]["memMiB"].is_number());
 }
}