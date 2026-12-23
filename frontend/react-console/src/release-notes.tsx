import React,{useEffect,useState} from 'react'
import {Button,Modal} from './shadcn-controls'
import {consoleFetch} from './console-session'
import releases from './release-notes.json'
export default function ReleaseNotes(){
 const [open,setOpen]=useState(false),[published,setPublished]=useState<string>()
 useEffect(()=>{
  if(!open)return
  const a=new AbortController()
  void consoleFetch('/api/release',{credentials:'same-origin',cache:'no-store',signal:a.signal}).then(r=>r.ok?r.json():null).then(data=>{
   if(!a.signal.aborted&&data?.version==='v33.6'&&typeof data.publishedAt==='string'&&/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\+08:00$/.test(data.publishedAt))setPublished(data.publishedAt.slice(0,16).replace('T',' ')+'（北京时间）')
  }).catch(()=>{})
  return()=>a.abort()
 },[open])
 return <><Button title="查看更新日志" onClick={()=>setOpen(true)}>v33.6 · 更新日志</Button><Modal open={open} title="Watching Dot 更新日志" footer={null} onCancel={()=>setOpen(false)}><div className="space-y-5">{releases.map(release=><section key={release.title} className="space-y-2"><h3 className="font-semibold">{release.title}</h3><p className="text-xs text-muted-foreground">{release.title.endsWith('v33.6')?(published??release.date):release.date}</p><ul className="list-disc space-y-1 pl-5 text-sm">{release.items.map(item=><li key={item}>{item}</li>)}</ul></section>)}</div></Modal></>
}
