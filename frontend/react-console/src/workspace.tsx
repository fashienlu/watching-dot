import {useState,useEffect} from 'react'
import {Search,Home,Monitor,Activity,Zap,Settings,ChartLine,Network,Smartphone,Folder,Terminal,Clipboard,LayoutGrid} from 'lucide-react'
import {Modal} from './shadcn-controls'
import {watchInventory} from './adb-inventory'
import {stateText,serviceCards} from './service-cards'
import type {Snapshot} from './status'
import {catalog,presets} from './widgets'

export const tabs=[
 ['#services','控制台',Home],['#tools','设备',Monitor],['#events','事件',Activity],
 ['#service/dotmail','自动化',Zap],['#settings','设置',Settings]
] as const
export const groups=[
 [['#services','工作台'],['#tools','设备'],['#events','事件中心']],
 [['#resources','系统资源'],['#network','网络与连接'],['#adb','ADB / 手机'],['#service/webdav','WebDAV'],['#service/dotmail','自动化'],['#service/codex-proxy','Codex Proxy'],['#sync','剪贴板与通知']],
 [['#fixed/zte','中兴监控'],['#fixed/tv','雷鸟电视']],
 [['#settings','设置'],['#shortcuts','服务快捷入口']]
]
export const serviceIcons:Record<string,typeof Home>={
 '#resources':ChartLine,'#network':Network,'#adb':Smartphone,'#service/webdav':Folder,
 '#service/codex-proxy':Terminal,'#sync':Clipboard,'#shortcuts':LayoutGrid
}
export const panels:Record<string,number[]>={
 '#events':[34,31,33,32],'#network':[13,14,15,16,17,18],'#sync':[23,32,24]
}

export function initialPreset(){
 try{const k=localStorage.getItem('wd.preset');if(k&&Object.hasOwn(presets,k))return k}catch{}
 return '日常'
}

export function destination(i:number){
 return i===1?'#events':i<=6?'#tools':i<=12?'#resources':i===17?'#adb':i<=18?'#network':i<=22?'#service/webdav':i<=24||i===32?'#sync':i<=26?'#service/codex-proxy':i<=28?'#shortcuts':i<=30||i===37?'#service/dotmail':i<=34?'#events':'#services'
}
export function Finder({services}:{services:string[][]}){
 const [open,set]=useState(false),[query,type]=useState('')
 useEffect(()=>{
  function key(e:KeyboardEvent){
   if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'&&!document.querySelector('[role=dialog]')&&!document.querySelector('.wd-page[inert]')){
    e.preventDefault();set(true)
   }
  }
  window.addEventListener('keydown',key);return()=>window.removeEventListener('keydown',key)
 },[])
 const results=[...groups.flat(),...services,...catalog.map(c=>['#widget/'+c.id,'磁贴 · '+c.title])].filter(([,label])=>label.toLowerCase().includes(query.trim().toLowerCase()))
 function close(){set(false);type('')}
 return <><button className="wd-find" aria-label="搜索" title="搜索 (Ctrl K)" onClick={()=>set(true)}><Search/></button>
 <Modal open={open} title="搜索工作区" footer={null} onCancel={close}>
 <input autoFocus type="search" aria-label="搜索页面、服务或磁贴" placeholder="页面、服务或磁贴" className="rounded-xl border p-3" value={query} onChange={e=>type(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing&&results.length){location.hash=results[0][0];close()}}}/>
 <div className="grid">{results.map(([url,label])=><a className="rounded-lg p-3 hover:bg-muted" key={url} href={url} onClick={close}>{label}</a>)}{!results.length&&'未找到匹配项'}</div></Modal></>
}
export function Summary({data}:{data:Snapshot}){
 const [inv,set]=useState<Parameters<typeof import('./adb-inventory').InventoryView>[0]['data']>()
 useEffect(()=>watchInventory(set,()=>set(undefined)),[])
 const devices=inv?.fresh?inv.rows:null
 const rows=serviceCards(data.services).map(c=>c.s)
 const bad=rows.filter(s=>stateText(s).tone==='error'||s.controlPending).length
 const time=new Date(data.at<1e12?data.at*1000:data.at)
 return <div className="ws-strip">
 <a href="#adb" title="ADB 最新清单"><small>设备在线 · ADB</small><b>{devices?devices.filter(d=>d.state==='device').length+' / '+devices.length:'—'}</b></a>
 <a href="#shortcuts"><small>服务健康</small><b>{data.degraded?'—':rows.filter(s=>stateText(s).tone==='ok').length+' / '+rows.length}</b></a>
 <a href="#events" title="异常或操作待确认的服务"><small>待处理事件</small><b data-alert={!!bad}>{bad|| (data.degraded?'—':0)}</b></a>
 <a href="#resources"><small>最近同步</small><b>{Number.isFinite(time.valueOf())?time.toLocaleTimeString('zh-CN',{hour12:false}):'—'}</b></a>
 </div>
}
