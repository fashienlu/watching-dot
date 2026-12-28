use super::{obs,read_json,Catalog,Service as CatalogService};
use std::{path::PathBuf,io::{self,Write},time::{Duration,Instant},process::{Command,Stdio},fs::{self,OpenOptions},os::windows::process::CommandExt};
use tokio::{net::TcpStream,time::{timeout,sleep}};
use super::operations::{Action,Service};

pub struct Windows {root:PathBuf}
impl Windows {
 pub fn new(root:PathBuf)->Self{Self{root}}
 fn item(&self,id:Service)->Option<CatalogService>{
    read_json::<Catalog>(&self.root.join("data/config.json")).ok()?.services.into_iter().find(|s|s.id==id.id())
 }
 fn hold(&self,id:Service)->PathBuf{self.root.join("data").join(format!("{}.hold",id.id()))}
 fn pending(&self,id:Service)->bool{self.hold(id).is_file()}
 fn create_hold(&self,id:Service)->io::Result<bool>{
    match OpenOptions::new().create_new(true).write(true).open(self.hold(id)){
       Ok(mut f)=>{if let Err(e)=writeln!(f,"{}",super::now()).and_then(|()|f.sync_all()){
           let _=fs::remove_file(self.hold(id));return Err(e);
       } Ok(true)},
       Err(e) if e.kind()==io::ErrorKind::AlreadyExists&&self.pending(id)=>Ok(false),
       Err(e)=>Err(e),
    }
 }
 fn remove_hold(&self,id:Service)->io::Result<()>{
    match fs::remove_file(self.hold(id)){Err(e)if e.kind()==io::ErrorKind::NotFound=>Ok(()),r=>r}
 }
 fn role(s:Service)->Option<&'static str>{
    match s{Service::Desktop=>Some("Desktop"),Service::Camera=>Some("Camera"),_=>None}
 }
 async fn port_open(port:u16)->bool{matches!(timeout(Duration::from_millis(800),TcpStream::connect(std::net::SocketAddr::from(([127,0,0,1],port)))).await,Ok(Ok(_)))}
 async fn verified(&self,id:Service,up:bool,seconds:u64)->Result<(),()>{
    let port=super::fixed(id.id()).ok_or(())?;
    let mut confirmed=0;
    let until=Instant::now()+Duration::from_secs(seconds);
    loop {
       let listening=Self::port_open(port).await;
       let good=if !up{!listening&&self.pending(id)}else if let Some(role)=Self::role(id){
          listening&&obs(&self.root,role,port).await==Some(true)
       }else{
          listening&&super::probes::protocol(&self.root,id.id(),port).await==Some(true)
       };
       if good{confirmed+=1;if confirmed>=2{return Ok(())}}else{confirmed=0}
       if Instant::now()>=until{return Err(())}
       sleep(Duration::from_millis(850)).await;
    }
 }
 async fn task(&self,id:Service,start:bool)->Result<(),()>{
    let script=self.root.join("service-task.ps1");
    let exe=PathBuf::from(r"C:\Program Files\WindowsApps\OpenAI.CodexPrimaryRuntime.v26-1210-742-0_26.1210.742.0_x64__3k8sg7r9htsxt\dependencies\native\powershell\pwsh.exe");
    let verb=if start{"start"}else{"stop"};
    let result=tokio::task::spawn_blocking(move||{
       let mut child=Command::new(exe).creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-File"]).arg(script)
         .args(["-Id",id.id(),"-Verb",verb]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_|())?;
       let deadline=Instant::now()+Duration::from_secs(23);
       loop {
          if let Some(status)=child.try_wait().map_err(|_|())?{return if status.success(){Ok(())}else{Err(())}}
          if Instant::now()>=deadline{let _=child.kill();let _=child.wait();return Err(())}
          std::thread::sleep(Duration::from_millis(100));
       }
    }).await.map_err(|_|())?;
    if result.is_ok(){return Ok(())}
    super::vscreen::service_fallback(self.root.clone(),id.id(),verb).await.ok_or(())
 }
 async fn stop(&self,id:Service)->Result<(),()>{
    let ours=self.create_hold(id).map_err(|_|())?;
    let result=async{
       if Self::role(id).is_none(){self.task(id,false).await?;}
       self.verified(id,false,36).await
    }.await;
    if result.is_err()&&ours {
      if Self::role(id).is_none(){let _=self.task(id,true).await;}
      self.remove_hold(id).map_err(|_|())?;
    }
    result
 }
 async fn start(&self,id:Service)->Result<(),()>{
    let owned=Self::role(id).is_none_or(|r|self.root.parent().is_some_and(|p|p.join("obs-dual-capture").join(format!("owned-{r}.flag")).is_file()));
    if !owned{return Err(())}
    self.task(id,true).await?;
    self.remove_hold(id).map_err(|_|())?;
    self.verified(id,true,70).await
 }
 async fn act_dav_mount(&self,id:Service,a:Action)->Result<(),()>{
    if matches!(a,Action::Restart|Action::Stop){self.stop(id).await?;}
    if matches!(a,Action::Restart|Action::Start){self.start(id).await?;}
    Ok(())
 }
 pub async fn act(&self,id:Service,a:Action)->Result<(),()>{
    if id==Service::DavGroup{
       let targets=[Service::DavC,Service::DavD];
       if targets.iter().any(|&mount|self.item(mount).is_none()){return Err(())}
       let (c,d)=tokio::join!(self.act_dav_mount(Service::DavC,a),self.act_dav_mount(Service::DavD,a));
       return if c.is_ok()&&d.is_ok(){Ok(())}else{Err(())}
    }
    if self.item(id).is_none(){return Err(())}
    if id==Service::Notifier{
      let dispatch=|verb|super::vscreen::service_fallback(self.root.clone(),id.id(),verb);
      let wait=|target:&'static [&'static str]|async move{
         let deadline=Instant::now()+Duration::from_secs(40);
         loop{
            if super::probes::notifier_state(&self.root).is_some_and(|s|target.contains(&s.as_str())){return Ok(())}
            if Instant::now()>=deadline{return Err(())}
            sleep(Duration::from_millis(600)).await;
         }
      };
      if matches!(a,Action::Restart|Action::Stop){
         self.create_hold(id).map_err(|_|())?;
         dispatch("stop").await.ok_or(())?;
         wait(&["held"]).await?;
      }
      if matches!(a,Action::Restart|Action::Start){
         let was_held=self.pending(id);
         self.remove_hold(id).map_err(|_|())?;
         if dispatch("start").await.is_none(){if was_held{let _=self.create_hold(id);}return Err(())}
         wait(&["connected","waiting"]).await?;
      }
      return Ok(());
    }
    if matches!(a,Action::Restart|Action::Stop){self.stop(id).await?;}
    if matches!(a,Action::Restart|Action::Start){self.start(id).await?;}
    Ok(())
 }
 pub fn log(&self,id:Service,status:&str,at:u64)->rusqlite::Result<()>{
    let db=rusqlite::Connection::open_with_flags(self.root.join("data/history.sqlite"),rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute("INSERT INTO history(at,id,status) VALUES (?1,?2,?3)",(at,id.id(),status))?;
    Ok(())
 }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persists_only_registered_hold_and_preserves_existing() {
        let p=std::env::temp_dir().join(format!("watching-dot-ops-{}", super::super::random_token()));
        fs::create_dir_all(p.join("data")).unwrap();
        let w=Windows::new(p.clone());
        assert!(w.create_hold(Service::Camera).unwrap());
        assert!(!w.create_hold(Service::Camera).unwrap());
        assert!(Windows::new(p.clone()).pending(Service::Camera));
        assert!(!w.pending(Service::Desktop));
        w.remove_hold(Service::Camera).unwrap();
        assert!(!w.pending(Service::Camera));
        fs::remove_dir(p.join("data")).unwrap();
        fs::remove_dir(p).unwrap();
    }
}

