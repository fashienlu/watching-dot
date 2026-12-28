mod capture;
mod auto_clipboard;
use rand::{RngCore,rngs::OsRng};
use rusqlite::{Connection,OptionalExtension,TransactionBehavior,params};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::collections::{BTreeSet,HashMap};

#[derive(Debug)]
pub enum Error { Unauthorized, Forbidden, Invalid, Conflict, Stale, Full, NotFound, Storage }
impl From<rusqlite::Error> for Error { fn from(_:rusqlite::Error)->Self { Self::Storage } }
type Result<T> = std::result::Result<T,Error>;
pub const READ:i64=1;
pub const MESSAGE:i64=2;
pub const NOTICE:i64=4;
pub const FILTER:i64=8;
pub const FILE_READ:i64=16;
pub const FILE_WRITE:i64=32;
pub const ALL:i64=READ|MESSAGE|NOTICE|FILTER|FILE_READ|FILE_WRITE;
const MAX_TTL:i64=90*86400;

const CLIP_TTL:i64=600;
const CLIP_MAX_BYTES:usize=16_384;
const CLIP_MAX_SLOTS:usize=200;
pub struct Store(Connection,HashMap<(String,bool),Clipboard>);
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Clipboard { pub text:String,pub expires_at:i64 }
/// Sensitive: neither struct nor token implements Debug output.
pub struct Pairing { pub token:String, pub device:String, pub scopes:i64, pub expires_at:i64 }
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Kind { Text, Notification, Attachment }
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input { pub id:String,pub kind:Kind,pub body:String,pub app:Option<String> }
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct Event { pub seq:i64,pub source:String,pub target:String,pub at:i64,#[serde(flatten)] pub input:Input,#[serde(default,skip_serializing_if="Option::is_none")] pub attachment:Option<FileMeta> }
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy { pub rev:i64,pub hidden:BTreeSet<String> }

fn random()->Result<String> { let mut b=[0;32]; OsRng.try_fill_bytes(&mut b).map_err(|_|Error::Storage)?; Ok(hex::encode(b)) }
fn hash(token:&str)->Vec<u8> { Sha256::digest(token.as_bytes()).to_vec() }
fn valid_id(value:&str)->bool { (1..=80).contains(&value.len()) && value.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-' || b==b'_' || b==b'.') }
fn device(id:&str)->bool { valid_id(id) && id!="big" }
fn token_shape(token:&str)->bool { token.len()==64 && token.bytes().all(|b|b.is_ascii_hexdigit()) }
fn encode<T:Serialize>(x:&T)->Result<String> { serde_json::to_string(x).map_err(|_|Error::Invalid) }
fn decode<T:serde::de::DeserializeOwned>(x:&str)->Result<T> { serde_json::from_str(x).map_err(|_|Error::Storage) }

impl Store {
    pub fn new(mut cx:Connection)->Result<Self> {
        cx.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;
          CREATE TABLE IF NOT EXISTS wd_devices(id TEXT PRIMARY KEY,digest BLOB NOT NULL UNIQUE,scopes INTEGER NOT NULL,expires INTEGER NOT NULL,revoked INTEGER NOT NULL DEFAULT 0);
          CREATE TABLE IF NOT EXISTS wd_parallel_installations(id TEXT PRIMARY KEY,digest TEXT NOT NULL UNIQUE);
          CREATE TABLE IF NOT EXISTS wd_invites(digest BLOB PRIMARY KEY,device TEXT NOT NULL,scopes INTEGER NOT NULL,expires INTEGER NOT NULL,ttl INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS wd_policy(singleton INTEGER PRIMARY KEY CHECK(singleton=1),rev INTEGER NOT NULL, hidden TEXT NOT NULL);
          INSERT OR IGNORE INTO wd_policy VALUES(1,0,'[]');
          CREATE TABLE IF NOT EXISTS wd_events(seq INTEGER PRIMARY KEY AUTOINCREMENT,source TEXT NOT NULL,target TEXT NOT NULL,id TEXT NOT NULL,at INTEGER NOT NULL,payload TEXT NOT NULL,UNIQUE(source,id));
          CREATE TABLE IF NOT EXISTS wd_source_icon(source TEXT,app TEXT,ver INTEGER,rgba BLOB NOT NULL CHECK(length(rgba)=4096),PRIMARY KEY(source,app,ver));
          CREATE TABLE IF NOT EXISTS wd_capture(seq INTEGER PRIMARY KEY REFERENCES wd_events(seq) ON DELETE CASCADE,source TEXT NOT NULL,k TEXT NOT NULL,revision INTEGER NOT NULL,state TEXT NOT NULL,ver INTEGER,UNIQUE(source,k,revision));
          CREATE TABLE IF NOT EXISTS wd_capture_app_label(seq INTEGER PRIMARY KEY REFERENCES wd_events(seq) ON DELETE CASCADE,label TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS wd_notice_meta(seq INTEGER PRIMARY KEY REFERENCES wd_events(seq) ON DELETE CASCADE,title TEXT NOT NULL,published INTEGER NOT NULL,category TEXT NOT NULL);
          CREATE INDEX IF NOT EXISTS wd_event_target_seq ON wd_events(target,seq);
          CREATE INDEX IF NOT EXISTS wd_event_source_seq ON wd_events(source,seq);
          ")?;
        Self::migrate_files(&mut cx)?;
        Ok(Self(cx,HashMap::new()))
    }
    fn migrate_files(cx:&mut Connection)->Result<()> {
        const COLUMNS:&str="seq INTEGER PRIMARY KEY REFERENCES wd_events(seq) ON DELETE CASCADE,file_id TEXT NOT NULL UNIQUE,name TEXT NOT NULL,size INTEGER NOT NULL CHECK(size BETWEEN 1 AND {max}),sha256 TEXT NOT NULL,bytes BLOB NOT NULL CHECK(length(bytes)=size)";
        let tx=cx.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let stored:Option<String>=tx.query_row("SELECT sql FROM sqlite_schema WHERE type='table' AND name='wd_files'",[],|r|r.get(0)).optional()?;
        let columns=COLUMNS.replace("{max}",&MAX_FILE.to_string());
        // SQLite can't widen a CHECK in place. Copy only the attachment table;
        // preserve row IDs, receipts, payloads, and event foreign keys atomically.
        match stored.as_deref() {
            None=>tx.execute_batch(&format!("CREATE TABLE wd_files({columns});"))?,
            Some(sql) if sql.contains("CHECK(size BETWEEN 1 AND 2097152)")=>{
                tx.execute_batch(&format!("CREATE TABLE wd_files_v8({columns});
                    INSERT INTO wd_files_v8(seq,file_id,name,size,sha256,bytes)
                    SELECT seq,file_id,name,size,sha256,bytes FROM wd_files;
                    DROP TABLE wd_files;
                    ALTER TABLE wd_files_v8 RENAME TO wd_files;"))?;
            }
            Some(sql) if sql.contains(&format!("CHECK(size BETWEEN 1 AND {MAX_FILE})"))=>(),
            Some(_)=>return Err(Error::Storage),
        }
        tx.commit()?;
        Ok(())
    }
    /// Authenticated per-direction single-slot exchange; intentionally never stored in SQLite.
    pub fn clipboard(&mut self, token:Option<&str>, peer:Option<&str>, text:Option<String>, now:i64)->Result<Option<Clipboard>>{
        let sending=text.is_some();
        let id=match (token,peer) {
            (Some(t),None)=>Self::who(&self.0,t,if sending{MESSAGE}else{READ},now)?,
            (None,Some(id))=>{
                if !device(id) {return Err(Error::Invalid)}
                let required=if sending{READ}else{MESSAGE};
                if self.0.query_row("SELECT 1 FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & ?3)=?3",params![id,now,required],|r|r.get::<_,i64>(0)).optional()?.is_none(){return Err(Error::Forbidden)}
                id.to_owned()
            },
            _=>return Err(Error::Invalid)
        };
        self.1.retain(|_,v|v.expires_at>now);
        let key=(id, token.is_none()==sending); // true: Big to the phone; false: phone to Big.
        if let Some(text)=text{
            if text.is_empty() || text.len()>CLIP_MAX_BYTES || text.contains('\0'){return Err(Error::Invalid)}
            if self.1.len()>=CLIP_MAX_SLOTS && !self.1.contains_key(&key){return Err(Error::Full)}
            self.1.insert(key,Clipboard{text,expires_at:now.saturating_add(CLIP_TTL)});
            // Sending never echoes the clipboard payload.
            Ok(None)
        }else{
            Ok(self.1.get(&key).cloned())
        }
    }
    /// Verified Big administrator only. Caller parses the public wire scope names.
    pub fn invite(&mut self,id:&str,scopes:i64,ttl:i64,now:i64)->Result<String> {
        if !device(id) || scopes<=0 || scopes & !ALL !=0 || !(1..=MAX_TTL).contains(&ttl) { return Err(Error::Invalid) }
        let key=random()?;
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM wd_invites WHERE device=?1 OR expires<=?2",params![id,now])?;
        tx.execute("INSERT INTO wd_invites VALUES(?1,?2,?3,?4,?5)",params![hash(&key),id,scopes,now.saturating_add(300),ttl])?;
        tx.commit()?;
        Ok(key)
    }
    pub fn pair(&mut self,invite:&str,now:i64)->Result<Pairing> {
        if !token_shape(invite) {return Err(Error::Unauthorized)}
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row:Option<(String,i64,i64)>=tx.query_row("DELETE FROM wd_invites WHERE digest=?1 AND expires>?2 RETURNING device,scopes,ttl",params![hash(invite),now],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let Some((id,scopes,ttl))=row else {return Err(Error::Unauthorized)};
        let bearer=random()?;
        let expires_at=now.saturating_add(ttl);
        tx.execute("INSERT INTO wd_devices(id,digest,scopes,expires) VALUES(?1,?2,?3,?4)
                    ON CONFLICT(id) DO UPDATE SET digest=excluded.digest,scopes=excluded.scopes,expires=excluded.expires,revoked=0",params![id,hash(&bearer),scopes,expires_at])?;
        tx.commit()?;
        Ok(Pairing { token:bearer, device:id, scopes, expires_at })
    }
    /// Verified Big administrator only. Invalidate pending invitations as well.
    pub fn revoke(&mut self,id:&str)->Result<()> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE wd_devices SET revoked=1 WHERE id=?1",[id])?;
        tx.execute("DELETE FROM wd_invites WHERE device=?1",[id])?;
        tx.commit()?;
        self.1.retain(|(peer,_),_|peer!=id);
        Ok(())
    }
    /// Verified Big administrator only. Never project token or invitation digests.
    pub fn devices(&self,now:i64)->Result<Vec<(String,&'static str,i64)>> {
        let mut q=self.0.prepare(
            "SELECT ids.id,
              CASE WHEN d.revoked=0 AND d.expires>?1 THEN 0
                   WHEN i.expires>?1 THEN 1 WHEN d.revoked=1 THEN 2 ELSE 3 END AS state,
              CASE WHEN d.revoked=0 AND d.expires>?1 THEN d.expires
                   WHEN i.expires>?1 THEN i.expires ELSE d.expires END AS ends
             FROM (SELECT id FROM wd_devices UNION SELECT device FROM wd_invites WHERE expires>?1) ids
             LEFT JOIN wd_devices d ON ids.id=d.id
             LEFT JOIN (SELECT device,MAX(expires) AS expires FROM wd_invites WHERE expires>?1 GROUP BY device) i ON i.device=ids.id
             ORDER BY state, ends DESC, ids.id LIMIT 100"
        )?;
        let rows=q.query_map([now],|r| {
            let state=match r.get::<_,i64>(1)?{0=>"paired",1=>"pending",2=>"revoked",_=>"expired"};
            Ok((r.get(0)?,state,r.get(2)?))
        })?;
        rows.collect::<std::result::Result<Vec<_>,_>>().map_err(Error::from)
    }
    /// Caller must authenticate the WD account before issuing a device session.
    pub fn login_device(&mut self,id:&str,now:i64)->Result<Pairing>{
        self.login_installation(id,None,now)
    }
    pub fn login_installation(&mut self,id:&str,parallel:Option<&str>,now:i64)->Result<Pairing>{
        if !device(id){return Err(Error::Invalid)}
        let token=random()?;
        let until=now.saturating_add(MAX_TTL);
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.query_row("SELECT revoked FROM wd_devices WHERE id=?1",[id],|r|r.get::<_,i64>(0)).optional()?.is_some_and(|v|v!=0){
            return Err(Error::Forbidden)
        }
        match (parallel,Self::parallel_installation(&tx,id)?) {
            (None,Some(_)) => return Err(Error::Forbidden),
            (Some(wanted),Some(prior)) if wanted!=prior => return Err(Error::Forbidden),
            (Some(wanted),None) => {
                if tx.query_row("SELECT 1 FROM wd_parallel_installations WHERE digest=?1",[wanted],|r|r.get::<_,i64>(0)).optional()?.is_some()
                    || tx.query_row("SELECT 1 FROM wd_devices WHERE id=?1",[id],|r|r.get::<_,i64>(0)).optional()?.is_some()
                    || tx.query_row("SELECT 1 FROM wd_invites WHERE device=?1 LIMIT 1",[id],|r|r.get::<_,i64>(0)).optional()?.is_some(){
                    return Err(Error::Conflict)
                }
                tx.execute("INSERT INTO wd_parallel_installations(id,digest) VALUES(?1,?2)",params![id,wanted])?;
            }
            _=>{}
        }
        tx.execute("INSERT INTO wd_devices(id,digest,scopes,expires) VALUES(?1,?2,?3,?4)
          ON CONFLICT(id) DO UPDATE SET digest=excluded.digest,scopes=excluded.scopes,expires=excluded.expires",
          params![id,hash(&token),ALL,until])?;
        tx.commit()?;
        Ok(Pairing{token,device:id.into(),scopes:ALL,expires_at:until})
    }
    fn parallel_installation(cx:&Connection,id:&str)->Result<Option<String>> {
        Ok(cx.query_row("SELECT digest FROM wd_parallel_installations WHERE id=?1",[id],|r|r.get(0)).optional()?)
    }
    fn who(cx:&Connection,token:&str,scope:i64,now:i64)->Result<String> {
        if !token_shape(token) {return Err(Error::Unauthorized)}
        let (id,scopes):(String,i64)=cx.query_row("SELECT id,scopes FROM wd_devices WHERE digest=?1 AND revoked=0 AND expires>?2",params![hash(token),now],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(Error::Unauthorized)?;
        if scopes&scope!=scope { return Err(Error::Forbidden) }
        Ok(id)
    }
    fn store(cx:&Connection,source:&str,target:&str,input:&Input,now:i64)->Result<Event> {
        let payload=encode(input)?;
        if !valid_id(&input.id) || input.body.len()>16384 || (input.kind==Kind::Text && (input.body.trim().is_empty()||input.app.is_some())) ||
            (input.kind==Kind::Notification && !input.app.as_deref().is_some_and(valid_id)) {return Err(Error::Invalid)}
        let prior:Option<(i64,String,i64,String)>=cx.query_row("SELECT seq,target,at,payload FROM wd_events WHERE source=?1 AND id=?2",params![source,input.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        let (seq,at)=if let Some((seq,t,at,p))=prior {
            if t!=target || p!=payload {return Err(Error::Conflict)}
            (seq,at)
        } else {
            // Refuse without acknowledging receipt so the client preserves its outbox. No silent eviction.
            let count:i64=cx.query_row("SELECT COUNT(*) FROM (SELECT seq FROM wd_events LIMIT 50000)",[],|r|r.get(0))?;
            if count>=50000{return Err(Error::Full)}
            cx.execute("INSERT INTO wd_events(source,target,id,at,payload) VALUES(?1,?2,?3,?4,?5)",params![source,target,input.id,now,payload])?;
            (cx.last_insert_rowid(),now)
        };
        Ok(Event{seq,source:source.into(),target:target.into(),at,input: input.clone(),attachment:None})
    }
    pub fn post_device(&mut self,token:&str,input:&Input,now:i64)->Result<Event> {
        self.post_with_meta(token,input,now,None,None)
    }
    fn post_with_meta(&mut self,token:&str,input:&Input,now:i64,meta:Option<(String,i64,String)>,capture:Option<capture::Capture>)->Result<Event> {
        if let Some((title,at,category))=&meta{
            if input.kind!=Kind::Notification || title.chars().count()>1024 || !(1..=8640000000000).contains(at)
                || category.chars().count()>128 || category.chars().any(char::is_control){return Err(Error::Invalid)}
        }
        if input.kind==Kind::Attachment {return Err(Error::Invalid)}
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id=Self::who(&tx,token,if input.kind==Kind::Text {MESSAGE} else {NOTICE},now)?;
        let e=Self::store(&tx,&id,"big",input,now)?;
        if let Some(c)=capture{if meta.is_none(){return Err(Error::Invalid)} c.save(&tx,&e)?;}
        if let Some((title,published,category))=meta{
            tx.execute("INSERT OR IGNORE INTO wd_notice_meta VALUES(?1,?2,?3,?4)",params![e.seq,title,published,category])?;
            let same:bool=tx.query_row("SELECT title=?2 AND published=?3 AND category=?4 FROM wd_notice_meta WHERE seq=?1",params![e.seq,title,published,category],|r|r.get(0))?;
            if !same{return Err(Error::Conflict)}
        }
        tx.commit()?;
        Ok(e)
    }
    /// Verified Big administrator only. Never impersonate notifications.
    pub fn post_big(&mut self,target:&str,input:&Input,now:i64)->Result<Event> {
        if input.kind!=Kind::Text || !device(target) {return Err(Error::Invalid)}
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A revoked device can replay neither old nor newly queued items until explicitly paired again.
        if tx.query_row("SELECT 1 FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & 1)=1",params![target,now],|r|r.get::<_,i64>(0)).optional()?.is_none(){return Err(Error::Invalid)}
        let e=Self::store(&tx,"big",target,input,now)?;
        tx.commit()?;
        Ok(e)
    }
    fn page(cx:&Connection,peer:&str,after:i64,limit:u16)->Result<Vec<Event>> {
        if after<0 || !(1..=100).contains(&limit) {return Err(Error::Invalid)}
        let mut statement=cx.prepare("SELECT seq,source,target,at,payload FROM wd_events WHERE (source=?1 OR target=?1) AND seq>?2 ORDER BY seq LIMIT ?3")?;
        let rows=statement.query_map(params![peer,after,limit],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get::<_,String>(4)?)))?;
        rows.map(|row|{let (seq,source,target,at,payload)=row?;let input:Input=decode(&payload)?; let attachment=if input.kind==Kind::Attachment {Some(Self::read_meta(cx,seq)?.ok_or(Error::Storage)?)} else {None}; Ok(Event{seq,source,target,at,input,attachment})}).collect()
    }
    /// Authorized history cursor. Fetch one extra row to detect older data,
    /// never materialize all events. The forward device API stays unchanged.
    fn older_page(&self,token:Option<&str>,now:i64,before:i64,limit:u16,notices:Option<bool>)->Result<(Vec<Event>,bool)> {
        if before<0 || !(1..=100).contains(&limit){return Err(Error::Invalid)}
        let cx=&self.0;
        let peer=match token { Some(t)=>Self::who(cx,t,READ,now)?,None=>"big".to_owned() };
        let mut stmt=cx.prepare("SELECT seq,source,target,at,payload FROM wd_events
            WHERE (source=?4 OR target=?4) AND seq < ?1
            AND (?2 IS NULL OR (json_extract(payload,'$.kind')='notification')=?2)
            ORDER BY seq DESC LIMIT ?3")?;
        let ceiling=if before==0 {i64::MAX} else {before};
        let rows=stmt.query_map(params![ceiling,notices,limit+1,peer],|r|
            Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get::<_,String>(4)?)))?;
        let mut events=Vec::with_capacity(limit as usize);
        let mut more=false;
        for row in rows {
            let (seq,source,target,at,payload)=row?;
            if events.len()==limit as usize {more=true;break}
            let input:Input=decode(&payload)?;
            let attachment=if input.kind==Kind::Attachment {Some(Self::read_meta(cx,seq)?.ok_or(Error::Storage)?)} else {None};
            events.push(Event{seq,source,target,at,input,attachment});
        }
        events.reverse();
        Ok((events,more))
    }
    pub fn read_device(&mut self,token:&str,after:i64,limit:u16,now:i64)->Result<Vec<Event>> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let id=Self::who(&tx,token,READ,now)?;
        let e=Self::page(&tx,&id,after,limit)?;
        tx.commit()?;
        Ok(e)
    }
    /// Verified Big administrator only.
    pub fn read_big(&self,after:i64,limit:u16)->Result<Vec<Event>> {Self::page(&self.0,"big",after,limit)}
    fn policy_of(cx:&Connection)->Result<Policy> {
        let (rev,hidden):(i64,String)=cx.query_row("SELECT rev,hidden FROM wd_policy WHERE singleton=1",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
        Ok(Policy{rev,hidden:decode(&hidden)?})
    }
    pub fn policy_big(&self)->Result<Policy> {Self::policy_of(&self.0)}
    pub fn policy_device(&mut self,token:&str,now:i64)->Result<Policy> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Deferred)?;
        Self::who(&tx,token,READ,now)?;
        let p=Self::policy_of(&tx)?;
        tx.commit()?;
        Ok(p)
    }
    fn write_policy(cx:&Connection,expected:i64,hidden:BTreeSet<String>)->Result<Policy> {
        if expected<0 || expected==i64::MAX || hidden.len()>512 || !hidden.iter().all(|app|valid_id(app)) {return Err(Error::Invalid)}
        if cx.execute("UPDATE wd_policy SET rev=rev+1,hidden=?1 WHERE singleton=1 AND rev=?2",params![encode(&hidden)?,expected])?!=1 {return Err(Error::Stale)}
        Ok(Policy{rev:expected+1,hidden})
    }
    pub fn update_big(&mut self,rev:i64,hidden:BTreeSet<String>)->Result<Policy> {
        Self::write_policy(&self.0,rev,hidden)
    }
    pub fn update_device(&mut self,token:&str,rev:i64,hidden:BTreeSet<String>,now:i64)->Result<Policy> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::who(&tx,token,FILTER,now)?;
        let p=Self::write_policy(&tx,rev,hidden)?;
        tx.commit()?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn store()->Store {Store::new(Connection::open_in_memory().unwrap()).unwrap()}
    fn text(id:&str,body:&str)->Input {Input{id:id.into(),kind:Kind::Text,body:body.into(),app:None}}
    fn enroll(s:&mut Store,id:&str,scopes:i64)->String {
        let code=s.invite(id,scopes,600,10).unwrap();
        s.pair(&code,11).unwrap().token
    }
    #[test]
    fn pairing_single_use_scope_expiry_revocation() {
        let mut s=store();
        let code=s.invite("flip",READ,50,10).unwrap();
        let token=s.pair(&code,11).unwrap().token;
        assert!(matches!(s.pair(&code,12),Err(Error::Unauthorized)));
        assert!(matches!(s.post_device(&token,&text("x","hello"),12),Err(Error::Forbidden)));
        assert!(matches!(s.read_device(&token,0,5,61),Err(Error::Unauthorized)));
        assert_eq!(s.read_device(&token,0,5,60).unwrap().len(),0);
        let pending=s.invite("flip",ALL,80,20).unwrap();
        s.revoke("flip").unwrap();
        assert!(matches!(s.pair(&pending,22),Err(Error::Unauthorized)));
        assert!(matches!(s.read_device(&token,0,5,22),Err(Error::Unauthorized)));
        let expired=s.invite("flip",ALL,50,100).unwrap();
        assert!(matches!(s.pair(&expired,400),Err(Error::Unauthorized)));
    }
    #[test]
    fn outbox_retries_cursor_and_device_isolation() {
        let mut s=store();
        let flip=enroll(&mut s,"flip",ALL);
        let tv=enroll(&mut s,"tv",ALL);
        let one=s.post_device(&flip,&text("one","hello"),20).unwrap();
        assert_eq!(s.post_device(&flip,&text("one","hello"),90).unwrap(),one);
        assert!(matches!(s.post_device(&flip,&text("one","changed"),25),Err(Error::Conflict)));
        let two=s.post_big("tv",&text("two","tv only"),20).unwrap();
        let three=s.post_big("flip",&text("three","flip only"),19).unwrap();
        assert_eq!(s.read_device(&flip,one.seq,1,30).unwrap(),[three.clone()]);
        assert_eq!(s.read_device(&tv,0,100,30).unwrap(),[two.clone()]);
        assert_eq!(s.read_big(0,100).unwrap(),[one,two,three]);
    }
    #[test]
    fn hiding_does_not_prevent_ingestion_and_stale_edits_fail() {
        let mut s=store();
        let flip=enroll(&mut s,"flip",ALL);
        let hidden=BTreeSet::from(["fixture.app".into()]);
        let p=s.update_device(&flip,0,hidden.clone(),20).unwrap();
        assert_eq!(p.rev,1);
        assert_eq!(s.policy_big().unwrap(),p);
        assert!(matches!(s.update_big(0,BTreeSet::new()),Err(Error::Stale)));
        let notice=Input{id:"notice".into(),kind:Kind::Notification,body:"example".into(),app:Some("fixture.app".into())};
        let event=s.post_device(&flip,&notice,21).unwrap();
        assert_eq!(s.read_big(0,100).unwrap(),[event]);
        assert_eq!(s.update_big(1,BTreeSet::new()).unwrap(),s.policy_device(&flip,22).unwrap());
    }
    #[test]
    fn rejects_impersonation_unknown_fields_and_bad_cursors() {
        let mut s=store();
        let token=enroll(&mut s,"flip",READ|MESSAGE);
        let n=Input{id:"notice".into(),kind:Kind::Notification,body:"example".into(),app:Some("fixture.app".into())};
        assert!(matches!(s.post_big("flip",&n,20),Err(Error::Invalid)));
        assert!(matches!(s.post_device(&token,&n,20),Err(Error::Forbidden)));
        assert!(matches!(s.read_device(&token,-1,100,20),Err(Error::Invalid)));
        assert!(serde_json::from_str::<Input>(r#"{"id":"x","kind":"text","body":"x","source":"big"}"#).is_err());
    }
}



#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileInput { pub id:String,pub name:String,pub size:u32,pub sha256:String }

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct FileMeta { pub file_id:String,pub name:String,pub size:u32,pub sha256:String }

pub const MAX_FILE:usize=8*1024*1024;
const MAX_FILE_POOL:i64=64*1024*1024;
const MAX_FILE_COUNT:i64=512;

fn valid_name(name:&str)->bool {
    // Portable leaf label only. This is never a filesystem path or HTTP header value.
    let upper=name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserved=matches!(upper.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$") ||
        (upper.len()==4 && (upper.starts_with("COM")||upper.starts_with("LPT")) && upper.as_bytes()[3].is_ascii_digit());
    (1..=180).contains(&name.len()) && name==name.trim() && !name.starts_with('.') && !name.ends_with('.') &&
        !reserved && name.chars().all(|ch| !ch.is_control() &&
            !matches!(ch,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

impl Store {
    fn read_meta(cx:&Connection,seq:i64)->Result<Option<FileMeta>> {
        Ok(cx.query_row("SELECT file_id,name,size,sha256 FROM wd_files WHERE seq=?1",[seq],|r|
            Ok(FileMeta {file_id:r.get(0)?,name:r.get(1)?,size:r.get(2)?,sha256:r.get(3)?})).optional()?)
    }

    fn store_file(cx:&Connection,source:&str,target:&str,file:&FileInput,bytes:&[u8],now:i64)->Result<Event> {
        if !valid_id(&file.id) || !valid_name(&file.name) || bytes.is_empty() || bytes.len()>MAX_FILE ||
            bytes.len()!=file.size as usize || file.sha256.len()!=64 || file.sha256!=hex::encode(Sha256::digest(bytes)) { return Err(Error::Invalid) }
        let input=Input{id:file.id.clone(),kind:Kind::Attachment,body:String::new(),app:None};
        let mut event=Self::store(cx,source,target,&input,now)?;
        if let Some(existing)=Self::read_meta(cx,event.seq)? {
            if existing.name!=file.name || existing.size!=file.size || existing.sha256!=file.sha256 {return Err(Error::Conflict)}
            event.attachment=Some(existing);
            return Ok(event);
        }
        let (count,total):(i64,i64)=cx.query_row("SELECT count(*),coalesce(sum(size),0) FROM wd_files",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if count>=MAX_FILE_COUNT || total+i64::from(file.size)>MAX_FILE_POOL {return Err(Error::Full)}
        let meta=FileMeta{file_id:random()?,name:file.name.clone(),size:file.size,sha256:file.sha256.clone()};
        cx.execute("INSERT INTO wd_files(seq,file_id,name,size,sha256,bytes) VALUES(?1,?2,?3,?4,?5,?6)",
            params![event.seq,meta.file_id,meta.name,meta.size,meta.sha256,bytes])?;
        event.attachment=Some(meta);
        Ok(event)
    }

    pub fn file_device(&mut self,token:&str,file:&FileInput,bytes:&[u8],now:i64)->Result<Event> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id=Self::who(&tx,token,FILE_WRITE,now)?;
        let event=Self::store_file(&tx,&id,"big",file,bytes,now)?;
        tx.commit()?;
        Ok(event)
    }

    /// Verified Big administrator only.
    pub fn file_big(&mut self,target:&str,file:&FileInput,bytes:&[u8],now:i64)->Result<Event> {
        if !device(target) {return Err(Error::Invalid)}
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.query_row("SELECT 1 FROM wd_devices WHERE id=?1 AND revoked=0 AND expires>?2 AND (scopes & ?3)=?3",
            params![target,now,READ|FILE_READ],|r|r.get::<_,i64>(0)).optional()?.is_none() {return Err(Error::Invalid)}
        let event=Self::store_file(&tx,"big",target,file,bytes,now)?;
        tx.commit()?;
        Ok(event)
    }

    fn download(cx:&Connection,peer:&str,file_id:&str)->Result<(FileMeta,Vec<u8>)> {
        if !token_shape(file_id) {return Err(Error::Invalid)}
        let (meta,bytes)=cx.query_row("SELECT f.file_id,f.name,f.size,f.sha256,f.bytes FROM wd_files f
            JOIN wd_events e ON f.seq=e.seq WHERE f.file_id=?1 AND (e.source=?2 OR e.target=?2)
            AND f.size BETWEEN 1 AND ?3 AND length(f.bytes)=f.size",
            params![file_id,peer,MAX_FILE as i64],|r|Ok((FileMeta{file_id:r.get(0)?,name:r.get(1)?,size:r.get(2)?,sha256:r.get(3)?},r.get::<_,Vec<u8>>(4)?))).optional()?.ok_or(Error::NotFound)?;
        if hex::encode(Sha256::digest(&bytes))!=meta.sha256 {return Err(Error::Storage)}
        Ok((meta,bytes))
    }

    pub fn download_device(&mut self,token:&str,file_id:&str,now:i64)->Result<(FileMeta,Vec<u8>)> {
        let tx=self.0.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let id=Self::who(&tx,token,FILE_READ,now)?;
        let item=Self::download(&tx,&id,file_id)?;
        tx.commit()?;
        Ok(item)
    }

    /// Verified Big administrator only.
    pub fn download_big(&self,file_id:&str)->Result<(FileMeta,Vec<u8>)> {
        Self::download(&self.0,"big",file_id)
    }
}


#[cfg(test)]
mod file_tests {
    use super::*;
    fn fresh()->Store {Store::new(Connection::open_in_memory().unwrap()).unwrap()}
    fn enroll(s:&mut Store,id:&str,scopes:i64)->String {
        let code=s.invite(id,scopes,600,10).unwrap();
        s.pair(&code,11).unwrap().token
    }
    fn input(id:&str,name:&str,body:&[u8])->FileInput {
        FileInput{id:id.into(),name:name.into(),size:body.len() as u32,sha256:hex::encode(Sha256::digest(body))}
    }
    #[test]
    fn widens_legacy_attachment_schema_without_changing_history() {
        let mut s=fresh();
        s.0.execute_batch("DROP TABLE wd_files;
          CREATE TABLE wd_files(seq INTEGER PRIMARY KEY REFERENCES wd_events(seq) ON DELETE CASCADE,file_id TEXT NOT NULL UNIQUE,name TEXT NOT NULL,size INTEGER NOT NULL CHECK(size BETWEEN 1 AND 2097152),sha256 TEXT NOT NULL,bytes BLOB NOT NULL CHECK(length(bytes)=size));").unwrap();
        let phone=enroll(&mut s,"phone",ALL);
        s.post_device(&phone,&Input{id:"text".into(),kind:Kind::Text,body:"fixture".into(),app:None},19).unwrap();
        let old=s.file_device(&phone,&input("legacy","legacy.bin",b"old bytes"),b"old bytes",20).unwrap();
        let old_id=old.attachment.as_ref().unwrap().file_id.clone();
        let history=s.read_big(0,10).unwrap();
        let mut s=Store::new(s.0).unwrap();
        assert_eq!(s.read_big(0,10).unwrap(),history);
        assert_eq!(s.download_big(&old_id).unwrap().1,b"old bytes");
        assert_eq!(s.file_device(&phone,&input("legacy","legacy.bin",b"old bytes"),b"old bytes",21).unwrap(),old);
        let large=vec![42;8*1024*1024];
        let new=s.file_device(&phone,&input("large","large.bin",&large),&large,22).unwrap();
        assert!(new.seq>old.seq);
        let new_id=new.attachment.unwrap().file_id;
        let s=Store::new(s.0).unwrap(); // repeated startup is idempotent
        assert_eq!(s.download_big(&new_id).unwrap().1,large);
        s.0.execute("DELETE FROM wd_events WHERE seq=?1",[old.seq]).unwrap();
        let count:i64=s.0.query_row("SELECT count(*) FROM wd_files WHERE seq=?1",[old.seq],|r|r.get(0)).unwrap();
        assert_eq!(count,0); // retention's event deletion still cascades
    }
    #[test]
    fn two_way_transfer_is_participant_only() {
        let mut s=fresh();
        let phone=enroll(&mut s,"phone",READ|FILE_READ|FILE_WRITE);
        let other=enroll(&mut s,"other",READ|FILE_READ|FILE_WRITE);
        let no_files=enroll(&mut s,"no-files",READ|MESSAGE);
        let bytes=b"synthetic payload";
        let f=input("up","example.unknown",bytes);
        assert!(matches!(s.file_device(&no_files,&f,bytes,20),Err(Error::Forbidden)));
        let event=s.file_device(&phone,&f,bytes,20).unwrap();
        let id=&event.attachment.clone().unwrap().file_id;
        assert!(matches!(s.download_device(&other,id,21),Err(Error::NotFound)));
        assert!(matches!(s.download_device(&no_files,id,21),Err(Error::Forbidden)));
        assert_eq!(s.download_big(id).unwrap().1,bytes);
        assert_eq!(s.read_big(0,10).unwrap(),[event]);
        let f=input("down","合成文件.unknown",bytes);
        assert!(matches!(s.file_big("no-files",&f,bytes,22),Err(Error::Invalid)));
        let e=s.file_big("phone",&f,bytes,22).unwrap();
        let id=&e.attachment.clone().unwrap().file_id;
        assert_eq!(s.download_device(&phone,id,23).unwrap().1,bytes);
        assert!(matches!(s.download_device(&other,id,23),Err(Error::NotFound)));
        s.revoke("phone").unwrap();
        assert!(matches!(s.download_device(&phone,id,24),Err(Error::Unauthorized)));
    }
    #[test]
    fn bad_payload_and_failed_insert_never_emit_an_event() {
        let mut s=fresh();
        let phone=enroll(&mut s,"phone",ALL);
        let bytes=b"validated bytes";
        let f=input("up","valid.bin",bytes);
        for name in ["../escape","C:\\escape","../../x","https://example.com/x","a\r\nSet-Cookie","CON.txt","file\u{202e}exe"] {
            let bad=input("up",name,bytes);
            assert!(matches!(s.file_device(&phone,&bad,bytes,20),Err(Error::Invalid)));
        }
        assert!(matches!(s.file_device(&phone,&f,b"wrong",20),Err(Error::Invalid)));
        assert!(matches!(s.file_device(&phone,&f,b"XXXXXXXXXXXXXXX",20),Err(Error::Invalid)));
        let oversize=vec![0;MAX_FILE+1];
        assert!(matches!(s.file_device(&phone,&input("large","a.bin",&oversize),&oversize,20),Err(Error::Invalid)));
        s.0.execute_batch("CREATE TRIGGER fail_file BEFORE INSERT ON wd_files BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        assert!(matches!(s.file_device(&phone,&f,bytes,20),Err(Error::Storage)));
        assert!(s.read_big(0,10).unwrap().is_empty());
    }
    #[test]
    fn retry_keeps_original_receipt_and_download_detects_corruption() {
        let mut s=fresh();
        let phone=enroll(&mut s,"phone",ALL);
        let bytes=b"validated";
        let f=input("up","valid.bin",bytes);
        let event=s.file_device(&phone,&f,bytes,20).unwrap();
        assert_eq!(s.file_device(&phone,&f,bytes,25).unwrap(),event);
        assert!(matches!(s.file_device(&phone,&input("up","new.bin",bytes),bytes,25),Err(Error::Conflict)));
        let t=Input{id:"up".into(),kind:Kind::Text,body:"text".into(),app:None};
        assert!(matches!(s.post_device(&phone,&t,25),Err(Error::Conflict)));
        let forgery=Input{id:"fake".into(),kind:Kind::Attachment,body:"".into(),app:None};
        assert!(matches!(s.post_device(&phone,&forgery,25),Err(Error::Invalid)));
        let id=&event.attachment.unwrap().file_id;
        s.0.execute("UPDATE wd_files SET bytes=?1",&[b"CORRUPTED".as_slice()]).unwrap();
        assert!(matches!(s.download_big(id),Err(Error::Storage)));
        assert_eq!(s.read_big(0,10).unwrap().len(),1);
    }
}

pub mod routes;
