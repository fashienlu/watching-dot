
use crate::{Shared,now,safety::{directory,identity}};
use rusqlite::{Connection,params};
use serde_json::{Value,json};
use std::{collections::BTreeSet,fs::{self,OpenOptions},io::{self,BufWriter,Write},path::Path,sync::atomic::{AtomicU64,Ordering},time::Duration};
const DAY:i64=86_400_000;
const KEEP:i64=30*DAY;
static NONCE:AtomicU64=AtomicU64::new(0);
fn io_other(e:impl std::fmt::Display)->io::Error{io::Error::other(e.to_string())}
fn day_shape(s:&str)->bool{s.len()==10&&s.bytes().enumerate().all(|(i,b)|if i==4||i==7{b==b'-'}else{b.is_ascii_digit()})}
            fn write_line(out:&mut impl Write,r:&rusqlite::Row<'_>)->io::Result<()>{
                let payload=r.get::<_,String>(0).map_err(io_other)?;
                let n=serde_json::from_str::<Value>(&payload).map_err(io_other)?;
                let (stamp,seq)=(r.get::<_,i64>(1).map_err(io_other)?,r.get::<_,i64>(2).map_err(io_other)?);
                let attachments=n.get("attachments").and_then(Value::as_array);
                let mut v=json!({"schemaVersion":1,"sequence":seq,"id":n["id"],"direction":n["direction"],"kind":n["kind"],"source":n["source"],
                    "occurredAt":n["occurredAt"],"receivedAt":stamp,"title":n["title"],"body":n["body"],
                    "attachmentAvailability":if attachments.is_some_and(|x|x.is_empty()){"reported_none"}else if attachments.is_some(){"metadata_only"}else{"unknown"},
                    "attachments":attachments.cloned().unwrap_or_default()});
                if let Some(l)=n.get("appLabel").and_then(Value::as_str){v["appLabel"]=json!(l);}
                serde_json::to_writer(&mut *out,&v).map_err(io_other)?;
                out.write_all(b"\n")
            }
pub(crate) fn refresh(db:&Connection,root:&Path,millis:i64,full:bool,changed:BTreeSet<i64>)->io::Result<()>{
    let container=root.join("notification-jsonl");
    directory(root,&container,true)?;
    let dir=container.join("v1");
    directory(root,&dir,true)?;
    let cut=millis-KEEP;
    let mut days=BTreeSet::new();
    if full{
        db.execute("DELETE FROM events WHERE stamp<?",[cut]).map_err(io_other)?;
        let mut q=db.prepare("SELECT DISTINCT strftime('%Y-%m-%d',stamp/1000,'unixepoch') FROM events WHERE stamp>=?").map_err(io_other)?;
        let rows=q.query_map([cut],|r|r.get::<_,String>(0)).map_err(io_other)?;
        for day in rows{days.insert(day.map_err(io_other)?);}
        for e in fs::read_dir(&dir)?{
          let e=e?;let n=e.file_name();let Some(n)=n.to_str()else{continue};
          if let Some(day)=n.strip_suffix(".jsonl").filter(|d|day_shape(d)){days.insert(day.to_owned());}
        }
    }else{
        for first in changed {
          let day=db.query_row("SELECT strftime('%Y-%m-%d',?/1000,'unixepoch')",[first*DAY],|r|r.get::<_,String>(0)).map_err(io_other)?;
          days.insert(day);
        }
    }
    for day in days{
        if !day_shape(&day){continue}
        let start=db.query_row("SELECT CASE WHEN strftime('%Y-%m-%d',unixepoch(?),'unixepoch')=? THEN unixepoch(?)*1000 END",params![day,day,day],|r|r.get::<_,Option<i64>>(0)).map_err(io_other)?;
        let Some(start)=start else{continue};
        let target=dir.join(format!("{day}.jsonl"));
        let prior=match fs::symlink_metadata(&target){Ok(_)=>{identity(&target,1)?;true},Err(e) if e.kind()==io::ErrorKind::NotFound=>false,Err(e)=>return Err(e)};
        let mut q=db.prepare("SELECT e.payload,e.stamp,s.seq FROM events e JOIN notification_seq s ON s.id=e.id WHERE e.stamp>=? AND e.stamp<? ORDER BY s.seq").map_err(io_other)?;
        let mut rows=q.query(params![start.max(cut),start+DAY]).map_err(io_other)?;
        let Some(first)=rows.next().map_err(io_other)? else{if prior{fs::remove_file(&target)?;}continue};
        let mut first_line=Vec::new(); write_line(&mut first_line,first)?;
        let temp=dir.join(format!("{day}.jsonl.rust-fixture-{}-{}-{}",std::process::id(),millis,NONCE.fetch_add(1,Ordering::Relaxed)));
        let mut out=BufWriter::with_capacity(128*1024,OpenOptions::new().write(true).create_new(true).open(&temp)?);
        let result=(||{
            out.write_all(&first_line)?;
            while let Some(r)=rows.next().map_err(io_other)?{write_line(&mut out,r)?;}
            out.flush()?;out.get_ref().sync_all()?;drop(out);
            identity(&temp,1)?;
            if prior{identity(&target,1)?;}
            fs::rename(&temp,&target)
        })();
        if result.is_err()&&identity(&temp,1).is_ok(){let _=fs::remove_file(&temp);}
        result?;
    }
    Ok(())
}
pub(crate) fn start(app:Shared){
    tokio::spawn(async move{
      let mut retry=Duration::ZERO;
      let mut first=true;
      let mut was_error=false;
      let mut tick=tokio::time::interval(Duration::from_secs(600));
      loop{
        let full=if first{first=false;tick.tick().await;true}else{tokio::select!{_=tick.tick()=>true,_=app.events.changed.notified()=>false}};
        tokio::time::sleep(if retry.is_zero(){Duration::from_millis(400)}else{retry}).await;
        let task_app=app.clone();
        let result=tokio::task::spawn_blocking(move||{
            let db=task_app.events.db.lock().map_err(|_|io::Error::other("SQLite lock poisoned"))?;
            let changed=std::mem::take(&mut *task_app.events.days.lock().map_err(|_|io::Error::other("date queue poisoned"))?);
            refresh(&db,&task_app.events.inbox,now(),full||was_error,changed)
        }).await;
        was_error=!matches!(result,Ok(Ok(())));
        if was_error{
            if retry.is_zero(){eprintln!("preview JSONL refresh failed; receipt remains durable");}
            retry=if retry.is_zero(){Duration::from_secs(2)}else{(retry*2).min(Duration::from_secs(60))};
            app.events.changed.notify_one();
        }else{retry=Duration::ZERO;}
      }
    });
}
