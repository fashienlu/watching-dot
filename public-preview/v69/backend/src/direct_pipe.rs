//! No network route. Only the owned host's inherited control pipes reach this code.
use std::{collections::HashMap,sync::{Arc,Mutex},time::{Instant,Duration}};
use wd_messaging_rust::routes::{Adapter,direct::DirectLease};
use serde::Deserialize;
use serde_json::{json,Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    seq:String, action:String, id:String, pin:String,
    #[serde(default)] device:String, #[serde(default)] binding:String,
    #[serde(default)] data:Value,
}

type Slots=HashMap<String,(DirectLease,Instant)>;
#[derive(Default)]
pub struct Pipe(Arc<Mutex<Slots>>);

impl Pipe {
    fn execute(&self, adapter:&Adapter, cmd:&Command)->Option<Value>{
        if cmd.id.len()!=64 || !cmd.id.bytes().all(|x|x.is_ascii_hexdigit() && !x.is_ascii_uppercase()) {return None}
        if matches!(cmd.action.as_str(),"publish"|"withdraw"|"inspect"|"offer") {
            return adapter.direct_host_command(&cmd.action,&cmd.device,&cmd.id,&cmd.pin,cmd.data.clone()).ok()
        }
        if !cmd.data.is_null(){return None}
        let mut jobs=self.0.lock().ok()?;
        match cmd.action.as_str(){
            "bind"|"revoke"=>{
                adapter.direct_registration(&cmd.id,&cmd.device,&cmd.pin,cmd.action=="bind").ok()?;
                Some(Value::Null)
            }
            "claim"=>{
                if jobs.len()>=2 || jobs.contains_key(&cmd.id) || cmd.pin.len()!=64 ||
                     !cmd.pin.bytes().all(|x| x.is_ascii_hexdigit()){return None}
                let lease=adapter.claim_direct(&cmd.id,&cmd.pin,&cmd.binding).ok()?;
                let ticket=lease.check().ok()?;
                let weak=Arc::downgrade(&self.0);
                let id=cmd.id.clone();
                // Never pin the maintenance read lock indefinitely after an abandoned claim.
                std::thread::Builder::new().name("wd-lease-expiry".into()).spawn(move||loop{
                    std::thread::sleep(Duration::from_secs(5));
                    let Some(all)=weak.upgrade() else{break};
                    let Ok(mut jobs)=all.lock() else{break};
                    let Some((lease,last))=jobs.get(&id) else{break};
                    if last.elapsed()>=Duration::from_secs(30)||lease.check().is_err(){jobs.remove(&id);break}
                }).ok()?;
                jobs.insert(cmd.id.clone(),(lease,Instant::now()));
                Some(json!(ticket))
            }
            "check" if cmd.pin.is_empty()=>{
                let (lease,last)=jobs.get_mut(&cmd.id)?;
                if last.elapsed()>=Duration::from_secs(30){return None}
                let ticket=lease.check().ok()?;
                *last=Instant::now();Some(json!(ticket))
            }
            "release" if cmd.pin.is_empty()=>{jobs.remove(&cmd.id)?;Some(Value::Null)}
            _=>None
        }
    }
    pub fn reply(&self,a:Option<&Adapter>,line:&str)->String{
        let denied="WD_MANAGED direct:{}".to_string();
        let Ok(cmd)=serde_json::from_str::<Command>(line) else{return denied};
        if cmd.seq.len()!=32 || !cmd.seq.bytes().all(|x|x.is_ascii_hexdigit()){return denied}
        let result=a.and_then(|db|self.execute(db,&cmd));
        format!("WD_MANAGED direct:{}",json!({"seq":cmd.seq,"ok":result.is_some(),"ticket":result}))
    }
}
