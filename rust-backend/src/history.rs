use super::{App,Shared,Catalog,authenticated,now,read_json,valid_id,validate};
use axum::{Json,extract::{Query,State},http::{HeaderMap,StatusCode},response::{IntoResponse,Response}};
use rusqlite::{Connection, OpenFlags,params};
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
    let page=bounded(s.page.as_deref(),1,100000);
    let size=bounded(s.size.as_deref(),20,100);
    let paged=s.paged.as_deref()==Some("1");
    let from=from.unwrap_or(start).max(start);
    let to=to.unwrap_or(n).min(n);
    let where_clause=" WHERE at>=?1 AND at<=?2 AND (?3 IS NULL OR id=?3) AND (?4 IS NULL OR status=?4)";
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
    if !matches!(key,"cpu"|"memMiB"|"gpu"){return Err(StatusCode::BAD_REQUEST)}
    let minutes=match s.minutes.as_deref(){None|Some("15")=>15,Some("60")=>60,_=>return Err(StatusCode::BAD_REQUEST)};
    if s.after.as_ref().is_some_and(|x|x.len()!=13){return Err(StatusCode::BAD_REQUEST)}
    let last=date(s.after.as_deref()).map_err(|_|StatusCode::BAD_REQUEST)?.unwrap_or(0);
    let start=now().saturating_sub(minutes*60000);
    let catalog=read_json::<Catalog>(&a.root.join("data/config.json")).ok().filter(validate).ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let mut labels=serde_json::Map::new();
    for svc in catalog.services{
        let obs=matches!(svc.id.as_str(),"obs-camera"|"obs-desktop");
        labels.insert(format!("{}:main",svc.id),json!(if obs{format!("{} · OBS",svc.name)}else{svc.name.clone()}));
        if obs{for i in 1..=4{
            labels.insert(format!("{}:mux{i}",svc.id),json!(if i==1{format!("{} · 写盘",svc.name)}else{format!("{} · 写盘 {i}",svc.name)}));
        }}
    }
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
                if let Some(n)=v[id][key].as_f64().filter(|n|n.is_finite()&&*n>=0.){t.insert(id.clone(),json!(n));}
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

const CURRENT_FIELDS: [&str;8]=["cpu","memMiB","gpu","vramMiB","diskReadKiBps","diskWriteKiBps","netRxKiBps","netTxKiBps"];
fn current_processes(series: &Value) -> serde_json::Map<String,Value> {
    series.as_object().into_iter().flatten().filter_map(|(key,v)|{
        let (id,slot)=key.split_once(':')?;
        if id.len()>31||!valid_id(id)||!matches!(slot,"main"|"mux1"|"mux2"|"mux3"|"mux4"){return None}
        let metrics=v.as_object()?;
        let allowlisted=metrics.iter().filter(|(name,value)| {
            CURRENT_FIELDS.contains(&name.as_str())&&value.as_f64().is_some_and(|n|n.is_finite()&&n>=0.)
        }).map(|(k,v)|(k.clone(),v.clone())).collect::<serde_json::Map<String,Value>>();
        (!allowlisted.is_empty()).then(||(key.clone(),Value::Object(allowlisted)))
    }).collect()
}
fn current_at(root:&Path,now:u64)->Result<Value,StatusCode>{
    let empty=||json!({"at":now,"processes":{}});
    let path=root.join("data/argus-resource-history.sqlite");
    match std::fs::metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(empty()),
        Ok(m) if m.is_file()=>{},
        _=>return Err(StatusCode::SERVICE_UNAVAILABLE),
    }
    let conn=db(&path).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    use rusqlite::OptionalExtension;
    let row=conn.query_row(
        "SELECT at,series FROM resource_samples WHERE at>=?1 AND at<=?2 ORDER BY at DESC LIMIT 1",
        params![now.saturating_sub(30_000),now],
        |r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)),
    ).optional().map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    let Some((at,raw))=row else{return Ok(empty())};
    let v:Value=serde_json::from_str(&raw).map_err(|_|StatusCode::SERVICE_UNAVAILABLE)?;
    if !v.is_object(){return Err(StatusCode::SERVICE_UNAVAILABLE)}
    Ok(json!({"at":at,"processes":current_processes(&v)}))
}
pub async fn current_resources(State(a):State<Shared>,h:HeaderMap)->Response{
    responder(a,h,|a|current_at(&a.root,now())).await
}
#[cfg(test)]
mod current_tests {
    use super::*;
    #[test]
    fn selects_newest_fresh_row_without_inventing_data(){
        let root=std::env::temp_dir().join(format!("wd-resource-{}",super::super::random_token()));
        let data=root.join("data");
        let clock=2_000_000_u64;
        assert_eq!(current_at(&root,clock).unwrap(),json!({"at":clock,"processes":{}}));
        std::fs::create_dir_all(&data).unwrap();
        let path=data.join("argus-resource-history.sqlite");
        {
            let conn=Connection::open(&path).unwrap();
            conn.execute_batch("CREATE TABLE resource_samples(at INTEGER PRIMARY KEY, series TEXT NOT NULL);").unwrap();
            let sample=json!({"relay:main":{"cpu":0,"gpu":null}}).to_string();
            for at in [clock-31_000,clock-8_000,clock-1_000,clock+1]{
                conn.execute("INSERT INTO resource_samples VALUES(?1,?2)",params![at,&sample]).unwrap();
            }
        }
        let fresh=current_at(&root,clock).unwrap();
        let stale=current_at(&root,clock+40_000).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&data).unwrap();
        std::fs::remove_dir(&root).unwrap();
        assert_eq!(fresh,json!({"at":clock-1_000,"processes":{"relay:main":{"cpu":0}}}));
        assert_eq!(stale,json!({"at":clock+40_000,"processes":{}}));
    }
    #[test]
    fn preserves_real_zero_and_never_infers_missing_metrics(){
        let v=json!({"webdav-c:main":{"cpu":0,"gpu":null,"memMiB":"4","netRxKiBps":-1,"privatePath":"path"},
            "obs-desktop:mux2":{"diskWriteKiBps":3.5},"../other:main":{"cpu":8},"obs-desktop:mux9":{"cpu":1},
            "empty:main":{"cpu":null}});
        assert_eq!(Value::Object(current_processes(&v)),
            json!({"webdav-c:main":{"cpu":0},"obs-desktop:mux2":{"diskWriteKiBps":3.5}}));
    }
}
