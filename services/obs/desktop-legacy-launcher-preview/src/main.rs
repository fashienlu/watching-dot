#![cfg(windows)]
#![cfg_attr(not(test),windows_subsystem="windows")]
use std::{env,fs,io,path::{Path,PathBuf},ffi::c_void,os::windows::{ffi::OsStrExt,fs::MetadataExt},time::{Duration,Instant}};
const NO_WINDOW:u32=0x08000000;
const SUSPENDED:u32=0x4;
const KILL_ON_CLOSE:u32=0x2000;
const REPARSE:u32=0x400;
#[repr(C)]#[derive(Default)]
struct JobLimits{
 low_user:i64,high_user:i64,flags:u32,min_ws:usize,max_ws:usize,
 process_limit:u32,affinity:usize,priority:u32,sched:u32,
}
#[repr(C)]#[derive(Default)]
struct JobExtended{basic:JobLimits,io:[u64;6],process_mem:usize,job_mem:usize,peak_process:usize,peak_job:usize}
#[repr(C)]#[derive(Default)]
struct StartInfo{
 size:u32,reserved:*mut u16,desktop:*mut u16,title:*mut u16,x:u32,y:u32,sx:u32,sy:u32,chars_x:u32,chars_y:u32,
 fill:u32,flags:u32,show:u16,reserved_count:u16,reserved_bytes:*mut u8,input:*mut c_void,output:*mut c_void,error:*mut c_void
}
#[repr(C)]#[derive(Default)]
struct ProcessInfo{process:*mut c_void,thread:*mut c_void,pid:u32,tid:u32}
#[link(name="Kernel32")]
unsafe extern "system"{
 fn CreateJobObjectW(attributes:*const c_void,name:*const u16)->*mut c_void;
 fn SetInformationJobObject(job:*mut c_void,kind:i32,info:*const c_void,length:u32)->i32;
 fn AssignProcessToJobObject(job:*mut c_void,process:*mut c_void)->i32;
 fn CreateProcessW(application:*const u16,command:*mut u16,pa:*const c_void,ta:*const c_void,inherited:i32,flags:u32,environment:*const c_void,cwd:*const u16,start:*const StartInfo,out:*mut ProcessInfo)->i32;
 fn ResumeThread(thread:*mut c_void)->u32;
 fn WaitForSingleObject(handle:*mut c_void,ms:u32)->u32;
 fn TerminateProcess(p:*mut c_void,exit:u32)->i32;
 fn CloseHandle(handle:*mut c_void)->i32;
}
struct Handle(*mut c_void);
impl Drop for Handle{fn drop(&mut self){if !self.0.is_null(){unsafe{CloseHandle(self.0);}}}}
struct Supervised{job:Handle,process:Handle,pid:u32}
fn wide(p:&Path)->Vec<u16>{p.as_os_str().encode_wide().chain(Some(0)).collect()}
fn err(s:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidInput,s)}
fn normalize(p:&Path)->String{let a=p.to_string_lossy();a.strip_prefix(r"\\?\").unwrap_or(&a).to_ascii_lowercase()}
fn verify(p:&Path,d:bool)->io::Result<PathBuf>{
 let m=fs::symlink_metadata(p)?;
 if m.file_attributes()&REPARSE!=0||(if d{!m.is_dir()}else{!m.is_file()})||normalize(p)!=normalize(&p.canonicalize()?){return Err(err("unexpected fixture scope redirect"))}
 Ok(p.to_owned())
}
fn fixture(p:&Path)->io::Result<PathBuf>{
 let root=verify(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp"),true)?;
 let p=verify(p,true)?;
 if p.parent()!=Some(root.as_path())||!p.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("legacy-launcher-fixture-")){return Err(err("only disposable fixture children are allowed"))}
 if fs::read_to_string(verify(&p.join("SYNTHETIC-ONLY"),false)?)?!="synthetic only\n"{return Err(err("missing fixture marker"))}
 Ok(p)
}
fn node(dir:&Path)->io::Result<Supervised>{
 let node=verify(Path::new(r"C:\Program Files\nodejs\node.exe"),false)?;
 let boot=verify(&dir.join("worker.cjs"),false)?;
 let j=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
 if j.is_null(){return Err(io::Error::last_os_error())}
 let job=Handle(j);let mut limits=JobExtended::default();limits.basic.flags=KILL_ON_CLOSE;
 if unsafe{SetInformationJobObject(job.0,9,(&limits as *const JobExtended).cast(),std::mem::size_of::<JobExtended>() as u32)}==0{return Err(io::Error::last_os_error())}
 let app=wide(&node);let cwd=wide(dir);
 let command_line=format!("\"{}\" \"{}\"",node.display(),boot.display());
 let mut command:Vec<u16>=command_line.encode_utf16().chain(Some(0)).collect();
 let start=StartInfo{size:std::mem::size_of::<StartInfo>() as u32,..Default::default()};
 let mut info=ProcessInfo::default();
 if unsafe{CreateProcessW(app.as_ptr(),command.as_mut_ptr(),std::ptr::null(),std::ptr::null(),0,SUSPENDED|NO_WINDOW,std::ptr::null(),cwd.as_ptr(),&start,&mut info)}==0{
   return Err(io::Error::last_os_error())
 }
 let process=Handle(info.process);let thread=Handle(info.thread);
 if unsafe{AssignProcessToJobObject(job.0,process.0)}==0{
   let e=io::Error::last_os_error();
   // Only the newly created, still suspended synthetic child can reach here.
   unsafe{TerminateProcess(process.0,1);}
   return Err(e)
 }
 if unsafe{ResumeThread(thread.0)}==u32::MAX{
   let e=io::Error::last_os_error();return Err(e)
 }
 Ok(Supervised{job,process,pid:info.pid})
}
fn event(p:&Path,s:&str)->io::Result<()>{
 use std::io::Write;
 let mut f=fs::OpenOptions::new().write(true).create_new(true).open(p)?;
 f.write_all(s.as_bytes())?;f.flush()
}
fn run()->io::Result<()>{
 let a:Vec<_>=env::args().skip(1).collect();
 if a.len()!=2||a[0]!="--fixture-supervise"{return Err(err("supervisor preview accepts only staged synthetic fixtures"))}
 let dir=fixture(Path::new(&a[1]))?;
 let Supervised{job,process,pid}=node(&dir)?;
 event(&dir.join("supervisor.json"),&format!("{{\"pid\":{pid},\"suspendedAssignResume\":true}}"))?;
 let until=Instant::now()+Duration::from_secs(25);
 while Instant::now()<until{
  let r=unsafe{WaitForSingleObject(process.0,150)};
  if r==0{
     drop(job);
     event(&dir.join("supervisor-done.json"),"{\"graceful\":true}")?;
     return Ok(())
  }
  if r!=258{return Err(io::Error::last_os_error())}
 }
 Err(err("fixture did not acknowledge graceful shutdown"))
}
fn main(){if let Err(e)=run(){eprintln!("{e}");std::process::exit(1)}}
