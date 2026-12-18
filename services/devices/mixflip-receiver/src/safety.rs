
use std::{fs::{self,File,OpenOptions},io,path::Path};
#[cfg(windows)]
use std::os::windows::{fs::{MetadataExt,OpenOptionsExt},io::AsRawHandle};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(crate) struct Identity{pub dev:u32,pub inode:u64,pub links:u32,pub size:u64}
#[cfg(windows)]
#[repr(C)]
struct WinInfo{attr:u32,creation:[u32;2],access:[u32;2],write:[u32;2],volume:u32,size_hi:u32,size_lo:u32,links:u32,index_hi:u32,index_lo:u32}
#[cfg(windows)]
#[link(name="Kernel32")]
unsafe extern "system" {fn GetFileInformationByHandle(handle:*mut std::ffi::c_void,out:*mut WinInfo)->i32;}
fn bad()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"inbox filesystem verification failed")}
pub(crate) fn identity(p:&Path,count:u32)->io::Result<Identity>{
    let mut options=OpenOptions::new();
    options.read(true);
    // Open the reparse object, then inspect its handle. Never follow a substituted link.
    #[cfg(windows)] options.custom_flags(0x0020_0000);
    let f=options.open(p)?;
    let identity=file_identity(&f,count)?;
    if p.canonicalize()?!=p{return Err(bad())}
    Ok(identity)
}
pub(crate) fn file_identity(f:&File,count:u32)->io::Result<Identity>{
    #[cfg(windows)]{
      let mut info=std::mem::MaybeUninit::<WinInfo>::uninit();
      if unsafe{GetFileInformationByHandle(f.as_raw_handle(),info.as_mut_ptr())}==0{return Err(io::Error::last_os_error())}
      let v=unsafe{info.assume_init()};
      if v.attr&(0x400|0x10)!=0||v.links!=count{return Err(bad())}
      let n=Identity{dev:v.volume,inode:(u64::from(v.index_hi)<<32)|u64::from(v.index_lo),links:v.links,size:(u64::from(v.size_hi)<<32)|u64::from(v.size_lo)};
      if n.inode==0{return Err(bad())}
      Ok(n)
    }
    #[cfg(not(windows))]{
      use std::os::unix::fs::MetadataExt;
      let m=f.metadata()?;
      if !m.is_file()||m.nlink()!=u64::from(count){return Err(bad())}
      Ok(Identity{dev:m.dev() as u32,inode:m.ino(),links:count,size:m.len()})
    }
}
pub(crate) fn directory(root:&Path,p:&Path,create:bool)->io::Result<()>{
    if !p.starts_with(root){return Err(bad())}
    if create{match fs::create_dir(p){Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e)}}
    let m=fs::symlink_metadata(p)?;
    if !m.is_dir()||m.file_type().is_symlink()||p.canonicalize()?!=p{return Err(bad())}
    #[cfg(windows)] if m.file_attributes()&0x400!=0{return Err(bad())}
    Ok(())
}

pub(crate) fn sqlite_preflight(path:&Path)->io::Result<()> {
    let d=path.parent().ok_or_else(bad)?;
    directory(d,d,false)?;
    for suffix in ["","-wal","-shm","-journal"] {
       let mut name=path.as_os_str().to_owned();name.push(suffix);
       let full=Path::new(&name);
       match fs::symlink_metadata(full) {
          Ok(_)=>{identity(full,1)?;},
          Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
          Err(e)=>return Err(e),
       }
    }
    Ok(())
}