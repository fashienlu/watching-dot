use super::*;
use base64::{Engine,engine::general_purpose::STANDARD};
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Capture{
 key:String,version:i64,state:String,app_version:Option<i64>,rgba32:Option<String>,app_label:Option<String>
}
impl Capture{
 pub(crate) fn save(&self,db:&Connection,e:&Event)->Result<()>{
  let app=e.input.app.as_deref().ok_or(Error::Invalid)?;
  if self.key.len()!=64||!self.key.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())||
    !(1..=9007199254740991).contains(&self.version)||!matches!(self.state.as_str(),"posted"|"updated"|"removed")
    ||self.app_version.is_some_and(|n|n<0) {return Err(Error::Invalid)}
  if let Some(label)=&self.app_label {
   if label.trim().is_empty()||label.chars().count()>128||label.chars().any(char::is_control){return Err(Error::Invalid)}
   db.execute("INSERT OR IGNORE INTO wd_capture_app_label VALUES(?,?)",params![e.seq,label])?;
   let same:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM wd_capture_app_label WHERE seq=? AND label=?)",params![e.seq,label],|r|r.get(0))?;
   if !same{return Err(Error::Conflict)}
  }
  if let Some(icon)=&self.rgba32{
   let ver=self.app_version.ok_or(Error::Invalid)?;
   if icon.len()!=5464{return Err(Error::Invalid)}
   let raw=STANDARD.decode(icon).map_err(|_|Error::Invalid)?;
   if raw.len()!=4096{return Err(Error::Invalid)}
   db.execute("INSERT OR IGNORE INTO wd_source_icon VALUES(?,?,?,?)",params![e.source,app,ver,raw])?;
  }
  let cached:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM wd_source_icon WHERE source=? AND app=? AND ver=?)",params![e.source,app,self.app_version],|r|r.get(0))?;
  if self.app_version.is_some()&&!cached{return Err(Error::Conflict)}
  db.execute("INSERT OR IGNORE INTO wd_capture VALUES(?,?,?,?,?,?)",params![e.seq,e.source,self.key,self.version,self.state,self.app_version])?;
  let same:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM wd_capture WHERE seq=? AND source=? AND k=? AND revision=? AND state=? AND ver IS ?)",params![e.seq,e.source,self.key,self.version,self.state,self.app_version],|r|r.get(0))?;
  if !same{return Err(Error::Conflict)}
  Ok(())
 }
}
pub(crate) fn enrich(db:&Connection,e:&Event,v:&mut serde_json::Value)->Result<()>{
 let mut stmt=db.prepare_cached("SELECT c.k,c.revision,c.state,c.ver,i.rgba,l.label FROM wd_capture c LEFT JOIN wd_source_icon i ON i.source=c.source AND i.app=? AND i.ver=c.ver LEFT JOIN wd_capture_app_label l ON l.seq=c.seq WHERE c.seq=?")?;
 let mut rows=stmt.query(params![e.input.app,e.seq])?;
 let current=if let Some(r)=rows.next()?{
  let label=r.get::<_,Option<String>>(5)?;
  v["capture"]=serde_json::json!({"key":r.get::<_,String>(0)?,"version":r.get::<_,i64>(1)?,"state":r.get::<_,String>(2)?,"appVersion":r.get::<_,Option<i64>>(3)?,"rgba32":r.get::<_,Option<Vec<u8>>>(4)?.map(|raw|STANDARD.encode(raw)),"appLabel":label});
  label
 }else{None};
 // Fill an older missing label only from a label actually captured for the
 // same app and authenticated device/direction. Never use another device.
 if let Some(app)=e.input.app.as_deref(){
  let label=match current.filter(|s| s!=app && !s.trim().is_empty()){
   Some(label)=>Some(label),
   None=>db.query_row("SELECT l.label FROM wd_capture_app_label l JOIN wd_events h ON h.seq=l.seq WHERE h.source=? AND h.target=? AND json_extract(h.payload,'$.app')=? AND l.label<>? ORDER BY h.seq DESC LIMIT 1",params![e.source,e.target,app,app],|r|r.get::<_,String>(0)).optional()?
  };
  if let Some(label)=label{
   v["appLabel"]=serde_json::json!(label);
   if v.get("capture").is_some(){v["capture"]["appLabel"]=serde_json::json!(label);}
  }
 }
 Ok(())
}
