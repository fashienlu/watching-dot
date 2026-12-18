
use rusqlite::{Connection,Error};
use std::{fmt,path::Path};
#[derive(Debug)]
pub(crate) struct InitError {
 store:&'static str, step:&'static str, code:i32, desc:String
}
impl InitError{
 pub(crate) fn sqlite(store:&'static str, step:&'static str, e:Error)->Self{
    let (code,desc)=match e{
        Error::SqliteFailure(err,_) => (err.extended_code, format!("{:?}",err.code)),
        Error::InvalidPath(_) => (0,"invalid SQLite path".into()),
        _ => (0,"SQLite API/statement initialization failed".into())
    };
    Self{store,step,code,desc}
 }
 pub(crate) fn logical(store:&'static str, step:&'static str, desc:&str)->Self{
    Self{store,step,code:0,desc:desc.into()}
 }
}
impl fmt::Display for InitError{
 fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
   write!(f,"SQLite startup store={} step={} code={} ({})",self.store,self.step,self.code,self.desc)
 }
}
impl std::error::Error for InitError{}
pub(crate) type R<T>=Result<T,InitError>;
pub(crate) fn open(name:&'static str,path:&Path)->R<Connection>{
 crate::safety::sqlite_preflight(path).map_err(|_|InitError::logical(name,"file-identity","NTFS identity invalid"))?;
 let c=step(name,"sqlite3_open_v2",Connection::open(path))?;
 let read_only=step(name,"sqlite3_db_readonly(main)",c.is_readonly("main"))?;
 if read_only{return Err(InitError{store:name,step:"sqlite3_db_readonly(main)",code:8,desc:"SQLite returned a read-only handle after requested read-write open".into()})}
 Ok(c)
}
pub(crate) fn step<T>(name:&'static str,label:&'static str,r:rusqlite::Result<T>)->R<T>{r.map_err(|e|InitError::sqlite(name,label,e))}
pub(crate) fn batch(c:&Connection,name:&'static str,steps:&[(&'static str,&str)])->R<()>{
 for &(label,sql) in steps{step(name,label,c.execute_batch(sql))?;}
 Ok(())
}
