/// <reference types="vite/client" />
import React,{useEffect,useRef,useState,lazy,Suspense} from 'react'
import {createRoot} from 'react-dom/client'
import {SidebarProvider,Sidebar,SidebarHeader,SidebarContent,SidebarGroup,SidebarGroupContent,SidebarFooter,SidebarMenu,SidebarMenuItem,SidebarMenuButton,SidebarInset} from './components/ui/sidebar'
import {Alert,Badge,Button,Col,Collapse,Descriptions,Empty,Flex,List,Modal,Row,Segmented,Space,Spin,Tag,Typography,ProCard} from './shadcn-controls'
import {PanelsTopLeft as AppstoreOutlined,Menu as MenuIcon,RotateCw as ReloadOutlined,Wrench as ToolOutlined} from 'lucide-react'
import {loadStatus,type Action,type Snapshot} from './status'
import {actionAllowed,nativeCameraControl,submitAction,validToken} from './actions'
import './theme.css'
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
   if(id==='receiver'&&page==='messages')setPage('services')
   if(id==='obs-camera'&&expandedMedia==='camera'||id==='obs-desktop'&&expandedMedia==='desktop')setExpandedMedia(undefined)
  }
 }
 const [expandedMedia,setExpandedMedia]=useState<"camera"|"desktop">()
 const [dark,setDark]=useState(()=>matchMedia('(prefers-color-scheme: dark)').matches)
 const [drawer,setDrawer]=useState(false)
 const [compact,setCompact]=useState(()=>matchMedia('(max-width: 991px)').matches)
 useEffect(()=>{const mq=matchMedia('(max-width: 991px)');const sync=()=>setCompact(mq.matches);mq.addEventListener('change',sync);return()=>mq.removeEventListener('change',sync)},[])
 useEffect(()=>{const m=matchMedia('(prefers-color-scheme: dark)');const f=()=>setDark(m.matches);m.addEventListener('change',f);return()=>m.removeEventListener('change',f)},[])
 useEffect(()=>{setDrawer(false)},[compact])
 useEffect(()=>{
   if(!compact||!drawer)return
   const close=(e:KeyboardEvent)=>{if(e.key==="Escape"){setDrawer(false);document.querySelector<HTMLButtonElement>(".wd-toggle")?.focus()}}
   window.addEventListener("keydown",close)
   return ()=>window.removeEventListener("keydown",close)
 },[compact,drawer])
 const [data,setData]=useState<Snapshot>()
 const [error,setError]=useState('')
 const [refresh,setRefresh]=useState(0)
 const [pending,setPending]=useState<string>()
 const [receipt,setReceipt]=useState('')
 const [confirm,setConfirm]=useState<{id:string;name:string;action:Action}>()
 const actionRun=useRef<AbortController|null>(null)
 useEffect(()=>()=>actionRun.current?.abort(),[])
 useEffect(()=>{
  const stop=new AbortController(); let busy=false
  async function update(){
   if(busy||document.hidden||page==="devices")return
   busy=true
   try{const s=await loadStatus(AbortSignal.any([stop.signal,AbortSignal.timeout(6000)])); if(!stop.signal.aborted){setData(s);setError('')}}catch(e){if(!stop.signal.aborted){setData(undefined);setError(e instanceof Error?e.message:'无法读取服务状态')}}finally{busy=false}
  }
  void update(); const tick=setInterval(update,5000); document.addEventListener('visibilitychange',update)
  return()=>{stop.abort(); clearInterval(tick);document.removeEventListener('visibilitychange',update)}
 },[refresh,page])
 async function run(id:string,action:Action){
  if(actionRun.current)return
  const stop=new AbortController()
  actionRun.current=stop;setPending(id);setReceipt('');setConfirm(undefined)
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
    if(o.state==='done'){setReceipt(labels[action]+'已确认');return}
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
 const navPage=page==="devices"?"devices":"services"
 function navigate(next:"devices"|"services"){if(!pending){setDrawer(false);setPage(next);window.scrollTo(0,0)}}
 const statusCounts=cards.reduce((acc,{s})=>{acc[stateText(s).tone]++;return acc},{ok:0,error:0,muted:0})
 function controlReason(s:Service){
  if(!canControl)return '缺少操作校验，请刷新控制台。'
  if(nativeCameraControl(s.id,s.mode))return s.controlPending?'等待中兴手机确认上一条操作。':undefined
  if(!data?.controls.includes(s.id))return s.id==='receiver'?'互通集成在控制台后台，未接独立启停。':s.id==='relay'?'推流进程还没接入控制台启停。':s.id==='codex-proxy'?'已接入代理健康检查，未接入进程启停。':'此服务未开放启动、停止或重启。'
 }
 function control(s:Service,perMount=false){
  const allowed=canControl&&(nativeCameraControl(s.id,s.mode)||data?.controls.includes(s.id))
  const deny=controlReason(s)
  return <><Space wrap size={[4,4]} aria-label={s.name+'控制'}>{actions.map(a=>{
   const disabled=!allowed||!!pending||!data||!actionAllowed(data,s.id,a)
   return <Button key={a} title={deny??(disabled?'等待状态更新或当前动作不可用':undefined)}
    className='wd-global-action' color={a==='start'?'primary':'default'} variant={a==='start'?'solid':'outlined'} disabled={disabled}
    onClick={()=>a==='start'?void run(s.id,a):setConfirm({id:s.id,name:s.name,action:a})}>{perMount&&a==='stop'?'暂停':a==='stop'?'关闭':labels[a]}</Button>
  })}</Space></>
 }
 return <SidebarProvider className={dark?'wd-console dark':'wd-console'} defaultOpen={!compact}>
 <button className="wd-toggle" aria-label="菜单" aria-expanded={compact?drawer:!drawer} onClick={()=>setDrawer(!drawer)}><MenuIcon/></button>
 {compact&&drawer&&<button className="wd-scrim" aria-label="关闭菜单" onClick={()=>setDrawer(false)}/>}
 <Sidebar collapsible="none" className={drawer?"wd-sidebar wd-shift":"wd-sidebar"} inert={compact?!drawer:drawer}>
 <SidebarHeader className="h-16 justify-center px-4"><div className="flex items-center gap-2 font-semibold"><img src={import.meta.env.BASE_URL+"assets/watchdog-icon.svg"} width="28" height="28" alt=""/>Watching Dot</div></SidebarHeader>
 <SidebarContent><SidebarGroup><SidebarGroupContent><SidebarMenu>
 {([{id:'services',label:'服务',Icon:AppstoreOutlined},{id:'devices',label:'工具',Icon:ToolOutlined}] as const).map(({id,label,Icon})=>
  <SidebarMenuItem key={id}><SidebarMenuButton asChild isActive={navPage===id}><a href={id==='devices'?'#tools':'#services'} aria-current={navPage===id?'page':undefined} aria-disabled={!!pending} onClick={e=>{e.preventDefault();navigate(id)}}><Icon aria-hidden/><span>{label}</span></a></SidebarMenuButton></SidebarMenuItem>)}
 </SidebarMenu></SidebarGroupContent></SidebarGroup></SidebarContent><SidebarFooter className="border-t p-4 text-xs text-muted-foreground">Big 控制台</SidebarFooter></Sidebar>
 <SidebarInset inert={compact&&drawer} className="wd-page min-w-0 px-4 pt-4 md:px-6 md:pt-6">
 <header className="mb-4 flex flex-wrap items-start justify-between gap-2"><div><h1 className="text-xl font-semibold tracking-tight md:text-2xl">{page==="devices"?"设备工具":"服务总览"}</h1>{!compact&&<p className="text-sm text-muted-foreground">{page==="devices"?"屏幕、ADB 和文件":"Big 上的服务与资源"}</p>}</div><Button aria-hidden={page==="devices"} disabled={page==="devices"} className="wd-refresh" icon={<ReloadOutlined/>} onClick={()=>setRefresh(v=>v+1)}>{compact?"刷新":"刷新状态"}</Button></header>
 {compact&&<nav className="wd-mobile-nav" aria-label="手机控制台导航"><Segmented block size="large" value={navPage}
  options={[{label:"服务",value:"services",icon:<AppstoreOutlined/>},{label:"工具",value:"devices",icon:<ToolOutlined/>}]} disabled={!!pending} onChange={navigate}/></nav>}
 {page==="devices"?<Devices/>:<>
 {data&&!canControl&&<Alert className="mb-3" message="当前页面无法核验操作，请刷新控制台。" type="warning" showIcon/>}
 {receipt&&<Alert className="mb-3" message={receipt} type="info" showIcon/>}
 {confirm&&<Modal open title="确认服务操作" okText={labels[confirm.action]} cancelText="取消" onCancel={()=>setConfirm(undefined)} onOk={()=>void run(confirm.id,confirm.action)}><p>确认{labels[confirm.action]}「{confirm.name}」？</p></Modal>}
 {error?<Alert type="error" showIcon message={error}/>:!data?<Flex align="center" gap="small" role="status"><Spin size="small"/><Typography.Text type="secondary">正在读取服务状态…</Typography.Text></Flex>:<>
 <ProCard bordered size="small" className="wd-overview">
   <Flex gap={12} align="center" justify="space-between" wrap="wrap" role="status">
    <Space wrap size={[13,4]}><Badge status="success" text={<><span className="wd-status-count">{statusCounts.ok}</span> 个运行中</>}/><Badge status="error" text={<><span className="wd-status-count">{statusCounts.error}</span> 个异常</>}/><Badge status="default" text={<><span className="wd-status-count">{statusCounts.muted}</span> 个未运行</>}/></Space>
    <Typography.Text type="secondary" className="wd-update">更新于 {new Date(data.at).toLocaleTimeString('zh-CN')}</Typography.Text>
   </Flex>
 </ProCard>
 {!cards.length&&<Empty description="没有已登记的服务"/>}
 <Row gutter={{xs:12,lg:24}} className="wd-service-grid" aria-label="服务列表">{cards.map(({s,mounts,children,relay})=><Col xs={24} lg={24} xl={12} className="wd-service-column" key={s.id}><ProCard className="wd-service-card" title={s.name} extra={<ServiceState service={s} waiting={pending===s.id}/>} bordered>
 <div className="wd-service-actions" aria-label={s.name+'操作'}>{control(s)}</div>
 <Collapse size="small" ghost expandIconPosition="end" destroyOnHidden className="wd-service-collapse"
  activeKey={openCards.includes(s.id)?[s.id]:[]} onChange={keys=>setCardOpen(s.id,keys.length>0)}
  items={[{key:s.id,label:'服务专属区',children:<div aria-label={s.name+'详情'}>
  {controlReason(s)&&<Typography.Text type="secondary">{controlReason(s)}</Typography.Text>}
  {(s.detail||s.label||s.id==="receiver"||s.id==="codex-proxy"||s.id==="webdav"||mounts.length>0||s.id==="obs-camera"||s.id==="obs-desktop"||children.length>0)&&<div className="wd-service-panel" aria-label={s.name+'专属参数'}>
  {(s.detail||s.label)&&<Typography.Text type="secondary" aria-label="状态说明">{[s.label,s.detail].filter(Boolean).join(' · ')}</Typography.Text>}
 {s.id==="receiver"&&<><WindowsBannerSetting compact/><Button disabled={!!pending} onClick={()=>setPage(page==="messages"?"services":"messages")}>{page==="messages"?"收起互通对话":"打开互通对话"}</Button>{page==="messages"&&<Messages embedded/>}</>}
 {s.id==="codex-proxy"&&<Suspense fallback={<Spin/>}><CodexProxyPanel/></Suspense>}
 {mounts.length>0&&<List size="small" header="已共享路径" aria-label="WebDAV 已挂载目录" dataSource={mounts} renderItem={m=>{
  const c=m.id==='webdav-c', state=stateText(m), url=new URL('/',location.href)
  url.protocol='https:';url.port=c?'18443':'18444'
  return <List.Item key={m.id}><Space wrap>
    <strong>{c?'C:\\':'D:\\'}</strong><Tag color={state.tone==='ok'?'success':state.tone==='error'?'error':undefined}>{state.text}</Tag>
    {control({...m,name:c?'C 盘':'D 盘'},true)}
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
 {children.map(c=><section className="rounded-xl border border-wd-line p-3" key={c.id} aria-label={c.name}><h3 className="font-semibold">{c.name}</h3><ServiceState service={c} waiting={pending===c.id}/>{c.detail&&<Typography.Text type="secondary" style={{display:'block'}}>{c.detail}</Typography.Text>}{control(c)}</section>)}
 </div>}
 <Descriptions className="wd-resources" title={s.id==='receiver'?'资源开销 · 与控制台共用后台':s.id==='obs-camera'?'资源开销 · Big 转发（录像在中兴）':'资源开销'} size="small" column={compact?2:3} colon={false}
 items={([['cpu','CPU','%'],['gpu','GPU','%'],['memMiB','内存',' MiB'],['vramMiB','显存',' MiB'],['diskReadKiBps','磁盘读',' KiB/s'],['netRxKiBps','网络收',' KiB/s'],['diskWriteKiBps','磁盘写',' KiB/s'],['netTxKiBps','网络发',' KiB/s']] as const).map(([metric,label,unit])=>{
   const value=serviceMetric(resources,metric,s.id)
   return {key:metric,label:((metric==='gpu'||metric==='vramMiB')&&['obs-desktop','webdav'].includes(s.id))?label+'（进程峰值）':label,children:value===undefined?'暂未采到':value.toFixed(1)+unit}
 })}/>
 </div>}]}/>
 </ProCard></Col>)}</Row></>}
 <ProCard className="wd-resource-section" bordered><Suspense fallback={<Spin/>}><Resources/></Suspense></ProCard>
 </>}</SidebarInset></SidebarProvider>
}
createRoot(document.getElementById('root')!).render(<App/>)
