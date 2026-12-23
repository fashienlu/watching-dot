import {Tooltip,TooltipContent,TooltipTrigger} from './components/ui/tooltip'
/// <reference types="vite/client" />
import React,{useEffect,useRef,useState,lazy,Suspense} from 'react'
import {createRoot} from 'react-dom/client'
import {SidebarProvider,Sidebar,SidebarHeader,SidebarContent,SidebarGroup,SidebarGroupContent,SidebarFooter,SidebarMenu,SidebarMenuItem,SidebarMenuButton,SidebarInset} from './components/ui/sidebar'
import {consoleSession} from './console-session'
import {Overview,ServiceTitle} from './overview'
import {Alert,Button,Col,Collapse,Descriptions,Empty,Flex,List,Modal,Row,Segmented,Space,Spin,Tag,Typography,ProCard} from './shadcn-controls'
import {PanelsTopLeft as AppstoreOutlined,Menu as MenuIcon,RotateCw as ReloadOutlined,Wrench as ToolOutlined} from 'lucide-react'
import {loadStatus,type Action,type Snapshot} from './status'
import {actionAllowed,nativeCameraControl,submitAction,validToken} from './actions'
import './theme.css'
import {type ThemeMode,loadTheme,themeIsDark,applyTheme} from './theme-mode'
import ReleaseNotes from './release-notes'
import {serviceCards,stateText} from './service-cards'
import {useServiceResources,serviceMetric} from './service-resources'
import type {Service} from './status'
import MediaPane,{useMediaReports} from './media'
import {controlMedia} from './media-controls'
import Devices from './devices'
import PhoneArchive from './phone-archive'
import Messages,{WindowsBannerSetting} from './messages'
const Resources=lazy(()=>import('./resources'))
const CodexProxyPanel=lazy(()=>import('./codex-proxy'))
const DavMounts=lazy(()=>import('./dav-mounts-panel'))

const labels:Record<Action,string>={start:'启动',stop:'停止',restart:'重启'}
const actions=Object.keys(labels) as Action[]
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
const pause=(ms:number)=>new Promise<void>(resolve=>setTimeout(resolve,ms))

function ServiceState({service,waiting}:{service:Service;waiting:boolean}){
 const state=stateText(service)
 return <Tag className="wd-status-tag" color={waiting?'processing':state.tone==='ok'?'success':state.tone==='error'?'error':'default'}>{waiting?'等待确认':state.text}</Tag>
}
function App(){
 const [page,setPage]=useState<"services"|"media"|"resources"|"devices"|"messages"|"history">("services")
 const [openCards,setOpenCards]=useState<string[]>([])
 function setCardOpen(id:string,open:boolean){
  setOpenCards(items=>open?[...new Set([...items,id])]:items.filter(key=>key!==id))
  if(!open){
   if(id==='receiver'&&(page==='messages'||page==='history'))setPage('services')
   if(id==='obs-camera'&&expandedMedia==='camera'||id==='obs-desktop'&&expandedMedia==='desktop')setExpandedMedia(undefined)
  }
 }
 const [expandedMedia,setExpandedMedia]=useState<"camera"|"desktop">()
 const [theme,setTheme]=useState<ThemeMode>(loadTheme)
 const [systemDark,setSystemDark]=useState(()=>matchMedia('(prefers-color-scheme: dark)').matches)
 const dark=themeIsDark(theme,systemDark)
 const [drawer,setDrawer]=useState(false)
 const [compact,setCompact]=useState(()=>matchMedia('(max-width: 991px)').matches)
 useEffect(()=>{const mq=matchMedia('(max-width: 991px)');const sync=()=>setCompact(mq.matches);mq.addEventListener('change',sync);return()=>mq.removeEventListener('change',sync)},[])
 useEffect(()=>{const m=matchMedia('(prefers-color-scheme: dark)');const f=()=>setSystemDark(m.matches);m.addEventListener('change',f);return()=>m.removeEventListener('change',f)},[])
 useEffect(()=>{applyTheme(theme,dark)},[theme,dark])
 useEffect(()=>{setDrawer(false)},[compact])
 useEffect(()=>{
   if(!compact||!drawer)return
   const previous=document.body.style.overflow
   document.body.style.overflow='hidden'
   document.querySelector<HTMLAnchorElement>('.wd-sidebar [aria-current]')?.focus({preventScroll:true})
   const close=(e:KeyboardEvent)=>{if(e.key==="Escape"){setDrawer(false);document.querySelector<HTMLButtonElement>(".wd-toggle")?.focus()}}
   window.addEventListener("keydown",close)
   return ()=>{document.body.style.overflow=previous;window.removeEventListener("keydown",close)}
 },[compact,drawer])
 const [data,setData]=useState<Snapshot>()
 const [error,setError]=useState('')
 const [refresh,setRefresh]=useState(0)
 const [pending,setPending]=useState<string>()
 const [receipt,setReceipt]=useState('')
 const [toast,setToast]=useState<{message:string}>()
 useEffect(()=>{
  if(!toast)return
  const timer=window.setTimeout(()=>setToast(undefined),3200)
  return ()=>window.clearTimeout(timer)
 },[toast])
 const [confirm,setConfirm]=useState<{id:string;name:string;action:Action}>()
 const actionRun=useRef<AbortController|null>(null)
 useEffect(()=>()=>actionRun.current?.abort(),[])
 useEffect(()=>{
  const stop=new AbortController(); let busy=false
  async function update(){
   if(busy||document.hidden)return
   busy=true
   try{const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)])); if(!stop.signal.aborted){setData(s);setError('')}}catch(e){if(!stop.signal.aborted){setData(undefined);setError(e instanceof Error?e.message:'无法读取服务状态')}}finally{busy=false}
  }
  void update(); const tick=setInterval(update,5000); document.addEventListener('visibilitychange',update);window.addEventListener('pageshow',update)
  return()=>{stop.abort(); clearInterval(tick);document.removeEventListener('visibilitychange',update);window.removeEventListener('pageshow',update)}
 },[refresh,page])
 async function run(id:string,action:Action){
  if(actionRun.current)return
  if(!data||!validToken(token())||!actionAllowed(data,id,action)){
   setConfirm(undefined);setReceipt('状态或权限已变更，本次操作未发送。请刷新后重试。');return
  }
  const stop=new AbortController()
  actionRun.current=stop;setPending(id);setReceipt('');setToast(undefined);setConfirm(undefined)
  try{
   if(nativeCameraControl(id,data?.services.find(s=>s.id===id)?.mode)){
    setReceipt(await controlMedia(action,token(),stop.signal))
    return
   }
   const at=await submitAction(id,action,token(),stop.signal)
   const deadline=Date.now()+150000
   while(Date.now()<deadline&&!stop.signal.aborted){
    await pause(1100)
    const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)]));setData(s)
    const o=s.operation
    if(!o||o.state==='working')continue
    if(o.id!==id||o.action!==action||o.at<at)throw new Error('未能确认本次操作；未自动重试')
    if(o.state==='done'){setToast({message:labels[action]+'已确认'});return}
    if(o.state==='error')throw new Error(labels[action]+'未成功；请检查服务状态')
   }
   if(!stop.signal.aborted)throw new Error('等待确认超时；未自动重试')
  }catch(e){if(!stop.signal.aborted)setReceipt(e instanceof Error?e.message:'未能确认操作；未自动重试')}finally{
   if(actionRun.current===stop){actionRun.current=null;if(!stop.signal.aborted){setPending(undefined);setRefresh(i=>i+1)}}
  }
 }
 const {reports}=useMediaReports(page!=="devices"&&(openCards.includes('obs-camera')||openCards.includes('obs-desktop')))
 const canControl=validToken(token())
 const cards=serviceCards(data?.services??[])
 const resources=useServiceResources(page!=="devices"&&!!data)
 const confirmAllowed=!!(confirm&&canControl&&data&&!pending&&actionAllowed(data,confirm.id,confirm.action))
 const navPage=page==="devices"?"devices":"services"
 function navigate(next:"devices"|"services"){if(!pending){if(compact&&drawer){setDrawer(false);document.querySelector<HTMLButtonElement>('.wd-toggle')?.focus({preventScroll:true})}setPage(next);window.scrollTo(0,0)}}
 const statusCounts=cards.reduce((acc,{s})=>{acc[stateText(s).tone]++;return acc},{ok:0,error:0,muted:0})
 function controlReason(s:Service){
  if(!canControl)return '缺少操作校验，请刷新控制台。'
  if(nativeCameraControl(s.id,s.mode))return s.controlPending?'等待中兴手机确认上一条操作。':undefined
  if(!data?.controls.includes(s.id))return s.id==='receiver'?'互通集成在控制台后台，未接独立启停。':s.id==='relay'?'推流进程还没接入控制台启停。':s.id==='codex-proxy'?'已接入代理健康检查，未接入进程启停。':'此服务未开放启动、停止或重启。'
 }
 function control(s:Service,scope:'global'|'mount'|'child'='global'){
  const allowed=canControl&&(nativeCameraControl(s.id,s.mode)||data?.controls.includes(s.id))
  const reasonId='wd-control-'+scope+'-'+s.id
  const reason=controlReason(s)
   ?? (pending?'正在等待上一次操作结果。':undefined)
   ?? (data?.operation?.state==='working'?'后台正在执行服务操作。':undefined)
   ?? (data?.degraded?'服务状态暂不可用，请刷新后重试。':undefined)
   ?? (data&&(Date.now()-data.at>=20000||data.at-Date.now()>=5000)?'状态数据已过期，请刷新后重试。':undefined)
   ?? (stateText(s).tone==='error'?'服务异常，恢复正常后才能操作。':undefined)
  return <><div role="group" aria-label={s.name+'操作'} aria-describedby={reason?reasonId:undefined} data-wd-operation-scope={scope}><Space wrap size={[4,4]}>{actions.map(a=>{
   const disabled=!allowed||!!pending||!data||!actionAllowed(data,s.id,a)
   return <span key={a} title={reason??(disabled?(a==='start'?'服务已运行或启动条件未满足':'需要服务处于运行状态'):labels[a]+s.name)}><Button data-action={a}
    className='wd-global-action' color={a==='start'?'primary':'default'} variant={a==='start'?'solid':'outlined'} disabled={disabled}
    onClick={()=>a==='start'?void run(s.id,a):setConfirm({id:s.id,name:s.name,action:a})}>{scope==='mount'&&a==='stop'?'暂停':a==='stop'?'关闭':labels[a]}</Button></span>
  })}</Space></div>{reason&&<p className='wd-operation-note' id={reasonId}>{reason}</p>}</>
 }
 return <SidebarProvider className={dark?'wd-console dark':'wd-console'} defaultOpen={!compact}>
 <Tooltip><TooltipTrigger asChild><button className="wd-toggle" aria-label="菜单" aria-controls="wd-navigation" aria-expanded={compact?drawer:!drawer} onClick={()=>setDrawer(!drawer)}><MenuIcon/></button></TooltipTrigger><TooltipContent side="right">{(compact?drawer:!drawer)?"收起侧栏":"展开侧栏"}</TooltipContent></Tooltip>
 {compact&&drawer&&<button className="wd-scrim" aria-label="关闭菜单" onClick={()=>setDrawer(false)}/>}
 <Sidebar id="wd-navigation" role="navigation" aria-label="控制台" collapsible="none" className={drawer?"wd-sidebar wd-shift":"wd-sidebar"} inert={compact?!drawer:drawer}>
 <SidebarHeader className="h-16 justify-center px-4"><div className="flex items-center gap-2 font-semibold"><img src={import.meta.env.BASE_URL + "assets/watchdog-icon.svg"} width={28} height={28} alt="" />Watching Dot</div></SidebarHeader>
 <SidebarContent><SidebarGroup><SidebarGroupContent><SidebarMenu>
 {([{id:'services',label:'服务',Icon:AppstoreOutlined},{id:'devices',label:'工具',Icon:ToolOutlined}] as const).map(({id,label,Icon})=>
  <SidebarMenuItem key={id}><SidebarMenuButton asChild isActive={navPage===id}><a href={id==='devices'?'#tools':'#services'} aria-current={navPage===id?'page':undefined} aria-disabled={!!pending} onClick={e=>{e.preventDefault();navigate(id)}}><Icon aria-hidden/><span>{label}</span></a></SidebarMenuButton></SidebarMenuItem>)}
 </SidebarMenu></SidebarGroupContent></SidebarGroup></SidebarContent><SidebarFooter className="border-t p-4 text-xs text-muted-foreground">Big 控制台</SidebarFooter></Sidebar>
 <SidebarInset inert={compact&&drawer} className="wd-page min-w-0 px-4 pt-4 md:px-6 md:pt-6">
 <header className="mb-4 flex flex-wrap items-start justify-between gap-2"><div><p className="wd-eyebrow">BIG / WATCHING DOT</p><h1 className="text-xl font-semibold tracking-tight md:text-2xl">{page==="devices"?"设备工具":"服务总览"}</h1></div><div className="flex flex-wrap items-center gap-2"><label className="text-xs flex items-center gap-1">外观 <select aria-label="外观主题" className="rounded-lg border border-wd-line bg-wd-card px-2 min-h-9 text-sm" value={theme} onChange={e=>setTheme(e.target.value as ThemeMode)}><option value="system">跟随系统</option><option value="light">浅色</option><option value="dark">深色 AMOLED</option></select></label><ReleaseNotes/><Button aria-hidden={page==="devices"} disabled={page==="devices"} className="wd-refresh" aria-label="刷新状态" title="立即刷新状态" icon={<ReloadOutlined/>} onClick={()=>setRefresh(v=>v+1)}>{compact?"刷新":"刷新状态"}</Button></div></header>
 {compact&&<nav className="wd-mobile-nav" aria-label="手机控制台导航"><Segmented block size="large" value={navPage}
  options={[{label:"服务",value:"services",icon:<AppstoreOutlined/>},{label:"工具",value:"devices",icon:<ToolOutlined/>}]} disabled={!!pending} onChange={navigate}/></nav>}
 {page==="devices"?<>
  {!canControl&&<Alert type="warning" className="mb-3" message="页面无法核验操作，请重新打开控制台。"/>}
  {error&&<Alert type="error" className="mb-3" message={error} action={<Button onClick={()=>setRefresh(i=>i+1)}>重试</Button>}/>}
  <Devices/>
 </>:<>
 {data&&!canControl&&<Alert className="mb-3" message="当前页面无法核验操作，请刷新控制台。" type="warning" showIcon/>}
 {receipt&&<Alert role="alert" className="mb-3" message={receipt} type="warning" showIcon action={<Button onClick={()=>setReceipt('')}>知道了</Button>}/>}
 {toast&&<div role="status" aria-live="polite" className="wd-toast">{toast.message}</div>}
 {confirm&&<Modal open title={labels[confirm.action]+'「'+confirm.name+'」？'} footer={<><Button onClick={()=>setConfirm(undefined)}>取消</Button><Button danger disabled={!confirmAllowed} onClick={()=>void run(confirm.id,confirm.action)}>确认{labels[confirm.action]}</Button></>} onCancel={()=>setConfirm(undefined)}>{!confirmAllowed&&<Alert type="warning" role="alert" message="当前状态已变更，请取消并刷新后重试。"/>}<p>{confirm.action==='stop'?'正在使用此服务的连接可能中断。':'重启期间服务会暂时中断，正在进行的任务可能失败。'}</p></Modal>}
 {error?<Alert type="error" showIcon message={error} action={<Button onClick={()=>setRefresh(i=>i+1)}>重试</Button>}/>:!data?<Flex align="center" gap="small" role="status"><Spin size="small"/><Typography.Text type="secondary">正在读取服务状态…</Typography.Text></Flex>:<>
 <Overview counts={statusCounts} at={data.at}/>
 <div className="wd-section-heading"><h2>服务管理</h2><span>{cards.length} 项服务</span></div>
 {!cards.length&&<Empty description="没有已登记的服务"/>}
 <Row gutter={{xs:12,lg:24}} className="wd-service-grid" aria-label="服务列表">{cards.map(({s,mounts,children,relay})=><Col xs={24} lg={24} xl={12} className="wd-service-column" key={s.id}><ProCard className="wd-service-card" data-wd-service={s.id} title={<ServiceTitle id={s.id} name={s.name}/>} extra={<span aria-label={s.name+'运行状态'}><ServiceState service={s} waiting={pending===s.id}/></span>} bordered>
 <div className="wd-service-actions">{control(s)}</div>
 {s.id==='codex-proxy' && import.meta.env.VITE_WD_TAIL_DNS==='wd-example.invalid' && <div className="wd-service-panel"><a href="https://wd-example.invalid/codex/v1/models" target="_blank" rel="noopener noreferrer">HTTPS API: https://wd-example.invalid/codex/v1</a></div>}
 <Collapse size="small" ghost expandIconPosition="end" destroyOnHidden className="wd-service-collapse"
  activeKey={openCards.includes(s.id)?[s.id]:[]} onChange={keys=>setCardOpen(s.id,keys.length>0)}
  items={[{key:s.id,label:s.id==='codex-proxy'?'代理用量、Key 与明细':s.id==='receiver'?'消息与通知设置':'服务参数与资源',children:<div aria-label={s.name+'详情'}>
  {(s.detail||s.label||s.id==="receiver"||s.id==="codex-proxy"||s.id==="webdav"||mounts.length>0||s.id==="obs-camera"||s.id==="obs-desktop"||children.length>0)&&<div className="wd-service-panel" aria-label={s.name+'专属参数'}>
  {(s.detail||s.label)&&<Typography.Text type="secondary" aria-label="状态说明">{[s.label,s.detail].filter(Boolean).join(' · ')}</Typography.Text>}
 {s.id==="receiver"&&<><WindowsBannerSetting compact/><div className="flex flex-wrap gap-2"><Button disabled={!!pending} aria-expanded={page==="messages"} onClick={()=>setPage(page==="messages"?"services":"messages")}>{page==="messages"?"收起互通对话":"打开互通对话"}</Button><Button disabled={!!pending} aria-expanded={page==="history"} onClick={()=>setPage(page==="history"?"services":"history")}>{page==="history"?"收起历史通知":"打开历史通知"}</Button></div>{page==="messages"&&<Messages embedded/>}{page==="history"&&<Messages history/>}</>}
 {s.id==="codex-proxy"&&<Suspense fallback={<Spin/>}><CodexProxyPanel/></Suspense>}
 {mounts.length>0&&<List size="small" header="已共享路径" aria-label="WebDAV 已挂载目录" dataSource={mounts} renderItem={m=>{
  const c=m.id==='webdav-c', state=stateText(m), url=new URL('/',location.href)
  url.protocol='https:';url.port=c?'18443':'18444'
  return <List.Item key={m.id}><Space wrap>
    <strong>{c?'LOCAL_PATH_REQUIRED':'LOCAL_PATH_REQUIRED'}</strong><Tag color={state.tone==='ok'?'success':state.tone==='error'?'error':undefined}>{state.text}</Tag>
    {control({...m,name:c?'C 盘':'D 盘'},'mount')}
    {state.tone==='ok'&&<Button href={url.href} target="_blank" rel="noopener noreferrer">打开目录</Button>}
  </Space></List.Item>
 }}/>}
 {s.id==="webdav"&&<Suspense fallback={<Spin size="small"/>}><DavMounts blocked={!canControl||!!pending}/></Suspense>}
 {(s.id==="obs-camera"||s.id==="obs-desktop")&&(()=>{
   const channel=s.id==="obs-camera"?"camera":"desktop"
   return <>{channel==='camera'&&<div aria-label="直播转发状态"><Space wrap><Typography.Text>直播转发</Typography.Text>{relay?<ServiceState service={relay} waiting={false}/>:<Typography.Text type="secondary">状态未确认</Typography.Text>}</Space>{relay?.detail&&<p className="mt-1 text-sm">{relay.detail}</p>}</div>}
   <Space wrap><Button disabled={!!pending} onClick={()=>setExpandedMedia(expandedMedia===channel?undefined:channel)}>{expandedMedia===channel?"收起直播":channel==='camera'?"查看实时监控":"查看实时画面与录像"}</Button>{channel==='camera'&&<PhoneArchive/>}</Space>
   <p>最早留存：{reports[channel]?.retained??"暂不可查"}</p>
   {expandedMedia===channel&&<MediaPane only={channel}/>}</>
 })()}
 {children.map(c=><section className="rounded-xl border border-wd-line p-3" key={c.id} aria-label={c.name}><h3 className="font-semibold">{c.name}</h3><ServiceState service={c} waiting={pending===c.id}/>{c.detail&&<Typography.Text type="secondary" style={{display:'block'}}>{c.detail}</Typography.Text>}{control(c,'child')}</section>)}
 </div>}
 <Descriptions className="wd-resources" title={s.id==='receiver'?'资源开销 · 与控制台共用后台':s.id==='obs-camera'?'资源开销 · Big 网关与转发（录像在中兴，不计手机开销）':'资源开销'} size="small" column={compact?2:3} colon={false}
 items={([['cpu','CPU','%'],['gpu','GPU','%'],['memMiB','内存',' MiB'],['vramMiB','显存',' MiB'],['diskReadKiBps','磁盘读',' KiB/s'],['netRxKiBps','网络收',' KiB/s'],['diskWriteKiBps','磁盘写',' KiB/s'],['netTxKiBps','网络发',' KiB/s']] as const).map(([metric,label,unit])=>{
   const value=serviceMetric(resources,metric,s.id)
   return {key:metric,label:((metric==='gpu'||metric==='vramMiB')&&['obs-desktop','webdav'].includes(s.id))?label+'（进程峰值）':label,children:value===undefined?'暂未采到':value.toFixed(1)+unit}
 })}/>
 </div>}]}/>
 </ProCard></Col>)}</Row></>}
 <ProCard className="wd-resource-section" data-wd-global-resources="true" bordered><Suspense fallback={<Spin/>}><Resources/></Suspense></ProCard>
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
