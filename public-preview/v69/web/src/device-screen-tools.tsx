import {consoleFetch} from './console-session.ts'
import React,{useEffect,useRef,useState} from 'react'
import {Alert,Button,ConfirmModal,Select,Space,Tag,Typography} from './shadcn-controls'
import {record} from './status'
import {validToken} from './actions'
type Id='flip'|'zte'|'tv'
type VirtualStatus={state:'inactive'|'starting'|'live';expires?:number;tick?:number;sequence?:number;reason?:string}
type Result={text:string;color:'success'|'warning'|'error'|'processing'|'default'}
const appOptions=[{value:'Calculator',label:'计算器'},{value:'Clock',label:'时钟'},{value:'Compass',label:'指南针'}]
const grant=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
const codeMessage=(code:number)=>code===401?'控制台会话过期，请刷新页面。':code===403?'屏幕授权未通过或已过期。':code===409?'设备忙，或已有屏幕会话。请先关闭它再重试。':code===503?'设备未连接、已锁屏或未返回画面。':'Big 未能完成操作（HTTP '+code+'）。'
function reason(e:unknown){return e instanceof Error&&e.name==='TimeoutError'?'等待设备响应超时。':e instanceof Error?e.message:'设备没有返回有效状态。'}
async function post(url:string,data:Record<string,string>={},ms=13000){
 const token=grant();if(!validToken(token))throw Error('页面授权已过期，请刷新控制台。')
 const r=await consoleFetch(url,{method:'POST',credentials:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.timeout(ms),body:new URLSearchParams({form_token:token,...data})})
 if(!r.ok){const j:unknown=await r.json().catch(()=>null);throw Error(record(j)&&typeof j.error==='string'?j.error:codeMessage(r.status))}
 return r.json().catch(()=>null) as Promise<unknown>
}
async function get(url:string,signal:AbortSignal){
 const r=await consoleFetch(url,{credentials:'same-origin',cache:'no-store',redirect:'error',signal})
 if(!r.ok)throw Error(codeMessage(r.status))
 return r
}
function Picture({src,alt}:{src:string;alt:string}){return <img src={src} alt={alt} style={{display:'block',maxWidth:'100%',maxHeight:'min(65vh,700px)',objectFit:'contain',borderRadius:8}}/>}
function Physical({id}:{id:Id}){
 const base='/api/'+id+(id==='flip'?'/primary':'/remote')
 const [expires,setExpires]=useState(0),[frame,setFrame]=useState(''),[loading,setLoading]=useState(false),[error,setError]=useState('')
 const lease=useRef(0), busy=useRef(false), mounted=useRef(true), request=useRef<AbortController|null>(null)
 function clear(){lease.current=0;setExpires(0);setFrame('')}
 async function capture(){
  const c=new AbortController();request.current=c
  const res=await get(base+'/frame',AbortSignal.any([c.signal,AbortSignal.timeout(10000)]))
  const img=await res.blob()
  if(mounted.current&&!c.signal.aborted)setFrame(URL.createObjectURL(img))
 }
 async function action(kind:'open'|'frame'|'close'){
  if(busy.current)return;busy.current=true;setLoading(true);setError('')
  try {
   if(kind==='close'){try{await post(base+'/close')}finally{if(mounted.current)clear()};return}
   if(kind==='open'){
    const j=await post(base+'/enable',{consent:id==='flip'?'main-display-60s':id+'-primary-90s'})
    if(!record(j)||typeof j.expires!=='number')throw Error('Big 没有返回屏幕授权期限。')
    if(!mounted.current){void post(base+'/close').catch(()=>{});return}
    lease.current=j.expires;setExpires(j.expires)
   }
   await capture()
  }catch(e){if(mounted.current)setError(reason(e))}
  finally{busy.current=false;if(mounted.current)setLoading(false)}
 }
 useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;request.current?.abort();if(lease.current>Date.now())void post(base+'/close').catch(()=>{})}},[base])
 useEffect(()=>{if(!expires)return;const t=window.setTimeout(clear,Math.max(0,expires-Date.now()));return()=>window.clearTimeout(t)},[expires])
 useEffect(()=>{if(!frame)return;return()=>URL.revokeObjectURL(frame)},[frame])
 return <Space direction="vertical" style={{width:'100%'}}>
  <Space wrap>
   {expires>0?<><Button loading={loading} onClick={()=>void action('frame')}>刷新画面</Button><Button disabled={loading} onClick={()=>void action('close')}>关闭画面</Button></>:
    <ConfirmModal title="允许读取设备主屏幕？" description={id==='flip'?'只查看，不操作手机。授权 60 秒。':'只查看，不操作设备。授权 90 秒。'} okText="查看" cancelText="取消" onConfirm={()=>action('open')}>
    <Button loading={loading}>查看屏幕</Button></ConfirmModal>}
  </Space>
  {error&&<Alert showIcon type="error" message={error}/>}
  {frame&&<Picture src={frame} alt="设备屏幕预览"/>}
 </Space>
}
function Virtual(){
 const base='/api/flip/virtual'
 const [app,setApp]=useState('Calculator'),[attempt,setAttempt]=useState(0),[frame,setFrame]=useState(''),[busy,setBusy]=useState(false)
 const [state,setState]=useState<Result>({text:'尚未开启虚拟屏',color:'default'})
 const tracked=useRef(false),mounted=useRef(true)
 useEffect(()=>{mounted.current=true;return()=>{mounted.current=false;if(tracked.current)void post(base+'/close').catch(()=>{})}},[base])
 useEffect(()=>{if(!frame)return;return()=>URL.revokeObjectURL(frame)},[frame])
 useEffect(()=>{
  if(!attempt)return
  const c=new AbortController()
  let timer:number|undefined,last='',started=Date.now()
  async function poll(){
   try{
    const signal=AbortSignal.any([c.signal,AbortSignal.timeout(9000)])
    const s=await(await get(base+'/state',signal)).json() as VirtualStatus
    if(c.signal.aborted)return
    if(s.state==='inactive'){
     tracked.current=false;setAttempt(0);setFrame('');setState(last?{text:'虚拟屏会话已结束。',color:'default'}:{text:s.reason??'虚拟屏未返回画面，请检查 Agent-VScreen 后重试。',color:'error'});return
    }
    if(s.state==='live'&&Number.isSafeInteger(s.tick)&&Number.isSafeInteger(s.sequence)){
     const seq=s.tick+':'+s.sequence
     if(seq!==last){
      const q=new URLSearchParams({tick:String(s.tick),sequence:String(s.sequence)})
      const b=await(await get(base+'/frame?'+q,signal)).blob()
      if(c.signal.aborted)return
      setFrame(URL.createObjectURL(b));last=seq
     }
     setState({text:'虚拟屏已连接',color:'success'})
    }else if(s.state==='starting'&&Date.now()-started<95000)setState({text:'正在打开虚拟屏',color:'processing'})
    else throw Error('虚拟屏连接没有返回有效状态。')
   }catch(e){if(!c.signal.aborted){setState({text:reason(e),color:'error'});if(!last&&Date.now()-started>95000){setAttempt(0);return}}}
   if(!c.signal.aborted)timer=window.setTimeout(()=>void poll(),1600)
  }
  void poll()
  return()=>{c.abort();if(timer!==undefined)window.clearTimeout(timer)}
 },[attempt,base])
 async function act(op:'start'|'close'|'check'){
  if(busy)return;setBusy(true)
  try {
   if(op==='start'){
    setState({text:'正在打开虚拟屏',color:'processing'})
    const j=await post(base+'/start',{app})
    if(!record(j)||j.state!=='starting')throw Error('Big 未确认开启虚拟屏。')
    if(!mounted.current){void post(base+'/close').catch(()=>{});return}
    tracked.current=true;setAttempt(Date.now())
   }else if(op==='close'){
    await post(base+'/close');if(!mounted.current)return
    tracked.current=false;setAttempt(0);setFrame('');setState({text:'虚拟屏已关闭',color:'default'})
   }else{
    setState({text:'正在检查 Agent-VScreen',color:'processing'})
    const j=await post(base+'/check',{},46000)
    if(!mounted.current)return
    if(!record(j)||typeof j.ready!=='boolean'||typeof j.reason!=='string')throw Error('Big 未返回 Agent-VScreen 检测结果。')
    setState({text:j.reason,color:j.ready?'success':'error'})
   }
  }catch(e){if(mounted.current)setState({text:reason(e),color:'error'})}
  finally{if(mounted.current)setBusy(false)}
 }
 return <Space direction="vertical" style={{width:'100%',marginTop:8}}>
  <Typography.Text strong>Flip 2 虚拟屏</Typography.Text>
  <Tag color={state.color} role="status" style={{maxWidth:'100%',whiteSpace:'normal'}}>{state.text}</Tag>
  <Space wrap>
   <Select aria-label="虚拟屏应用" options={appOptions} value={app} onChange={setApp} disabled={busy||attempt>0} style={{minWidth:105}}/>
   {!attempt?<><Button loading={busy} onClick={()=>void act('start')}>开启虚拟屏</Button><Button disabled={busy} onClick={()=>void act('check')}>检查虚拟屏</Button></>:<Button disabled={busy} onClick={()=>void act('close')}>关闭虚拟屏</Button>}
  </Space>
  {frame&&<Picture src={frame} alt="Flip 2 虚拟屏画面"/>}
 </Space>
}
export default function DeviceScreenTools({id}:{id:Id}){
 return <Space direction="vertical" style={{width:'100%',marginBlock:8}}><Physical id={id}/>{id==='flip'&&<Virtual/>}</Space>
}
