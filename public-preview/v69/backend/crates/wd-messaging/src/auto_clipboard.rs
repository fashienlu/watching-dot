use std::{sync::{Mutex,Arc},collections::HashMap};
use base64::{engine::general_purpose::STANDARD,Engine};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use crate::{Error,Result};

const MAX_RAW:usize=10_000_000;
pub(crate) const MAX_WIRE:usize=13_340_000;
pub(crate) const TTL:i64=600;
const MAX_RECEIPTS:usize=256;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClipboardInput {
    kind:String,name:Option<String>,mime:String,bytes:String,
    // Native clients echo the ID they received when a system clipboard callback
    // is caused by applying a remote item. Never treat that callback as a new send.
    #[serde(default,rename="receivedId")]
    received_id:Option<String>,
    #[serde(default,rename="sendId")]
    send_id:Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ClipboardContent {
    pub(crate) id:String, kind:String, name:Option<String>, mime:String,
    bytes:String, expires_at:i64, origin:String,
}

pub(crate) struct AutoClipboard{
    device:String,
    local_host:String,
    digest:[u8;32],
    // Index 0: computer -> phone. Index 1: phone -> computer.
    slots:Mutex<ClipboardSlots>,
}
struct Receipt { id:String, digest:[u8;32], expires_at:i64 }
struct ClipboardSlots {
    latest:[Option<Arc<ClipboardContent>>;2],
    receipts:[HashMap<String,Receipt>;2],
}
impl ClipboardSlots {
    fn new()->Self {Self{latest:[None,None],receipts:[HashMap::new(),HashMap::new()]}}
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
    pub(crate) fn for_sync(&self)->bool {
        matches!(self.kind.as_str(),"text"|"image") && self.name.is_none()
    }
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
        Ok(ClipboardContent{id:crate::random()?,kind:self.kind,name:self.name,mime:self.mime,
            bytes:self.bytes,expires_at:now.saturating_add(TTL),origin:String::new()})
    }
}
impl AutoClipboard {
    // Paired routes use only the existing WD credentials, never the legacy
    // loopback endpoint or a synthesized persistent local secret.
    pub(crate) fn paired(device:String)->Self {
        Self{device,local_host:String::new(),digest:[0;32],slots:Mutex::new(ClipboardSlots::new())}
    }
    pub(crate) fn new(device:String,secret:&str,local_host:String)->Option<Self>{
        let secret_is_hex=secret.len()==64&&secret.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f'));
        if !secret_is_hex || device.len()!=32 || !device.bytes().all(|b|b.is_ascii_hexdigit()) || !local_host.starts_with("127.0.0.1:"){return None}
        Some(Self{device,local_host,digest:Sha256::digest(secret.as_bytes()).into(),slots:Mutex::new(ClipboardSlots::new())})
    }
    pub(crate) fn device(&self)->&str{&self.device}
    pub(crate) fn local_host(&self)->&str{&self.local_host}
    pub(crate) fn local_token(&self,token:&str)->bool{
        let other=Sha256::digest(token.as_bytes());
        self.digest.iter().zip(other.iter()).fold(0u8,|diff,(a,b)|diff|(a^b))==0
    }
    pub(crate) fn send(&self,local:bool,input:ClipboardInput,now:i64)->Result<String>{
        let received=input.received_id.clone();
        let send_id=input.send_id.clone();
        if let Some(id)=send_id.as_ref() {
            if received.is_some() || id.len()!=32 || !id.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
                return Err(Error::Invalid)
            }
        }
        let mut item=input.validated(now)?;
        item.origin=if local{"desktop".into()}else{self.device.clone()};
        let item=Arc::new(item);
        let mut slots=self.slots.lock().map_err(|_|Error::Storage)?;
        if let Some(id)=received {
            if id.len()!=64 || !id.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')){
                return Err(Error::Invalid);
            }
            let original=slots.latest[usize::from(local)].as_ref().ok_or(Error::Invalid)?;
            if original.expires_at<=now || original.id!=id ||
                original.kind!=item.kind || original.name!=item.name ||
                original.mime!=item.mime || original.bytes!=item.bytes {
                return Err(Error::Invalid);
            }
            // Existing route response is NO_CONTENT; no outgoing slot is changed.
            return Ok(id);
        }
        let id=item.id.clone();
        let lane=usize::from(!local);
        let receipts=&mut slots.receipts[lane];
        receipts.retain(|_,r|r.expires_at>now);
        if let Some(key)=send_id {
            // Only a content digest is retained, never a second copy of clipboard payload.
            let digest:[u8;32]=Sha256::digest(serde_json::to_vec(&(&item.kind,&item.name,&item.mime,&item.bytes))
                .map_err(|_|Error::Invalid)?).into();
            if let Some(old)=receipts.get(&key) {
                return if old.digest==digest{Ok(old.id.clone())}else{Err(Error::Conflict)}
            }
            if receipts.len()>=MAX_RECEIPTS{return Err(Error::Full)}
            receipts.insert(key,Receipt{id:id.clone(),digest,expires_at:item.expires_at});
        }
        slots.latest[lane]=Some(item);
        Ok(id)
    }
    pub(crate) fn receive(&self,local:bool,now:i64)->Result<Option<Arc<ClipboardContent>>>{
        let mut slots=self.slots.lock().map_err(|_|Error::Storage)?;
        let slot=&mut slots.latest[usize::from(local)];
        if slot.as_ref().is_some_and(|v|v.expires_at<=now){*slot=None}
        Ok(slot.clone())
    }
    pub(crate) fn purge(&self,local:bool,id:&str)->Result<()>{
        let mut slots=self.slots.lock().map_err(|_|Error::Storage)?;
        let lane=usize::from(!local);
        slots.receipts[lane].retain(|_,r|r.id!=id);
        let slot=&mut slots.latest[lane];
        if slot.as_ref().is_some_and(|v|v.id==id){*slot=None}
        Ok(())
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn input(kind:&str,name:Option<&str>,mime:&str,bytes:&[u8])->ClipboardInput{
    ClipboardInput{kind:kind.into(),name:name.map(str::to_owned),mime:mime.into(),bytes:STANDARD.encode(bytes),received_id:None,send_id:None}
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
 #[test]fn received_clipboard_echo_never_creates_a_reverse_event(){
    let c=AutoClipboard::new("1234567890abcdef1234567890abcdef".into(),&"a".repeat(64),"127.0.0.1:18447".into()).unwrap();
    let sent=c.send(true,input("text",None,"text/plain",b"synthetic clipboard"),100).unwrap();
    let mut echo=input("text",None,"text/plain",b"synthetic clipboard");
    echo.received_id=Some(sent.clone());
    assert_eq!(c.send(false,echo,101).unwrap(),sent);
    assert!(c.receive(true,101).unwrap().is_none());
    assert_eq!(c.receive(false,101).unwrap().unwrap().id,sent);
    let mut altered=input("text",None,"text/plain",b"altered");
    altered.received_id=Some(sent.clone());
    assert!(c.send(false,altered,102).is_err());
    let mut stale=input("text",None,"text/plain",b"synthetic clipboard");
    stale.received_id=Some(sent.clone());
    assert!(c.send(false,stale,700).is_err());
    let reverse=c.send(false,input("text",None,"text/plain",b"new local clipboard"),701).unwrap();
    assert_eq!(c.receive(true,702).unwrap().unwrap().id,reverse);
    let mut back=input("text",None,"text/plain",b"new local clipboard");
    back.received_id=Some(reverse.clone());
    assert_eq!(c.send(true,back,702).unwrap(),reverse);
    assert!(c.receive(false,702).unwrap().is_none());
 }

 #[test]fn retry_receipts_survive_replacement_without_replaying_old_content(){
    let c=AutoClipboard::paired("1234567890abcdef1234567890abcdef".into());
    let make=|key:&str,bytes:&[u8]|{let mut i=input("text",None,"text/plain",bytes);i.send_id=Some(key.into());i};
    let a="a".repeat(32);let b="b".repeat(32);
    let first=c.send(true,make(&a,b"synthetic alpha"),100).unwrap();
    assert_eq!(c.send(true,make(&a,b"synthetic alpha"),101).unwrap(),first);
    let next=c.send(true,make(&b,b"synthetic beta"),102).unwrap();
    assert_eq!(c.send(true,make(&a,b"synthetic alpha"),103).unwrap(),first);
    assert_eq!(c.receive(false,103).unwrap().unwrap().id,next);
    assert!(matches!(c.send(true,make(&a,b"changed"),104),Err(Error::Conflict)));
    let reverse=c.send(false,make(&a,b"synthetic reverse"),104).unwrap();
    assert_ne!(reverse,first);
    assert_eq!(c.send(false,make(&a,b"synthetic reverse"),105).unwrap(),reverse);
    let mut bad=make(&b,b"synthetic reverse");bad.received_id=Some(reverse);
    assert!(matches!(c.send(true,bad,105),Err(Error::Invalid)));
    // Receipts expire with their data; legacy no-ID send remains compatible.
    let renewed=c.send(true,make(&a,b"synthetic alpha"),700).unwrap();
    assert_ne!(renewed,first);
    assert!(c.send(true,input("text",None,"text/plain",b"legacy"),701).is_ok());
 }
}
