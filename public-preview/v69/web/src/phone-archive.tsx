import {consoleFetch} from './console-session.ts'
import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react'
import {Alert,Button,Grid,List,Modal,Table} from './shadcn-controls'
import {record} from './status'
import {archiveDay,archiveDates,archiveRange,parseStart,slotLabel,type ArchiveEntry as Entry,type ArchiveListing as Listing} from './archive-timeline'
import './phone-archive.css'
function parse(value:unknown):Listing {
 if(!record(value)||!Number.isSafeInteger(value.count)||Number(value.count)<0||!Array.isArray(value.entries)||value.entries.length>240||value.entries.length>Number(value.count))throw Error('invalid archive listing')
 const entries=value.entries.map((entry:unknown)=>{
  if(!record(entry)||typeof entry.start!=='string'||!parseStart(entry.start)||typeof entry.bytes!=='number'||!Number.isSafeInteger(entry.bytes)||entry.bytes<1)throw Error('invalid archive entry')
  return {start:entry.start,bytes:entry.bytes,playbackId:typeof entry.playbackId==='string'&&/^[a-f0-9]{64}$/.test(entry.playbackId)?entry.playbackId:undefined}
 })
 return {count:Number(value.count),entries}
}
const calendar=new Intl.NumberFormat('zh-CN',{maximumFractionDigits:1})
export default function PhoneArchive(){
 const {md}=Grid.useBreakpoint()
 const [open,setOpen]=useState(false),[listing,setListing]=useState<Listing>(),[fault,setFault]=useState(''),[tick,reload]=useState(0)
 const [playing,setPlaying]=useState<Entry>(),[videoError,setVideoError]=useState(false)
 const [date,setDate]=useState(''),[range,setRange]=useState<{from:number;to:number}|undefined>()
 const dates=useMemo(()=>archiveDates(listing?.entries??[]),[listing])
 const day=useMemo(()=>listing&&date?archiveDay(listing,date):undefined,[listing,date])
 const selected=range&&day?archiveRange(day.rows,range.from,range.to):day?.rows
 const timelineRef=useRef<HTMLElement>(null),playerRef=useRef<HTMLElement>(null),resultsRef=useRef<HTMLElement>(null)
 const scrollTarget=useRef<'player'|'results'|null>(null)
 useLayoutEffect(()=>{
  const target=scrollTarget.current
  if(!target)return
  const node=target==='player'?playerRef.current:resultsRef.current
  if(node){scrollTarget.current=null;node.scrollIntoView({block:'start',inline:'nearest',behavior:'instant'});node.focus({preventScroll:true})}
 },[playing,range,date])
 const backToTimeline=()=>timelineRef.current?.scrollIntoView({block:'start',inline:'nearest',behavior:'instant'})
 const closePlayer=()=>{scrollTarget.current=null;setPlaying(undefined);setVideoError(false)}
 const close=()=>{closePlayer();setOpen(false)}
 const play=(entry:Entry)=>{scrollTarget.current='player';setVideoError(false);setPlaying(entry)}
 const chooseDate=(value:string)=>{setDate(value);setRange(undefined);closePlayer()}
 const chooseSlot=(index:number)=>{
  setRange({from:index,to:index+1});closePlayer()
  const entries=day?.slots[index]?.entries??[]
  if(entries.length===1&&entries[0].playbackId)play(entries[0])
  else scrollTarget.current='results'
 }
 const playButton=(row:Entry)=>row.playbackId?<Button size="small" onClick={()=>play(row)}>回放</Button>:<span className="text-muted-foreground">暂不可播</span>
 useEffect(()=>{
  if(!open)return
  const c=new AbortController()
  let timer:ReturnType<typeof setTimeout>|undefined
  setPlaying(undefined);setVideoError(false);setListing(undefined);setFault('');setDate('');setRange(undefined)
  async function get(retries:number){
   try{
    const r=await consoleFetch('/api/services/obs-camera/native/archive',{credentials:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.any([c.signal,AbortSignal.timeout(6500)])})
    if(r.status===503&&retries>0&&!c.signal.aborted){timer=setTimeout(()=>void get(retries-1),1250);return}
    if(!r.ok)throw Error('cannot read archive')
    const result=parse(await r.json())
    if(!c.signal.aborted){setListing(result);setDate(archiveDates(result.entries)[0]??'')}
   }catch{
    if(!c.signal.aborted)setFault('手机录像目录暂时无法读取，请确认手机在线后重试。')
   }
  }
  void get(3)
  return ()=>{c.abort();clearTimeout(timer)}
 },[open,tick])
 return <>
  <Button onClick={()=>setOpen(true)}>查看手机录像目录</Button>
  <Modal title="中兴手机录像回放" open={open} onCancel={close} footer={<Button onClick={close}>关闭</Button>}>
   <p className="text-xs text-muted-foreground">手机保存片段，时间按手机录像时钟显示。</p>
   {listing&&<p>手机上共 {listing.count} 段{listing.count>listing.entries.length?'，本次仅列出最近 '+listing.entries.length+' 段':''}。</p>}
   {listing&&listing.count>listing.entries.length&&<p className="archive-hint" role="status">目录接口只返回最新片段，最早已列片段之前的空档无法确认。</p>}
   {listing&&!listing.entries.length&&<p role="status">{listing.count?"目录未返回片段，无法判断录像情况。":"目录中没有已封存录像。"}</p>}
   {day&&<section ref={timelineRef} className="archive-timeline" aria-label="按日期及时间段筛选录像">
    <div className="archive-date-row">
     <label htmlFor="archive-date">录像日期</label>
     <input type="date" aria-label="指定录像日期" min={dates.at(-1)} max={dates[0]} value={date} onChange={e=>{const v=e.currentTarget.value;if(v&&e.currentTarget.validity.valid)chooseDate(v)}}/>
     <select id="archive-date" value={date} onChange={e=>chooseDate(e.target.value)}>
      {!dates.includes(date)&&<option value={date}>{date} · 未列出片段</option>}
      {dates.map(value=><option key={value} value={value}>{value}</option>)}
     </select>
     <button className="archive-all" type="button" aria-pressed={range===undefined} onClick={()=>{setRange(undefined);closePlayer()}}>全天 · {day.rows.length} 段</button>
    </div>
    {!day.rows.length&&<p role="status">{day.incomplete?"当前目录未覆盖此日，无法确认录像。":"当日目录中没有已封存片段。"}</p>}
    <div className="archive-range-row" role="group" aria-label="选择开始和结束时间">
     <label htmlFor="archive-from">开始时间</label>
     <select id="archive-from" value={range?.from??0} onChange={e=>{const from=Number(e.target.value);setRange({from,to:Math.max(from+1,range?.to??48)});closePlayer()}}>
      {Array.from({length:48},(_,i)=><option key={i} value={i}>{slotLabel(i)}</option>)}
     </select>
     <label htmlFor="archive-to">结束时间</label>
     <select id="archive-to" value={range?.to??48} onChange={e=>{const to=Number(e.target.value);setRange({from:Math.min(to-1,range?.from??0),to});closePlayer()}}>
      {Array.from({length:48},(_,i)=><option key={i+1} value={i+1}>{slotLabel(i+1)}</option>)}
     </select>
    </div>
    <div className="archive-timeline-legend" aria-label="时间段图例">
     <span><i className="archive-legend-playable"/>有可播放录像</span><span><i className="archive-legend-listed"/>有录像，暂不可播</span><span><i className="archive-legend-gap"/>未列出录像</span>
     {day.incomplete&&<span><i className="archive-legend-unknown"/>目录未覆盖</span>}
    </div>
    <p className="archive-selected" aria-live="polite">{date} · {range===undefined?'全天':slotLabel(range.from)+'–'+slotLabel(range.to)} · {selected?.length??0} 段</p>
    <div className="archive-slot-grid" role="group" aria-label="24小时半小时录像开始时间轨道">
     {day.slots.map(s=>{
      const label=slotLabel(s.index)+'–'+slotLabel(s.index+1)
      const detail=s.entries.length?`${s.entries.length}段，${s.playable}段可播放`:s.unknown?'目录未覆盖':'未列出录像'
      const state=s.playable?'playable':s.entries.length?'listed':s.unknown?'unknown':'gap'
      return <button className="archive-slot" data-state={state} type="button" key={s.index} disabled={!s.entries.length}
       aria-label={`${label}，${detail}`} aria-pressed={!!range&&s.index>=range.from&&s.index<range.to&&s.entries.length>0} title={`${label} · ${detail}`} onClick={()=>chooseSlot(s.index)}>
       <span>{label}</span><small>{s.entries.length?`${s.entries.length} 段`:s.unknown?'未知':'—'}</small>
      </button>
     })}
    </div>
    <p className="archive-hint">按实际文件开始时间归入半小时区间，不推断录像覆盖时长。未列出不代表确认整段无录像；目录不完整或旧片段已清理时尤须注意。时间段包含起点、不含终点；24:00 表示当天结束。</p>
   </section>}
   {playing?.playbackId&&<section ref={playerRef} tabIndex={-1} aria-label="录像回放" className="archive-player">
    <div className="archive-section-heading"><p>录像始于 {playing.start}</p><Button size="small" onClick={backToTimeline}>返回时间轴</Button><Button size="small" onClick={closePlayer}>关闭播放器</Button></div>
    <video key={playing.playbackId} controls controlsList="nodownload" playsInline preload="metadata"
      aria-label="手机录像播放器" style={{display:'block',width:'100%',maxHeight:'45vh',background:'#111'}}
      src={'/api/services/obs-camera/native/archive/'+playing.playbackId}
      onError={()=>setVideoError(true)} />
    {videoError&&<Alert type="warning" showIcon message="暂时无法播放。录像可能已自动清理，或手机暂时不可用。"/>}
   </section>}
   <section ref={resultsRef} tabIndex={-1} aria-label="筛选后的录像" className="archive-results">
   {day&&<div className="archive-section-heading"><p>筛选结果 · {selected?.length??0} 段</p><Button size="small" onClick={backToTimeline}>返回时间轴</Button></div>}
   {fault?<Alert type="warning" message={fault} action={<Button onClick={()=>reload(x=>x+1)}>重试</Button>}/>:
   !md?<List<Entry> key={date+':'+(range?`${range.from}-${range.to}`:'all')} size="small" loading={!listing} rowKey={row=>row.start+':'+row.bytes}
    dataSource={selected??[]} pagination={{pageSize:8,showSizeChanger:false,size:'small'}}
    renderItem={row=><List.Item actions={[<span key="play">{playButton(row)}</span>]}>
     <List.Item.Meta title={row.start} description={calendar.format(row.bytes/1_000_000)+' MB'}/>
    </List.Item>}/>:
   <Table<Entry> key={date+':'+(range?`${range.from}-${range.to}`:'all')} scroll={{x:true}} size="small" loading={!listing} rowKey={entry=>entry.start+':'+entry.bytes} dataSource={selected??[]}
    columns={[{title:'开始时间',dataIndex:'start'},{title:'大小',dataIndex:'bytes',render:(bytes:number)=>calendar.format(bytes/1_000_000)+' MB'}, {title:'回放',key:'play',render:(_:unknown,row:Entry)=>playButton(row)}]}
    pagination={{pageSize:8,showSizeChanger:false}}/>}
   </section>
  </Modal>
 </>
}


