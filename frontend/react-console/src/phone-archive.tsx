import {consoleFetch} from './console-session.ts'
import {useEffect,useState} from 'react'
import {Alert,Button,Grid,List,Modal,Table} from './shadcn-controls'
import {record} from './status'
type Entry={start:string;bytes:number;playbackId?:string}
type Listing={count:number;entries:Entry[]}
function parse(value:unknown):Listing {
 if(!record(value)||!Number.isSafeInteger(value.count)||Number(value.count)<0||!Array.isArray(value.entries)||value.entries.length>240||value.entries.length>Number(value.count))throw Error('invalid archive listing')
 const entries=value.entries.map((entry:unknown)=>{
  if(!record(entry)||typeof entry.start!=='string'||!/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/.test(entry.start)||typeof entry.bytes!=='number'||!Number.isSafeInteger(entry.bytes)||entry.bytes<1)throw Error('invalid archive entry')
  return {start:entry.start,bytes:entry.bytes,playbackId:typeof entry.playbackId==="string"&&/^[a-f0-9]{64}$/.test(entry.playbackId)?entry.playbackId:undefined}
 })
 return {count:Number(value.count),entries}
}
const calendar=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:1})
export default function PhoneArchive(){
 const {md}=Grid.useBreakpoint()
 const [open,setOpen]=useState(false),[listing,setListing]=useState<Listing>(),[fault,setFault]=useState(''),[tick,reload]=useState(0)
 const [playing,setPlaying]=useState<Entry>(),[videoError,setVideoError]=useState(false)
 const close=()=>{setPlaying(undefined);setVideoError(false);setOpen(false)}
 useEffect(()=>{
  if(!open)return
  const c=new AbortController()
  let timer:ReturnType<typeof setTimeout>|undefined
  setPlaying(undefined);setVideoError(false);setListing(undefined);setFault('')
  async function get(retries:number){
   try{
    const r=await consoleFetch('/api/services/obs-camera/native/archive',{credentials:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.any([c.signal,AbortSignal.timeout(6500)])})
    if(r.status===503&&retries>0&&!c.signal.aborted){timer=setTimeout(()=>void get(retries-1),1250);return}
    if(!r.ok)throw Error('cannot read archive')
    const result=parse(await r.json())
    if(!c.signal.aborted)setListing(result)
   }catch{
    if(!c.signal.aborted)setFault('中兴录像目录暂时不可读取。请确认手机在线后重试。')
   }
  }
  void get(3)
  return ()=>{c.abort();clearTimeout(timer)}
 },[open,tick])
 return <>
  <Button onClick={()=>setOpen(true)}>查看手机录像目录</Button>
  <Modal title="中兴手机录像目录" open={open} onCancel={close} footer={<Button onClick={close}>关闭</Button>}>
   <p>仅列出已完成片段，不会复制录像到 Big。</p>
   {listing&&<p>手机上共 {listing.count} 段{listing.count>listing.entries.length?'，此处显示最近 '+listing.entries.length+' 段':''}。</p>}
   {playing?.playbackId&&<section aria-label="录像回放" style={{marginBlock:'12px'}}>
    <p>录像开始于 {playing.start} <Button size="small" onClick={()=>{setPlaying(undefined);setVideoError(false)}}>关闭播放器</Button></p>
    <video key={playing.playbackId} controls controlsList="nodownload" playsInline preload="metadata"
      aria-label="手机录像播放器" style={{display:'block',width:'100%',maxHeight:'45vh',background:'#111'}}
      src={'/api/services/obs-camera/native/archive/'+playing.playbackId}
      onError={()=>setVideoError(true)} />
    {videoError&&<Alert type="warning" showIcon message="暂时无法播放。录像可能已清理，或手机连接暂时不可用。"/>}
   </section>}
   {fault?<Alert type="warning" message={fault} action={<Button onClick={()=>reload(x=>x+1)}>重试</Button>}/>:
   !md?<List<Entry> size="small" loading={!listing} rowKey={row=>row.start+':'+row.bytes}
    dataSource={listing?.entries??[]} pagination={{pageSize:8,showSizeChanger:false,size:"small"}}
    renderItem={row=><List.Item actions={[row.playbackId?
     <Button key="play" onClick={()=>{setVideoError(false);setPlaying(row)}}>{'\u56de\u653e'}</Button>:
     <span key="unavailable">{'\u6682\u4e0d\u53ef\u64ad'}</span>]}>
     <List.Item.Meta title={row.start} description={calendar.format(row.bytes/1_000_000)+' MB'}/>
    </List.Item>}/>:
   <Table<Entry> scroll={{x:true}} size="small" loading={!listing} rowKey={entry=>entry.start+':'+entry.bytes} dataSource={listing?.entries??[]}
    columns={[{title:'开始时间（北京时间）',dataIndex:'start'},{title:'大小',dataIndex:'bytes',render:(bytes:number)=>calendar.format(bytes/1_000_000)+' MB'}, {title:'回放',key:'play',render:(_:unknown,row:Entry)=>row.playbackId?<Button size="small" onClick={()=>{setVideoError(false);setPlaying(row)}}>回放</Button>:'暂不可用'}]}
    pagination={{pageSize:8,showSizeChanger:false}}/>}
  </Modal>
 </>
}
