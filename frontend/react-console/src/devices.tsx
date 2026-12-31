import {AdbInventory} from './adb-inventory'
import ClipboardView from './clipboard-view'
import DirectView from './direct-view'
import {consoleFetch} from './console-session.ts'
import React,{useEffect,useRef,useState} from 'react'
import {record} from './status'
import {validToken} from './actions'
import DeviceFiles from './device-files-view'
import DeviceDiagnostics from './device-diagnostics'
import DeviceScreenTools from './device-screen-tools'
import {Button,Card,Col,Row,Space,Tag} from './shadcn-controls'
const devices=[['flip','Flip 2'],['tv','雷鸟电视'],['zte','中兴手机']] as const
type Id=typeof devices[number][0]
type Result={online:boolean;android?:string;virtualAvailable?:boolean}
function parse(x:unknown):Result{
 if(!record(x)||typeof x.online!=='boolean')throw new Error('设备状态格式无效')
 return {online:x.online,android:typeof x.android==='string'?x.android.slice(0,24):undefined,virtualAvailable:typeof x.virtualAvailable==='boolean'?x.virtualAvailable:undefined}
}
export default function Devices(){
 useEffect(()=>{
  const focusTarget=()=>{
  const target=location.hash.split('/')[1]
  const node=target==='clipboard'||target==='direct'?document.querySelector<HTMLElement>(target==='clipboard'?'section[aria-label="剪贴板"]':'section[aria-label="文件直传"]'):
   target==='screen'?document.getElementById('wd-screen-flip'):document.getElementById('wd-device-'+target)
  if(node){node.tabIndex=-1;node.focus({preventScroll:true});node.scrollIntoView({block:'start',behavior:'instant'})}
  }
  focusTarget()
  window.addEventListener('hashchange',focusTarget)
  return ()=>window.removeEventListener('hashchange',focusTarget)
 },[])
 const authorized=validToken(document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'')
 const active=useRef(new Map<Id,AbortController>())
 const [states,setStates]=useState<Partial<Record<Id,{loading?:boolean;result?:Result;error?:string}>>>({})
 useEffect(()=>{const cls=active.current;return()=>{for(const c of cls.values())c.abort();cls.clear()}},[])
 async function refresh(id:Id){
  if(active.current.has(id))return
  const c=new AbortController();active.current.set(id,c);setStates(s=>({...s,[id]:{loading:true}}))
  try{

   const grant=document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
   if(!validToken(grant))throw Error('页面授权已过期，请刷新控制台。')
   const r=await consoleFetch('/api/'+id+'/reconnect',{method:'POST',body:new URLSearchParams({form_token:grant}),credentials:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.any([c.signal,AbortSignal.timeout(13000)])})
   const payload:unknown=await r.json().catch(()=>null)
   if(!r.ok)throw Error(record(payload)&&typeof payload.error==='string'?payload.error:r.status===401||r.status===403?'控制台授权失效，请刷新后再试。':'Big 未能完成重连（HTTP '+r.status+'）。')
   const result=parse(payload)
   if(!result.online)throw Error(record(payload)&&typeof payload.reason==='string'?payload.reason:'设备未能建立 ADB 连接。')
   if(!c.signal.aborted)setStates(s=>({...s,[id]:{result}}))
  }catch(e){if(!c.signal.aborted)setStates(s=>({...s,[id]:{error:e instanceof Error&&e.name==='TimeoutError'?'Big 在规定时间内未返回重连结果。':e instanceof TypeError?'无法连接 Big 控制台，请检查网络。':e instanceof Error?e.message:'设备重连失败。'}}))}
  finally{if(active.current.get(id)===c)active.current.delete(id)}
 }
 return <section aria-label="设备工具列表"><AdbInventory/><DirectView/><ClipboardView/><p className="mb-4 text-sm text-muted-foreground">按需检查设备，不自动取画面，也不接管主屏。</p>
 <Row gutter={[12,12]}>{devices.map(([id,label])=>{
  const state=states[id],r=state?.result
  return <Col xs={24} md={12} xl={8} key={id} data-device-tool={id}>
   <Card className="wd-device-card" title={<h2 className="font-semibold" id={'wd-device-'+id}>{label}</h2>} extra={<Tag color={r?.online?'success':state?.error?'error':state?.loading?'processing':'default'}>{state?.loading?'正在重连':state?.error?'连接失败':r?.online?'已连接':'尚未检查'}</Tag>}>
    <section className="wd-tool-group" aria-labelledby={'wd-connect-'+id}><h3 id={'wd-connect-'+id}>连接与诊断</h3>
    {state?.error&&<p role="alert" className="text-destructive">{state.error}</p>}
    {r?.android&&<p>Android {r.android}</p>}
    {id==='flip'&&r?.virtualAvailable!==undefined&&<p>{r.virtualAvailable?'已配置 Agent-VScreen':'未检测到 Agent-VScreen 配置'}</p>}
    <Space wrap><Button aria-label={'检查设备 '+label} disabled={!authorized} color={r?.online?'green':'default'} variant={r?.online?'solid':'filled'} loading={state?.loading} onClick={()=>void refresh(id)}>检查设备</Button><DeviceDiagnostics id={id} label={label}/></Space></section>
    <section className="wd-tool-group" aria-labelledby={'wd-screen-'+id}><h3 id={'wd-screen-'+id}>屏幕</h3><DeviceScreenTools id={id}/></section>
    <section className="wd-tool-group" aria-labelledby={'wd-files-'+id}><h3 id={'wd-files-'+id}>文件</h3><DeviceFiles id={id} label={label}/></section>
   </Card>
  </Col>})}</Row></section>
}
