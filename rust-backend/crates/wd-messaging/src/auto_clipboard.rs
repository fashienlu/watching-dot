use std::sync::{Mutex,Arc};
use base64::{engine::general_purpose::STANDARD,Engine};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use crate::{Error,Result};

const MAX_RAW:usize=10_000_000;
pub(crate) const MAX_WIRE:usize=13_340_000;
pub(crate) const TTL:i64=600;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClipboardInput {kind:String,name:Option<String>,mime:String,bytes:String}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ClipboardContent {pub(crate) id:String,kind:String,name:Option<String>,mime:String,bytes:String,expires_at:i64}

pub(crate) struct AutoClipboard{
    device:String,
    local_host:String,
    digest:[u8;32],
    // Index 0: computer -> phone. Index 1: phone -> computer.
    slots:Mutex<[Option<Arc<ClipboardContent>>;2]>,
}
fn named(name:&str)->bool {
    let stem=name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !name.is_empty()&&name.len()<=180&& !name.starts_with('.')&&
        !name.starts_with(' ')&&!name.ends_with('.')&&!name.ends_with(' ')&&
        !name.chars().any(|c|c.is_control() || matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|') ||
            ('\u{202a}'..='\u{202e}').contains(&c)||('\u{2066}'..='\u{2069}').contains(&c))&&
        !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")&&
        !(stem.len()==4&&(stem.starts_with("COM")||stem.starts_with("LPT"))&&stem.as_bytes()[3].is_ascii_digit())
}
fn media_type(mime:&str)->bool{
    if mime.len()>100{return false}
    let Some((a,b))=mime.split_once('/')else{return false};
    !a.is_empty()&&!b.is_empty()&&a.bytes().chain(b.bytes()).all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'.'|b'+'|b'_'))
}
fn image_matches(mime:&str,b:&[u8])->bool{
    match mime{
      "image/png"=>b.len()>=24 && b.starts_with(b"\x89PNG\r\n\x1a\n") && b.get(12..16)==Some(b"IHDR"),
      "image/jpeg"=>b.len()>=4 && b.starts_with(&[0xff,0xd8,0xff]),
      "image/gif"=>b.len()>=13&&(b.starts_with(b"GIF87a")||b.starts_with(b"GIF89a")),
      "image/webp"=>b.len()>=16&&b.starts_with(b"RIFF")&&b.get(8..12)==Some(b"WEBP"),
      _=>false,
    }
}
impl ClipboardInput{
    fn validated(mut self,now:i64)->Result<ClipboardContent>{
        if self.bytes.is_empty()||self.bytes.len()>MAX_RAW.div_ceil(3)*4{return Err(Error::Invalid)}
        let b=STANDARD.decode(&self.bytes).map_err(|_|Error::Invalid)?;
        if b.is_empty()||b.len()>MAX_RAW{return Err(Error::Invalid)}
        if self.name.as_ref().is_some_and(|n|!named(n)){return Err(Error::Invalid)}
        match self.kind.as_str(){
            "text" if matches!(self.mime.as_str(),"text/plain"|"text/plain;charset=utf-8") && self.name.is_none() &&
                std::str::from_utf8(&b).is_ok()&&!b.contains(&0)=>{self.mime="text/plain".to_owned();}
            "image" if image_matches(&self.mime,&b)=>{},
            "file" if self.name.is_some()&&media_type(&self.mime)=>{},
            _=>return Err(Error::Invalid),
        }
        Ok(ClipboardContent{id:crate::random()?,kind:self.kind,name:self.name,mime:self.mime,bytes:self.bytes,expires_at:now.saturating_add(TTL)})
    }
}
impl AutoClipboard {
    pub(crate) fn new(device:String,secret:&str,local_host:String)->Option<Self>{
        let secret_is_hex=secret.len()==64&&secret.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f'));
        if !secret_is_hex || device.len()!=32 || !device.bytes().all(|b|b.is_ascii_hexdigit()) || !local_host.starts_with("127.0.0.1:"){return None}
        Some(Self{device,local_host,digest:Sha256::digest(secret.as_bytes()).into(),slots:Mutex::new([None,None])})
    }
    pub(crate) fn device(&self)->&str{&self.device}
    pub(crate) fn local_host(&self)->&str{&self.local_host}
    pub(crate) fn local_token(&self,token:&str)->bool{
        let other=Sha256::digest(token.as_bytes());
        self.digest.iter().zip(other.iter()).fold(0u8,|diff,(a,b)|diff|(a^b))==0
    }
    pub(crate) fn send(&self,local:bool,input:ClipboardInput,now:i64)->Result<String>{
        let item=Arc::new(input.validated(now)?);let id=item.id.clone();
        self.slots.lock().map_err(|_|Error::Storage)?[usize::from(!local)]=Some(item);Ok(id)
    }
    pub(crate) fn receive(&self,local:bool,now:i64)->Result<Option<Arc<ClipboardContent>>>{
        let mut slots=self.slots.lock().map_err(|_|Error::Storage)?;
        let slot=&mut slots[usize::from(local)];
        if slot.as_ref().is_some_and(|v|v.expires_at<=now){*slot=None}
        Ok(slot.clone())
    }
    pub(crate) fn purge(&self,local:bool,id:&str)->Result<()>{
        let mut slots=self.slots.lock().map_err(|_|Error::Storage)?;
        let slot=&mut slots[usize::from(!local)];
        if slot.as_ref().is_some_and(|v|v.id==id){*slot=None}
        Ok(())
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn input(kind:&str,name:Option<&str>,mime:&str,bytes:&[u8])->ClipboardInput{
    ClipboardInput{kind:kind.into(),name:name.map(str::to_owned),mime:mime.into(),bytes:STANDARD.encode(bytes)}
 }
 #[test]fn auto_clipboard_validates_all_kinds_and_limits(){
    assert!(input("text",None,"text/plain","一二三".as_bytes()).validated(10).is_ok());
    assert!(input("text",None,"text/plain",&[0xff]).validated(10).is_err());
    assert!(input("text",None,"text/plain",b"\0").validated(10).is_err());
    let png=b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR12345678";
    assert!(input("image",None,"image/png",png).validated(10).is_ok());
    assert!(input("image",None,"image/png",b"wrong").validated(10).is_err());
    assert!(input("file",Some("x.txt"),"text/plain",&vec![0;MAX_RAW]).validated(10).is_ok());
    assert!(input("file",Some("x.txt"),"text/plain",&vec![0;MAX_RAW+1]).validated(10).is_err());
    for name in ["../x.txt",r"c:\file.txt",r"dir\x.pdf","NUL.txt","trailing."]{
        assert!(input("file",Some(name),"text/plain",b"no").validated(10).is_err(),"{name}");
    }
 }
 #[test]fn auto_clipboard_latest_only_two_directions_and_expires(){
    let c=AutoClipboard::new("1234567890abcdef1234567890abcdef".into(),&"a".repeat(64),"127.0.0.1:18447".into()).unwrap();
    assert!(c.local_token(&"a".repeat(64)));assert!(!c.local_token(&"b".repeat(64)));
    let expired=c.send(true,input("text",None,"text/plain",b"first"),100).unwrap();
    let update=c.send(true,input("text",None,"text/plain",b"second"),101).unwrap();
    assert_ne!(expired,update);c.purge(true,&expired).unwrap();
    let back=c.send(false,input("file",Some("demo.txt"),"text/plain",b"synthetic"),103).unwrap();
    assert_eq!(c.receive(false,109).unwrap().unwrap().id,update);
    assert_eq!(c.receive(true,109).unwrap().unwrap().id,back);
    assert!(c.receive(false,701).unwrap().is_none());
    assert!(c.receive(true,703).unwrap().is_none());
 }
}