use axum::{Json,extract::{Form,Path,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use serde::{Deserialize,Serialize};
use serde_json::json;
use std::{collections::VecDeque,sync::Arc,time::Duration};
use tokio::sync::Mutex;
use super::{Shared,authenticated,csrf,now};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Service { DavC,DavD,Receiver,Relay,Camera,Desktop }
impl Service{
    fn parse(s:&str)->Option<Self>{Some(match s{"webdav-c"=>Self::DavC,"webdav-d"=>Self::DavD,"receiver"=>Self::Receiver,"relay"=>Self::Relay,"obs-camera"=>Self::Camera,"obs-desktop"=>Self::Desktop,_=>return None})}
    const IDS:[&'static str;6]=["webdav-c","webdav-d","receiver","relay","obs-camera","obs-desktop"];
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
struct Fixture { entries:Mutex<[bool;6]> }
impl Fixture{
    async fn set_verified(&self,service:Service,up:bool)->Result<(),()> {
        // Deliberately no process, Windows task, production marker, filesystem or network forwarding.
        tokio::time::sleep(Duration::from_millis(250)).await;
        self.entries.lock().await[service as usize]=up;
        if self.entries.lock().await[service as usize]==up{Ok(())}else{Err(())}
    }
}
pub struct Queue { data:Mutex<StateData>, backend:Option<Fixture>, windows:Option<super::windows_ops::Windows> }
impl Queue {
    pub fn new(simulated:bool)->Self{Self{data:Mutex::default(),backend:simulated.then(Fixture::default),windows:None}}
    pub fn for_windows(root:std::path::PathBuf)->Self{Self{data:Mutex::default(),backend:None,windows:Some(super::windows_ops::Windows::new(root))}}
    pub fn windows_enabled(&self)->bool{self.windows.is_some()}
    pub fn enabled(&self)->bool{self.backend.is_some()||self.windows.is_some()}
    pub fn allowed(&self)->&[&'static str]{if self.enabled(){&Service::IDS}else{&[]}}
    pub async fn current(&self)->serde_json::Value{json!(self.data.lock().await.current)}
    fn receipt(&self,service:Service,action:Action,phase:Phase)->Operation {
        let message=if self.windows.is_some(){match phase{Phase::Working=>"正在等待服务响应",Phase::Done=>"已确认目标服务的运行状态",Phase::Error=>"未确认操作成功；检查服务状态后再试"}}else{match phase{Phase::Working=>"夹具正在验证状态",Phase::Done=>"夹具已验证，无真实服务变更",Phase::Error=>"夹具未确认操作成功"}};
        Operation{id:service.id(),action,state:phase,message,at:now()}
    }
    async fn accept(self:Arc<Self>,service:Service,action:Action)->Result<Operation,StatusCode>{
        if !self.enabled(){return Err(StatusCode::NOT_IMPLEMENTED)}
        let mut data=self.data.lock().await;
        if data.current.as_ref().is_some_and(|o|o.state==Phase::Working){return Err(StatusCode::CONFLICT)}
        let initial=self.receipt(service,action,Phase::Working); data.current=Some(initial.clone());drop(data);
        tokio::spawn(async move{
            let ok=if let Some(w)=&self.windows{w.act(service,action).await.is_ok()}else{let f=self.backend.as_ref().expect("fixture selected");tokio::time::timeout(Duration::from_secs(3),async{
                if matches!(action,Action::Restart|Action::Stop){f.set_verified(service,false).await?;}
                if matches!(action,Action::Restart|Action::Start){f.set_verified(service,true).await?;}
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
#[derive(Deserialize)]
pub struct Input{action:Action,form_token:String}
pub async fn action(State(a):State<Shared>,Path(id):Path<String>,h:HeaderMap,Form(f):Form<Input>)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response()}
    if !a.ops.enabled(){return (StatusCode::NOT_IMPLEMENTED,"Rust 只读预览不执行真实控制").into_response()}
    if !csrf(&h,&f.form_token){return StatusCode::FORBIDDEN.into_response()}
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
        assert!(Service::parse("obs-notifier").is_none());
        assert!(Service::parse("obs-desktop;PowerShell").is_none());
        assert!(matches!(Arc::new(Queue::new(false)).accept(Service::Desktop,Action::Stop).await,Err(StatusCode::NOT_IMPLEMENTED)));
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
