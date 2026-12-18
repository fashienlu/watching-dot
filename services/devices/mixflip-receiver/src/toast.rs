
use rusqlite::{Connection,OpenFlags};
use sha2::{Digest,Sha256};
use std::{fs,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,Instant}};
const APP_ID:&str="MixFlip.Companion.Notices";
const EXE:&str=r"C:\Program Files\KDE Connect\bin\SnoreToast.exe";
const SHA:&str="8f691157b3aefe158f7746cd99562bcf00cf09e060289026ebc1c5aa981e13e7";
#[derive(Clone)]
pub(crate) enum Mode{Disabled,Kde{history:PathBuf}}
fn accepted(history:&Path,tag:&str)->bool{
 let ok=(||->rusqlite::Result<bool>{
    let c=Connection::open_with_flags(history,OpenFlags::SQLITE_OPEN_READ_ONLY|OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    c.busy_timeout(Duration::from_millis(150))?;
    c.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON")?;
    c.query_row("SELECT EXISTS(SELECT 1 FROM Notification n JOIN NotificationHandler h ON n.HandlerId=h.RecordId WHERE h.PrimaryId=? AND n.Tag=? LIMIT 1)",[APP_ID,tag],|r|r.get(0))
 })();
 ok.unwrap_or(false)
}
impl Mode{
 pub(crate) fn dispatch(self,id:&str,title:&str,body:&str)->&'static str{
    let Self::Kde{history}=self else{return "not_registered"};
    let exe=Path::new(EXE);
    if !fs::read(exe).is_ok_and(|b|hex::encode(Sha256::digest(b))==SHA){return "not_registered"}
    let tag=hex::encode(Sha256::digest(id.as_bytes()))[..16].to_owned();
    if accepted(&history,&tag){return "accepted_by_windows"}
    let mut cmd=Command::new(exe);
    cmd.args(["-appID",APP_ID,"-id",&tag,"-silent","-t",&format!("\u{200b}{title}"),"-m",&format!("\u{200b}{body}")])
       .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x0800_0000);}
    let Ok(mut child)=cmd.spawn() else{return "failed"};
    let start=Instant::now();
    while start.elapsed()<Duration::from_millis(4200){
        if accepted(&history,&tag){return "accepted_by_windows"}
        match child.try_wait(){
           Ok(Some(s)) if !s.success()=>return if s.code().is_some_and(|c|(1..=5).contains(&c)){"unknown"}else{"failed"},
           Err(_)=>return "failed",_=>{}
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if child.try_wait().ok().flatten().is_none(){
       std::thread::spawn(move||{while start.elapsed()<Duration::from_secs(20){if child.try_wait().ok().flatten().is_some(){return}std::thread::sleep(Duration::from_millis(250));}let _=child.kill();let _=child.wait();});
    }
    "unknown"
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn receipt_query_matches_app_and_tag(){
   let name=format!("mixflip-rust-toast-test-{}-{}.sqlite",std::process::id(),crate::now());
   let file=std::env::temp_dir().join(name);
   {
      let c=Connection::open(&file).unwrap();
      c.execute_batch("CREATE TABLE NotificationHandler(RecordId INTEGER,PrimaryId TEXT); CREATE TABLE Notification(HandlerId INTEGER,Tag TEXT); INSERT INTO NotificationHandler VALUES(1,'MixFlip.Companion.Notices'),(2,'unrelated'); INSERT INTO Notification VALUES(1,'exact-tag'),(2,'other-tag');").unwrap();
   }
   assert!(accepted(&file,"exact-tag"));
   assert!(!accepted(&file,"other-tag"));
   assert!(!accepted(&file,"absent"));
   let _=fs::remove_file(file);
 }
}
