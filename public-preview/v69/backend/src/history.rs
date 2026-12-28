use super::{App,Shared,authenticated,now,read_catalog,valid_id,owned_history_id,OWNED_SERVICE_IDS};
use axum::{Json,extract::{Query,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use rusqlite::{Connection, OpenFlags,OptionalExtension,params};
use serde::Deserialize;
use serde_json::{Value,json};
use std::{path::Path,time::Duration};
const DAY:u64=86400000;
fn db(path:&Path)->rusqlite::Result<Connection>{
    let c=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    c.busy_timeout(Duration::from_millis(1400))?;
    Ok(c)
}
fn name(s:&str)->Option<&'static str>{
    Some(match s{
        "healthy"=>"正常","waiting_login"=>"等待 Windows 登录","offline"=>"未启动 / 无法连接",
        "degraded"=>"端口可达，功能未确认","unknown"=>"检查失败","unsupported"=>"不支持","stopped"=>"手动停止",
        "action_start"=>"已启动","action_stop"=>"已停止","action_restart"=>"已重启","action_error"=>"操作未确认",_=>return None,
    })
}
#[derive(Deserialize)]
pub struct History {paged:Option<String>,id:Option<String>,kind:Option<String>,from:Option<String>,to:Option<String>,page:Option<String>,size:Option<String>}
fn date(s:Option<&str>)->Result<Option<u64>,()>{
    s.map(|v|{if !(10..=13).contains(&v.len())||!v.bytes().all(|b|b.is_ascii_digit()){Err(())}else{v.parse().map_err(|_|())}}).transpose()
}
fn bounded(x:Option<&str>,fallback:u64,max:u64)->u64{
    x.filter(|v|!v.is_empty()&&v.len()<=8&&v.bytes().all(|b|b.is_ascii_digit())).and_then(|x|x.parse::<u64>().ok()).unwrap_or(fallback).clamp(1,max)
}
fn rows(a:&App,s:History)->Result<Value,StatusCode>{
    let path=a.root.join("data/history.sqlite");
    let n=now();let start=n.saturating_sub(90*DAY);
    let conn=db(&path).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let from=date(s.from.as_deref()).map_err(|_|StatusCode::BAD_REQUEST)?;
    let to=date(s.to.as_deref()).map_err(|_|StatusCode::BAD_REQUEST)?;
    if from.zip(to).is_some_and(|(a,b)|a>b)
        ||s.id.as_deref().is_some_and(|id|!valid_id(id))||s.kind.as_deref().is_some_and(|v|name(v).is_none()){return Err(StatusCode::BAD_REQUEST)}
    if s.id.as_deref().is_some_and(|id| !owned_history_id(id)){return Err(StatusCode::BAD_REQUEST)}
    let page=bounded(s.page.as_deref(),1,100000);
    let size=bounded(s.size.as_deref(),20,100);
    let paged=s.paged.as_deref()==Some("1");
    let from=from.unwrap_or(start).max(start);
    let to=to.unwrap_or(n).min(n);
    let owned_sql=OWNED_SERVICE_IDS.iter().copied().chain(std::iter::once("webdav")).map(|id|format!("'{id}'")).collect::<Vec<_>>().join(",");
    let where_clause=format!(" WHERE at>=?1 AND at<=?2 AND id IN ({owned_sql}) AND (?3 IS NULL OR id=?3) AND (?4 IS NULL OR status=?4)");
    let total: u64= if paged{conn.query_row(&format!("SELECT count(*) FROM history{where_clause}"),
        params![from,to,s.id,s.kind],|r|r.get(0)).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?}else{0};
    let mut q=conn.prepare(&format!("SELECT at,id,status FROM history{where_clause} ORDER BY at DESC,rowid DESC LIMIT ?5 OFFSET ?6"))
        .map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let list=q.query_map(params![from,to,s.id,s.kind,if paged{size}else{1000},if paged{(page-1)*size}else{0}],|r|{
        let at:i64=r.get(0)?;let id:String=r.get(1)?;let status:String=r.get(2)?;
        Ok(json!({"at":at,"id":id,"status":status,"label":name(&status).unwrap_or(&status)}))
    }).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(if paged{json!({"total":total,"page":page,"size":size,"records":list})}else{json!(list)})
}
#[derive(Deserialize)]
pub struct Series {metric:Option<String>,minutes:Option<String>,after:Option<String>}
fn series(a:&App,s:Series)->Result<Value,StatusCode>{
    let key=s.metric.as_deref().unwrap_or("cpu");
    if !RESOURCE_FIELDS.contains(&key){return Err(StatusCode::BAD_REQUEST)}
    let minutes=match s.minutes.as_deref(){None|Some("15")=>15,Some("60")=>60,_=>return Err(StatusCode::BAD_REQUEST)};
    if s.after.as_ref().is_some_and(|x|x.len()!=13){return Err(StatusCode::BAD_REQUEST)}
    let last=date(s.after.as_deref()).map_err(|_|StatusCode::BAD_REQUEST)?.unwrap_or(0);
    let start=now().saturating_sub(minutes*60000);
    let catalog=read_catalog(&a.root).ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let mut labels=serde_json::Map::new();
    labels.insert("system:main".into(),json!("Big · 系统"));
    for svc in catalog.services{
        let obs=matches!(svc.id.as_str(),"obs-camera"|"obs-desktop");
        labels.insert(format!("{}:main",svc.id),json!(if svc.id=="obs-camera" && super::zte_native::enabled(&a.root){format!("{} · 网关",svc.name)}else if obs{format!("{} · OBS",svc.name)}else{svc.name.clone()}));
        if obs{for i in 1..=4{
            labels.insert(format!("{}:mux{i}",svc.id),json!(if i==1{format!("{} · 写盘",svc.name)}else{format!("{} · 写盘 {i}",svc.name)}));
        }}
    }
    labels.remove("webdav-c:main");labels.remove("webdav-d:main");
    labels.insert("webdav:main".into(),json!("WebDAV"));
    labels.insert("wd-shared:main".into(),json!("Watching Dot（共用后台）"));
    let path=a.root.join("data/argus-resource-history.sqlite");
    let mut points=Vec::new();
    if path.is_file(){
        let conn=db(&path).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let mut q=conn.prepare("SELECT at,series FROM resource_samples WHERE at>=?1 AND at>?2 ORDER BY at LIMIT 380").map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        let rs=q.query_map(params![start,last],|row|Ok((row.get::<_,i64>(0)?,row.get::<_,String>(1)?))).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
        for record in rs {
            let(at,raw)=record.map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
            let Ok(v)=serde_json::from_str::<Value>(&raw)else{continue};
            let mut t=serde_json::Map::new();
            for id in labels.keys(){
                let n=if id=="webdav:main"{number(&v,"webdav-c:main",key).zip(number(&v,"webdav-d:main",key)).map(|(a,b)|if matches!(key,"gpu"|"vramMiB"){a.max(b)}else{a+b})}else{number(&v,id,key)}; if let Some(n)=n{t.insert(id.clone(),json!(n));}
            }
            points.push(json!({"t":at,"v":t}));
        }
    }
    Ok(json!({"metric":key,"minutes":minutes,"start":start,"labels":labels,"points":points}))
}
async fn responder(a:Shared,h:HeaderMap,query:impl FnOnce(&App)->Result<Value,StatusCode>+Send+'static)->Response{
    if !authenticated(&a,&h).await{return StatusCode::UNAUTHORIZED.into_response();}
    match tokio::task::spawn_blocking(move||query(&a)).await{
        Ok(Ok(v))=>Json(v).into_response(),Ok(Err(s))=>s.into_response(),Err(_)=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
pub async fn history(State(a):State<Shared>,h:HeaderMap,Query(q):Query<History>)->Response{responder(a,h,move|a|rows(a,q)).await}
pub async fn history_resources(State(a):State<Shared>,h:HeaderMap,Query(q):Query<Series>)->Response{responder(a,h,move|a|series(a,q)).await}

const RESOURCE_FIELDS:[&str;8]=["cpu","memMiB","gpu","vramMiB","diskReadKiBps","diskWriteKiBps","netRxKiBps","netTxKiBps"];
const RESOURCE_PROCESSES:[&str;18]=["system:main","webdav-c:main","webdav-d:main","relay:main","obs-desktop:main","obs-desktop:mux1","obs-desktop:mux2","obs-desktop:mux3","obs-desktop:mux4","obs-camera:main","obs-camera:mux1","obs-camera:mux2","obs-camera:mux3","obs-camera:mux4","obs-notifier:main","codex-proxy:main","wd-shared:main","receiver:main"];
fn number(v:&Value,id:&str,key:&str)->Option<f64>{v[id][key].as_f64().filter(|n|n.is_finite()&&*n>=0.0)}
fn resource_snapshot(at:i64,raw:&str)->Value{
 let raw:Value=serde_json::from_str(raw).unwrap_or_default();
 let mut values=serde_json::Map::new();
 for id in RESOURCE_PROCESSES{
  let fields=RESOURCE_FIELDS.into_iter().filter_map(|key|number(&raw,id,key).map(|n|(key.into(),json!(n)))).collect::<serde_json::Map<_,_>>();
  if !fields.is_empty(){values.insert(id.into(),Value::Object(fields));}
 }
 json!({"at":at,"processes":values})
}
fn current(a:&App)->Result<Value,StatusCode>{
 if let Some((at,series))=super::native_metrics::latest(){return Ok(resource_snapshot(at,&series))}
 let path=a.root.join("data/argus-resource-history.sqlite");
 if !path.is_file(){return Ok(json!({"at":null,"processes":{}}))}
 let conn=db(&path).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
 let result=conn.query_row("SELECT at,series FROM resource_samples ORDER BY at DESC LIMIT 1",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).optional().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
 Ok(result.filter(|(t,_)|*t>=0&&now().saturating_sub(*t as u64)<=30000&&(*t as u64)<=now()+5000).map(|(at,raw)|resource_snapshot(at,&raw)).unwrap_or_else(||json!({"at":null,"processes":{}})))
}
pub async fn current_resources(State(a):State<Shared>,h:HeaderMap)->Response{
 let mut response=responder(a,h,current).await;
 response.headers_mut().insert(axum::http::header::CACHE_CONTROL,axum::http::HeaderValue::from_static("no-store"));
 response
}
#[cfg(test)]
mod resource_tests{
 use super::*;
 #[test] fn snapshot_keeps_zero_and_rejects_unregistered_fields(){
  let v=resource_snapshot(123,r#"{"codex-proxy:main":{"cpu":0,"memMiB":11.6,"netTxKiBps":0.1,"bad":"token"},"fake:main":{"cpu":42},"wd-shared:main":{"cpu":-1,"vramMiB":0}}"#);
  assert_eq!(v["processes"]["codex-proxy:main"]["cpu"],0.0);
  assert_eq!(v["processes"]["codex-proxy:main"]["netTxKiBps"],0.1);
  assert!(v["processes"]["codex-proxy:main"].get("bad").is_none());
  assert!(v["processes"].get("fake:main").is_none());
  assert!(v["processes"]["wd-shared:main"].get("cpu").is_none());
 }
}
