import React,{useEffect,useState} from 'react'
import {Button,Modal} from './shadcn-controls'
import {consoleFetch} from './console-session'
import fallback from './release-notes.json'
import {actualDate,isVersion,visibleNotes,type Release} from './release-history'
export default function ReleaseNotes(){
 const[open,setOpen]=useState(false),[release,setRelease]=useState<Release>(),[error,setError]=useState(false)
 useEffect(()=>{
  const a=new AbortController();setError(false)
  void consoleFetch('/api/release',{credentials:'same-origin',cache:'no-store',signal:a.signal}).then(r=>{if(!r.ok)throw Error();return r.json()}).then(data=>{
   if(!a.signal.aborted){if(!isVersion(data?.version))throw Error();setRelease(data)}
  }).catch(()=>{if(!a.signal.aborted){setRelease(undefined);setError(true)}})
  return()=>a.abort()
 },[open])
 const rows=visibleNotes(release,fallback)
 return <><Button title="查看更新日志" onClick={()=>setOpen(true)}>{release?.version??'版本'} · 更新日志</Button><Modal open={open} title="Watching Dot 更新日志" footer={null} onCancel={()=>setOpen(false)}><div className="space-y-5">{error&&<p role="alert">未取得正式发布记录，请重试。</p>}{!release&&!error&&<p>正在读取发布记录…</p>}{rows.map(n=><section key={n.version} className="space-y-2"><h3 className="font-semibold">{n.title}</h3><p className="text-xs text-muted-foreground">{n.version===release?.version?(actualDate(release?.publishedAt)??n.date):actualDate(n.publishedAt)??n.date}</p><ul className="list-disc space-y-1 pl-5 text-sm">{n.items.map((item,i)=><li key={i}>{item}</li>)}</ul></section>)}</div></Modal></>
}
