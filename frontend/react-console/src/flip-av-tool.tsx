import React,{useCallback,useEffect,useState} from 'react'
import {Alert,Button,Card,Space,Tag,Typography} from './shadcn-controls'

type Capabilities={configured:boolean;relayOnline:boolean;windowsInputVerified:boolean}
function parse(value:unknown):Capabilities{
 if(!value||typeof value!=='object')throw Error()
 const x=value as Partial<Capabilities>
 if(typeof x.configured!=='boolean'||typeof x.relayOnline!=='boolean'||typeof x.windowsInputVerified!=='boolean')throw Error()
 return {configured:x.configured,relayOnline:x.relayOnline,windowsInputVerified:x.windowsInputVerified}
}

export default function FlipAvTool(){
 const [cap,setCap]=useState<Capabilities>()
 const [failed,setFailed]=useState(false)
 const [loading,setLoading]=useState(true)
 const [version,setVersion]=useState(0)
 const refresh=useCallback(()=>setVersion(n=>n+1),[])
 useEffect(()=>{
  const c=new AbortController()
  setLoading(true);setFailed(false);setCap(undefined)
  void (async()=>{
   try{
    const r=await fetch('/api/flip2-av/status',{credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([c.signal,AbortSignal.timeout(5000)])})
    if(!r.ok)throw Error()
    const value=parse(await r.json())
    if(!c.signal.aborted)setCap(value)
   }catch{if(!c.signal.aborted)setFailed(true)}
   finally{if(!c.signal.aborted)setLoading(false)}
  })()
  return ()=>c.abort()
 },[version])
 const ready=!!(cap?.configured&&cap.relayOnline)
 const status=loading?'检测中':failed?'状态不可用':!cap?.configured?'尚未启用':ready?'可建立浏览器连接':'中继离线'
 return <Card size="small" title="摄像头与麦克风" extra={<Tag color={ready?'success':failed||cap?.configured&&!ready?'warning':'default'}>{status}</Tag>}>
  <Space direction="vertical" size="small">
   <Typography.Text type="secondary">Flip 2 作为音视频来源，与中兴监控分开。在 Flip 2 上打开采集页并手动授权后才会发送。</Typography.Text>
   {!loading&&!ready&&<Alert type="info" showIcon message={failed?'当前控制台未能确认音视频能力。':cap?.configured?'中继目前不可用，暂不能收发。':'Big 上尚未启用音视频中继。'}/>}
   <Space wrap>
    <Button disabled={!ready} href={ready?'/react/flip2-camera/?mode=camera':undefined}>在 Flip 2 打开摄像头页</Button>
    <Button disabled={!ready} href={ready?'/react/flip2-camera/?mode=audio':undefined}>在 Flip 2 打开麦克风页</Button>
    <Button disabled={!ready} href={ready?'/react/flip2-camera/':undefined}>在 Flip 2 打开音视频页</Button>
    <Button type="primary" disabled={!ready} href={ready?'/react/flip2-receiver/':undefined}>在 Big 接收</Button>
    <Button loading={loading} onClick={refresh}>刷新状态</Button>
   </Space>
   {!cap?.windowsInputVerified&&<Typography.Text type="secondary">浏览器接收不等于 Windows 系统输入，系统虚拟摄像头和麦克风尚未在真机验证。</Typography.Text>}
  </Space>
 </Card>
}
