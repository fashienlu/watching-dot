#![cfg(windows)]
// Validation for additional share roots. Existing drive shares are unaffected.
use std::{fs,io,os::windows::fs::MetadataExt,path::{Component,Path,PathBuf,Prefix}};

fn denied()->io::Error{io::Error::new(io::ErrorKind::PermissionDenied,"folder is outside the approved WebDAV share roots")}
fn local_dir(p:&Path)->io::Result<PathBuf>{
    let mut parts=p.components();
    if !matches!(parts.next(),Some(Component::Prefix(px)) if matches!(px.kind(),Prefix::Disk(_)))
       || parts.next()!=Some(Component::RootDir){return Err(denied())}
    let text=p.to_str().ok_or_else(denied)?;
    if text.len()<4 || text[3..].split(['\\','/']).any(|seg|{
        seg.is_empty()||seg=="."||seg==".."||seg.ends_with(['.',' '])||
        seg.chars().any(|c|c.is_control()||matches!(c,':'|'*'|'?'|'<'|'>'|'|'|'"'))
    }) {return Err(denied())}
    for anc in p.ancestors().filter(|x|!x.as_os_str().is_empty()){
        let meta=fs::symlink_metadata(anc)?;
        if !meta.is_dir()||meta.file_attributes()&0x400!=0{return Err(denied())}
    }
    p.canonicalize()
}
/// Both selection and opening a persisted registration must run this guard.
pub fn authorized_folder(p:&Path,approved:&[PathBuf])->io::Result<PathBuf>{
    let candidate=local_dir(p)?;
    for root in approved{
        if let Ok(root)=local_dir(root){
            if candidate.starts_with(root){return Ok(candidate)}
        }
    }
    Err(denied())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn allows_selected_folder_without_following_aliases_or_escaping_root(){
        let base=std::env::current_dir().unwrap().join(format!("dav-root-check-{}",std::process::id()));
        fs::create_dir(&base).unwrap();
        let allowed=base.join("approved");let sibling=base.join("approved-other");let interior=allowed.join("slides");
        fs::create_dir_all(&interior).unwrap();
        fs::create_dir(&sibling).unwrap();
        let approve=[allowed.clone()];
        assert_eq!(authorized_folder(&interior,&approve).unwrap(),interior.canonicalize().unwrap());
        assert!(authorized_folder(&sibling,&approve).is_err());
        assert!(authorized_folder(&interior.join("..").join("slides"),&approve).is_err());
        assert!(authorized_folder(Path::new(r"\\unspecified\Temp"),&approve).is_err());
        assert!(authorized_folder(Path::new(r"C:"),&approve).is_err());
        assert!(authorized_folder(&interior,&[]).is_err());
        fs::remove_dir(&interior).unwrap();fs::remove_dir(&allowed).unwrap();fs::remove_dir(&sibling).unwrap();fs::remove_dir(&base).unwrap();
    }
}
