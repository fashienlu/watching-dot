import {useEffect,useState} from 'react'
import {Tv,Video} from 'lucide-react'
import {consoleFetch} from './console-session.ts'
import PhoneArchive from './phone-archive'
import MediaPane from './media'

const devices=[
 {id:'zte',name:'中兴监控',note:'实时画面 · 手机录像',Icon:Video},
 {id:'tv',name:'雷鸟电视',note:'主屏 · 当前虚拟屏',Icon:Tv}
]
const key='wd.fixed.hidden.v1'
export function FixedTiles({all=false}:{all?:boolean}){
 const [hidden,set]=useState(()=>{try{return localStorage.getItem(key)?.split(',')??[]}catch{return []}})
 const [failed,warn]=useState(false)
 return <section aria-label="固定设备" className="mb-5">
  <div className="wd-section-heading"><h2>固定设备</h2>
   {!all&&<details><summary className="cursor-pointer">首页显示</summary>
    {devices.map(({id,name})=><label key={id} className="inline-flex gap-2 p-2"><input type="checkbox" checked={!hidden.includes(id)} onChange={()=>{
     const next=hidden.includes(id)?hidden.filter(v=>v!==id):[...hidden,id]
     set(next)
     try{localStorage.setItem(key,next.join(','));warn(false)}catch{warn(true)}
    }}/>{name}</label>)}
    {failed&&<p role="alert">布局仅本次生效</p>}
   </details>}
  </div>
  <div className="wd-tiles">{devices.filter(d=>all||!hidden.includes(d.id)).map(({id,name,note,Icon})=>
   <a className="wd-tile" key={id} href={'#fixed/'+id}><strong className="flex gap-2 items-center"><Icon size={19}/>{name}</strong><small>{note}</small></a>)}</div>
 </section>
}

type Screen={id:number,virtual:boolean}
async function get(path:string,signal:AbortSignal){
 const response=await consoleFetch('/api/tv/view/'+path,{signal,cache:'no-store',redirect:'error',headers:{'X-WD-View':'1'}})
 if(!response.ok)throw Error('设备不可用')
 return response
}
function Viewer({screen,stop}:{screen:Screen,stop:()=>void}){
 const [url,setUrl]=useState('')
 const [failed,warn]=useState(false)
 useEffect(()=>{
  if(failed)return
  const controller=new AbortController()
  const {signal}=controller
  let previous='',timer=0
  async function update(){
   try{
    const r=await get(String(screen.id),signal)
    const blob=await r.blob()
    signal.throwIfAborted()
    if(blob.type!==(screen.virtual?'video/mp4':'image/png'))throw Error()
    const next=URL.createObjectURL(blob)
    setUrl(next)
    if(previous)URL.revokeObjectURL(previous)
    previous=next
    timer=window.setTimeout(update,screen.virtual?150:1100)
   }catch{if(!signal.aborted)warn(true)}
  }
  void update()
  return ()=>{controller.abort();clearTimeout(timer);if(previous)URL.revokeObjectURL(previous)}
 },[screen,failed])
 return <div className="grid gap-3 mt-4">
  <div className="flex flex-wrap items-center gap-3">{screen.virtual?'虚拟屏':'主屏'} · ID {screen.id} · 只读预览
   <button className="ios-primary" onClick={stop}>停止查看</button></div>
  {failed?<p role="alert">画面已停止，请重新检测屏幕。</p>:!url?<p role="status">获取画面中…</p>:screen.virtual?
   <video className="w-full rounded-xl" src={url} autoPlay muted playsInline onError={()=>warn(true)}/>:
   <img className="w-full rounded-xl" src={url} alt="电视主屏" onError={()=>warn(true)}/>}
 </div>
}
function Television(){
 const [screens,set]=useState<Screen[]>()
 const [selected,select]=useState<Screen>()
 const [round,reload]=useState(0)
 const [failed,warn]=useState(false)
 useEffect(()=>{
  const controller=new AbortController()
  const stop=()=>{select(undefined)}
  const hide=()=>{if(document.hidden)stop()}
  document.addEventListener('visibilitychange',hide)
  window.addEventListener('pagehide',stop)
  get('displays',controller.signal).then(r=>r.json()).then(rows=>{
   if(!Array.isArray(rows)||!rows.some(s=>!s.virtual))throw Error()
   if(!controller.signal.aborted)set(rows)
  }).catch(()=>{if(!controller.signal.aborted)warn(true)})
  return ()=>{controller.abort();document.removeEventListener('visibilitychange',hide);window.removeEventListener('pagehide',stop)}
 },[round])
 return <>
  <div className="flex flex-wrap items-center gap-3">
   {screens?.map(s=><button className="ios-primary" key={s.id} onClick={()=>select(s)}>{s.virtual?'查看虚拟屏 · '+s.id:'查看主屏'}</button>)}
   <button className="underline p-2" onClick={()=>{select(undefined);set(undefined);warn(false);reload(n=>n+1)}}>重新检测</button>
  </div>
  <p role="status">{failed?'无法检测屏幕，请检查私网连接和设备授权。':!screens?'正在检测屏幕…':!screens.some(s=>s.virtual)?'当前无虚拟屏':'仅列出已存在的屏幕，预览间歇刷新。'}</p>
  {selected&&<Viewer key={selected.id} screen={selected} stop={()=>select(undefined)}/>}
 </>
}
export function FixedDetail({tv}:{tv:boolean}){
 return <section className="wd-tile grid gap-4">
  {tv?<Television/>:<>
   <PhoneArchive/>
   <MediaPane only="camera"/>
  </>}
  <a href="#tools" className="underline">返回设备工作台</a>
 </section>
}
