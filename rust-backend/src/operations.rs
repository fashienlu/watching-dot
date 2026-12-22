use axum::{Json,extract::{Form,Path,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use serde::{Deserialize,Serialize};
use serde_json::json;
use std::{collections::VecDeque,sync::Arc,time::Duration};
use tokio::sync::Mutex;
use super::{Shared,authenticated,csrf,now};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Service { DavC,DavD,Receiver,Relay,Camera,Desktop,Notifier,DavGroup }
impl Service{
    fn parse(s:&str)->Option<Self>{Some(match s{"webdav-c"=>Self::DavC,"webdav-d"=>Self::DavD,"receiver"=>Self::Receiver,"relay"=>Self::Relay,"obs-camera"=>Self::Camera,"obs-desktop"=>Self::Desktop,"obs-notifier"=>Self::Notifier,"webdav"=>Self::DavGroup,_=>return None})}
    const IDS:[&'static str;8]=["webdav-c","webdav-d","receiver","relay","obs-camera","obs-desktop","obs-notifier","webdav"];
    pub(crate) fn id(self)->&'static str{Self::IDS[self as usize]}
}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(rename_all="lowercase")]
pub(crate) enum Action { Start,Stop,Restart }
impl Action {fn event(self)->&'static str{match self{Self::Start=>"action_start",Self::Stop=>"action_stop",Self::Restart=>"action_restart"}}}
#[derive(Clone,Copy,Serialize,Debug,PartialEq,Eq)]
#[serde(rename_all="lowercase")]
enum Phase { Working,Done,Error }
#[derive(Clone,Serialize)]
struct Operation {id:&'static str,action:Action,state:Phase,message:&'static str,at:u64}
#[derive(Clone,Serialize)]
struct Record {at:u64,id:&'static str,status:&'static str}
#[derive(Default)]
struct StateData { current:Option<Operation>,history:VecDeque<Record> }
#[derive(Default)]
struct Fixture { entries:Mutex<[bool;8]> }
impl Fixture{
    async fn set_verified(&self,service:Service,up:bool)->Result<(),()> {
        // Deliberately no process, Windows task, production marker, filesystem or network forwarding.
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.entries.lock().await[service as usize]=up;
        if self.entries.lock().await[service as usize]==up{Ok(())}else{Err(())}
    }
}
pub struct Queue { data:Mutex<StateData>, backend:Option<Fixture>, windows:Option<super::windows_ops::Windows>, #[cfg(test)] proxy_fixture:Option<(std::path::PathBuf,u16)> }
impl Queue {
    pub fn new(simulated:bool)->Self{Self{data:Mutex::default(),backend:simulated.then(Fixture::default),windows:None,#[cfg(test)] proxy_fixture:None}}
    pub fn for_windows(root:std::path::PathBuf)->Self{Self{data:Mutex::default(),backend:None,windows:Some(super::windows_ops::Windows::new(root)),#[cfg(test)] proxy_fixture:None}}
    #[cfg(test)]
    pub(crate) fn for_proxy_fixture(root:std::path::PathBuf,port:u16)->Self{
        let mut q=Self::for_windows(root.clone());q.proxy_fixture=Some((root,port));q
    }
    pub(crate) fn proxy_root(&self)->Option<std::path::PathBuf>{
        #[cfg(test)]
        if let Some((root,_))=&self.proxy_fixture{return Some(root.clone())}
        proxy_root()
    }
    async fn proxy_health(&self)->Option<&'static str>{
        #[cfg(test)]
        if let Some((_,port))=&self.proxy_fixture{return super::resident::fixture_codex_check(*port).await}
        super::resident::check("codex-proxy").await.map(|r|r.0)
    }
    pub(crate) async fn proxy_state(&self,root:&std::path::Path)->super::codex_proxy_intent::State{
        proxy_state_from(root,self.proxy_health()).await
    }
    pub fn windows_enabled(&self)->bool{self.windows.is_some()}
    pub fn enabled(&self)->bool{self.backend.is_some()||self.windows.is_some()}
    pub fn allowed(&self)->&[&'static str]{if self.enabled(){&Service::IDS}else{&[]}}
    pub async fn current(&self)->serde_json::Value{json!(self.data.lock().await.current)}
    fn receipt(&self,service:Service,action:Action,phase:Phase)->Operation {
        let message=if self.windows.is_some(){match phase{Phase::Working=>"正在等待服务响应",Phase::Done=>"已确认目标服务的运行状态",Phase::Error=>"未确认操作成功；检查服务状态后再试"}}else{match phase{Phase::Working=>"夹具正在验证状态",Phase::Done=>"夹具已验证，无真实服务变更",Phase::Error=>"夹具未确认操作成功"}};
        Operation{id:service.id(),action,state:phase,message,at:now()}
    }
    async fn accept_receiver(self:Arc<Self>, messaging:wd_messaging_rust::routes::Adapter,action:Action)->Result<Operation,StatusCode>{
        let mut data=self.data.lock().await;
        if data.current.as_ref().is_some_and(|o|o.state==Phase::Working){return Err(StatusCode::CONFLICT)}
        if messaging.console_storage_ready().await!=Some(true){return Err(StatusCode::SERVICE_UNAVAILABLE)}
        let paused=messaging.transfer_paused().await;
        if !matches!((paused,action),(true,Action::Start)|(false,Action::Stop|Action::Restart)){return Err(StatusCode::CONFLICT)}
        let initial=Operation{id:"receiver",action,state:Phase::Working,message:"Changing transfer availability",at:now()};
        data.current=Some(initial.clone());drop(data);
        tokio::spawn(async move{
            let result=match action{
                Action::Start=>messaging.set_transfer_paused(false).await,
                Action::Stop=>messaging.set_transfer_paused(true).await,
                Action::Restart=>messaging.restart_transfer().await,
            };
            let ok=result.is_ok()&&messaging.transfer_paused().await==matches!(action,Action::Stop)
                &&messaging.console_storage_ready().await==Some(true);
            let (phase,message)=if ok{(Phase::Done,"Transfer state verified")}else{(Phase::Error,"Transfer state was not confirmed")};
            let mut d=self.data.lock().await;
            let at=now();
            d.history.push_front(Record{at,id:"receiver",status:if ok{action.event()}else{"action_error"}});
            d.history.truncate(1000);
            d.current=Some(Operation{id:"receiver",action,state:phase,message,at});
        });
        Ok(initial)
    }
    async fn accept_proxy(self:Arc<Self>, action:Action)->Result<Operation,StatusCode>{
        use super::codex_proxy_intent::{self as intent, State as P};
        if !self.windows_enabled(){return Err(StatusCode::NOT_IMPLEMENTED)}
        let root=self.proxy_root().ok_or(StatusCode::NOT_IMPLEMENTED)?;
        let mut data=self.data.lock().await;
        if data.current.as_ref().is_some_and(|o|o.state==Phase::Working){return Err(StatusCode::CONFLICT)}
        let state=self.proxy_state(&root).await;
        let op=match action{Action::Start=>intent::Action::Start,Action::Stop=>intent::Action::Stop,Action::Restart=>intent::Action::Restart};
        let nonce=rand::random::<u128>();
        let result=tokio::task::spawn_blocking(move||intent::apply(&root,state,op,nonce)).await;
        match result{
            Ok(Ok(()))=>{},
            Ok(Err(intent::ApplyError::Conflict))=>return Err(StatusCode::CONFLICT),
            Ok(Err(intent::ApplyError::Io(e)))=>{eprintln!("proxy control write failed: {:?}",e.kind());return Err(StatusCode::SERVICE_UNAVAILABLE)},
            Err(_)=>return Err(StatusCode::SERVICE_UNAVAILABLE),
        }
        let initial=Operation{id:"codex-proxy",action,state:Phase::Working,message:"Waiting for proxy health confirmation",at:now()};
        data.current=Some(initial.clone());drop(data);
        tokio::spawn(async move {
            let ok=tokio::time::timeout(Duration::from_secs(30),async{
                let root=self.proxy_root().ok_or(())?;
                let mut saw_down=false;
                loop{
                    let current=self.proxy_state(&root).await;
                    match action{
                        Action::Start if current==P::Running=>break,
                        Action::Stop if current==P::Stopped=>break,
                        Action::Restart=>{
                            if current==P::Running&&(saw_down||intent::restart_confirmed(&root,nonce)){break}
                            if self.proxy_health().await==Some("offline"){saw_down=true}
                        },
                        _=>{},
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
                Ok::<(),()>(())
            }).await.is_ok_and(|v|v.is_ok());
            let (state,message)=if ok{(Phase::Done,"Proxy state verified")}else{(Phase::Error,"Proxy state was not confirmed")};
            self.data.lock().await.current=Some(Operation{id:"codex-proxy",action,state,message,at:now()});
        });
        Ok(initial)
    }
    async fn accept(self:Arc<Self>,service:Service,action:Action)->Result<Operation,StatusCode>{
        if !self.enabled(){return Err(StatusCode::NOT_IMPLEMENTED)}
        let mut data=self.data.lock().await;
        if data.current.as_ref().is_some_and(|o|o.state==Phase::Working){return Err(StatusCode::CONFLICT)}
        let initial=self.receipt(service,action,Phase::Working); data.current=Some(initial.clone());drop(data);
        tokio::spawn(async move{
            let ok=if let Some(w)=&self.windows{w.act(service,action).await.is_ok()}else{let f=self.backend.as_ref().expect("fixture selected");tokio::time::timeout(Duration::from_secs(3),async{
                let targets:&[Service]=if service==Service::DavGroup{&[Service::DavC,Service::DavD]}else{std::slice::from_ref(&service)};
                for &target in targets{
                    if matches!(action,Action::Restart|Action::Stop){f.set_verified(target,false).await?;}
                    if matches!(action,Action::Restart|Action::Start){f.set_verified(target,true).await?;}
                }
                Ok::<_,()>(())
            }).await.is_ok_and(|r|r.is_ok())};
            let end=self.receipt(service,action,if ok{Phase::Done}else{Phase::Error});
            if let Some(w)=&self.windows{if let Err(e)=w.log(service,if ok{action.event()}else{"action_error"},end.at){eprintln!("Unable to append operation receipt: {e}");}}
            let mut d=self.data.lock().await;
            d.history.push_front(Record{at:end.at,id:end.id,status:if ok{action.event()}else{"action_error"}});
            d.history.truncate(1000);
            d.current=Some(end);
        });
        Ok(initial)
    }
}
pub(crate) fn proxy_root()->Option<std::path::PathBuf>{
    let enabled=std::env::args().nth(4).as_deref()==Some("--production")||std::env::var("WD_CODEX_PROXY_CONTROL").ok().as_deref()==Some("1");
    if !enabled{return None}
    let p=std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("WD-CodexProxy-Admin");
    p.is_absolute().then_some(p)
}
async fn proxy_state_from(root:&std::path::Path,health:impl std::future::Future<Output=Option<&'static str>>)->super::codex_proxy_intent::State{
    use super::codex_proxy_intent::{self as intent,State as P};
    if !intent::supervisor_fresh(root,now()){return P::Abnormal}
    use std::os::windows::fs::MetadataExt;
    let held=match std::fs::symlink_metadata(root.join("proxy.paused")){
        Ok(m) if m.is_file()&&m.file_attributes()&0x400==0=>true,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>false,
        _=>return P::Abnormal,
    };
    match (held,health.await){
        (true,Some("offline"))=>P::Stopped,
        (false,Some("healthy"))=>P::Running,
        _=>P::Abnormal,
    }
}
#[derive(Deserialize)]
pub struct Input{action:Action,form_token:String}
pub async fn action(State(a):State<Shared>,Path(id):Path<String>,h:HeaderMap,Form(f):Form<Input>,messaging:Option<wd_messaging_rust::routes::Adapter>,receiver_control:bool)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !a.ops.enabled(){return (StatusCode::NOT_IMPLEMENTED,"Rust 只读预览不执行真实控制").into_response()}
    if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
    if id=="codex-proxy"{
        return match a.ops.clone().accept_proxy(f.action).await {
            Ok(receipt)=>(StatusCode::ACCEPTED,Json(receipt)).into_response(),
            Err(s)=>s.into_response(),
        };
    }
    if id=="receiver"{if let Some(messaging)=messaging{
        if !receiver_control{return StatusCode::CONFLICT.into_response()}
        return match a.ops.clone().accept_receiver(messaging,f.action).await{
            Ok(receipt)=>(StatusCode::ACCEPTED,Json(receipt)).into_response(),
            Err(s)=>s.into_response(),
        }
    }}
    if matches!(id.as_str(),"obs-camera"|"relay")&&super::zte_native::enabled(&a.root){return StatusCode::CONFLICT.into_response()} let Some(s)=Service::parse(&id)else{return StatusCode::NOT_FOUND.into_response()};
    match a.ops.clone().accept(s,f.action).await{
        Ok(receipt)=>(StatusCode::ACCEPTED,Json(receipt)).into_response(),
        Err(s)=>s.into_response(),
    }
}
pub async fn fixture_history(State(a):State<Shared>,h:HeaderMap)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if a.ops.backend.is_none(){return StatusCode::NOT_FOUND.into_response()}
    let d=a.ops.data.lock().await;
    Json(json!({"fixture":true,"records":d.history})).into_response()
}
#[cfg(test)]
mod tests{
    use super::*;
    #[tokio::test]async fn disabled_and_strict_allowlist(){
        assert_eq!(Service::parse("obs-notifier"),Some(Service::Notifier));
        assert!(Service::parse("obs-desktop;PowerShell").is_none());
        assert!(matches!(Arc::new(Queue::new(false)).accept(Service::Desktop,Action::Stop).await,Err(StatusCode::NOT_IMPLEMENTED)));
    }
    #[tokio::test]async fn dav_group_operations_affect_both_mounts_only(){
        let q=Arc::new(Queue::new(true));
        for (action,expected) in [(Action::Start,true),(Action::Restart,true),(Action::Stop,false)]{
            let p=q.clone().accept(Service::DavGroup,action).await.unwrap();
            assert_eq!(p.id,"webdav");
            assert!(matches!(q.clone().accept(Service::DavC,Action::Stop).await,Err(StatusCode::CONFLICT)));
            tokio::time::timeout(Duration::from_secs(4),async{
                loop{
                    let current=q.current().await;
                    if current["state"]=="done"{break}
                    assert_eq!(current["state"],"working");
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            }).await.unwrap();
            let entries=q.backend.as_ref().unwrap().entries.lock().await;
            assert_eq!(entries[Service::DavC as usize],expected);
            assert_eq!(entries[Service::DavD as usize],expected);
            assert!(!entries[Service::Receiver as usize]);
        }
    }
    #[tokio::test]async fn serializes_and_records_confirmation(){
        let q=Arc::new(Queue::new(true));
        let p=q.clone().accept(Service::Desktop,Action::Restart).await.unwrap();
        assert_eq!(p.state,Phase::Working);
        assert!(matches!(q.clone().accept(Service::Camera,Action::Stop).await,Err(StatusCode::CONFLICT)));
        for _ in 0..12{
            if q.current().await["state"]=="done"{break}
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let d=q.data.lock().await;
        assert_eq!(d.history[0].status,"action_restart");
        assert_eq!(d.history[0].id,"obs-desktop");
    }
}
