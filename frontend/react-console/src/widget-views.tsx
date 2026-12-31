import {useState,type ReactNode,type ComponentType} from 'react'
import {Folder,Monitor,Smartphone,Settings,Mail,Clipboard,List,FileText,Tv,Activity} from 'lucide-react'
import {serviceHash,serviceDisplayName} from './service-navigation'
import {countStates,stateText} from './service-cards'
import type {Snapshot,Service} from './status'
import type {Sources} from './widget-data'
import DeviceDiagnostics from './device-diagnostics'
import DeviceFiles from './device-files-view'
import {ServiceLog} from './service-log'
import {noticeAt,phase} from './notice-filters'

type Props={rows:Service[],data:Snapshot,source:Sources,samples:Snapshot[],control:(s:Service)=>ReactNode}
const devices=[['flip','Flip 2',Smartphone],['tv','雷鸟电视',Tv],['zte','中兴手机',Smartphone]] as const
const name=(s:Service)=>serviceDisplayName(s.id,s.name)
const time=(n:number)=>new Date(n).toLocaleTimeString('zh-CN')
const link=(text:string,href='#tools')=><a className="button" href={href}>{text} ›</a>
const detail=(rows:Service[],id:string,text:string)=>rows.some(s=>s.id===id)?link(text,serviceHash(id)):<small>服务未登记</small>
const row=(a:ReactNode,b:ReactNode,key?:string|number)=><div className="row line" key={key}><span>{a}</span>{b}</div>
const pill=(s?:Service)=><span className={'pill '+(!s?'neutral':({ok:'ok',error:'bad',muted:'neutral'})[stateText(s).tone])}>{s?stateText(s).text:'未确认'}</span>
const tile=(label:string,value:ReactNode)=><div key={label} className="tile"><div className="muted">{label}</div><strong className="h2">{value}</strong></div>
const bar=(v?:number,color='')=><div className={'bar '+color}>{v!=null&&<i style={{width:Math.min(v,100)+'%'}}/>}</div>
const num=(v?:number,u='%')=>v==null?'—':+v.toFixed(1)+u
const path=(...nodes:string[])=><div className="row flow">{nodes.map((n,i)=><span key={n}>{i>0&&'→ '}<b className="tile">{n}</b></span>)}</div>
function Health({rows,data}:Props){
 const c=countStates(rows)
 return <>{row('管理服务 · '+time(data.at),<small>{rows.length} 项</small>)}<strong className="big">{data.degraded?'数据不完整':c.error?c.error+' 项异常':c.unknown||!rows.length?'待确认':c.muted?'部分未运行':'全部正常'}</strong>
 <div className="tiles3">{tile('正常',c.ok)}{tile('未运行',c.muted)}{tile('未确认',c.unknown)}</div></>
}
function Directory(){return <>{devices.map(([id,label,Icon])=>row(<><Icon/>{label}</>,link('去检查','#tools/'+id),id))}{link('全部设备')}</>}
function Topology(){return <><b>控制台设备关系 · 配置视图</b><div className="row"><div className="tile"><Monitor/> Big</div><span className="grow rule"/> <div className="stack">{devices.map(([id,label,Icon])=><div className="tile" key={id}><Icon/> {label}</div>)}</div></div><small>直连、中继及延迟未接入</small>{link('连接与诊断')}</>}
function Inspector(){
 const [index,set]=useState(0),[id,label]=devices[index]
 return <>{row('设备',<select aria-label="检查目标" value={index} onChange={e=>set(+e.target.value)}>{devices.map(([,n],i)=><option key={n} value={i}>{n}</option>)}</select>)}{row('平台','Android')}{row('系统版本 / 运行时长','按需诊断')}<DeviceDiagnostics key={id} id={id} label={label}/>{link('检查连接','#tools/'+id)}</>
}
function Matrix(){return <><b>工具入口 · 在线能力未检查</b><table><thead><tr><th>设备</th><th>诊断</th><th>屏幕</th><th>文件</th><th>电池</th></tr></thead><tbody>{devices.map(([id,n])=><tr key={id}><td>{n}</td><td>✓</td><td>✓</td><td>✓</td><td>{id==='flip'?'✓':'—'}</td></tr>)}</tbody></table>{link('设备工具')}</>}
function DeviceActions(){return <><b>Flip 2 · 手动操作</b><div className="tiles2"><DeviceDiagnostics id="flip" label="Flip 2"/>{link('屏幕工具','#tools/screen')}{link('连接检查','#tools/flip')}{link('剪贴板','#tools/clipboard')}</div><DeviceFiles id="flip" label="Flip 2"/></>}
function Spark({values,color='var(--tint)'}:{values?:(number|undefined)[]|null,color?:string}){
 if(!values||values.filter(v=>v!=null).length<2)return <small>{values===null?'读取失败':'采样不足'}</small>
 const max=Math.max(1,...values.map(v=>v??0))
 const d=values.map((v,i)=>v==null?'':(values[i-1]==null?'M':'L')+i*300/(values.length-1)+' '+(48-45*v/max)).join(' ')
 return <svg viewBox="0 0 300 50" preserveAspectRatio="none" aria-hidden="true"><path d={d} fill="none" stroke={color} strokeWidth="2"/></svg>
}
const fields=['cpu','gpu','memMiB','vramMiB'] as const
const labels=['CPU','GPU','内存','显存']
function SnapshotView({source:s}:Props){
 return <>{row('Big · 系统快照',s.current?time(s.current.at):'暂无有效采样')}<div className="tiles2">{fields.map((k,i)=><div className="tile" key={k}>{labels[i]}<div className="h2">{num(s.current?.processes['system:main']?.[k],i<2?'%':' MiB')}</div>{i<2&&<Spark values={s.history.data?.[i]===null?null:s.history.data?.[i]?.values}/>}</div>)}</div></>
}
function Trend({source:{history}}:Props){
 const [metric,pick]=useState(-1)
 if(!history.data)return <p role="status">{history.error??'正在读取系统趋势…'}</p>
 const series=history.data.map((s,i)=>({
  label:labels[i],color:i?'#bf7a12':'var(--tint)',points:s?.times.map((t,j)=>({t,v:s.values[j]}))
 })).filter((_,i)=>metric<0||metric===i)
 const times=series.flatMap(s=>s.points?.map(p=>p.t)??[])
 const end=Math.max(...times),start=Math.min(...times)
 const peak=Math.max(100,...series.flatMap(s=>s.points?.map(p=>p.v??0)??[]))
 return <div className="ws-trend">
 <div className="row"><span>系统 · 近 15 分钟</span><select aria-label="趋势指标" value={metric} onChange={e=>pick(Number(e.target.value))}><option value={-1}>全部指标</option><option value={0}>CPU</option><option value={1}>GPU</option></select></div>
 {end>start&&<svg viewBox="0 0 360 100" preserveAspectRatio="none" aria-hidden="true">
 {series.map(({points,label,color})=><path key={label} d={points?.map(({v,t},j)=>v==null?'':(points[j-1]?.v==null?'M':'L')+360*(t-start)/(end-start)+' '+(97-94*v/peak)).join(' ')} fill="none" stroke={color} strokeWidth="2.2" vectorEffect="non-scaling-stroke"/>)}
 </svg>}
 {end>start&&<div className="axis"><span>{time(start)}</span><span>{time(end)}</span></div>}
 {series.map(({points,label,color})=>{
  const values=points?.map(p=>p.v).filter(v=>v!=null)??[]
  return row(<><span style={{color}}>●</span> {label}</>,!points?'读取失败':values.length<2?'采样不足':<span title={'峰值 '+num(Math.max(...values))}>{num(points.at(-1)?.v)}</span>,label)
 })}
 </div>
}
function Gauge({source:s}:Props){
 const [limit,set]=useState(85)
 return <>{row('本地提示阈值 '+limit+'%',<input aria-label="负载阈值" type="range" min="1" max="100" value={limit} onChange={e=>set(+e.target.value)}/>)}<div className="tiles3">{['cpu','gpu','commit'].map((k,i)=>{
 const v=i===2?undefined:s.current?.processes['system:main']?.[k as 'cpu'|'gpu']
 return <div key={k}>{i===2?'内存提交':labels[i]}<div className="ring" style={{background:'conic-gradient('+(v!=null&&v>=limit?'#d89123':'var(--tint)')+' '+Math.min(100,v??0)+'%,var(--hair) 0)'}}><b>{num(v)}</b></div>{v==null?'无数据':v>=limit?'达阈值':'低于阈值'}</div>
 })}</div></>
}
function Disk(){return <><b>Big · 存储空间</b>{['C:','D:'].map(d=><div className="tile" key={d}>{row(d,'容量未接入')}{bar()}<small>已用 —　剩余 —</small></div>)}{link('设备存储诊断')}</>}
function Rank({source:s}:Props){
 const [key,set]=useState<'cpu'|'gpu'|'vramMiB'>('cpu')
 const entries=Object.entries(s.current?.processes??{}).filter(([id,m])=>id!=='system:main'&&m[key]!=null).sort((a,b)=>b[1][key]!-a[1][key]!)
 return <>{row('受监测进程',<select aria-label="排行指标" value={key} onChange={e=>set(e.target.value as typeof key)}><option value="cpu">CPU</option><option value="gpu">GPU</option><option value="vramMiB">显存</option></select>)}
 {entries.slice(0,6).map(([id,m])=><div key={id}>{row(id,num(m[key],key==='vramMiB'?' MiB':'%'))}{bar(m[key]!*100/(entries[0][1][key]||1))}</div>)}{!entries.length&&'暂无进程采样'}</>
}
function Power(){return <><div className="tiles2">{tile('温度','— °C')}{tile('电量','— %')}</div>{row('功率','— W')}<small>传感器流未接入 · Flip 2 支持手动电池诊断</small><DeviceDiagnostics id="flip" label="Flip 2"/></>}
function Route(){return <><b>当前页面请求路径</b>{path('浏览器',location.host,'/api/status')}<div className="tile tint">底层路由、出口与备用链路未接入</div>{link('连接工具')}</>}
function Latency(){return <><b>同一目标 · 暂无路径探测</b>{['直连','经 Big','中继'].map(k=><div key={k}>{row(k,'— ms')}{bar()}</div>)}{link('设备诊断')}</>}
function Ports(){return <><table><thead><tr><th>入口</th><th>端口</th><th>探测</th></tr></thead><tbody><tr><td>当前 Web</td><td>{location.port||(location.protocol==='https:'?443:80)}</td><td>页面已载入</td></tr>{['ADB','VScreen'].map(k=><tr key={k}><td>{k}</td><td>—</td><td>未接入</td></tr>)}</tbody></table>{link('检查设备')}</>}
function Addresses({rows}:Props){return <>{[['Watching Dot','#services'],...rows.map(s=>[name(s),serviceHash(s.id)])].map(([n,h])=><div className="tile" key={h}>{row(n,link('打开',h))}<small>{location.origin+location.pathname+h}</small></div>)}</>}
function Sessions({source:s}:Props){return <>{row('直连授权请求',s.direct.error??(s.direct.data?.length??'暂无数据'))}{s.direct.data?.slice(0,4).map(t=>row('请求 '+t.id.slice(0,6),t.approved?'已批准':'未批准',t.id))}<small>活动会话未接入</small>{link('直连管理','#tools/direct')}</>}
function Throughput({source:s}:Props){
 const m=s.current?.processes['system:main']
 return <><b>系统网络 · KiB/s</b><div className="tiles2">{tile('下载',num(m?.netRxKiBps,''))}{tile('上传',num(m?.netTxKiBps,''))}</div><small>{s.current?time(s.current.at):'暂无有效采样'} · 近 60 秒下载 / 上传</small><Spark values={s.traffic.map(t=>t.rx)}/><Spark values={s.traffic.map(t=>t.tx)} color="#557fca"/></>
}


function Dav({rows,source:{dav}}:Props){
 const manager=rows.find(s=>s.id==='webdav')
 return <>{row('WebDAV 管理',pill(manager))}{manager?.detail&&<small>{manager.detail}</small>}
 {dav.data?.mounts.map(m=>row(m.path,m.sharing?'共享中':!dav.data?.transportReady?'仅登记':m.workerReady===undefined?'未确认':'未共享',m.id))}
 <small>{dav.error??(dav.data?'已登记 '+dav.data.mounts.length+' 个额外目录':'目录登记暂无数据')}</small>{detail(rows,'webdav','管理目录')}</>
}
function Backup({rows}:Props){return <><b>备份项目未接入</b><strong className="big">— GB</strong>{bar()}{row('最近写入','未知')}{row('连接范围','未知')}{detail(rows,'webdav','查看共享目录')}</>}
function Records({rows}:Props){return <><b>完成时间线</b><div className="timeline">暂无备份任务回执<br/><small>共享目录变更无法确认备份完成</small></div>{detail(rows,'webdav','管理入口')}</>}
function Files({rows,source:{dav}}:Props){
 return <><b>已登记目录</b>{dav.data?.mounts.map(m=>row(<><Folder/> {m.path}</>,m.sharing?'共享中':'未共享或未确认',m.id))}
 {!dav.data?.mounts.length&&<small>{dav.error??'暂无目录数据'}</small>}{detail(rows,'webdav','浏览 WebDAV')}<DeviceFiles id="flip" label="Flip 2"/></>
}
function Clips(){return <><b>跨端剪贴板</b><div className="tile"><Clipboard/> 文本 · 按需读取</div><div className="tile"><FileText/> 图像 · 按需传输</div><small>首页不读取剪贴板内容</small>{link('打开剪贴板','#tools/clipboard')}</>}
function Queue({rows}:Props){return <><b>传输进度未接入</b>{['文件上传','同步任务'].map(n=><div className="tile" key={n}>{row(n,'— / —')}{bar()}</div>)}{detail(rows,'receiver','消息与附件')}</>}
function Quota({rows,source:{meter}}:Props){
 return <>{row('Codex Proxy',pill(rows.find(s=>s.id==='codex-proxy')))}{['5 小时','每周'].map((l,i)=>{
 const w=meter.data?.quota[i]
 return <div className="tile" key={l}>{row(l+'剩余',<b>{num(w?.n)}</b>)}{bar(w?.n,i?'blue':'')}<small>{w?.reset?'重置 '+new Date(w.reset*1000).toLocaleString('zh-CN'):'重置时间未知'}</small></div>
 })}<small>{meter.error??meter.data?.at??'暂无额度快照'}</small>{detail(rows,'codex-proxy','额度详情')}</>
}
function Usage({rows,source:{meter}}:Props){
 const [by,set]=useState<'model'|'key'>('model')
 const groups=Array.from(meter.data?.totals[by]??[]).sort((a,b)=>b[1]-a[1])
 return <>{row('近 24 小时请求',<select aria-label="请求分组" value={by} onChange={e=>set(e.target.value as typeof by)}><option value="model">模型</option><option value="key">Key</option></select>)}
 {groups.slice(0,5).map(([k,n],i)=><div key={k}>{row(by==='key'?'Key · 排名 '+(i+1):k,n+' 次')}{bar(n*100/(groups[0][1]||1),i?'blue':'')}</div>)}
 {groups.length?<strong className="big">{groups.reduce((n,g)=>n+g[1],0)} 次</strong>:meter.error??'暂无统计'}{detail(rows,'codex-proxy','账单明细')}</>
}
function Controls({rows,control}:Props){return <>{rows.map(s=><div className="line" key={s.id}>{row(<a href={serviceHash(s.id)}>{name(s)} ›</a>,pill(s))}{s.id==='webdav'?link('目录控制',serviceHash(s.id)):control(s)}</div>)}{!rows.length&&'暂无服务'}</>}
function Availability({rows,samples}:Props){
 return <><b>本次浏览 · 最近 {samples.length} 次采样</b>{rows.map(s=><div key={s.id}>{row(name(s),pill(s))}<div className="ticks">{samples.map(d=>{
 const r=d.services.find(v=>v.id===s.id)
 return <span key={d.at} data-tone={r?stateText(r).tone:'muted'} title={time(d.at)+' '+(r?stateText(r).text:'未知')}/>
 })}</div></div>)}<small>绿 正常　红 异常　灰 未运行或未知</small></>
}
function Schedule(){return <><div className="tile tint">下一次执行<div className="big">— : —</div></div>{row('计划列表','未接入')}{row('执行记录','无数据')}{link('控制台设置','#settings')}</>}
function Rules({rows}:Props){return <>{path('事件','匹配条件','动作')}<div className="tile dark">规则定义未接入<br/>暂无触发记录</div>{detail(rows,'receiver','查看通知')}</>}
function ActivityFeed({samples,data,rows}:Props){
 const [selected,set]=useState('')
 const changes=samples.flatMap((d,i)=>rows.flatMap(s=>{
 const a=samples[i-1]?.services.find(r=>r.id===s.id),b=d.services.find(r=>r.id===s.id)
 return a&&b&&a.status!==b.status?[{at:d.at,label:name(s)+' · '+stateText(b).text}]:[]
 }))
 const events=[...changes,...(data.operations??(data.operation?[data.operation]:[])).filter(o=>rows.some(s=>s.id===o.id)).map(o=>({at:o.at,label:o.id+' · '+o.action+' · '+o.state}))].sort((a,b)=>b.at-a.at)
 return <><b>本页服务变化与操作</b><div className="timeline">{events.slice(0,8).map((v,i)=>row(time(v.at),v.label,i))}{!events.length&&'本次浏览暂无变化'}</div><select value={selected} aria-label="活动历史服务" onChange={e=>set(e.target.value)}><option value="">查询服务历史…</option>{rows.map(s=><option key={s.id} value={s.id}>{name(s)}</option>)}</select>{rows.some(s=>s.id===selected)&&<ServiceLog key={selected} id={selected}/>}</>
}
function Inbox({source:{events},rows}:Props){
 const [app,set]=useState('')
 const items=events.data?.filter(e=>!app||e.app===app)??[]
 return <>{row('近期通知',<select aria-label="通知应用" value={app} onChange={e=>set(e.target.value)}><option value="">全部</option>{Array.from(new Set(events.data?.map(e=>e.app).filter(Boolean))).map(a=><option key={a}>{a}</option>)}</select>)}
 {items.slice(0,5).map(e=>row(<><b>{e.appLabel||e.app}</b><br/>{e.title||'通知'}</>,time(noticeAt(e)*1000),e.seq))}{!items.length&&(events.error??'暂无通知')}{detail(rows,'receiver','打开消息')}{rows.some(s=>s.id==='receiver')&&link('历史通知','#history')}</>
}
function Logs({source:{events}}:Props){
 const [q,set]=useState('')
 const list=events.data?.filter(e=>[e.appLabel,e.app,e.title,phase(e)].join(' ').includes(q))??[]
 return <><input aria-label="搜索事件" placeholder="搜索近期通知" value={q} onChange={e=>set(e.target.value)}/><table><thead><tr><th>时间</th><th>来源</th><th>类型</th><th>标题</th></tr></thead><tbody>{list.slice(0,6).map(e=><tr key={e.seq}><td>{time(noticeAt(e)*1000)}</td><td>{e.appLabel||e.app}</td><td>{e.capture?.state??'通知'}</td><td>{e.title}</td></tr>)}</tbody></table><div className="tile dark">{list.length?'最近事件 · #'+list[0].seq:events.error??'暂无匹配记录'}</div></>
}
function Alerts({rows,data}:Props){
 const bad=rows.filter(s=>stateText(s).tone==='error'||s.controlPending)
 return <>{row('需关注的服务',bad.length+' 项')}{data.degraded&&<p>状态数据不完整</p>}{bad.map(s=><div className="tile alert" key={s.id}>{row(name(s),pill(s))}<p>{s.detail||s.label}</p>{link('查看处理',serviceHash(s.id))}</div>)}{!bad.length&&'暂无已报告的异常或待确认操作'}</>
}
function Shortcuts({rows}:Props){
 const [editing,edit]=useState(false)
 const [hidden,set]=useState<string[]>(()=>{try{const h=JSON.parse(localStorage.getItem('wd.shortcuts')??'[]');return Array.isArray(h)?h:[]}catch{return []}})
 const [error,warn]=useState(false)
 function toggle(n:string){
  const next=hidden.includes(n)?hidden.filter(v=>v!==n):[...hidden,n]
  set(next)
  try{localStorage.setItem('wd.shortcuts',JSON.stringify(next));warn(false)}catch{warn(true)}
 }
 const has=(id:string)=>rows.some(s=>s.id===id)
 const actions=[['设备','#tools',Monitor],['剪贴板','#tools/clipboard',Clipboard],['设置','#settings',Settings],['文件',has('webdav')?serviceHash('webdav'):'#tools',Folder],['消息','#messages',Mail],['通知日志','#history',List]] as const
 return <>{row('我的快捷方式',<button className="button" onClick={()=>edit(!editing)}>{editing?'保存并关闭':'编辑'}</button>)}{error&&'本次设置无法保存'}<div className="tiles3">{actions.slice(0,has('receiver')?6:4).map(([n,h,Icon])=>editing?<label key={n} className="tile"><input type="checkbox" checked={!hidden.includes(n)} onChange={()=>toggle(n)}/>{n}</label>:hidden.includes(n)?null:<a className="tile" href={h} key={n}><Icon/><br/>{n}</a>)}</div></>
}
function Mini({source:s,rows}:Props){
 const m=s.current?.processes['system:main']
 return <><div className="tiles2">{tile('CPU',num(m?.cpu))}{tile('GPU',num(m?.gpu))}</div>{row('Proxy',pill(rows.find(s=>s.id==='codex-proxy')))}</>
}
import {AutomationTile} from './dotmail'
export const views:ComponentType<Props>[]=[Health,Directory,Topology,Inspector,Matrix,DeviceActions,SnapshotView,Trend,Gauge,Disk,Rank,Power,Route,Latency,Ports,Addresses,Sessions,Throughput,Dav,Backup,Records,Files,Clips,Queue,Quota,Usage,Controls,Availability,Schedule,Rules,ActivityFeed,Inbox,Logs,Alerts,Shortcuts,Mini,AutomationTile]
