
#![cfg(windows)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
use serde_json::{json,Value};
use std::{env,fs::{self,File,OpenOptions},io,path::{Path,PathBuf},time::{SystemTime,UNIX_EPOCH}};
use std::os::windows::{fs::{OpenOptionsExt,MetadataExt},ffi::OsStrExt,io::AsRawHandle};

const GIB:u64=1024*1024*1024;
const FLOOR:u64=5*GIB;
const QUIET:i64=120_000;
const HOUR:i64=3_600_000;
const REPARSE:u32=0x400;
const DIRECTORY:u32=0x10;
const OPEN_REPARSE_POINT:u32=0x0020_0000;
const FILE_SHARE_ALL:u32=7;
const FILE_SHARE_DELETE:u32=4;
const FILE_READ_ATTRIBUTES:u32=0x80;
const DELETE:u32=0x10000;
const FILE_DISPOSITION_INFO_CLASS:i32=4;
const WINDOWS_EPOCH:u64=116444736000000000;

#[repr(C)]#[derive(Clone,Copy,Default,Debug)]
struct Calendar{year:u16,month:u16,weekday:u16,day:u16,hour:u16,minute:u16,second:u16,millis:u16}
#[repr(C)]
struct Info{attr:u32,opened:[u32;2],accessed:[u32;2],written:[u32;2],vol:u32,size_h:u32,size_l:u32,links:u32,id_h:u32,id_l:u32}
#[link(name="kernel32")]
unsafe extern "system"{
 fn TzSpecificLocalTimeToSystemTimeEx(zone:*const std::ffi::c_void,local:*const Calendar,utc:*mut Calendar)->i32;
 fn SystemTimeToTzSpecificLocalTimeEx(zone:*const std::ffi::c_void,utc:*const Calendar,local:*mut Calendar)->i32;
 fn FileTimeToSystemTime(filetime:*const [u32;2],system:*mut Calendar)->i32;
 fn SystemTimeToFileTime(utc:*const Calendar,filetime:*mut [u32;2])->i32;
 fn GetFileInformationByHandle(handle:*mut std::ffi::c_void,result:*mut Info)->i32;
 fn GetFinalPathNameByHandleW(handle:*mut std::ffi::c_void,path:*mut u16,capacity:u32,flags:u32)->u32;
 fn SetFileInformationByHandle(handle:*mut std::ffi::c_void,kind:i32,data:*const std::ffi::c_void,bytes:u32)->i32;
 fn GetDiskFreeSpaceExW(dir:*const u16,available:*mut u64,total:*mut u64,free:*mut u64)->i32;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Role{Camera,Desktop,Replay}
impl Role{
 fn hours(self)->i64{match self{Self::Camera=>24,Self::Desktop=>2,Self::Replay=>336}}

}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Identity{volume:u32,file_id:u64,size:u64,modified:u64,created:u64}
#[derive(Debug)]
struct Segment{role:Role,filepath:PathBuf,name:String,recorded:i64,identity:Identity}
fn join(a:u32,b:u32)->u64{(u64::from(a)<<32)|u64::from(b)}
fn filetime(v:[u32;2])->u64{join(v[1],v[0])}
fn as_millis(ft:u64)->Option<i64>{ft.checked_sub(WINDOWS_EPOCH).and_then(|t|i64::try_from(t/10000).ok())}
fn now_ms()->i64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().min(i64::MAX as u128) as i64}
fn bad(x:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,x)}
fn canon_same(a:&Path,b:&Path)->bool{a.as_os_str().to_string_lossy().eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())}
fn ordinary(p:&Path)->PathBuf{let a=p.as_os_str().to_string_lossy();PathBuf::from(a.strip_prefix(r"\\?\").unwrap_or(&a))}
fn verify_dir(p:&Path)->io::Result<PathBuf>{
 let meta=fs::symlink_metadata(p)?;
 if !meta.is_dir()||meta.file_type().is_symlink()||meta.file_attributes()&REPARSE!=0{return Err(bad("recording directory missing, linked, or not a directory"))}
 let c=p.canonicalize()?;
 if !canon_same(&ordinary(&c),&ordinary(p)){return Err(bad("unexpected recording directory redirection"))}
 Ok(c)
}
fn capture_shape(name:&str,role:Role)->Option<String>{
 let lower=name.to_ascii_lowercase();
 let base=lower.strip_suffix(".mkv")?;
 let t=match role {
    Role::Desktop=>base.strip_prefix("desktop-")?,
    Role::Camera=>base.strip_prefix("camera-")?,
    Role::Replay=>{
        let rest=base.strip_prefix("replay")?;
        let n=rest.len()-rest.trim_start_matches([' ','_','-']).len();
        if n==0{return None}
        rest[n..].strip_prefix("desktop-")?
    }
 };
 let b=t.as_bytes();
 if b.len()<19{return None}
 let separators=[(4,b'-'),(7,b'-'),(10,b'_'),(13,b'-'),(16,b'-')];
 for (i,x) in separators{if b[i]!=x{return None}}
 if b[..19].iter().enumerate().any(|(i,x)|!separators.iter().any(|(j,_)|*j==i)&&!x.is_ascii_digit()){return None}
 if b.len()>19{
    let prefix=b[19..].iter().take_while(|x|matches!(x,b' '|b'_'|b'-')).count();
    if prefix==0||prefix==b.len()-19||!b[19+prefix..].iter().all(u8::is_ascii_digit){return None}
 }
 Some(t[..19].to_owned())
}
fn parse_capture(name:&str,role:Role)->Option<i64>{
 let digits=capture_shape(name,role)?;
 let b=digits.as_bytes();
 let p=|a:usize,z:usize|->Option<u16>{std::str::from_utf8(&b[a..z]).ok()?.parse().ok()};
 let x=Calendar{year:p(0,4)?,month:p(5,7)?,day:p(8,10)?,hour:p(11,13)?,minute:p(14,16)?,second:p(17,19)?,..Default::default()};
 if x.year<100{return None}
 let mut utc=Calendar::default();
 if unsafe{TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(),&x,&mut utc)}==0{return None}
 let mut local=Calendar::default();
 if unsafe{SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(),&utc,&mut local)}==0{return None}
 let digits=|v:Calendar|(v.year,v.month,v.day,v.hour,v.minute,v.second);
 if digits(local)!=digits(x){return None}
 let mut f=[0u32;2];
 if unsafe{SystemTimeToFileTime(&utc,&mut f)}==0{return None}
 as_millis(filetime(f))
}
fn handle_identity(f:&File,p:&Path)->io::Result<Identity>{
 let h=f.as_raw_handle();
 let mut r=std::mem::MaybeUninit::<Info>::uninit();
 if unsafe{GetFileInformationByHandle(h,r.as_mut_ptr())}==0{return Err(io::Error::last_os_error())}
 let r=unsafe{r.assume_init()};
 if r.attr&(REPARSE|DIRECTORY)!=0||r.links!=1||r.id_h==0&&r.id_l==0{return Err(bad("recording replaced or linked"))}
 let mut path=vec![0u16;32768];
 let used=unsafe{GetFinalPathNameByHandleW(h,path.as_mut_ptr(),path.len() as u32,0)} as usize;
 if used==0||used>=path.len(){return Err(bad("native recording path unavailable"))}
 use std::os::windows::ffi::OsStringExt;
 let final_path=PathBuf::from(std::ffi::OsString::from_wide(&path[..used]));
 if !canon_same(&ordinary(&final_path),&ordinary(p)){return Err(bad("recording handle escaped its exact path"))}
 Ok(Identity{volume:r.vol,file_id:join(r.id_h,r.id_l),size:join(r.size_h,r.size_l),modified:filetime(r.written),created:filetime(r.opened)})
}
fn open_identity(p:&Path,exclusive:bool)->io::Result<(File,Identity)>{
 let access=if exclusive{FILE_READ_ATTRIBUTES|DELETE}else{FILE_READ_ATTRIBUTES};
 let share=if exclusive{FILE_SHARE_DELETE}else{FILE_SHARE_ALL};
 let opened=OpenOptions::new().read(true).access_mode(access).share_mode(share).custom_flags(OPEN_REPARSE_POINT).open(p)?;
 let id=handle_identity(&opened,p)?;
 Ok((opened,id))
}
fn safe_dirs(root:&Path)->io::Result<[PathBuf;3]>{
 verify_dir(root)?;
 let desktop=verify_dir(&root.join("Desktop"))?;
 let camera=verify_dir(&root.join("Camera"))?;
 let replay=root.join("Desktop").join("Replay");
 let actual=match fs::symlink_metadata(&replay){Ok(_)=>verify_dir(&replay)?,Err(e)if e.kind()==io::ErrorKind::NotFound=>desktop.clone(),Err(e)=>return Err(e)};
 Ok([camera,desktop,actual])
}
fn scan(root:&Path,now:i64,exclude_active:bool)->io::Result<Vec<Segment>>{
 let dirs=safe_dirs(root)?;
 let mut all=vec![];
 for (role,folder) in [Role::Camera,Role::Desktop,Role::Replay].into_iter().zip(&dirs){
   for d in fs::read_dir(folder)?{
      let d=d?;
      let Some(name)=d.file_name().into_string().ok()else{continue};
      let Some(recorded)=parse_capture(&name,role) else{continue};
      if now.saturating_sub(recorded)<QUIET{continue}
      let filepath=d.path();
      let Ok((_,id))=open_identity(&filepath,false) else{continue};
      if id.size==0||!as_millis(id.modified).is_some_and(|t|now.saturating_sub(t)>=QUIET){continue}
      // Open just an attribute/delete-capable handle, deny concurrent readers or writers; never change the file during scan.
      if exclude_active&&!open_identity(&filepath,true).is_ok_and(|(_,recheck)|recheck==id){continue}
      all.push(Segment{role,filepath,name,recorded,identity:id});
   }
 }
 all.sort_by(|a,b|a.recorded.cmp(&b.recorded).then_with(||a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())).then_with(||a.name.cmp(&b.name)));
 Ok(all)
}
fn available(root:&Path)->io::Result<u64>{
 let wide=root.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
 let mut a=0;
 if unsafe{GetDiskFreeSpaceExW(wide.as_ptr(),&mut a,std::ptr::null_mut(),std::ptr::null_mut())}==0{return Err(io::Error::last_os_error())}
 Ok(a)
}
fn native_delete_fixture(root:&Path,s:&Segment,now:i64)->io::Result<()>{
 let parents=safe_dirs(root)?;
 let ix=match s.role{Role::Camera=>0,Role::Desktop=>1,Role::Replay=>2};
 if s.filepath.parent()!=Some(parents[ix].as_path())||!s.filepath.starts_with(root){return Err(bad("fixture scope changed"))}
 let (h,actual)=open_identity(&s.filepath,true)?;
 if actual!=s.identity||now.saturating_sub(as_millis(actual.modified).ok_or_else(||bad("invalid modification time"))?)<QUIET||
   parse_capture(&s.name,s.role)!=Some(s.recorded)||now.saturating_sub(s.recorded)<QUIET{return Err(bad("closed file identity changed"))}
 let on=1i32;
 if unsafe{SetFileInformationByHandle(h.as_raw_handle(),FILE_DISPOSITION_INFO_CLASS,((&on) as *const i32).cast(),4)}==0{return Err(io::Error::last_os_error())}
 drop(h);
 match fs::symlink_metadata(&s.filepath){Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),_=>Err(bad("fixture deletion not confirmed"))}
}

#[repr(C)]
struct RenameInfo{replace:i32,root:*mut std::ffi::c_void,len:u32,name:[u16;1]}
const FILE_RENAME_INFO_CLASS:i32=3;
const DIRECTORY_HANDLES:u32=0x0200_0000;
fn folder_volume(path:&Path)->io::Result<u32>{
 verify_dir(path)?;
 let f=OpenOptions::new().read(true).access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_ALL)
     .custom_flags(OPEN_REPARSE_POINT|DIRECTORY_HANDLES).open(path)?;
 let mut info=std::mem::MaybeUninit::<Info>::uninit();
 if unsafe{GetFileInformationByHandle(f.as_raw_handle(),info.as_mut_ptr())}==0{return Err(io::Error::last_os_error())}
 let info=unsafe{info.assume_init()};
 if info.attr&REPARSE!=0||info.attr&DIRECTORY==0{return Err(bad("invalid target directory handle"))}
 Ok(info.vol)
}
fn rename_no_replace(h:&File,dst:&Path)->io::Result<()>{
 let plain=ordinary(dst);
 let name=plain.as_os_str().encode_wide().collect::<Vec<_>>();
 if name.len()>32000{return Err(bad("target path too long"))}
 let offset=std::mem::offset_of!(RenameInfo,name);
 let total=offset+(name.len()+1)*2;
 let mut mem=vec![0u64;total.div_ceil(8)];
 unsafe {
    let ptr=mem.as_mut_ptr().cast::<RenameInfo>();
    (*ptr).replace=0;
    (*ptr).root=std::ptr::null_mut();
    (*ptr).len=(name.len()*2) as u32;
    let dst_addr=mem.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>();
    std::ptr::copy_nonoverlapping(name.as_ptr(),dst_addr,name.len());
    if SetFileInformationByHandle(h.as_raw_handle(),FILE_RENAME_INFO_CLASS,mem.as_ptr().cast(),total as u32)==0{return Err(io::Error::last_os_error())}
 }
 Ok(())
}
fn fixture_replay_migration(root:&Path,now:i64)->io::Result<(u64,u64)>{
 let checked=fixture_scope(root)?;
 if !canon_same(root,&checked){return Err(bad("migration outside synthetic scope"))}
 replay_migration(root,now)
}
fn replay_migration(root:&Path,now:i64)->io::Result<(u64,u64)>{
 let children=safe_dirs(root)?;
 let desktop=children[1].clone();
 let expected=desktop.join("Replay");
 match fs::symlink_metadata(&expected){
   Ok(_)=>{},
   Err(e) if e.kind()==io::ErrorKind::NotFound=>fs::create_dir(&expected)?,
   Err(e)=>return Err(e)
 }
 let replay=verify_dir(&expected)?;
 if !replay.starts_with(root)||replay.parent()!=Some(desktop.as_path()){return Err(bad("migration destination left fixture scope"))}
 let source_volume=folder_volume(&desktop)?;
 let dest_volume=folder_volume(&replay)?;
 if source_volume!=dest_volume{return Err(bad("cross-volume replay movement refused"))}
 let mut moved=0;let mut pending=0;
 for entry in fs::read_dir(&desktop)?{
    let entry=entry?;
    let Some(n)=entry.file_name().into_string().ok() else{continue};
    if capture_shape(&n,Role::Replay).is_none(){continue}
    let src=desktop.join(&n);let dst=replay.join(&n);
    let attempt=(||->io::Result<()>{
       if src.parent()!=Some(desktop.as_path())||dst.parent()!=Some(replay.as_path()){return Err(bad("unexpected split filename"))}
       if !matches!(fs::symlink_metadata(&dst),Err(e) if e.kind()==io::ErrorKind::NotFound){return Err(bad("destination already exists or unverified"))}
       let (h,id)=open_identity(&src,true)?;
       if id.size==0||id.volume!=source_volume||!as_millis(id.modified).is_some_and(|m|now.saturating_sub(m)>=QUIET){return Err(bad("source is fresh or differs"))}
       let again=safe_dirs(root)?;
       if !canon_same(&again[1],&desktop)||!canon_same(&again[2],&replay)||folder_volume(&replay)?!=id.volume{return Err(bad("destination was redirected"))}
       if handle_identity(&h,&src)?!=id{return Err(bad("recording changed before move"))}
       rename_no_replace(&h,&dst)?;
       // The rename is executed on the already verified handle and forbids replacement.
       if handle_identity(&h,&dst)?!=id{return Err(bad("same file not confirmed after rename"))}
       drop(h);
       if !matches!(fs::symlink_metadata(&src),Err(e) if e.kind()==io::ErrorKind::NotFound){return Err(bad("original rename path still present"))}
       Ok(())
    })();
    if attempt.is_ok(){moved+=1}else{pending+=1}
 }
 Ok((moved,pending))
}

fn fixture_scope(raw:&Path)->io::Result<PathBuf>{
 let base=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp");
 let parent=verify_dir(&base)?;
 let root=verify_dir(raw)?;
 if !canon_same(root.parent().ok_or_else(||bad("fixture root absent"))?,&parent)||
    !root.file_name().and_then(|v|v.to_str()).is_some_and(|v|v.starts_with("retention-fixture-")&&v.len()>19)||
    !open_identity(&root.join("SYNTHETIC-RECORDINGS-ONLY"),false).is_ok_and(|(_,id)|id.size>0&&id.size<=128){return Err(bad("only a marked, directly nested synthetic recording folder is allowed"))}
 Ok(root)
}
struct Lock{file:Option<File>,p:PathBuf}
impl Drop for Lock{
 fn drop(&mut self){
   if let Some(h)=self.file.take(){
      if handle_identity(&h,&self.p).is_ok(){
         let on=1i32;unsafe{SetFileInformationByHandle(h.as_raw_handle(),FILE_DISPOSITION_INFO_CLASS,((&on) as *const i32).cast(),4);}
      }
   }
 }
}
fn shared_lock(path:&Path)->io::Result<Option<Lock>>{
 let opened=OpenOptions::new().create_new(true).write(true)
  .access_mode(0x4000_0000|FILE_READ_ATTRIBUTES|DELETE).share_mode(FILE_SHARE_DELETE|1)
  .custom_flags(OPEN_REPARSE_POINT).open(path);
 let f=match opened{Ok(f)=>f,Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>return Ok(None),Err(e)=>return Err(e)};
 let mut lock=Lock{file:Some(f),p:path.to_path_buf()};
 use std::io::Write;
 let f=lock.file.as_mut().unwrap();
 write!(f,"{}",std::process::id())?;
 f.sync_all()?;
 Ok(Some(lock))
}
fn execute(root:&Path,now:i64,sim:Option<u64>,apply:bool,migrate_only:bool,active_guard:bool,report_simulated:bool)->io::Result<()>{
 let _lock=if apply||migrate_only{
    let p=root.join("candidate-fixture.lock");
    match OpenOptions::new().create_new(true).write(true).access_mode(0x4000_0000|FILE_READ_ATTRIBUTES|DELETE).share_mode(0).custom_flags(OPEN_REPARSE_POINT).open(&p){
        Ok(f)=>Some(Lock{file:Some(f),p}),
        Err(e)if e.kind()==io::ErrorKind::AlreadyExists=>{println!("{}",json!({"busy":true}));return Ok(())},Err(e)=>return Err(e)
    }
 }else{None};
 if apply||migrate_only{
    let (m,p)=fixture_replay_migration(root,now)?;
    if m>0||p>0||migrate_only{println!("{}",json!({"replayMigrated":m,"replayPending":p}));}
    if migrate_only{drop(_lock);if p>0{std::process::exit(2)}else{return Ok(())}}
 }
 let all=scan(root,now,active_guard)?;
 let mut done=vec![false;all.len()];
 let initial=sim.map_or_else(||available(root),Ok)?;
 let mut remaining=initial;
 let mut try_visit=|i:usize,reason:&str|{
   if done[i]{return 0}
   let s=&all[i];
   if apply&&native_delete_fixture(root,s,now).is_err(){println!("{}",json!({"error":"active, changed or scope rejected","file":s.name,"reason":reason}));return 0}
   let mut event=json!({"bytes":s.identity.size,"reason":reason});
   event[if apply{"deleted"}else{"candidate"}]=Value::String(s.name.clone());
   println!("{event}");
   done[i]=true;
   s.identity.size
 };
 if remaining<FLOOR{
    for (i,s) in all.iter().enumerate(){
       if remaining>=FLOOR{break}
       if s.role==Role::Desktop{remaining=remaining.saturating_add(try_visit(i,"space-under-5GiB"))}
    }
 }
 for (i,s) in all.iter().enumerate(){
    if now.saturating_sub(s.recorded)>=s.role.hours()*HOUR{remaining=remaining.saturating_add(try_visit(i,"age"))}
 }
 let summary=if report_simulated&&sim.is_some(){remaining}else{initial};
 println!("{}",json!({"freeGiB":((summary as f64/GIB as f64)*100.0).round()/100.0,"belowFloor":summary<FLOOR,"floorGiB":5,"mode":if apply{"apply"}else{"dry run"}}));
 Ok(())
}

fn live_scope()->io::Result<PathBuf>{
 verify_dir(Path::new(r"D:\OBS_Replay"))?;
 let root=verify_dir(Path::new(r"D:\OBS_Replay\Managed"))?;
 let d=root.join("Desktop");let y=root.join("Camera");let r=d.join("Replay");
 let vol=folder_volume(&root)?;
 if [d,y,r].iter().map(|p|folder_volume(p)).collect::<io::Result<Vec<_>>>()?.iter().any(|v|*v!=vol){return Err(bad("managed library volume mismatch"))}
 Ok(root)
}
fn shadow(root:&Path,now:i64,free:Option<u64>)->io::Result<Value>{
 let original=free.map_or_else(||available(root),Ok)?;
 let mut remaining=original;
 let mut done=0;let mut sum=0u64;let mut age=0;let mut floor=0;
 let mut roles=[0;3];let mut handled=std::collections::HashSet::new();
 let all=scan(root,now,false)?;
 let mut mark=|idx:usize,emergency:bool|{
   if !handled.insert(idx){return 0;}
   let v=&all[idx];let bytes=v.identity.size;
   done+=1;sum+=bytes;
   if emergency{floor+=1}else{age+=1;}
   roles[match v.role{Role::Camera=>0,Role::Desktop=>1,Role::Replay=>2}]+=1;
   bytes
 };
 if remaining<FLOOR{
   for (idx,s) in all.iter().enumerate(){if remaining>=FLOOR{break}if s.role==Role::Desktop{remaining=remaining.saturating_add(mark(idx,true));}}
 }
 for (idx,s) in all.iter().enumerate(){if now.saturating_sub(s.recorded)>=s.role.hours()*HOUR{remaining=remaining.saturating_add(mark(idx,false));}}
  let replay_sources=fs::read_dir(root.join("Desktop"))?.try_fold(0u64,|n,e|->io::Result<u64>{let e=e?; Ok(n+u64::from(e.file_name().to_str().is_some_and(|name|capture_shape(name,Role::Replay).is_some())))})?;
 Ok(json!({"replaySources":replay_sources,"mode":"read-only-shadow","samples":done,"candidateBytes":sum,"age":age,"emergency":floor,"camera":roles[0],"desktop":roles[1],"replay":roles[2],"freeBytes":original,"belowFloor":original<FLOOR,"sameVolume":true}))
}


fn installed_paths(profile:&Path)->io::Result<(PathBuf,PathBuf)>{
 if !profile.is_absolute() || !matches!(profile.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
    || profile.components().any(|c|matches!(c,std::path::Component::ParentDir)){
     return Err(bad("Windows profile must be a local absolute directory"));
 }
 Ok((profile.join(r"AI\obs-dual-capture"),
     profile.join(r"AppData\Local\WatchingDotRecorderRuntime\RecordingRetention\retention.exe")))
}
fn installed_paths_current()->io::Result<(PathBuf,PathBuf)>{
 let profile=env::var_os("USERPROFILE").ok_or_else(||bad("Windows user profile missing"))?;
 let profile=PathBuf::from(profile);
 let paths=installed_paths(&profile)?;
 verify_dir(&profile)?;
 Ok(paths)
}
fn directory_hold(path:&Path)->io::Result<File>{
 let checked=verify_dir(path)?;
 let file=OpenOptions::new().read(true).access_mode(FILE_READ_ATTRIBUTES).share_mode(3)
    .custom_flags(OPEN_REPARSE_POINT|DIRECTORY_HANDLES).open(path)?;
 let mut b=vec![0u16;32768];
 let n=unsafe{GetFinalPathNameByHandleW(file.as_raw_handle(),b.as_mut_ptr(),b.len() as u32,0)} as usize;
 if n==0||n>=b.len()||!canon_same(&ordinary(&PathBuf::from(String::from_utf16_lossy(&b[..n]))),&ordinary(&checked)){return Err(bad("directory no longer points at expected place"))}
 let mut info=std::mem::MaybeUninit::<Info>::uninit();
 if unsafe{GetFileInformationByHandle(file.as_raw_handle(),info.as_mut_ptr())}==0{return Err(io::Error::last_os_error())}
 let info=unsafe{info.assume_init()};
 if info.attr&REPARSE!=0||info.attr&DIRECTORY==0{return Err(bad("non-directory or reparse handle"))}
 Ok(file)
}
fn utc_stamp(now:i64)->io::Result<String>{
 let micros=(now.max(0) as u64).saturating_mul(10_000).saturating_add(WINDOWS_EPOCH);
 let file=[micros as u32,(micros>>32) as u32];let mut utc=Calendar::default();
 if unsafe{FileTimeToSystemTime(&file,&mut utc)}==0{return Err(io::Error::last_os_error())}
 Ok(format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",utc.year,utc.month,utc.day,utc.hour,utc.minute,utc.second,utc.millis))
}
struct RetentionAudit{log:File}
impl RetentionAudit{
 fn record(&mut self,mut event:Value,save:bool)->io::Result<()>{
  event["at"]=json!(utc_stamp(now_ms())?);
  if save{use std::io::Write;writeln!(self.log,"{event}")?;self.log.flush()?;}
  // Production uses the existing local audit file; stdout carries no filenames.
  Ok(())
 }
}
fn open_audit(project:&Path)->io::Result<RetentionAudit>{
 let path=project.join("retention.log");
 let f=OpenOptions::new().create(true).append(true).access_mode(0x4|FILE_READ_ATTRIBUTES).share_mode(3).custom_flags(OPEN_REPARSE_POINT).open(&path)?;
 handle_identity(&f,&path)?;
 // Open the approved existing log before any mutation. A logging failure aborts safely.
 Ok(RetentionAudit{log:f})
}
fn engine(root:&Path,clock:i64,free:Option<u64>,audit:&mut RetentionAudit)->io::Result<Value>{
 let (moved,pending)=replay_migration(root,clock)?;
 let all=scan(root,clock,false)?;
 let begin=free.map_or_else(||available(root),Ok)?;
 let mut testfree=begin;
 let mut done=std::collections::HashSet::new();
 let mut deleted=0u64;let mut failed=0u64;
 let mut visit=|ix:usize,s:&Segment,reason:&str|->io::Result<u64>{
   if done.contains(&ix){return Ok(0);}
   match native_delete_fixture(root,s,clock){
    Ok(())=>{done.insert(ix);deleted+=1;audit.record(json!({"deleted":s.name,"reason":reason,"bytes":s.identity.size}),true)?;Ok(s.identity.size)},
    Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(0),
    Err(e) if e.raw_os_error()==Some(32)||e.raw_os_error()==Some(33)=>{failed+=1;audit.record(json!({"error":"recording busy","file":s.name,"reason":reason}),true)?;Ok(0)},
    Err(e)=>{audit.record(json!({"error":"closed-file identity, scope, or access guard rejected","file":s.name,"reason":reason}),true)?;Err(e)}
   }
 };
 if begin<FLOOR{
   for (ix,s) in all.iter().enumerate(){
    let remaining=if free.is_some(){testfree}else{available(root)?};
    if remaining>=FLOOR{break;}
    if s.role==Role::Desktop{testfree=testfree.saturating_add(visit(ix,s,"space-under-5GiB")?);}
   }
 }
 for (ix,s) in all.iter().enumerate(){if clock.saturating_sub(s.recorded)>=s.role.hours()*HOUR{testfree=testfree.saturating_add(visit(ix,s,"age")?);}}
 let finalfree=if free.is_some(){testfree}else{available(root)?};
 let below=finalfree<FLOOR;
 let summary=json!({"freeGiB":((finalfree as f64/GIB as f64)*100.0).round()/100.0,"belowFloor":below,"floorGiB":5,"mode":"apply","deletions":deleted,"busyFiles":failed,"replayMigrated":moved,"replayPending":pending});
 if below{audit.record(json!({"freeGiB":summary["freeGiB"],"belowFloor":true,"floorGiB":5,"mode":"apply"}),true)?;}
 Ok(summary)
}

#[link(name="advapi32")]
unsafe extern "system"{
 fn OpenProcessToken(process:*mut std::ffi::c_void,access:u32,token:*mut *mut std::ffi::c_void)->i32;
 fn GetTokenInformation(token:*mut std::ffi::c_void,class:i32,info:*mut std::ffi::c_void,size:u32,used:*mut u32)->i32;
 fn ConvertSidToStringSidW(sid:*mut std::ffi::c_void,text:*mut *mut u16)->i32;
}
#[link(name="kernel32")]
unsafe extern "system"{
 fn GetCurrentProcess()->*mut std::ffi::c_void;
 fn CloseHandle(handle:*mut std::ffi::c_void)->i32;
 fn LocalFree(value:*mut std::ffi::c_void)->*mut std::ffi::c_void;
}
struct Token(*mut std::ffi::c_void);
impl Drop for Token{fn drop(&mut self){unsafe{CloseHandle(self.0);}}}
fn runtime_identity()->io::Result<()>{
 const USER:&str="S-1-5-21-111111111-222222222-333333333-1001";
 let mut raw=std::ptr::null_mut();
 if unsafe{OpenProcessToken(GetCurrentProcess(),8,&mut raw)}==0{return Err(io::Error::last_os_error())}
 let token=Token(raw);let mut n=0u32;
 unsafe{GetTokenInformation(token.0,1,std::ptr::null_mut(),0,&mut n);}
 if n<16||n>4096{return Err(bad("unexpected Windows token size"))}
 let mut user=vec![0usize;(n as usize).div_ceil(std::mem::size_of::<usize>())];
 if unsafe{GetTokenInformation(token.0,1,user.as_mut_ptr().cast(),n,&mut n)}==0{return Err(io::Error::last_os_error())}
 let mut text=std::ptr::null_mut();
 if unsafe{ConvertSidToStringSidW(user[0] as *mut _,&mut text)}==0{return Err(io::Error::last_os_error())}
 let len=(0..128).find(|i|unsafe{*text.add(*i)}==0);
 let actual=len.map(|i|unsafe{String::from_utf16_lossy(std::slice::from_raw_parts(text,i))});
 unsafe{LocalFree(text.cast());}
 if actual.as_deref()!=Some(USER){return Err(bad("Windows user does not match authorized recorder"))}
 let mut elev=0u32;let mut size=0u32;
 if unsafe{GetTokenInformation(token.0,20,(&mut elev as *mut u32).cast(),4,&mut size)}==0{return Err(io::Error::last_os_error())}
 if elev!=0{return Err(bad("recording retention requires the existing limited task token"))}
 Ok(())
}

fn live_runtime(project:&Path,desired:&Path)->io::Result<()>{
 runtime_identity()?;
 let actual=ordinary(&env::current_exe()?.canonicalize()?);

 if !canon_same(&actual,desired)||!canon_same(&ordinary(&desired.canonicalize()?),desired){return Err(bad("requires exact installed Runtime executable"))}
 let exe=open_identity(desired,false)?;
 if exe.1.size==0{return Err(bad("runtime file missing"))}
 if !canon_same(&ordinary(&env::current_dir()?.canonicalize()?),project){return Err(bad("unexpected task working directory"))}
 Ok(())
}
fn run_marker(executable:&Path,status:&Value)->io::Result<()>{
 let runtime=verify_dir(executable.parent().ok_or_else(||bad("runtime directory missing"))?)?;
 let _hold=directory_hold(&runtime)?;
 let dst=runtime.join("last-run.json");
 let tmp=runtime.join(format!("last-run-{}.tmp",std::process::id()));
 if let Ok(m)=fs::symlink_metadata(&dst){if m.file_attributes()&REPARSE!=0||!m.is_file()||!open_identity(&dst,false).is_ok(){return Err(bad("runtime marker target changed"));}}
 let mut payload=status.clone();
 payload["at"]=json!(utc_stamp(now_ms())?);
 payload["pid"]=json!(std::process::id());
 let mut f=OpenOptions::new().create_new(true).write(true).custom_flags(OPEN_REPARSE_POINT).open(&tmp)?;
 use std::io::Write;
 writeln!(f,"{payload}")?;
 f.sync_all()?;drop(f);
 fs::rename(&tmp,&dst)
}
fn live_apply()->io::Result<()>{
 let (expected_project, executable)=installed_paths_current()?;
 live_runtime(&expected_project,&executable)?;
 let root=live_scope()?;
 let project=verify_dir(&expected_project)?;
 let _project_hold=directory_hold(&project)?;
 let all=[PathBuf::from(r"D:\OBS_Replay"),root.clone(),root.join("Desktop"),root.join("Camera"),root.join(r"Desktop\Replay")];
 let _hold=all.iter().map(|p|directory_hold(p)).collect::<io::Result<Vec<_>>>()?;
 let Some(_guard)=shared_lock(&project.join("retention-apply.lock"))? else {let state=json!({"busy":true,"mode":"apply"});run_marker(&executable,&state)?;println!("{state}");return Ok(())};
 let mut audit=open_audit(&project)?;
 match engine(&root,now_ms(),None,&mut audit){
   Ok(v)=>{run_marker(&executable,&v)?;println!("{v}");Ok(())},
   Err(e)=>{audit.record(json!({"error":"guarded retention aborted"}),true)?;Err(e)}
 }
}
fn fixture_engine(root:&Path,now:i64,free:u64)->io::Result<()>{
 let scope=fixture_scope(root)?;
 let Some(_guard)=shared_lock(&scope.join("retention-apply.lock"))? else {println!("{}",json!({"busy":true}));return Ok(())};
 let mut audit=open_audit(&scope)?;
 println!("{}",engine(&scope,now,Some(free),&mut audit)?);
 Ok(())
}

fn run()->io::Result<()>{
 let args=env::args().skip(1).collect::<Vec<_>>();
 if args==["--live-apply"]{return live_apply();}
 if args==["--live-zero-confirm"]{
   let (expected_project, executable)=installed_paths_current()?;
 live_runtime(&expected_project,&executable)?;
   let report=shadow(&live_scope()?,now_ms(),None)?;
   let no_change=report["samples"]==0&&report["replaySources"]==0&&report["belowFloor"]==false;
   println!("{report}");
   if !no_change{return Err(bad("no automatic activation: this pass could mutate managed files"))}
   return Ok(())
 }
 if args.len()==4&&args[0]=="--fixture-guarded-apply"{
   let now=args[3].parse::<i64>().map_err(|_|bad("invalid synthetic clock"))?;
   let free=args[2].parse::<u64>().map_err(|_|bad("invalid synthetic capacity"))?;
   return fixture_engine(Path::new(&args[1]),now,free)
 }
 if args.len()==2&&args[0]=="--fixture-legacy-lock"{
    let scope=fixture_scope(Path::new(&args[1]))?;
    let p=scope.join("retention-apply.lock");
    let Some(lock)=shared_lock(&p)? else {println!("{}",json!({"busy":true}));return Ok(())};
    println!("{}",json!({"locked":true,"pid":std::process::id()}));
    std::thread::sleep(std::time::Duration::from_millis(1200));
    drop(lock);
    return Ok(())
 }
 if args==["--scheduled-shadow"]{
 runtime_identity()?;
    let root=live_scope()?;
    println!("{}",shadow(&root,now_ms(),None)?);
    return Ok(())
 }
 if args==["--live-replay-volume"]{
    verify_dir(Path::new(r"D:\OBS_Replay"))?;
    let root=verify_dir(Path::new(r"D:\OBS_Replay\Managed"))?;
    let a=folder_volume(&root.join("Desktop"))?;
    let b=folder_volume(&root.join("Desktop").join("Replay"))?;
    if a!=b{return Err(bad("cross-volume replay movement refused"))}
    println!("replay_source_and_destination_same_volume=true");
    return Ok(())
 }
 if args==["--live-plan"]{
    let root=verify_dir(Path::new(r"D:\OBS_Replay\Managed"))?;
    verify_dir(Path::new(r"D:\OBS_Replay"))?;
    return execute(&root,now_ms(),None,false,false,false,false)
 }
 if args.len()==3&&args[0]=="--live-compare-plan"{
    let root=verify_dir(Path::new(r"D:\OBS_Replay\Managed"))?;
    verify_dir(Path::new(r"D:\OBS_Replay"))?;
    let free=args[1].parse::<u64>().map_err(|_|bad("invalid observed comparison free bytes"))?;
    let now=args[2].parse::<i64>().map_err(|_|bad("invalid observed comparison time"))?;
    return execute(&root,now,Some(free),false,false,false,false)
 }
 if args.len()!=4||!matches!(args[0].as_str(),"--fixture-plan"|"--fixture-apply"|"--fixture-migrate-replay-only"){return Err(bad("preview: use --live-plan or a marked synthetic fixture; live apply is unavailable"))}
 let root=fixture_scope(Path::new(&args[1]))?;
 let free=args[2].parse::<u64>().map_err(|_|bad("invalid synthetic free bytes"))?;
 let now=args[3].parse::<i64>().map_err(|_|bad("invalid synthetic wall clock"))?;
 execute(&root,now,Some(free),args[0]=="--fixture-apply",args[0]=="--fixture-migrate-replay-only",true,true)
}
fn main(){if let Err(e)=run(){println!("{}",json!({"error":e.to_string()}));std::process::exit(1);}}


#[cfg(test)]
mod tests{
 #[test]
 fn install_paths_follow_local_profile(){
    let (project,exe)=installed_paths(Path::new(r"E:\Profiles\Example User")).unwrap();
    assert_eq!(project,PathBuf::from(r"E:\Profiles\Example User\AI\obs-dual-capture"));
    assert_eq!(exe,PathBuf::from(r"E:\Profiles\Example User\AppData\Local\WatchingDotRecorderRuntime\RecordingRetention\retention.exe"));
    for invalid in [r"Profiles\Example",r"C:Profiles\Example",r"\\storage\users\Example",r"C:\Profiles\..\Example"]{
        assert!(installed_paths(Path::new(invalid)).is_err());
    }
 }
 use super::*;
 #[test]
 fn casefold_parse_and_invalid_dates(){
    assert!(parse_capture("DESKTOP-2026-01-18_10-30-00 2.MKV",Role::Desktop).is_some());
    assert!(parse_capture("Replay___Desktop-2026-01-18_10-30-00.mkv",Role::Replay).is_some());
    assert!(parse_capture("Desktop-2026-02-30_10-30-00.mkv",Role::Desktop).is_none());
    assert!(parse_capture("Desktop-2026-01-18_10-30-00.mkv.bak",Role::Desktop).is_none());
    assert!(parse_capture("Desktop-2026-01-18_10-30-00 2 3.mkv",Role::Desktop).is_none());
 }
 #[test]
 fn same_name_and_size_replacement_cannot_be_deleted(){
    use std::fs::FileTimes;
    use std::time::Duration;
    let p=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-tmp").join(format!("retention-fixture-collision-{}-{}",std::process::id(),now_ms()));
    fs::create_dir(&p).unwrap();
    fs::write(p.join("SYNTHETIC-RECORDINGS-ONLY"),"synthetic only").unwrap();
    for d in ["Desktop","Camera"]{fs::create_dir(p.join(d)).unwrap();}
    let root=fixture_scope(&p).unwrap();
    let path=root.join("Desktop").join("Desktop-2026-01-18_10-30-00.mkv");
    let age=SystemTime::now()-Duration::from_secs(300);
    let prepare=|p:&Path|{fs::write(p,[9u8;4]).unwrap();File::options().write(true).open(p).unwrap().set_times(FileTimes::new().set_modified(age)).unwrap();};
    prepare(&path);
    let check_time=now_ms();
    let first=scan(&root,check_time,true).unwrap();
    assert_eq!(first.len(),1);
    let displaced=root.join("Desktop").join("fixture-replaced.mkv.copy");
    fs::rename(&path,&displaced).unwrap();
    prepare(&path);
    assert!(native_delete_fixture(&root,&first[0],check_time).is_err());
    assert!(path.is_file()&&displaced.is_file());
 }
}
