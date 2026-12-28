use std::{net::{IpAddr, Ipv4Addr},path::Path,time::Duration};
use serde::Deserialize;
use sha2::{Digest,Sha256};
use subtle::ConstantTimeEq;

#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedPhone { node:String, device:String, ip:Ipv4Addr }
impl TrustedPhone {
    pub fn load(path:&Path)->Option<Self>{
        let m=std::fs::symlink_metadata(path).ok()?;
        if !m.is_file() || m.file_type().is_symlink() || m.len()>1024{return None}
        let out:Self=serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        if !matches!(out.ip.octets(),[100,64..=127,_,_]) || out.node.is_empty() || out.node.len()>128
            || !out.node.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')
            || out.device.len()!=32 || !out.device.bytes().all(|b|matches!(b,b'0'..=b'9'|b'a'..=b'f')){
            return None
        }
        Some(out)
    }
    pub fn installation(&self)->&str { &self.device }
    pub fn matches_installation(&self,id:&str)->bool {self.device==id}
    pub fn allowed_direct_source(&self,ip:IpAddr)->bool {
        let v=match ip { IpAddr::V4(v)=>Some(v),IpAddr::V6(v)=>v.to_ipv4_mapped() };
        v==Some(self.ip)
    }
    fn eligible(&self,ip:IpAddr,id:&str)->bool { self.allowed_direct_source(ip) && id==self.device }
    fn match_identity(&self,result:&[u8])->bool {
        let Ok(lookup)=serde_json::from_slice::<serde_json::Value>(result) else{return false};
        lookup.pointer("/Node/StableID").and_then(|x|x.as_str())==Some(self.node.as_str())
            && lookup.pointer("/Node/Addresses").and_then(|a|a.as_array()).is_some_and(|entries|
                entries.iter().any(|e|e.as_str()==Some(format!("{}/32",self.ip).as_str())))
    }
    pub async fn verify(self, ip:IpAddr,id:&str)->bool {
        if !self.eligible(ip,id){return false}
        self.verify_node(ip).await
    }
    async fn verify_node(self, ip:IpAddr)->bool {
        if !self.eligible(ip,&self.device){return false}
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let address=self.ip.to_string();
            let result=tokio::time::timeout(Duration::from_secs(3),tokio::task::spawn_blocking(move ||
                std::process::Command::new(r"C:\Program Files\Tailscale\tailscale.exe").args(["whois","--json",&address])
                    .creation_flags(0x08000000).output())).await;
            if let Ok(Ok(Ok(output)))=result {
                return output.status.success() && output.stdout.len()<=131072 && self.match_identity(&output.stdout);
            }
        }
        false
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all="camelCase")]
pub struct NextInstallation { device:String, proof_sha256:String }
impl NextInstallation {
    pub fn load_public(path:&Path)->Option<Self>{
        let m=std::fs::symlink_metadata(path).ok()?;
        if !m.is_file() || m.file_type().is_symlink() || m.len()>512{return None}
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return None}}
        let f=std::fs::File::open(path).ok()?;
        let out:Self=serde_json::from_reader(std::io::Read::take(f,513)).ok()?;
        let hex=|b:u8|matches!(b,b'0'..=b'9'|b'a'..=b'f');
        if out.device.len()!=32 || !out.device.bytes().all(hex)
            || out.proof_sha256.len()!=64 || !out.proof_sha256.bytes().all(hex) {return None}
        Some(out)
    }
    pub fn load(path:&Path,legacy:&TrustedPhone)->Option<Self>{
        Self::load_public(path).filter(|out|out.device!=legacy.installation())
    }
    pub fn matches(&self,id:&str,digest:&str)->bool{self.device==id && self.proof_sha256==digest}
    pub fn verify_proof(&self,id:&str,proof:&str)->Option<String> {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD,Engine};
        if self.device!=id || proof.len()!=43 || URL_SAFE_NO_PAD.decode(proof).ok()?.len()!=32{return None}
        let digest=hex::encode(Sha256::digest(proof.as_bytes()));
        bool::from(digest.as_bytes().ct_eq(self.proof_sha256.as_bytes())).then_some(digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_config_serialization_and_hash_are_strict(){
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD,Engine};
        let legacy=TrustedPhone{node:"mock-node".into(),device:"0123456789abcdef0123456789abcdef".into(),ip:"100.100.1.2".parse().unwrap()};
        let proof=URL_SAFE_NO_PAD.encode([9u8;32]);
        let digest=hex::encode(Sha256::digest(proof.as_bytes()));
        let id="1123456789abcdef0123456789abcdef";
        let path=std::env::temp_dir().join(format!("wd-parallel-fixture-{}.json",rand::random::<u64>()));
        let json=|device:&str|serde_json::json!({"device":device,"proofSha256":digest}).to_string();
        std::fs::write(&path,json(id)).unwrap();
        let next=NextInstallation::load(&path,&legacy).unwrap();
        assert!(next.matches(id,&digest));
        assert_eq!(next.verify_proof(id,&proof),Some(digest.clone()));
        assert!(next.verify_proof(legacy.installation(),&proof).is_none());
        assert!(next.verify_proof(id,&URL_SAFE_NO_PAD.encode([10u8;32])).is_none());
        assert!(next.verify_proof(id,&format!("{proof}=")).is_none());
        for invalid in [json(legacy.installation()),format!(r#"{{"device":"{id}","device":"{id}","proofSha256":"{digest}"}}"#),
                        format!(r#"{{"device":"{id}","proofSha256":"{digest}","node":"injected"}}"#),
                        format!(r#"{{"device":"{id}","proofSha256":"{}"}}"#,digest.to_uppercase())] {
            std::fs::write(&path,invalid).unwrap();
            assert!(NextInstallation::load(&path,&legacy).is_none());
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn requires_the_enrolled_app_transport_and_node(){
        let p=TrustedPhone{node:"n-allowed".into(),device:"0123456789abcdef0123456789abcdef".into(),ip:"100.100.1.2".parse().unwrap()};
        assert!(p.eligible("100.100.1.2".parse().unwrap(),&p.device));
        assert!(!p.eligible("100.100.1.3".parse().unwrap(),&p.device));
        assert!(!p.eligible("10.1.1.2".parse().unwrap(),&p.device));
        assert!(!p.eligible("100.100.1.2".parse().unwrap(),"other-installation"));
        assert!(p.match_identity(br#"{"Node":{"StableID":"n-allowed","Addresses":["100.100.1.2/32"]}}"#));
        assert!(!p.match_identity(br#"{"Node":{"StableID":"n-replaced","Addresses":["100.100.1.2/32"]}}"#));
        assert!(!p.match_identity(br#"{"Node":{"StableID":"n-allowed","Addresses":["100.100.1.3/32"]}}"#));
    }
}