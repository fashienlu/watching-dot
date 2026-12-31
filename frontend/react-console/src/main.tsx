import {Composition,DeviceDesk,Panel} from './compositions'
import {ServiceLog} from './service-log'
import {Tooltip,TooltipContent,TooltipTrigger} from './components/ui/tooltip'
/// <reference types="vite/client" />
import React,{useEffect,useRef,useState,lazy,Suspense} from 'react'
import {createRoot} from 'react-dom/client'
import {SidebarProvider,Sidebar,SidebarHeader,SidebarContent,SidebarGroup,SidebarGroupContent,SidebarFooter,SidebarMenu,SidebarMenuItem,SidebarMenuButton,SidebarInset} from './components/ui/sidebar'
import {consoleSession} from './console-session'
import Board from './board'
import {ServiceTitle} from './overview'
import {Alert,Button,Col,Descriptions,Empty,Flex,Modal,Row,Segmented,Space,Spin,Tag,Typography,ProCard} from './shadcn-controls'
import {readPage,readLayout,effectiveLayout,type Layout} from "./layout"
import {readServicePrefs,toggleTile,visibleTiles,orderedServiceIds,toggleServicePin,moveService,serviceIdFromHash,serviceHash,serviceDisplayName} from './service-navigation'
import {Home,MessageSquare,Settings,List as AppstoreOutlined,Sun,Moon,PanelLeft as MenuIcon,ArrowLeft,ArrowUp,ArrowDown,Pin,ChevronRight,RotateCw as ReloadOutlined,Wrench as ToolOutlined} from 'lucide-react'
import {loadStatus,type Action,type Snapshot} from './status'
import {actionAllowed,nativeCameraControl,submitAction,conflicts,serviceBlocked,receiptOutcome,validToken} from './actions'
import './theme.css'
import './tiles.css'
import './glass.css'
import {useDrawerSwipe} from './drawer-swipe'
import {type ThemeMode,loadTheme,themeIsDark,applyTheme} from './theme-mode'
import ReleaseNotes from './release-notes'
import {serviceCards,countStates,stateText} from './service-cards'
import {useServiceResources,serviceMetric} from './service-resources'
import type {Service} from './status'
import MediaPane,{useMediaReports} from './media'
import {controlMedia} from './media-controls'
import Devices from './devices'
import PhoneArchive from './phone-archive'
import Messages,{WindowsBannerSetting} from './messages'
const Resources=lazy(()=>import('./resources'))
import {Dotmail} from './dotmail'
import {tabs,groups,serviceIcons,panels,Summary,initialPreset,Finder} from './workspace'
import {catalog} from './widgets'
import {AdbInventory} from './adb-inventory'
import './parity.css'
const CodexProxyPanel=lazy(()=>import('./codex-proxy'))
const DavMounts=lazy(()=>import('./dav-mounts-panel'))

const labels:Record<Action,string>={start:'启动',stop:'停止',restart:'重启'}
const actions=Object.keys(labels) as Action[]
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
const pause=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms))

function ServiceState({service}:{service:Service}){
 const state=stateText(service)
 return <Tag className="wd-status-tag" color={state.tone==='ok'?'success':state.tone==='error'?'error':'default'}>{state.text}</Tag>
}
function App(){
 const [page,setPage]=useState(()=>readPage(location.hash))
 const [route,setRoute]=useState(()=>location.hash)
 const [preset,setPreset]=useState(initialPreset)
 function choose(k:string){setPreset(k);try{localStorage.setItem('wd.preset',k)}catch{}}
 const [selectedService,setSelectedService]=useState(()=>serviceIdFromHash(location.hash))
 const [prefs,setPrefs]=useState(readServicePrefs)
 const [full,setFull]=useState(false)
 const [arranging,setArranging]=useState(false)
 const [unsaved,setUnsaved]=useState(false)
 useEffect(()=>{try{localStorage.setItem('wd.services.preferences.v1',JSON.stringify(prefs));setUnsaved(false)}catch{setUnsaved(true)}},[prefs])
 useEffect(()=>{const sync=()=>{if(!location.hash.startsWith('#tools/'))window.scrollTo(0,0);setDrawer(false);setArranging(false);setExpandedMedia(undefined);setRoute(location.hash);setPage(readPage(location.hash));setSelectedService(serviceIdFromHash(location.hash))};window.addEventListener('hashchange',sync);return()=>window.removeEventListener('hashchange',sync)},[])
 const [mode,setMode]=useState<Layout>(readLayout)
 const effective=effectiveLayout(mode,navigator.userAgent,(navigator as Navigator & {userAgentData?:{mobile:boolean}}).userAgentData?.mobile)

 const [expandedMedia,setExpandedMedia]=useState<"camera"|"desktop">()
 const [theme,setTheme]=useState<ThemeMode>(loadTheme)
 const [systemDark,setSystemDark]=useState(()=>matchMedia('(prefers-color-scheme: dark)').matches)
 const dark=themeIsDark(theme,systemDark)
 const [drawer,setDrawer]=useState(false)
 const [narrow,setNarrow]=useState(()=>matchMedia('(max-width: 991px)').matches)
 const compact=effective==='mobile'||(mode==='auto'&&narrow)
 useDrawerSwipe(compact||narrow,drawer,setDrawer)
 useEffect(()=>{const mq=matchMedia('(max-width: 991px)');const sync=()=>{setNarrow(mq.matches);setDrawer(false)};mq.addEventListener('change',sync);return()=>mq.removeEventListener('change',sync)},[])
 useEffect(()=>{if(!(narrow||compact)||!drawer)return
  document.querySelector<HTMLAnchorElement>('.wd-sidebar [aria-current]')?.focus()
  const escape=(e:KeyboardEvent)=>{if(e.key==='Escape'){setDrawer(false);document.querySelector<HTMLButtonElement>('.wd-toggle')?.focus()}}
  window.addEventListener('keydown',escape);return()=>window.removeEventListener('keydown',escape)
 },[drawer,narrow,compact])
 useEffect(()=>{const m=matchMedia('(prefers-color-scheme: dark)');const f=()=>setSystemDark(m.matches);m.addEventListener('change',f);return()=>m.removeEventListener('change',f)},[])
 useEffect(()=>{applyTheme(theme,dark)},[theme,dark])
 useEffect(()=>{setDrawer(false)},[compact])

 const [data,setData]=useState<Snapshot>()
 const [error,setError]=useState('')
 const [refresh,setRefresh]=useState(0)
 const [pending,setPending]=useState<Record<string,Action>>({})
 const busyFor=(id:string)=>Object.keys(pending).some(other=>conflicts(id,other))
 const [receipt,setReceipt]=useState('')
 const [toast,setToast]=useState<{message:string}>()
 useEffect(()=>{
  if(!toast)return
  const timer=window.setTimeout(()=>setToast(undefined),3200)
  return ()=>window.clearTimeout(timer)
 },[toast])
 const [confirm,setConfirm]=useState<{id:string;name:string;action:Action}>()
 const actionRun=useRef(new Map<string,AbortController>())
 useEffect(()=>()=>{for(const stop of actionRun.current.values())stop.abort()},[])
 useEffect(()=>{
  const stop=new AbortController(); let busy=false
  async function update(){
   if(busy||document.hidden)return
   busy=true
   try{const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)])); if(!stop.signal.aborted){setData(s);setError('')}}catch(e){if(!stop.signal.aborted){setData(undefined);setError(e instanceof Error?e.message:'无法读取服务状态')}}finally{busy=false}
  }
  void update(); const tick=setInterval(update,5000); document.addEventListener('visibilitychange',update);window.addEventListener('pageshow',update)
  return()=>{stop.abort(); clearInterval(tick);document.removeEventListener('visibilitychange',update);window.removeEventListener('pageshow',update)}
 },[refresh,page,selectedService])
 async function run(id:string,action:Action){
  if([...actionRun.current.keys()].some(other=>conflicts(id,other)))return
  if(!data||!validToken(token())||!actionAllowed(data,id,action)){
   setConfirm(undefined);setReceipt('状态或权限已变更，本次操作未发送。请刷新后重试。');return
  }
  const stop=new AbortController()
  actionRun.current.set(id,stop);setPending(items=>({...items,[id]:action}));setReceipt('');setToast(undefined);setConfirm(undefined)
  try{
   if(nativeCameraControl(id,data?.services.find(s=>s.id===id)?.mode)){
    setReceipt(await controlMedia(action,token(),stop.signal))
    return
   }
   const at=await submitAction(id,action,token(),stop.signal)
   const deadline=Date.now()+300000
   while(Date.now()<deadline&&!stop.signal.aborted){
    await pause(1100)
    const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)]));setData(s)
    const result=receiptOutcome(s,id,action,at)
    if(result.kind==="pending")continue
    if(result.kind==="mismatch")throw new Error("操作回执不匹配；未自动重试")
    if(result.kind==="done"){setToast({message:labels[action]+"已确认"});return}
    if(result.kind==="error"){const row=s.services.find(v=>v.id===id);throw new Error([labels[action]+"未成功",result.operation.message,row?.detail||row?.label].filter(Boolean).join(" · "))}
   }
   if(!stop.signal.aborted)throw new Error('操作反馈超时；将重新读取服务状态，未自动重试')
  }catch(e){if(!stop.signal.aborted)setReceipt(e instanceof Error?e.message:'未能确认操作；未自动重试')}finally{
   if(actionRun.current.get(id)===stop){actionRun.current.delete(id);if(!stop.signal.aborted){setPending(items=>{const next={...items};delete next[id];return next});setRefresh(i=>i+1)}}
  }
 }
 const {reports}=useMediaReports(selectedService==='obs-camera'||selectedService==='obs-desktop')
 const canControl=validToken(token())
 const cards=serviceCards(data?.services??[])
 const ids=orderedServiceIds(cards.map(c=>c.s.id),prefs)
 const ordered=ids.map(id=>cards.find(c=>c.s.id===id)!)
 const active=cards.find(c=>c.s.id===selectedService)
 const name=(s:Service)=>serviceDisplayName(s.id,s.name)
 function openService(id:string){if(location.hash!==serviceHash(id))location.hash=serviceHash(id);setSelectedService(id);setPage('services');setExpandedMedia(undefined);if(compact||narrow)setDrawer(false);window.scrollTo(0,0)}
 const resources=useServiceResources(!!selectedService&&selectedService!=="dotmail"&&selectedService!=="webdav"&&!!data)
 const confirmAllowed=!!(confirm&&canControl&&data&&!busyFor(confirm.id)&&actionAllowed(data,confirm.id,confirm.action))
 const widget=/^#widget\/([1-9]|[12]\d|3[0-7])$/.exec(route)
 const panel=widget?[Number(widget[1])]:panels[route]
 const current=selectedService?serviceHash(selectedService):page==='devices'?'#tools':page==='settings'?'#settings':groups.flat().some(([url])=>url===route)||widget?route:'#services'
 const tabIndex=current==='#service/dotmail'?3:current==='#settings'?4:['#tools','#adb'].includes(current)?1:['#events','#sync','#service/receiver'].includes(current)?2:0
 const title=widget&&!selectedService?catalog[Number(widget[1])-1].title:groups.flat().find(([url])=>url===current)?.[1]??(active?name(active.s):'服务详情')
 const extras=ordered.filter(({s})=>!groups.flat().some(([url])=>url===serviceHash(s.id)))
 const headings:Record<string,string[]>={
  '#events':['EVENTS / 03','事件调度台','先处理异常，再核验恢复。'],
  '#tools':['DEVICES / 02','设备工作台','查看连接清单，选择设备并使用可用工具。'],
  '#settings':['SETTINGS','设置与服务','调整此浏览器的布局和外观。'],
  '#service/dotmail':['AUTOMATION','自动化','管理任务、版本和执行历史。'],
  '#service/webdav':['WEBDAV','WebDAV 管理','管理服务健康与具体挂载启停分别呈现。'],
  '#service/codex-proxy':['CODEX PROXY','Codex Proxy','额度、健康、模型与接入管理。'],
  '#adb':['ADB / PHONE','ADB 与手机控制','设备在线和 ADB 授权分别显示。'],
  '#sync':['SYNC','剪贴板与通知','按需访问剪贴板、消息和历史通知。'],
  '#resources':['RESOURCES','系统资源','查看主机实时指标和历史趋势。'],
  '#network':['NETWORK','网络与连接','查看访问路径、会话与吞吐。']
 }
 const [eyebrow,heading,sub]=headings[current]??[widget?'WIDGET':'SERVICES',title,'']





 function navigate(next:typeof page){
  const hash='#'+(next==='devices'?'tools':next)
  if(location.hash!==hash)location.hash=hash
  if(narrow||compact)setDrawer(false);setSelectedService(serviceIdFromHash(hash));setExpandedMedia(undefined);setPage(next);window.scrollTo(0,0)
 }
 const tileIds=[...ids,'_resources']
 const visible=visibleTiles(tileIds,prefs)
 const statusCounts=countStates(cards.map(c=>c.s))
 function controlReason(s:Service){
  if(!canControl)return '未授权，请刷新。'
  if(nativeCameraControl(s.id,s.mode))return s.controlPending?'等待设备确认':undefined
  if(!data?.controls.includes(s.id))return s.id==='receiver'?'与后台共用':s.id==='relay'?'不可独立控制':s.id==='codex-proxy'?'不可独立控制':'不可控制'
 }
 function control(s:Service,scope:'global'|'child'='global'){
  const allowed=canControl&&(nativeCameraControl(s.id,s.mode)||data?.controls.includes(s.id))
  const reasonId='wd-control-'+scope+'-'+s.id
  const activeOperation=data?.operations?.find(o=>o.state==='working'&&conflicts(s.id,o.id))??(!data?.operations?data?.operation:undefined)
  const reason=controlReason(s)
   ?? (busyFor(s.id)?(pending[s.id]?labels[pending[s.id]]+'中…':'同一服务资源正在操作。'):undefined)
   ?? (data&&serviceBlocked(data,s.id)?(activeOperation&&Date.now()-activeOperation.at>=300000?'操作反馈已超时，后台仍在核验；未自动重试。':'后台正在核验同一服务资源；未自动重试。'):undefined)
   ?? (data?.degraded?'服务状态暂不可用，请刷新后重试。':undefined)
   ?? (data&&(Date.now()-data.at>=20000||data.at-Date.now()>=5000)?'状态数据已过期，请刷新后重试。':undefined)
   ?? (stateText(s).tone==='error'?(s.detail||s.label||'服务状态异常，具体原因尚未返回。'):undefined)
  return <><div role="group" aria-label={s.name+'操作'} aria-describedby={reason?reasonId:undefined} data-wd-operation-scope={scope}><Space wrap size={[4,4]}>{actions.map(a=>{
   const disabled=!allowed||busyFor(s.id)||!data||!actionAllowed(data,s.id,a)
   return <span key={a} title={reason??(disabled?(a==='start'?'服务已运行或启动条件未满足':'需要服务处于运行状态'):labels[a]+s.name)}><Button data-action={a}
    className='wd-global-action' color={a==='start'?'primary':'default'} variant={a==='start'?'solid':'outlined'} disabled={disabled}
    onClick={()=>a==='start'?void run(s.id,a):setConfirm({id:s.id,name:s.name,action:a})}>{a==='stop'?'关闭':labels[a]}</Button></span>
  })}</Space></div>{reason&&<p className='wd-operation-note' id={reasonId}>{reason}</p>}</>
 }
 return <SidebarProvider className={'wd-console wd-'+(compact?'mobile':'desktop')+(dark?' dark':'')} defaultOpen={!compact}>
 {<Tooltip><TooltipTrigger asChild><button className="wd-toggle" aria-label="菜单" aria-controls="wd-navigation" aria-expanded={compact||narrow?drawer:!drawer} onClick={()=>setDrawer(!drawer)}><MenuIcon/></button></TooltipTrigger><TooltipContent side="right">{((compact||narrow)?drawer:!drawer)?"收起侧栏":"展开侧栏"}</TooltipContent></Tooltip>}

 {<Sidebar id="wd-navigation" role="navigation" aria-label="控制台" collapsible="none" className={drawer?"wd-sidebar wd-shift":"wd-sidebar"} inert={compact||narrow?!drawer:drawer}>
 <SidebarHeader className="h-16 justify-center px-4"><div className="flex items-center gap-2 font-semibold"><img src={import.meta.env.BASE_URL + "assets/watchdog-icon.svg"} width={28} height={28} alt="" />Watching Dot</div></SidebarHeader>
 <SidebarContent>{groups.map((group,i)=><SidebarGroup key={i}>
 <div className="wd-service-sidebar-label">{['工作区','服务详情','系统'][i]}</div><SidebarGroupContent><SidebarMenu>
 {(i===1?[...group,...extras.map(({s})=>[serviceHash(s.id),name(s)])]:group).map(([url,label])=>{
 const Icon=tabs.find(([href])=>href===url)?.[2]??serviceIcons[url]??AppstoreOutlined
 return <SidebarMenuItem key={url}><SidebarMenuButton asChild isActive={current===url}><a href={url} aria-current={current===url?'page':undefined} onClick={()=>{if(narrow||compact)setDrawer(false)}}><Icon aria-hidden/><span>{label}</span>{url.startsWith('#service/')&&prefs.pinned.includes(url.slice(9))&&<Pin size={14} aria-label="已置顶"/>}</a></SidebarMenuButton></SidebarMenuItem>
 })}
 </SidebarMenu></SidebarGroupContent></SidebarGroup>)}</SidebarContent><SidebarFooter className="border-t p-4 text-xs text-muted-foreground">Watching Dot</SidebarFooter></Sidebar>}



 {(compact||narrow)&&drawer&&<button className="wd-scrim" aria-label="关闭菜单" onClick={()=>{setDrawer(false);document.querySelector<HTMLButtonElement>('.wd-toggle')?.focus()}}/>}
 <SidebarInset inert={(compact||narrow)&&drawer} className="wd-page min-w-0 px-4 pt-4 md:px-6 md:pt-6">
 <header className="wd-workspace-header"><div className="ws-crumb">{title}{current==='#services'?' / '+preset:''}</div><div className="glass-actions">
 <Finder services={extras.map(({s})=>[serviceHash(s.id),name(s)])}/>
 <label className="glass-theme">{dark?<Moon/>:<Sun/>}<select aria-label="切换外观" value={theme} onChange={e=>setTheme(e.target.value as ThemeMode)}><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option><option value="oled">OLED 纯黑</option></select></label>
 <Button className="wd-refresh" aria-label="刷新状态" title="立即刷新状态" icon={<ReloadOutlined/>} onClick={()=>setRefresh(v=>v+1)}>{null}</Button></div></header>
 {compact&&<nav className="wd-mobile-nav" aria-label="手机控制台导航">
 <div className="ws-tabs"><i style={{transform:'translateX('+tabIndex*100+'%)'}}/>
 {tabs.map(([href,label,Icon],i)=><a key={href} aria-current={tabIndex===i?'page':undefined} href={href}><Icon aria-hidden/>{label}</a>)}</div></nav>}
 {current!=='#services'&&<div className="ws-heading"><div><small>{eyebrow}</small><h1>{heading}</h1>{sub&&<p>{sub}</p>}</div>
 <div className="ws-actions">
 {current==='#adb'&&<a href="#tools/flip">手机工具</a>}
 {current==='#sync'&&<a href="#tools/clipboard">剪贴板</a>}
 {['#sync'].includes(current)&&<><a href="#messages">互通消息</a><a href="#history">历史通知</a></>}{current==="#events"&&<button onClick={()=>setRefresh(i=>i+1)}>刷新事件</button>}
  {['#resources','#network','#adb','#service/codex-proxy'].includes(current)&&<button className="ios-primary" onClick={()=>setRefresh(v=>v+1)}>刷新状态</button>}
 {current==='#service/webdav'&&<span id="share-actions"/>}
 {current==='#service/dotmail'&&<button className="ios-primary" onClick={()=>setRefresh(v=>v+1)}>刷新任务</button>}
 {current==='#tools'&&<a href="#adb">查看 ADB 清单</a>}
 {selectedService&&!['dotmail','webdav','codex-proxy'].includes(selectedService)&&<a href="#services"><ArrowLeft size={16}/> 工作台</a>}
 </div></div>}


 {page==="settings"?<div className="ws-settings"><section className="wd-preferences"><h2>外观</h2>
 <label>布局模式 <select aria-label="布局模式" value={mode} onChange={e=>{const value=e.target.value as Layout;setDrawer(false);setMode(value);try{localStorage.setItem('wd.layout',value)}catch{}}}><option value="auto">自动跟随浏览器</option><option value="mobile">移动</option><option value="desktop">桌面</option></select></label>
 <output aria-live="polite">当前布局 · {compact?'移动':'桌面'}</output>
 <label className="text-xs flex items-center gap-1">外观 <select aria-label="外观主题" className="rounded-lg border border-wd-line bg-wd-card px-2 min-h-9 text-sm" value={theme} onChange={e=>setTheme(e.target.value as ThemeMode)}><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色</option><option value="oled">OLED 纯黑</option></select></label><div className="ios-line">设计语言 <span>Liquid Glass</span></div><p>动画 · 自动适应系统减少动态设置</p><a href="#services">编辑工作区 ›</a><ReleaseNotes/></section><section><h2>服务管理</h2>{ordered.map(({s})=><a key={s.id} href={serviceHash(s.id)}>{name(s)}<ServiceState service={s}/></a>)}<a href="#shortcuts">管理服务快捷入口 ›</a></section></div>:page==="devices"?<>
  {!canControl&&<Alert type="warning" className="mb-3" message="页面无法核验操作，请重新打开控制台。"/>}
  {error&&<Alert type="error" className="mb-3" message={error} action={<Button onClick={()=>setRefresh(i=>i+1)}>重试</Button>}/>}
  {route.startsWith('#tools/')?<Devices/>:<DeviceDesk data={data}><details className="full"><summary>设备工具与诊断</summary><Devices/></details></DeviceDesk>}
 </>:<>
 {data&&!canControl&&<Alert className="mb-3" message="当前页面无法核验操作，请刷新控制台。" type="warning" showIcon/>}
 {receipt&&<Alert role="alert" className="mb-3" message={receipt} type="warning" showIcon action={<Button onClick={()=>setReceipt('')}>知道了</Button>}/>}
 {toast&&<div role="status" aria-live="polite" className="wd-toast">{toast.message}</div>}
 {confirm&&<Modal open title={labels[confirm.action]+'「'+confirm.name+'」？'} footer={<><Button onClick={()=>setConfirm(undefined)}>取消</Button><Button danger disabled={!confirmAllowed} onClick={()=>void run(confirm.id,confirm.action)}>确认{labels[confirm.action]}</Button></>} onCancel={()=>setConfirm(undefined)}>{!confirmAllowed&&<Alert type="warning" role="alert" message="当前状态已变更，请取消并刷新后重试。"/>}<p>{confirm.action==='stop'?'正在使用此服务的连接可能中断。':'重启期间服务会暂时中断，正在进行的任务可能失败。'}</p></Modal>}
 {error?<Alert type="error" showIcon message={error} action={<Button onClick={()=>setRefresh(i=>i+1)}>重试</Button>}/>:!data?<Flex align="center" gap="small" role="status"><Spin size="small"/><Typography.Text type="secondary">正在读取服务状态…</Typography.Text></Flex>:<>

 {!selectedService?["#resources","#events","#adb","#sync","#network"].includes(current)?<Composition key={current} route={current} data={data} reload={refresh} control={control}><Suspense fallback={<Spin/>}><Resources key={refresh}/></Suspense></Composition>:current!=='#shortcuts'?<Board key={current+preset} preset={preset} choose={choose} panel={panel} data={data} reload={refresh} control={control}/>:<>
 <section aria-label="主页磁贴">
 <div className="wd-section-heading"><h2>服务快捷入口</h2><Button onClick={()=>setArranging(v=>!v)}>{arranging?'完成':'管理服务入口'}</Button></div>
 {unsaved&&<p role="alert">浏览器无法保存布局，刷新后可能丢失。</p>}
 {arranging&&<p className="mb-3 text-sm text-muted-foreground">布局保存在此浏览器。置顶项排在前面，隐藏磁贴后仍可从菜单访问。</p>}
 {!arranging&&!visible.length&&<Empty description="已隐藏全部磁贴，可通过自定义磁贴重新添加。"/>}
 <div className="wd-tiles">{(arranging?orderedServiceIds(tileIds,prefs):visible).map(id=>{
   const service=cards.find(c=>c.s.id===id)?.s
   const title=service?name(service):'资源监控'
   const pinned=prefs.pinned.includes(id),shown=visible.includes(id)
   if(arranging)return <article className="wd-tile" key={id}>
    <label className="flex items-center gap-3"><input type="checkbox" checked={shown} onChange={()=>setPrefs(p=>toggleTile(p,id))}/>{title}</label>
    <div className="flex gap-2">
     <Button aria-label={(pinned?'取消置顶':'置顶')+title} aria-pressed={pinned} icon={<Pin/>} onClick={()=>setPrefs(p=>toggleServicePin(p,id))}/>
     {([-1,1] as const).map(d=><Button key={d} aria-label={(d===-1?'上移':'下移')+title} icon={d===-1?<ArrowUp/>:<ArrowDown/>} disabled={!shown||moveService(prefs,visible,id,d)===prefs} onClick={()=>setPrefs(p=>moveService(p,visible,id,d))}/>)}
    </div>
   </article>
   if(!service)return <aside className="wd-tile-wide" key={id}><ProCard className="wd-resource-section" data-wd-global-resources="true" bordered><details onToggle={e=>setFull(e.currentTarget.open)}><summary className="cursor-pointer">完整资源监控</summary>{full&&<Suspense fallback={<Spin/>}><Resources/></Suspense>}</details></ProCard></aside>
   return <a key={id} className="wd-tile" href={serviceHash(id)} onClick={e=>{if(!e.ctrlKey&&!e.metaKey&&!e.shiftKey&&!e.altKey&&e.button===0){e.preventDefault();openService(id)}}}>
    <div className="flex items-center justify-between gap-2"><ServiceTitle id={id} name={title}/>{pinned?<Pin size={16}/>:<ChevronRight size={16}/>}</div>
    <div className="flex flex-wrap items-center gap-2"><ServiceState service={service}/>{service.label&&service.label!==service.status&&service.label!==stateText(service).text&&<small>{service.label}</small>}</div>
   </a>
 })}</div></section></>:<div className="wd-service-workspace wd-detail-workspace"><section className="wd-workspace-registry">
 {selectedService==="dotmail"?<Dotmail key={refresh}/>:selectedService&&!active&&<Empty description="服务暂不可用"/>}
 {selectedService==='codex-proxy'&&active&&<Composition route={current} data={data} reload={refresh} control={control}/>}
 {selectedService==='webdav'&&active&&<div className="ios-grid"><Panel wide title="WebDAV 管理服务"><div className="ios-line">管理状态独立于各挂载的启停。<ServiceState service={active.s}/></div></Panel><Panel wide title="挂载目录"> {active.s.id==="webdav"&&<Suspense fallback={<Spin size="small"/>}><DavMounts blocked={!canControl||data.degraded||stateText(active.s).tone==='error'||busyFor("webdav")||!!data&&serviceBlocked(data,"webdav")}/></Suspense>}</Panel></div>}
  <Row gutter={{xs:12,lg:24}} className="wd-service-grid" aria-label="服务列表">{(active?[active]:[]).map(({s,children,relay})=><Col xs={24} lg={24} xl={24} className="wd-service-column" key={s.id}><details open={!["webdav","codex-proxy"].includes(s.id)}><summary>服务管理与日志</summary><ProCard className="wd-service-card" data-wd-service={s.id} title={<ServiceTitle id={s.id} name={name(s)}/>} extra={<span aria-label={s.name+'运行状态'}><ServiceState service={s}/></span>} bordered>
 {s.id!=='webdav'&&(data.controls.includes(s.id)||nativeCameraControl(s.id,s.mode))&&<div className="wd-service-actions">{control(s)}</div>}
 <div aria-label={name(s)+'详情'}>
 {s.id==='receiver'&&<><Segmented value={page==='history'?'history':'messages'} options={[{label:'互通消息',value:'messages'},{label:'历史通知',value:'history'}]} onChange={v=>navigate(v)}/><Messages key={page==='history'?'history':'messages'} embedded history={page==='history'}/></>}
  {(s.detail||s.label||s.id==="receiver"||s.id==="codex-proxy"||s.id==="webdav"||s.id==="obs-camera"||s.id==="obs-desktop"||children.length>0)&&<div className="wd-service-panel" aria-label={s.name+'专属参数'}>
  {(s.detail||s.label)&&<Typography.Text type="secondary" aria-label="状态说明">{[s.label,s.detail].filter(Boolean).join(' · ')}</Typography.Text>}
 {s.id==="receiver"&&<WindowsBannerSetting compact/>}

 {s.id==="codex-proxy"&&<Suspense fallback={<Spin/>}><CodexProxyPanel/></Suspense>}

 {(s.id==="obs-camera"||s.id==="obs-desktop")&&(()=>{
   const channel=s.id==="obs-camera"?"camera":"desktop"
   return <>{channel==='camera'&&<div aria-label="直播转发状态"><Space wrap><Typography.Text>直播转发</Typography.Text>{relay?<ServiceState service={relay}/>:<Typography.Text type="secondary">状态未确认</Typography.Text>}</Space>{relay?.detail&&<p className="mt-1 text-sm">{relay.detail}</p>}</div>}
   <Space wrap><Button onClick={()=>setExpandedMedia(expandedMedia===channel?undefined:channel)}>{expandedMedia===channel?"收起直播":channel==='camera'?"实时监控":"画面与录像"}</Button>{channel==='camera'&&<PhoneArchive/>}</Space>
   <p>最早留存：{reports[channel]?.retained??"暂无"}</p>
   {expandedMedia===channel&&<MediaPane only={channel}/>}</>
 })()}
 {children.map(c=><section className="rounded-xl border border-wd-line p-3" key={c.id} aria-label={c.name}><h3 className="font-semibold">{c.name}</h3><ServiceState service={c}/>{c.detail&&<Typography.Text type="secondary" style={{display:'block'}}>{c.detail}</Typography.Text>}{control(c,'child')}<ServiceLog id={c.id}/></section>)}
 </div>}
 <ServiceLog id={s.id}/>
 {s.id!=="webdav"&&<Descriptions className="wd-resources" title={s.id==='receiver'?'资源占用（WD 后端）':s.id==='obs-camera'?'资源占用（Big 网关）':'资源占用'} size="small" column={compact?2:3} colon={false}
 items={([['cpu','CPU','%'],['gpu','GPU','%'],['memMiB','内存',' MiB'],['vramMiB','显存',' MiB']] as const).map(([metric,label,unit])=>{
   const value=serviceMetric(resources,metric,s.id)
   return {key:metric,label:((metric==='gpu'||metric==='vramMiB')&&s.id==='obs-desktop')?label+'（进程峰值）':label,children:value===undefined?'未采集':value.toFixed(1)+unit}
 })}/>}
 </div>
 </ProCard></details></Col>)}</Row></section>
 </div>}</>}
 </>}</SidebarInset></SidebarProvider>
}
function ConsoleEntry(){
 const state=React.useSyncExternalStore(consoleSession.subscribe,consoleSession.snapshot)
 if(state==='open')return <App/>
 return <main className="grid min-h-dvh place-items-center p-6">
   <section className="max-w-md space-y-5" role="alert">
     <img src={import.meta.env.BASE_URL+'assets/watchdog-icon.svg'} width="48" height="48" alt="Watching Dot"/>
     <h1 className="text-2xl font-semibold">{state==='disabled'?'Web 控制台已关闭':'当前会话未获授权'}</h1>
     <p className="leading-relaxed text-muted-foreground">{state==='disabled'
      ?'此页面已停止更新，无法继续操作。请在 Big 重新开启 Web 入口后，从受信入口重新登录。'
      :'此页面已停止更新。请从受信入口重新登录。'}</p>
   </section>
 </main>
}
createRoot(document.getElementById('root')!).render(<ConsoleEntry/>)
