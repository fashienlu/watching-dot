use super::*;
use std::{ffi::c_void,os::windows::ffi::OsStrExt,thread,time::Instant};
#[repr(C)]#[derive(Default)] struct JobBasic{low:i64,high:i64,flags:u32,min:usize,max:usize,count:u32,affinity:usize,class:u32,sched:u32}
#[repr(C)]#[derive(Default)] struct JobInfo{limits:JobBasic,io:[u64;6],mem:usize,total:usize,peak:usize,total_peak:usize}
#[repr(C)]#[derive(Default)] struct Startup{size:u32,res:*mut u16,desktop:*mut u16,title:*mut u16,x:u32,y:u32,sx:u32,sy:u32,cx:u32,cy:u32,fill:u32,flags:u32,show:u16,res_size:u16,resv:*mut u8,in_: *mut c_void,out:*mut c_void,err:*mut c_void}
#[repr(C)]#[derive(Default)] struct Proc{p:*mut c_void,t:*mut c_void,pid:u32,tid:u32}
#[link(name="kernel32")]unsafe extern "system"{
 fn CreateJobObjectW(a:*const c_void,n:*const u16)->*mut c_void;
 fn SetInformationJobObject(j:*mut c_void,k:i32,v:*const c_void,n:u32)->i32;
 fn CreateProcessW(a:*const u16,c:*mut u16,pa:*const c_void,ta:*const c_void,i:i32,f:u32,e:*const c_void,d:*const u16,s:*const Startup,p:*mut Proc)->i32;
 fn AssignProcessToJobObject(j:*mut c_void,p:*mut c_void)->i32;
 fn ResumeThread(t:*mut c_void)->u32;
 fn WaitForSingleObject(h:*mut c_void,ms:u32)->u32;
 fn GetExitCodeProcess(h:*mut c_void,n:*mut u32)->i32;
 fn TerminateProcess(h:*mut c_void,n:u32)->i32;
 fn CloseHandle(h:*mut c_void)->i32;
}
#[link(name="user32")]unsafe extern "system"{
 fn EnumWindows(f:unsafe extern "system" fn(isize,isize)->i32,x:isize)->i32;
 fn GetWindowThreadProcessId(w:isize,p:*mut u32)->u32;
 fn GetWindow(w:isize,k:u32)->isize;
 fn PostMessageW(w:isize,m:u32,a:usize,b:isize)->i32;
}
unsafe extern "system" fn post_close(w:isize,p:isize)->i32{let mut n=0;unsafe{GetWindowThreadProcessId(w,&mut n);if n==p as u32&&GetWindow(w,4)==0{PostMessageW(w,0x10,0,0);}}1}
struct Handle(*mut c_void);
impl Drop for Handle{fn drop(&mut self){if !self.0.is_null(){unsafe{CloseHandle(self.0);}}}}
fn wide(p:&Path)->Vec<u16>{p.as_os_str().encode_wide().chain(Some(0)).collect()}
pub(crate) struct JobChild{_job:Handle,proc:Handle,pub(crate) pid:u32,token:u64}
impl JobChild{
 fn fixture_worker(w:&Path,r:&Path,port:u16,token:u64)->Res<Self>{
  let e=env::current_exe()?.canonicalize()?;
  Self::create(&e,w,format!("\"{}\" --fixture-worker \"{}\" \"{}\" {port}",e.display(),w.display(),r.display()),token)
 }
 pub(crate) fn obs(e:&Path,w:&Path)->Res<Self>{
  Self::create(e,w,format!("\"{}\" --portable --multi --disable-shutdown-check --minimize-to-tray --profile Desktop",e.display()),0)
 }
 fn create(e:&Path,w:&Path,arg:String,token:u64)->Res<Self>{
  let j=Handle(unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())});
  if j.0.is_null(){return Err(io::Error::last_os_error().into())}
  let mut v=JobInfo::default();v.limits.flags=0x2000;
  if unsafe{SetInformationJobObject(j.0,9,(&v as *const JobInfo).cast(),std::mem::size_of::<JobInfo>() as u32)}==0{return Err(io::Error::last_os_error().into())}
  let app=wide(e);let cwd=wide(w);let mut cmd:Vec<_>=arg.encode_utf16().chain(Some(0)).collect();
  let s=Startup{size:std::mem::size_of::<Startup>() as u32,..Default::default()};let mut p=Proc::default();
  if unsafe{CreateProcessW(app.as_ptr(),cmd.as_mut_ptr(),std::ptr::null(),std::ptr::null(),0,0x08000004,std::ptr::null(),cwd.as_ptr(),&s,&mut p)}==0{return Err(io::Error::last_os_error().into())}
  let h=Handle(p.p);let th=Handle(p.t);
  if unsafe{AssignProcessToJobObject(j.0,h.0)}==0{let e=io::Error::last_os_error();unsafe{TerminateProcess(h.0,1);}return Err(e.into())}
  if unsafe{ResumeThread(th.0)}==u32::MAX{return Err(io::Error::last_os_error().into())}
  Ok(Self{_job:j,proc:h,pid:p.pid,token})
 }
 pub(crate) fn status(&self)->Res<Option<u32>>{
  match unsafe{WaitForSingleObject(self.proc.0,0)}{258=>Ok(None),0=>{let mut n=0;if unsafe{GetExitCodeProcess(self.proc.0,&mut n)}==0{return Err(io::Error::last_os_error().into())}Ok(Some(n))},_=>Err(io::Error::last_os_error().into())}
 }
 pub(crate) fn end_obs_gracefully(&mut self)->Res<()>{
  if self.status()?.is_none(){unsafe{EnumWindows(post_close,self.pid as isize);} if unsafe{WaitForSingleObject(self.proc.0,8000)}!=0{return Err(bad("new owned Desktop OBS did not exit gracefully").into())}}
  Ok(())
 }
}
pub fn fixture(w:&Path,r:&Path,port:u16)->Res<Value>{
 let w=fixture_dir(w)?;let r=dir(r)?;
 if read(&w.join("SYNTHETIC-DESKTOP-WORKER-ONLY"),80)?.as_deref()!=Some("synthetic only\n")||!(31000..47000).contains(&port){return Err(bad("missing synthetic scope").into())}
 let mut scheduler=Supervisor::default();let mut child:Option<JobChild>=None;let mut created=0u64;
 let until=Instant::now()+Duration::from_secs(32);let mut next_tick=Instant::now();
 while Instant::now()<until{
  if let Some(c)=child.as_ref(){if let Some(exit)=c.status()?{scheduler.finished("Desktop",c.token,now(),exit!=0);child=None;}}
  let stop=matches_flag(&w.join("stop-worker.flag"))?;
  if stop&&child.is_none(){break}
  if Instant::now()>=next_tick{
   next_tick=Instant::now()+Duration::from_millis(3500);
   for x in scheduler.step(Some("Desktop"),stop||matches_flag(&w.join("paused.flag"))?,&Value::Null,now()){
    if child.is_some(){return Err(bad("unexpected second fixture worker requested").into())}
    let tok=x["token"].as_u64().ok_or_else(||bad("fixture worker token missing"))?;
    match JobChild::fixture_worker(&w,&r,port,tok){
      Ok(c)=>{created+=1;let p=w.join(format!("owned-worker-{created}.json"));
         let mut f=fs::OpenOptions::new().create_new(true).write(true).open(p)?;
         use std::io::Write;write!(f,"{}",json!({"pid":c.pid,"token":tok,"jobAttachedBeforeResume":true}))?;f.flush()?;child=Some(c);},
      Err(_)=>scheduler.finished("Desktop",tok,now(),true),
    }
   }
  }
  thread::sleep(Duration::from_millis(75));
 }
 if child.is_some(){return Err(bad("supervised fixture did not drain by deadline").into())}
 Ok(json!({"syntheticOnly":true,"children":created,"jobProof":created>0,"drained":true}))
}
