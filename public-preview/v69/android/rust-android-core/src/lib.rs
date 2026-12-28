const MAX_ATTACHMENT_BYTES:usize=8*1024*1024;

use jni::{JNIEnv,objects::{JByteArray,JClass},sys::jbyteArray};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use base64::{Engine,engine::general_purpose::URL_SAFE_NO_PAD};

fn val<'a>(v:&'a Value,k:&str)->Result<&'a str,()> {v.get(k).and_then(Value::as_str).ok_or(())}
fn hex(s:&str,n:usize)->bool {s.len()==n&&s.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())}
fn id(s:&str)->bool {(1..=80).contains(&s.len())&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'))}
fn file_name(s:&str)->bool {(1..=180).contains(&s.len())&&s==s.trim()&&!s.starts_with('.')&&!s.ends_with('.')&&s.chars().all(|c|!c.is_control()&&!matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))}
fn truncate(s:&str,n:usize)->&str {let mut i=s.len().min(n);while !s.is_char_boundary(i){i-=1}&s[..i]}
fn run(v:Value, bytes:&[u8])->Result<Value,()> {
    let op=val(&v,"op")?;
    let p="/api/wd/v1";
    Ok(match op {
        "pair"=>{let i=val(&v,"invite")?;if !hex(i,64){return Err(())}
            json!({"method":"POST","path":format!("{p}/pair"),"body":{"invite":i}})}
        "pair_receipt"=>{
            let r=&v["response"]; let t=val(r,"token")?;let d=val(r,"device")?;
            let scopes=r["scopes"].as_array().ok_or(())?;
            if !hex(t,64)||!hex(d,32)||!(1..=6).contains(&scopes.len())||!scopes.iter().all(|x|matches!(x.as_str(),Some("events:read"|"message:write"|"notification:write"|"filter:write"|"file:read"|"file:write")))||r["expiresAt"].as_u64().is_none(){return Err(())}
            let expected=val(&v,"expectedDevice")?;
            if !hex(expected,32)||expected!=d||r["expiresAt"].as_u64()==Some(0){return Err(())}
            json!({"token":t,"device":d,"scopes":scopes,"expiresAt":r["expiresAt"]})
        }
        "text"|"notification"=>{
            let event=val(&v,"id")?;if !id(event){return Err(())}
            let raw=val(&v,"body")?;
            let body=if op=="text"{if raw.trim().is_empty()||raw.len()>16384{return Err(())}raw}else{truncate(raw,16384)};
            let mut content=json!({"kind":op,"id":event,"body":body});
            if op=="notification"{let app=val(&v,"app")?;if !id(app){return Err(())};content["app"]=json!(app);}
            json!({"method":"POST","path":format!("{p}/device/events"),"body":content})
        }
        "events"=>{let after=v["after"].as_u64().filter(|n|*n<=i64::MAX as u64).ok_or(())?;
            json!({"method":"GET","path":format!("{p}/device/events?after={after}&limit=50")})}
        "policy"=> json!({"method":"GET","path":format!("{p}/device/display-policy")}),
        "set_policy"=>{
            let rev=v["rev"].as_u64().filter(|n|*n<i64::MAX as u64).ok_or(())?;
            let hidden=v["hidden"].as_array().ok_or(())?;
            if hidden.len()>512||!hidden.iter().all(|x|x.as_str().is_some_and(id)){return Err(())}
            json!({"method":"PUT","path":format!("{p}/device/display-policy"),"body":{"rev":rev,"hidden":hidden}})
        }
        "page_receipt"=>{
            let after=v["after"].as_u64().ok_or(())?;
            let me=val(&v,"device")?;
            if !hex(me,32){return Err(())}
            let r=&v["response"];let rows=r["events"].as_array().ok_or(())?;
            if rows.len()>50{return Err(())}
            let mut last=after;
            for row in rows {
                let next=row["seq"].as_u64().filter(|n|*n>last&&*n<=i64::MAX as u64).ok_or(())?;
                let a=val(row,"source")?;let b=val(row,"target")?;
                let kind=val(row,"kind")?;
                if !((a==me&&b=="big")||(b==me&&a=="big"))||!id(val(row,"id")?)||row["at"].as_u64().is_none()||
                    val(row,"body")?.len()>16384||!matches!(kind,"text"|"notification"|"attachment"){return Err(())}
                if kind=="notification"&&(a!=me||!id(val(row,"app")?)){return Err(())}
                if kind=="attachment" {
                    let f=&row["attachment"];
                    if !hex(val(f,"file_id")?,64)||!hex(val(f,"sha256")?,64)||!file_name(val(f,"name")?)||
                      !f["size"].as_u64().is_some_and(|s|(1..=MAX_ATTACHMENT_BYTES as u64).contains(&s)){return Err(())}
                }
                last=next;
            }
            if r["nextAfter"].as_u64()!=Some(last){return Err(())}
            r.clone()
        }
        "upload"=>{
            let name=val(&v,"name")?;let event=val(&v,"id")?;
            if !file_name(name)||!id(event)||!(1..=MAX_ATTACHMENT_BYTES).contains(&bytes.len()){return Err(())}
            let f=json!({"id":event,"name":name,"size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))});
            json!({"method":"POST","path":format!("{p}/device/files"),"fileMeta":URL_SAFE_NO_PAD.encode(f.to_string())})
        }
        "download"=>{let file=val(&v,"file_id")?;if !hex(file,64){return Err(())}
            json!({"method":"GET","path":format!("{p}/device/files/{file}")})}
        "verify_file"=>{
            let digest=val(&v,"sha256")?;let size=v["size"].as_u64().ok_or(())?;
            if !(1..=MAX_ATTACHMENT_BYTES as u64).contains(&size)||bytes.len() as u64!=size||!hex(digest,64)||digest!=format!("{:x}",Sha256::digest(bytes)){return Err(())}
            json!({"verified":true})
        }
        _=>return Err(())
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_watchingdot_wd_1android_WdBridge_rust(
    env:JNIEnv<'_>,_class:JClass<'_>,cmd:JByteArray<'_>,attachment:JByteArray<'_>
)->jbyteArray {
    let result=(||{
        let cmd=env.convert_byte_array(cmd).map_err(|_|())?;
        if cmd.len()>2_000_000{return Err(())}
        if env.get_array_length(&attachment).map_err(|_|())? as usize > MAX_ATTACHMENT_BYTES {return Err(())}
        let att=env.convert_byte_array(attachment).map_err(|_|())?;
        run(serde_json::from_slice(&cmd).map_err(|_|())?,&att)
    })();
    match env.byte_array_from_slice(result.unwrap_or_else(|_|json!({"error":"invalid_data"})).to_string().as_bytes()) {
        Ok(v)=>v.into_raw(),Err(_)=>std::ptr::null_mut()
    }
}
#[cfg(test)]
mod tests {
use super::*;
#[test] fn file_binding_and_digest() {
    let bytes=b"fixture";
    let u=run(json!({"op":"upload","id":"fixture","name":"a.txt"}),bytes).unwrap();
    let m:Value=serde_json::from_slice(&URL_SAFE_NO_PAD.decode(u["fileMeta"].as_str().unwrap()).unwrap()).unwrap();
    let v=json!({"op":"verify_file","size":m["size"],"sha256":m["sha256"]});
    assert!(run(v.clone(),bytes).is_ok()); assert!(run(v,b"fixture!").is_err());
    assert!(run(json!({"op":"upload","id":"fixture","name":"../a.txt"}),bytes).is_err());
}
#[test] fn cursor_and_sender_validation() {
    let me="01".repeat(16);
    let mut p=json!({"op":"page_receipt","device":me,"after":0,"response":{"events":[{"source":"big","target":me,"seq":3,"at":0,"id":"x","kind":"text","body":"sample"}],"nextAfter":3}});
    assert!(run(p.clone(),b"").is_ok());
    p["response"]["events"][0]["target"]=json!("unrelated");
    assert!(run(p,b"").is_err());
}
}



#[cfg(test)]
#[test]
fn eight_mib_attachment_boundary() {
    assert_eq!(MAX_ATTACHMENT_BYTES, 8_388_608);
    let mut bytes=vec![23; MAX_ATTACHMENT_BYTES];
    let input=json!({"op":"upload","id":"fixture","name":"payload.bin"});
    let result=run(input.clone(),&bytes).unwrap();
    let m:Value=serde_json::from_slice(&URL_SAFE_NO_PAD.decode(result["fileMeta"].as_str().unwrap()).unwrap()).unwrap();
    assert!(run(json!({"op":"verify_file","size":m["size"],"sha256":m["sha256"]}),&bytes).is_ok());
    bytes.push(0);
    assert!(run(input,&bytes).is_err());
}
#[cfg(test)]
#[test]
fn public_pair_receipt_is_bound_to_exact_installation() {
    let id="01".repeat(16);
    let mut v=json!({"op":"pair_receipt","expectedDevice":id,"response":{"token":"a1".repeat(32),"device":id,"scopes":["events:read"],"expiresAt":1,"unexpected":"untrusted"}});
    let result=run(v.clone(),b"").unwrap();
    assert!(result.get("unexpected").is_none());
    v["expectedDevice"]=json!("02".repeat(16));assert!(run(v.clone(),b"").is_err());
    v.as_object_mut().unwrap().remove("expectedDevice");assert!(run(v.clone(),b"").is_err());
    v["expectedDevice"]=json!("01".repeat(16));v["response"]["expiresAt"]=json!(0);assert!(run(v,b"").is_err());
}
