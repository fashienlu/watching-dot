import {consoleFetch} from './console-session.ts'
import React,{useEffect,useRef,useState} from 'react'
import {Alert,Button,Modal,Space} from './shadcn-controls'
import PhoneArchive from './phone-archive'
import {record} from './status'
import {controlMedia,mediaLabel,mediaAllowed,type MediaCommand} from './media-controls'
import {validToken} from './actions'
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
const phases:Record<string,string>={recording:'手机正在录制',stopped:'手机录制已停止',cooling:'手机正在降温',waiting_safe:'等待温度安全',starting:'手机正在启动录制',error:'手机录制异常',offline:'手机离线'}
const endpoints={
 camera:{label:'中兴监控',status:'/api/services/obs-camera/native/status',stream:'/api/services/obs-camera/native/live/index.m3u8'},
 desktop:{label:'桌面录屏',status:'/api/services/obs-desktop/live/status',stream:'/api/services/obs-desktop/live/index.m3u8'}
} as const
type Channel=keyof typeof endpoints
type Report={active:boolean; unknown:boolean; retained:string;wire:Record<string,unknown>}
export function describeMedia(data:unknown,kind:Channel,now=Date.now()):Report{
 if(!record(data))throw new Error('状态格式无效')
 const a=record(data.archive)?data.archive:undefined
 const d=a?.[kind==='camera'?'phone':'desktop']
 const expired=kind==='camera'&&a&&(typeof a.at!=='number'||now-a.at>100000)
 const stamp=record(d)&&typeof d.oldestStartMs==='number'&&Number.isSafeInteger(d.oldestStartMs)&&d.oldestStartMs>=1577836800000&&d.oldestStartMs<=now?new Date(d.oldestStartMs).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false}):null
 const retained=expired?'信息已过期':!record(d)?'暂不可查':d.count===0?'暂无录像':stamp?stamp+' · '+d.count+' 段'+(typeof d.bytes==='number'?' · '+(d.bytes/1073741824).toFixed(2)+' GiB':'')+(typeof d.freeBytes==='number'?' · 剩余 '+(d.freeBytes/1073741824).toFixed(2)+' GiB':''):typeof d.start==='string'?d.start+(typeof d.count==='number'?' · '+d.count+' 段':''):'开始时间未确认'
 const unknown=data.stale===true
 return {active:!unknown&&data[kind==='camera'?'live':'active']===true,unknown,retained,wire:data}
}
export function useMediaReports(enabled:boolean,tick=0){
 const [reports,setReports]=useState<Partial<Record<Channel,Report>>>({})
 const [failed,setFailed]=useState<Channel[]>([])
 useEffect(()=>{
  const stop=new AbortController();let busy=false
  async function update(){if(!enabled||busy||document.hidden)return;busy=true
   const keys=['camera','desktop'] as const
   const result=await Promise.allSettled(keys.map(async k=>{const r=await consoleFetch(endpoints[k].status,{credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([stop.signal,AbortSignal.timeout(6500)])});if(!r.ok)throw Error('HTTP '+r.status);return describeMedia(await r.json(),k)}))
   busy=false;if(stop.signal.aborted)return
   setReports(Object.fromEntries(result.flatMap((x,i)=>x.status==='fulfilled'?[[keys[i],x.value]]:[])))
   setFailed(result.flatMap((x,i)=>x.status==='rejected'?[keys[i]]:[]))
  }
  void update();const timer=setInterval(update,8000);document.addEventListener('visibilitychange',update)
  return()=>{stop.abort();clearInterval(timer);document.removeEventListener('visibilitychange',update)}
 },[tick,enabled])
 return {reports,failed}
}
export default function MediaPane({only}:{only?:Channel}={}){
 const [selected,setSelected]=useState<Channel>()
 const [error,setError]=useState('')
 const [action,setAction]=useState<MediaCommand>(),[working,setWorking]=useState(false),[receipt,setReceipt]=useState(''),[tick,sync]=useState(0)
 const {reports,failed}=useMediaReports(true,tick)
 const activeWrite=useRef<AbortController|null>(null)
 useEffect(()=>()=>activeWrite.current?.abort(),[])
 async function confirm(){
  if(!action||activeWrite.current||!validToken(token()))return
  const c=new AbortController();activeWrite.current=c;setWorking(true);setReceipt('')
  try{
   const text=await controlMedia(action,token(),c.signal)
   if(!c.signal.aborted)setReceipt(text)
  }catch{
   if(!c.signal.aborted)setReceipt('操作未确认，没有自动重试。请核对状态后再操作。')
  }finally{
   if(activeWrite.current===c){activeWrite.current=null;if(!c.signal.aborted){setWorking(false);setAction(undefined);sync(q=>q+1)}}
  }
 }
 const player=useRef<HTMLVideoElement>(null)

 useEffect(()=>{
  const v=player.current;if(!selected||!v)return
  let dead=false,clear=()=>{};setError('')
  const source=endpoints[selected].stream
  const play=()=>{void v.play().catch(()=>{})}
  const fail=()=>{if(!dead)setError('直播暂不可播放，请稍后手动重试')}
  v.addEventListener('error',fail)
  if(v.canPlayType('application/vnd.apple.mpegurl')){v.src=source;play()}
  else void import('hls.js').then(({default:Hls})=>{
   if(dead)return
   if(!Hls.isSupported()){fail();return}
   const h=new Hls({enableWorker:false})
   h.on(Hls.Events.MANIFEST_PARSED,play);h.on(Hls.Events.ERROR,(_event,detail)=>{if(detail.fatal)fail()})
   h.attachMedia(v);h.loadSource(source);clear=()=>h.destroy()
  },fail)
  return()=>{dead=true;clear();v.removeEventListener('error',fail);v.pause();v.removeAttribute('src');v.load()}
 },[selected])
 return <>{!only&&<h1 className="mb-4 text-3xl font-semibold">录像与监控</h1>}<div className={only?"grid gap-3":"grid gap-3 md:grid-cols-2"}>{(['camera','desktop'] as const).filter(k=>!only||k===only).map(k=>{
 const r=reports[k]
 const wire=r?.wire
 const choices:MediaCommand[]=k==='camera'?(only?[]:['start','stop','restart']):['on','off']
 const current=choices.filter(command=>mediaAllowed(command,wire))
 const phase=typeof wire?.capture==='string'&&Object.hasOwn(phases,wire.capture)?phases[wire.capture]:undefined
 const phoneReceipt=record(wire?.receipt)&&typeof wire.receipt.message==='string'?wire.receipt.message.slice(0,200):null
 return <article className="rounded-2xl border border-wd-line bg-wd-card p-4" key={k}>
 <h2 className="mb-2 text-lg font-semibold">{endpoints[k].label}</h2>
 <p>{r?.active?'直播可用':r?.unknown||failed.includes(k)?'状态未确认':r?'暂无活跃直播':'正在读取状态…'}</p>
 <p>最早留存：{r?.retained??'暂不可查'}</p>{k==='camera'&&<p>监控录像只保留在手机。</p>}
 <Button className="mt-3 wd-native-action min-h-11 rounded-lg border border-wd-line px-3 disabled:opacity-50" disabled={selected!==k&&!r?.active} onClick={()=>setSelected(selected===k?undefined:k)}>{selected===k?'停止观看':'观看直播'}</Button>
 {k==='camera'&&!only&&<div className="mt-2"><PhoneArchive/></div>}
 {phase&&<p className="mt-2">{phase}</p>}
 {phoneReceipt&&<p className="text-sm">{phoneReceipt}</p>}
 {validToken(token())&&<Space wrap className="mt-2">
  {[...current,...(k==='desktop'?(['recordings','replay','showWindow','hideWindow'] as const):[])].map(command=><Button key={command} disabled={working||!!action} onClick={()=>{setAction(command);setReceipt('')}}>{mediaLabel(command)}</Button>)}
 </Space>}
 </article>})}</div>
 <Modal open={!!action} title={action?mediaLabel(action):'媒体操作'} okText="确认操作" cancelText="取消" confirmLoading={working}
  closable={!working} maskClosable={!working} keyboard={!working} cancelButtonProps={{disabled:working}}
  onOk={()=>void confirm()} onCancel={()=>{if(!working)setAction(undefined)}}>
  {action==='showWindow'||action==='hideWindow'?'只改变 Big 上录屏窗口的显示状态，不停止录屏或回放。':'确认执行此操作？'}
 </Modal>
 {receipt&&<Alert className="mt-3" type="info" message={receipt} role="status"/>}
 {selected&&<section className="mt-4">{error&&<p role="alert">{error}</p>}<video ref={player} controls muted playsInline className="aspect-video w-full bg-black" aria-label={endpoints[selected].label+'直播'}/></section>}
 </>
}
