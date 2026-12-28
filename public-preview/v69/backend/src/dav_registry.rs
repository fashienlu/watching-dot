#![cfg(windows)]
// Private metadata only. Registration never opens a listener or accesses file contents.
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{io, path::{Path, PathBuf}};
use super::dav_path_policy::authorized_folder;

const CAP: usize = 16;
fn approved_id(s:&str)->bool{
    s.len()==24 && s.bytes().all(|x|x.is_ascii_digit()||matches!(x,b'a'..=b'f'))
}
#[derive(Debug)]
pub enum Error { Invalid, Denied(io::Error), Store(rusqlite::Error), Capacity, Missing }
impl From<rusqlite::Error> for Error {fn from(e:rusqlite::Error)->Self{Self::Store(e)}}
#[derive(Debug,PartialEq,Eq)]
pub struct Mount { pub id:String, pub folder:PathBuf, pub enabled:bool }

pub fn init(db:&Connection)->Result<(),Error>{
    db.execute_batch("CREATE TABLE IF NOT EXISTS extra_webdav_mount (
        id TEXT NOT NULL PRIMARY KEY, path TEXT NOT NULL UNIQUE COLLATE NOCASE,
        enabled INTEGER NOT NULL CHECK(enabled IN(0,1))) STRICT;")?;
    Ok(())
}
pub fn registrations(db:&Connection)->Result<Vec<(String,String,bool)>,Error>{
    let mut stmt=db.prepare("SELECT id,path,enabled FROM extra_webdav_mount ORDER BY path COLLATE NOCASE LIMIT 17")?;
    let rows=stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,bool>(2)?)))?.collect::<Result<Vec<_>,_>>()?;
    if rows.len()>CAP||rows.iter().any(|(id,path,_)|!approved_id(id)||path.len()>2048){return Err(Error::Invalid)}
    Ok(rows)
}
pub fn register(db:&mut Connection,id:&str,requested:&Path,approved:&[PathBuf])->Result<Mount,Error>{
    if !approved_id(id){return Err(Error::Invalid)}
    let folder=authorized_folder(requested,approved).map_err(Error::Denied)?;
    // Windows canonical output for local drives carries a verbatim prefix.
    // Persist the equivalent drive path so that the regular validator can re-check it.
    let canonical=folder.to_str().and_then(|s|s.strip_prefix(r"\\?\")).ok_or(Error::Invalid)?;
    let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let count:usize=tx.query_row("SELECT COUNT(*) FROM extra_webdav_mount",[],|r|r.get(0))?;
    if count>=CAP{return Err(Error::Capacity)}
    tx.execute("INSERT INTO extra_webdav_mount(id,path,enabled) VALUES (?1,?2,0)",params![id,canonical])?;
    tx.commit()?;
    Ok(Mount{id:id.into(),folder,enabled:false})
}
pub fn lookup(db:&Connection,id:&str,approved:&[PathBuf])->Result<Mount,Error>{
    if !approved_id(id){return Err(Error::Invalid)}
    let (path,enabled):(String,bool)=db.query_row("SELECT path,enabled FROM extra_webdav_mount WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(Error::Missing)?;
    let folder=authorized_folder(Path::new(&path),approved).map_err(Error::Denied)?;
    Ok(Mount{id:id.into(),folder,enabled})
}
pub fn set_enabled(db:&mut Connection,id:&str,enabled:bool,approved:&[PathBuf])->Result<(),Error>{
    if !approved_id(id){return Err(Error::Invalid)}
    let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Turning a mount off must remain possible when a directory vanished or permission changed.
    if enabled{lookup(&tx,id,approved)?;}
    if tx.execute("UPDATE extra_webdav_mount SET enabled=?1 WHERE id=?2",params![enabled,id])?!=1{return Err(Error::Missing)}
    tx.commit()?;
    Ok(())
}
pub fn unregister(db:&mut Connection,id:&str)->Result<(),Error>{
    if !approved_id(id){return Err(Error::Invalid)}
    if db.execute("DELETE FROM extra_webdav_mount WHERE id=?1",[id])?!=1{return Err(Error::Missing)}
    Ok(())
}

#[cfg(test)]
mod tests{
 use super::*;
 use std::fs;
 #[test]fn registration_persists_and_revoked_roots_cannot_restart(){
  let base=std::env::current_dir().unwrap().join(format!("dav-reg-fixture-{}",std::process::id()));
  let share=base.join("approved");let folder=share.join("selected");let unrelated=base.join("unrelated");
  fs::create_dir(&base).unwrap();fs::create_dir_all(&folder).unwrap();fs::create_dir(&unrelated).unwrap();
  let file=folder.join("keep.txt");fs::write(&file,b"untouched").unwrap();
  let dbpath=base.join("registry.sqlite");let id="00112233445566778899aabb";
  let approved=vec![share.clone()];
  let mut db=Connection::open(&dbpath).unwrap();init(&db).unwrap();
  assert!(!register(&mut db,id,&folder,&approved).unwrap().enabled);
  assert!(register(&mut db,"cc112233445566778899aaaa",&folder,&approved).is_err());
  assert!(register(&mut db,"cc112233445566778899aabb",&unrelated,&approved).is_err());
  set_enabled(&mut db,id,true,&approved).unwrap();drop(db);
  let mut db=Connection::open(&dbpath).unwrap();
  assert!(lookup(&db,id,&approved).unwrap().enabled);
  assert!(matches!(lookup(&db,id,&[]),Err(Error::Denied(_))));
  assert!(set_enabled(&mut db,id,true,&[]).is_err());
  set_enabled(&mut db,id,false,&[]).unwrap();
  assert!(!lookup(&db,id,&approved).unwrap().enabled);
  unregister(&mut db,id).unwrap();
  assert!(matches!(lookup(&db,id,&approved),Err(Error::Missing)));
  assert_eq!(fs::read(&file).unwrap(),b"untouched");
  drop(db);
  fs::remove_file(file).unwrap();fs::remove_file(dbpath).unwrap();
  for path in [folder,share,unrelated,base]{fs::remove_dir(path).unwrap();}
 }
}
