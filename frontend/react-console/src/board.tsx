import {useState,useRef,useEffect,type ReactNode} from 'react'
import {catalog,layoutFor,presets,slot,move,restore,type Slot} from './widgets'
import {useSources} from './widget-data'
import {serviceCards} from './service-cards'
import type {Service,Snapshot} from './status'
import {views} from './widget-views'
import './widgets.css'

import {Summary,destination} from './workspace'
import {ArrowUpRight} from 'lucide-react'
const groups=[...new Set(catalog.map(c=>c.group))]
const number=(id:number)=>String(id).padStart(2,'0')
export default function Board({data,control,reload,preset,choose,panel}:{preset:string,choose:(k:string)=>void,panel?:number[],data:Snapshot,control:(s:Service)=>ReactNode,reload:number}){
 const storage=preset==='日常'?'wd.widgets.v1':'wd.widgets.v1.'+preset
 const defaults=()=>layoutFor(panel??presets[preset])
 function read(){
  if(!panel)try{const raw=localStorage.getItem(storage);if(raw)return restore(raw,defaults)}catch{}
  return defaults()
 }
 const [list,set]=useState(read),[edit,editing]=useState(false),[q,search]=useState(''),[group,filter]=useState(''),[failed,warn]=useState(false)
 const drag=useRef<number|null>(null)
 function save(next:Slot[]){
  set(next)
  try{localStorage.setItem(storage,JSON.stringify(next));warn(false)}catch{warn(true)}
 }
 const rows=serviceCards(data.services).map(c=>c.s)
 const exists=(id:string)=>rows.some(s=>s.id===id)
 const [eventMode,selectEvents]=useState('全部')
 const eventPage=!!panel&&location.hash==='#events'
 const visible=(id:number)=>!eventPage||eventMode==='全部'||(eventMode==='需关注'?id===34:eventMode==='活动'?id===31:id===32||id===33)
 const ids=list.filter(c=>!c.hidden&&visible(c.id)).map(c=>c.id)
 const source=useSources(ids,reload,exists('codex-proxy'),exists('receiver'),exists('webdav'))
 const [samples,track]=useState<Snapshot[]>([])
 const observe=ids.includes(28)||ids.includes(31)
 useEffect(()=>{if(observe)track(old=>old.at(-1)?.at===data.at?old:[...old.slice(-23),data]);else track(old=>old.length?[]:old)},[data,observe])
 const matches=catalog.filter(c=>(!group||c.group===group)&&(number(c.id)+c.title+c.group+keywords[c.id-1]).toLowerCase().includes(q.trim().toLowerCase()))
 return <section className="wd36" aria-label={panel?"详情磁贴":"个人磁贴"}>
 {eventPage&&<div className="ws-bar"><div role="group" aria-label="事件分类">{['全部','需关注','活动','通知'].map(label=><button key={label} aria-pressed={eventMode===label} onClick={()=>selectEvents(label)}>{label}</button>)}</div></div>}
 {!panel&&<>
 <div className="ws-heading"><div><small>WORKSPACE / 01</small><h1>工作台</h1><p>在一个画布中组织你关心的设备、指标、服务和事件。</p></div>
 <div className="ws-actions"><button aria-expanded={edit} onClick={()=>editing(!edit)}>{edit?'完成编辑':'编辑磁贴'}</button>
 <button onClick={()=>{if(confirm('重置当前预设的布局？'))save(defaults())}}>重置布局</button></div></div>
 <Summary data={data} key={reload}/>
 <div className="ws-bar"><div role="group" aria-label="工作台预设">{Object.keys(presets).map(k=><button key={k} aria-pressed={preset===k} onClick={()=>choose(k)}>{k}</button>)}</div>
 <span>{ids.length} / {catalog.length} 磁贴</span><button aria-expanded={edit} onClick={()=>editing(!edit)}>{edit?'收起编辑':'＋ 添加磁贴'}</button></div>
 </>}
 {failed&&<p role="alert">无法保存布局，本次更改仅在当前页面生效。</p>}
 {edit&&<div className="card stack">
 <div className="row"><input type="search" placeholder="编号、名称或关键词" aria-label="搜索磁贴" value={q} onChange={e=>search(e.target.value)}/>
 <select aria-label="分类" value={group} onChange={e=>filter(e.target.value)}><option value="">全部分类</option>{groups.map(g=><option key={g}>{g}</option>)}</select>
 <button className="button" onClick={()=>{if(confirm('恢复默认磁贴及顺序？'))save(defaults())}}>恢复默认</button></div>
 <div className="picker">{matches.map(c=>{
 const item=list.find(x=>x.id===c.id)
 return <button className="button" data-add={c.id} key={c.id} disabled={!!item&&!item.hidden} onClick={()=>save(item?list.map(x=>x===item?{...x,hidden:false}:x):[...list,slot(c.id)])}>{number(c.id)} {c.title} · {item?item.hidden?'显示':'已添加':'＋'}</button>
 })}{!matches.length&&'没有匹配的磁贴'}</div>
 <p className="muted">已选 {ids.length} / {catalog.length} · 拖动编号或用箭头排序。窄屏自动收窄，设置保存在此浏览器。</p></div>}
 {!ids.length&&!edit&&<p>暂无可见磁贴，选择「添加磁贴」开始。</p>}
 <div className="mosaic">{list.map((x,i)=>{
 if((x.hidden&&!edit)||!visible(x.id))return null
 const c=catalog[x.id-1],View=views[x.id-1]
 const patch=(change:Partial<Slot>)=>save(list.map(y=>y===x?{...x,...change}:y))
 return <article style={x.height&&!edit?{height:x.height}:undefined} key={x.id} data-widget={x.id} data-width={x.w} aria-label={c.title} className="card"
 onDragOver={e=>{if(edit&&drag.current!==null)e.preventDefault()}} onDrop={e=>{e.preventDefault();if(edit&&drag.current!==null)save(move(list,drag.current,i));drag.current=null}}>
 <div className="card-head">{edit&&<span className="num" draggable={edit} onDragStart={e=>{drag.current=i;e.dataTransfer.setData('text/plain',String(x.id))}} onDragEnd={()=>drag.current=null}>{number(c.id)}</span>}<h3 className="ctitle">{c.title}</h3>{!edit&&destination(x.id)!==location.hash&&<a className="ws-open" href={destination(x.id)} aria-label={"打开"+c.title+"详情"}><ArrowUpRight/></a>}
 {edit&&<select aria-label={c.title+'尺寸'} value={x.w} onChange={e=>patch({w:+e.target.value})}>{[1,2,3,4].map(w=><option key={w} value={w}>{w}×{c.h}</option>)}</select>}</div>
 {edit&&<div className="row tools">{[-1,1].map(d=><button key={d} aria-label={(d<0?'上移':'下移')+c.title} disabled={!list[i+d]} onClick={()=>save(move(list,i,i+d))}>{d<0?'↑':'↓'}</button>)}
 <label>高度 {x.height??"自动"}<input type="range" aria-label={c.title+"高度"} min={160} max={960} value={x.height??320} onChange={e=>patch({height:+e.target.value})}/></label><button onClick={()=>patch({height:undefined})}>自动高度</button><button onClick={()=>patch({hidden:!x.hidden})}>{x.hidden?'显示':'隐藏'}</button><button onClick={()=>save(list.filter(y=>y!==x))}>删除</button></div>}
 {!x.hidden&&<div className="proto"><View {...{source,data,rows,control,samples}}/></div>}
 </article>
 })}</div></section>
}
const keywords='总态势健康 设备目录 网络拓扑 设备诊断 能力矩阵 快捷设备控制 资源CPU内存GPU 多指标趋势 阈值 磁盘空间 CPU显存VRAM 电量功率 路由图 延迟 端口 地址入口 会话状态 吞吐 WebDAV管理 单项目备份 备份记录 文件浏览 剪贴板 队列 双额度 代理模型Key 服务启停 时段健康矩阵 计划 触发流程 活动流 收件箱 规范日志 可操作告警 快捷动作 小型1x1 自动化计划任务脚本'.split(' ')
