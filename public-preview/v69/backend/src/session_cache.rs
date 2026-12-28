//! Bounded, process-local browser session admission. The absolute expiry is never extended by access.
use std::{collections::HashMap,time::{Duration,Instant}};

const LIMIT:usize=64;
#[derive(Clone,Copy)]
struct Entry {
    expires:Instant,
    created:Instant,
    last_used:Option<Instant>,
}
#[derive(Default)]
pub(super) struct SessionCache {
    entries:HashMap<String,Entry>,
}
impl SessionCache {
    fn purge(&mut self,now:Instant){self.entries.retain(|_,entry|entry.expires>now);}
    pub(super) fn authenticate(&mut self,token:&str,now:Instant,touch:bool)->bool{
        self.purge(now);
        if let Some(entry)=self.entries.get_mut(token) {
            if touch {entry.last_used=Some(now);}
            true
        } else {false}
    }
    pub(super) fn issue(&mut self,now:Instant,lifetime:Duration,confirmed:bool)->String {
        self.purge(now);
        // Unconsumed cookies (e.g. credential-free health GETs) are evicted before
        // any established browser session. At a full active cache, the LRU loses
        // its token; expiry of all surviving tokens remains absolute.
        while self.entries.len()>=LIMIT {
            let victim=self.entries.iter().min_by(|(ta,a),(tb,b)|{
                (a.last_used.is_some(),a.last_used.unwrap_or(a.created),a.created,ta)
                    .cmp(&(b.last_used.is_some(),b.last_used.unwrap_or(b.created),b.created,tb))
            }).map(|(token,_)|token.clone()).expect("full bounded session cache");
            self.entries.remove(&victim);
        }
        let token=loop{let t=super::random_token();if !self.entries.contains_key(&t){break t}};
        // Explicitly authenticated password/mobile admissions are already used. A trusted ambient browser GET is provisional until its cookie is presented.
        self.entries.insert(token.clone(),Entry{expires:now+lifetime,created:now,last_used:confirmed.then_some(now)});
        token
    }
    pub(super) fn remove(&mut self,token:&str){self.entries.remove(token);}
    #[cfg(test)] pub(super) fn clear(&mut self){self.entries.clear();}
    #[cfg(test)] pub(super) fn len(&self)->usize{self.entries.len()}
    #[cfg(test)] pub(super) fn from_expirations(entries:HashMap<String,Instant>)->Self{
        let now=Instant::now();
        assert!(entries.len()<=LIMIT);
        Self{entries:entries.into_iter().map(|(token,expires)|(token,Entry{expires,created:now,last_used:None})).collect()}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_health_pressure_preserves_used_cookie_and_absolute_expiry(){
        let mut s=SessionCache::default();
        let at=Instant::now();let life=Duration::from_secs(28800);
        let kept=s.issue(at,life,false);
        assert!(s.authenticate(&kept,at,true));
        let old=s.issue(at,life,false);
        for i in 1..=160 {
            let t=s.issue(at+Duration::from_secs(i),life,false);
            assert_eq!(s.authenticate(&t,at+Duration::from_secs(i),false),true);
            assert!(s.len()<=LIMIT);
        }
        assert!(!s.authenticate(&old,at+Duration::from_secs(161),false));
        assert!(s.authenticate(&kept,at+Duration::from_secs(28799),true));
        assert!(!s.authenticate(&kept,at+life,false)); // not sliding
    }
    #[test]
    fn verified_mobile_cookie_is_protected_before_first_browser_use(){
        let mut s=SessionCache::default();let at=Instant::now();let life=Duration::from_secs(28800);
        let verified=s.issue(at,life,true);
        for i in 1..=180{s.issue(at+Duration::from_secs(i),life,false);}
        assert_eq!(s.len(),LIMIT);
        assert!(s.authenticate(&verified,at+Duration::from_secs(181),false));
    }
    #[test]
    fn full_consumed_cache_evicts_lru_not_recently_used(){
        let mut s=SessionCache::default();let at=Instant::now();let life=Duration::from_secs(28800);
        let tokens=(0..LIMIT).map(|i|{let now=at+Duration::from_millis(i as u64);
            let t=s.issue(now,life,true);assert!(s.authenticate(&t,now,true));t}).collect::<Vec<_>>();
        let refresh=at+Duration::from_secs(1);
        assert!(s.authenticate(&tokens[0],refresh,true));
        let new=s.issue(refresh,life,true);
        assert_eq!(s.len(),LIMIT);
        assert!(s.authenticate(&new,refresh,true));
        assert!(s.authenticate(&tokens[0],refresh,false));
        assert!(!s.authenticate(&tokens[1],refresh,false));
        s.remove(&new);assert!(!s.authenticate(&new,refresh,false));
    }
}
