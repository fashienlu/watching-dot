import {useState,useEffect,type ReactNode} from 'react'
import {watchInventory,AdbInventory} from './adb-inventory'
import {fixedDevice,serviceCards,stateText} from './service-cards'
import {serviceHash} from './service-navigation'
import {useSources} from './widget-data'
import {views} from './widget-views'
import type {Snapshot,Service} from './status'
import './compositions.css'

export function Panel({title,children,wide=false}:{title:string,children:ReactNode,wide?:boolean}){
 return <section className={'ios-panel'+(wide?' full':'')}><h2>{title}</h2>{children}</section>
}
import {Metrics} from './metrics'
function Phone({reload}:{reload:number}){
 const [inv,set]=useState<Parameters<typeof import('./adb-inventory').InventoryView>[0]['data']>()
 useEffect(()=>watchInventory(set,()=>set(undefined)),[reload])
 return <><Metrics items={[[ '私网','未探测'],['端口','未探测'],['ADB 认证',inv?.fresh?inv.rows?.filter(r=>r.state==='device').length+' 台在线':'未确认']]}/>
 <Panel title="设备清单"><AdbInventory key={reload}/><div className="ios-links"><a href="#tools/flip">Flip 2</a><a href="#tools/tv">雷鸟电视</a><a href="#tools/zte">中兴手机</a></div></Panel>
 <Panel title="恢复策略"><p>连接异常时先检查设备授权，再核实连接状态。</p><div className="ios-links"><a href="#tools/screen">虚拟屏</a><a href="#service/dotmail">自动化与执行历史</a></div></Panel></>
}
export function DeviceDesk({children,data}:{children:ReactNode,data?:Snapshot}){
 const devices=[['Big','控制台主机','resources'],['Flip 2','手机','tools/flip'],['雷鸟电视','电视','tools/tv'],['中兴手机','手机','tools/zte']]
 const [index,pick]=useState(0),[tab,select]=useState('概览')
 const [label,type,path]=devices[index]
 const source=useSources(index===0&&tab==='概览'?[8]:[],0,false,false,false)
 const Trend=views[7]
 return <div className="ios-grid device-desk">
 <Panel title={'全部设备 · '+devices.length}>{devices.map(([name,kind],i)=><button className="ios-device" key={name} aria-pressed={index===i} onClick={()=>{pick(i);select('概览')}}><span>{name}<small>{kind}</small></span><small>{!i&&data?'已响应':'未核实'}</small></button>)}</Panel>
 <Panel title={label}><p>{type}</p><div className="ios-links">{['概览','服务','操作','信息'].map(t=><button key={t} aria-pressed={tab===t} onClick={()=>select(t)}>{t}</button>)}</div>
 {tab==='概览'?<>{!index&&data?<div className="wd36"><div className="proto"><Trend data={data} source={source} control={()=>null} rows={[]} samples={[]}/></div></div>:<p>尚无此设备的资源采样</p>}<h3>连接路径</h3><p>浏览器 › Big {index?'› '+label+'（未检查）':''}</p><h3>最近事件</h3>{index?'暂无设备专属回执':data?.operation?.message||'暂无操作回执'}</>:tab==='信息'?<p>名称 · {label}　设备类型 · {type}</p>:tab==='服务'?<a href={index?'#adb':'#shortcuts'}>{index?'ADB 与手机控制':'服务管理'} ›</a>:<a href={'#'+path}>打开{label}操作 ›</a>}</Panel>
 {children}</div>
}
export function Composition({route,data,reload,control,children}:{route:string,data:Snapshot,reload:number,control:(s:Service)=>ReactNode,children?:ReactNode}){
 const rows=serviceCards(data.services).map(c=>c.s)
 const has=(id:string)=>rows.some(s=>s.id===id)
 const ids:Record<string,number[]>={'#resources':[8,11],'#events':[31],'#network':[13,14,15,16,17,18],'#sync':[32,23,24,33],'#service/codex-proxy':[25,26]}
 const source=useSources(ids[route]??[],reload,has('codex-proxy'),has('receiver'),has('webdav'))
 const [samples,set]=useState<Snapshot[]>([])
 useEffect(()=>{if(route==='#events')set(old=>old.at(-1)?.at===data.at?old:[...old.slice(-23),data])},[data,route])
 const [filter,choose]=useState('全部')
 function view(id:number){const View=views[id-1];return <div className="wd36"><div className="proto"><View {...{rows,data,source,samples,control}}/></div></div>}
 const bad=rows.filter(s=>stateText(s).tone==='error'||s.controlPending)
 const m=source.current?.processes['system:main']
 const val=(v?:number,u='%')=>v==null?null:v.toFixed(1)+u
 const proxy=rows.find(s=>s.id==='codex-proxy')
 return <div className="ios-grid" data-section={route}>
 {route==='#adb'&&<Phone reload={reload}/>}
 {route==='#events'&&<>
 <div className="ws-strip full">{[['待处理事件',data.degraded?'未知':bad.length],['已恢复','未统计'],['断开',rows.filter(s=>s.status==='offline').length],['已验证',rows.filter(s=>stateText(s).tone==='ok').length+' 项正常']].map(([k,v])=><a key={k} href="#shortcuts"><small>{k}</small><b>{v}</b></a>)}</div>
 <Panel title="需要关注">{data.degraded&&<p>状态数据不完整</p>}{bad.map(s=><a className="ios-line" key={s.id} href={serviceHash(s.id)}>{s.name}<span>{s.controlPending?'待确认':stateText(s).text} ›</span></a>)}{!bad.length&&'暂无已报告异常'}</Panel>
 <Panel title="恢复流程"><p>触发　›　执行　›　校验</p><a href="#service/dotmail">查看自动化执行历史 ›</a></Panel>
 <Panel wide title="事件时间线"><div className="ios-links">{['全部','异常','正常'].map(k=><button aria-pressed={filter===k} key={k} onClick={()=>choose(k)}>{k}</button>)}</div>
 {filter==='全部'?view(31):<>{samples.flatMap((snap,i)=>snap.services.filter(s=>!fixedDevice(s.id)&&samples[i-1]?.services.some(a=>a.id===s.id&&a.status!==s.status)&&stateText(s).tone===(filter==='异常'?'error':'ok')).map(s=><p key={snap.at+s.id}>{new Date(snap.at).toLocaleTimeString()} · {s.name} · {stateText(s).text}</p>)).reverse().slice(0,20)}<small>仅显示本次浏览记录的状态变化</small></>}</Panel></>}
 {route==='#resources'&&<><Metrics items={[[ 'CPU',val(m?.cpu)],['GPU',val(m?.gpu)],['显存',val(m?.vramMiB,' MiB')]]}/><Panel title="CPU · GPU · VRAM">{view(8)}<details onToggle={e=>{if(e.currentTarget.open)window.dispatchEvent(new Event("resize"))}}><summary>资源图表与指标选择</summary>{children}</details></Panel><Panel title="提交内存"><div className="ios-line"><strong>未采集</strong>提交上限 · 未采集</div><h3>物理内存</h3>{val(m?.memMiB,' MiB')??'未采集'}<p>分页池 / 非分页池 · 未采集</p></Panel><Panel title="进程资源排行">{view(11)}</Panel><Panel title="磁盘容量">{view(10)}</Panel></>}
 {route==='#network'&&<><Panel title="私网拓扑">{view(13)}</Panel><Panel title="出口延迟">{view(14)}</Panel><Panel title="端口与应用入口">{view(15)}<details><summary>地址与连接会话</summary>{view(16)}{view(17)}</details></Panel><Panel title="网络吞吐">{view(18)}</Panel></>}
 {route==='#sync'&&<><Panel title="通知收件箱">{view(32)}</Panel><Panel title="剪贴板">{view(23)}</Panel><Panel title="同步队列">{view(24)}</Panel><Panel title="事件记录">{view(33)}</Panel></>}
 {route==='#service/codex-proxy'&&<><Panel title="服务状态"><p>代理服务 · {proxy?stateText(proxy).text:'未确认'}</p><p>私网入口 · 未单独探测</p><p>模型公网 API · 未单独探测</p></Panel><Panel title="额度窗口">{view(25)}</Panel><Panel title="模型调用分布">{view(26)}</Panel><Panel title="状态事件">{proxy?.detail||proxy?.label||'暂无服务回执'}</Panel></>}
 </div>
}
