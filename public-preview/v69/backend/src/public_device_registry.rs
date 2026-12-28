//! Public preview device registry parser. No device is registered by default.
use std::net::{Ipv4Addr,SocketAddrV4};
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Record{pub key:String,pub address:String,pub product:String,pub pin:String,pub name:String}
fn private(ip:Ipv4Addr)->bool{matches!(ip.octets(),[10,_,_,_]|[172,16..=31,_,_]|[192,168,_,_]|[100,64..=127,_,_])}
fn text(s:&str,max:usize)->bool{!s.is_empty()&&s.len()<=max&&s==s.trim()&&!s.chars().any(char::is_control)}
/// Format: alias|private-ip:port|expected model|SHA256(serial)|display name.
/// Reject invalid/duplicate entries rather than partially registering them.
pub fn parse(raw:&str)->Option<Vec<Record>>{
 if raw.len()>4096{return None}
 let mut out:Vec<Record>=Vec::new();
 for line in raw.lines(){
  if line.is_empty(){continue}
  let fields=line.split('|').collect::<Vec<_>>();let [key,address,product,pin,name]=fields.as_slice()else{return None};
  if !matches!(*key,"zte"|"flip"|"tv")||out.iter().any(|r|r.key==*key||r.address==*address)||out.len()>=3{return None}
  let target=address.parse::<SocketAddrV4>().ok()?;
  if target.port()==0||!private(*target.ip())||target.to_string()!=*address||!text(product,128)||!text(name,96)||pin.len()!=64||!pin.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()){return None}
  out.push(Record{key:(*key).into(),address:(*address).into(),product:(*product).into(),pin:(*pin).into(),name:(*name).into()});
 }
 Some(out)
}
#[cfg(test)]mod tests{use super::*;
 fn sample()->String{format!("flip|100.100.20.2:5555|Example phone|{}|My device", "a".repeat(64))}
 #[test]fn empty_is_unregistered(){assert_eq!(parse("").unwrap().len(),0)}
 #[test]fn owner_record_is_exact(){let p=parse(&sample()).unwrap();assert_eq!(p[0].key,"flip");assert_eq!(p[0].address,"100.100.20.2:5555");assert_eq!(p[0].pin,"a".repeat(64));}
 #[test]fn rejects_unverified_targets(){let s=sample();for bad in [s.replace("100.100.20.2","8.8.8.8"),s.replace(":5555",":0"),s.replace("100.100.20.2","100.100.020.2"),s.replace("flip|","unknown|"),s.replace(&"a".repeat(64),&"B".repeat(64)),s.replace("My device","bad\0name"),s.replace("Example phone",""),format!("{s}\n{s}"),format!("{s}\n{}",s.replace("flip|","tv|"))]{assert!(parse(&bad).is_none(),"invalid record accepted")}}
}
