use super::*;
use std::{ffi::c_void,os::windows::{io::AsRawHandle,ffi::OsStringExt},collections::BTreeMap};
const READ_ATTRIBUTES:u32=0x80;
const DELETE:u32=0x10000;
const DIR_HANDLE:u32=0x02000000;
const REPARSE_OPEN:u32=0x00200000;
const FILE_EPOCH:u64=116444736000000000;
#[repr(C)]
struct FileInfo{attrs:u32,created:[u32;2],accessed:[u32;2],modified:[u32;2],volume:u32,lenhi:u32,lenlo:u32,nlinks:u32,idhi:u32,idlo:u32}
#[repr(C)]
struct RenameInfo{replace:i32,root:*mut c_void,len:u32,name:[u16;1]}
#[link(name="kernel32")]
unsafe extern "system"{
 fn GetFileInformationByHandle(h:*mut c_void,i:*mut FileInfo)->i32;
 fn GetFinalPathNameByHandleW(h:*mut c_void,s:*mut u16,n:u32,flags:u32)->u32;
 fn SetFileInformationByHandle(h:*mut c_void,k:i32,data:*const c_void,n:u32)->i32;
}
#[derive(Clone,Copy,PartialEq,Eq)]
struct Identity{vol:u32,id:u64,size:u64,created:u64,modified:u64}
fn pair(a:u32,b:u32)->u64{u64::from(a)<<32|u64::from(b)}
fn filetime(t:[u32;2])->u64{pair(t[1],t[0])}
fn info(h:&fs::File,p:&Path)->Res<FileInfo>{
 let mut out=std::mem::MaybeUninit::<FileInfo>::uninit();
 if unsafe{GetFileInformationByHandle(h.as_raw_handle(),out.as_mut_ptr())}==0{return Err(io::Error::last_os_error().into())}
 let f=unsafe{out.assume_init()};
 if f.attrs&REPARSE!=0{return Err(bad("archive handle is redirected").into())}
 let mut text=vec![0u16;32768];
 let n=unsafe{GetFinalPathNameByHandleW(h.as_raw_handle(),text.as_mut_ptr(),text.len() as u32,0)} as usize;
 if n==0||n>=text.len()||norm(&PathBuf::from(std::ffi::OsString::from_wide(&text[..n])))!=norm(p){return Err(bad("archive handle escaped exact path").into())}
 Ok(f)
}
fn proof(h:&fs::File,p:&Path)->Res<Identity>{
 let x=info(h,p)?;
 if x.attrs&0x10!=0||x.nlinks!=1||x.idhi==0&&x.idlo==0{return Err(bad("unverified recording identity").into())}
 Ok(Identity{vol:x.volume,id:pair(x.idhi,x.idlo),size:pair(x.lenhi,x.lenlo),created:filetime(x.created),modified:filetime(x.modified)})
}
fn hold(p:&Path)->Res<(fs::File,u32)>{
 dir(p)?;
 let h=fs::OpenOptions::new().read(true).access_mode(READ_ATTRIBUTES).share_mode(3).custom_flags(DIR_HANDLE|REPARSE_OPEN).open(p)?;
 let x=info(&h,p)?;
 if x.attrs&0x10==0{return Err(bad("archive scope escaped directory").into())}
 Ok((h,x.volume))
}
fn observe(p:&Path,exclusive:bool)->Res<(fs::File,Identity)>{
 let access=READ_ATTRIBUTES|if exclusive{DELETE}else{0};
 let share=if exclusive{4}else{7};
 let h=fs::OpenOptions::new().read(true).access_mode(access).share_mode(share).custom_flags(REPARSE_OPEN).open(p)?;
 let id=proof(&h,p)?;Ok((h,id))
}
fn rename(h:&fs::File,p:&Path)->Res<()>{
 let absolute=p.to_string_lossy();
 let name:Vec<_>=absolute.strip_prefix(r"\\?\").unwrap_or(&absolute).encode_utf16().collect();
 if name.is_empty()||name.len()>32000{return Err(bad("archive destination length invalid").into())}
 let offset=std::mem::offset_of!(RenameInfo,name);
 let all=offset+(name.len()+1)*std::mem::size_of::<u16>();
 let mut mem=vec![0u64;all.div_ceil(8)];
 unsafe{
  let v=mem.as_mut_ptr().cast::<RenameInfo>();(*v).replace=0;(*v).root=std::ptr::null_mut();(*v).len=(name.len()*2) as u32;
  std::ptr::copy_nonoverlapping(name.as_ptr(),mem.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),name.len());
  if SetFileInformationByHandle(h.as_raw_handle(),3,mem.as_ptr().cast(),all as u32)==0{return Err(io::Error::last_os_error().into())}
 }
 Ok(())
}
pub fn run_name(s:&str)->bool{
 let b=s.as_bytes();
 if b.len()!=24{return false}
 for (i,&x) in b.iter().enumerate(){
  let fixed=match i{4|7|13|16|19=>Some(b'-'),10=>Some(b'T'),23=>Some(b'Z'),_=>None};
  if fixed.map_or(!x.is_ascii_digit(),|a|x!=a){return false}
 }
 true
}
fn clip_role(s:&str)->Option<bool>{
 let s=s.to_ascii_lowercase();let s=s.strip_suffix(".mkv")?;
 let (d,replay)=if let Some(v)=s.strip_prefix("replay"){
   let tail=v.trim_start_matches([' ','_','-']);if tail.len()==v.len(){return None} (tail,true)
 }else{(s,false)};
 let d=d.strip_prefix("desktop-")?;let b=d.as_bytes();
 if b.len()<19{return None}
 for i in 0..19{
  let fixed=match i{4|7|13|16=>Some(b'-'),10=>Some(b'_'),_=>None};
  if fixed.map_or(!b[i].is_ascii_digit(),|x|b[i]!=x){return None}
 }
 if b.len()>19{
  let tail=&d[19..];let tail2=tail.trim_start_matches([' ','_','-']);
  if tail2.len()==tail.len()||tail2.is_empty()||!tail2.bytes().all(|n|n.is_ascii_digit()){return None}
 }
 Some(replay)
}
pub(crate) struct Archiver{seen:BTreeMap<PathBuf,Identity>}
impl Archiver{ pub(crate) fn new()->Self{Self{seen:BTreeMap::new()}}
 pub(crate) fn once(&mut self,root:&Path,current:&str,final_pass:bool,now:i64)->Res<Value>{
  let (home_h,vol)=hold(root)?;let stage=root.join(".recorder-staging");let desktop=root.join("Desktop");let replay=desktop.join("Replay");
  let (a,stage_vol)=hold(&stage)?;let (b,desktop_vol)=hold(&desktop)?;let (c,replay_vol)=hold(&replay)?;
  let _locks=(home_h,a,b,c);
  if [stage_vol,desktop_vol,replay_vol].iter().any(|&v|v!=vol){return Err(bad("archive must remain on one volume").into())}
  let mut snapshot=BTreeMap::new();let mut moved=0u64;let mut pending=0u64;
  for entry in fs::read_dir(&stage)?{
   let ent=entry?;let Some(n)=ent.file_name().to_str().map(str::to_owned)else{continue};
   if !run_name(&n){continue;}
   if !ent.file_type()?.is_dir(){continue;}
   let run=ent.path();let run_role=run.join("Desktop");
   if !run_role.exists(){continue;}
   let (_run,rv)=hold(&run)?;let (_role,role_v)=hold(&run_role)?;
   if rv!=vol||role_v!=vol{return Err(bad("archive staging path is across a volume").into())}
   let mut items=vec![];
   for entry in fs::read_dir(&run_role)?{
    let e=entry?;if !e.file_type()?.is_file(){continue;}
    let Some(name)=e.file_name().to_str().map(str::to_owned)else{continue};
    let Some(rep)=clip_role(&name)else{continue};
    items.push((name,rep));
   }
   let newest=if !final_pass&&n==current{items.iter().filter(|(_,r)|!*r).map(|(n,_)|n).max().cloned()}else{None};
   for (name,rep) in items{
    if newest.as_ref()==Some(&name){continue;}
    let source=run_role.join(&name);let destination=if rep{replay.join(&name)}else{desktop.join(&name)};
    let Ok((_,id))=observe(&source,false)else{pending+=1;continue};
    if id.vol!=vol||id.size==0{pending+=1;continue;}
    if !final_pass{
      snapshot.insert(source.clone(),id);
      let age=id.modified.checked_sub(FILE_EPOCH).and_then(|t|i64::try_from(t/10000).ok()).map(|t|now.saturating_sub(t));
      if self.seen.get(&source)!=Some(&id)||!age.is_some_and(|t|t>=3500){pending+=1;continue}
    }
    if !matches!(fs::symlink_metadata(&destination),Err(e)if e.kind()==io::ErrorKind::NotFound){pending+=1;continue}
    let Ok((exclusive,again))=observe(&source,true)else{pending+=1;continue};
    if again!=id{pending+=1;continue;}
    rename(&exclusive,&destination)?;
    if proof(&exclusive,&destination)?!=id{return Err(bad("same native file no longer confirmed after archive").into())}
    drop(exclusive);
    moved+=1;snapshot.remove(&source);
   }
  }
  self.seen=snapshot;Ok(json!({"moved":moved,"pending":pending,"syntheticOnly":true}))
 }
}
pub fn fixture(scope:&Path)->Res<Value>{
 let scope=fixture_dir(scope)?;
 let stamp=read(&scope.join("SYNTHETIC-ARCHIVE-ONLY"),80)?;
 if stamp.as_deref()!=Some("synthetic Desktop archive\n"){return Err(bad("archive fixture lacks synthetic marker").into())}
 let spec=data(&scope.join("archive-fixture.json"))?;
 let current=spec["current"].as_str().filter(|s|run_name(s)).ok_or_else(||bad("invalid fake run"))?;
 let final_pass=spec["final"].as_bool().unwrap_or_default();
 let mut a=Archiver{seen:BTreeMap::new()};
 let first=a.once(&scope,current,final_pass,super::now())?;
 let second=if final_pass{Value::Null}else{a.once(&scope,current,false,super::now())?};
 Ok(json!({"first":first,"second":second}))
}
