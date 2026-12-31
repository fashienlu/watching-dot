import {Metrics} from './metrics'
import {useEffect,useState} from 'react'
import {consoleFetch} from './console-session'
import {validToken} from './actions'
import './dotmail.css'
type Event={at:number,state:string,code?:number}
type Task={protected?:boolean,historyRevision?:string,blocked?:string,outcome?:string,observed?:number,retry?:number,pending?:boolean,revision?:string,requested?:boolean,uid?:string,enabled?:boolean,command?:string,managed?:boolean,historySource?:string,id:string,state:string,purpose:string,source:string,trigger?:string,created?:number,last?:number,next?:number,expires?:number,path?:string,body?:string,events:Event[]}
type Report={rows:Task[],coverage:string[],ok:boolean,writable:boolean}
const labels:Record<string,string>={waiting:'等待',ready:'待处理',completed:'已完成',expired:'已过期',cancelled:'已取消',failed:'失败',accepted:'已受理',sending:'发送中',unknown:'待核实',unrecognized:'未知状态',registered:'已登记',running:'运行中',queued:'排队',scheduled:'已计划',disabled:'已停用'}
const history=(t:Task)=>['completed','expired','cancelled','failed'].includes(t.state)
const source=(t:Task)=>({Local:'Dotmail 审核脚本',CLI:'Dotmail 登记',Windows:'Windows 调度器',WD:'WD 内部恢复'}[t.source]??t.source)
const inTab=(t:Task,past:boolean)=>past?(history(t)||t.source==='Windows'||t.source==='WD'):!history(t)
const kind=(t:Task)=>t.source==='Local'?'脚本':'计划任务'
const time=(v?:number)=>v?new Date(v*1000).toLocaleString('zh-CN',{hour12:false}):'未知'
const api='/api/dotmail'
const actions:Record<string,string>={enable:'启用',disable:'停用',add:'新建',cancel:'取消任务',complete:'确认已完成',tick:'采样一次'}
export function Dotmail({mini=false}:{mini?:boolean}){
 const [report,set]=useState<Report>(),[error,warn]=useState(''),[reload,refresh]=useState(0),[busy,lock]=useState(false)
 const [past,tab]=useState(false),[q,search]=useState(''),[filters,filter]=useState(['','','']),[since,start]=useState(''),[until,end]=useState(''),[id,input]=useState('wd-')
 const token=typeof document==="undefined"?"":document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
 useEffect(()=>{
 const ac=new AbortController()
 consoleFetch(api,{cache:'no-store',signal:AbortSignal.any([ac.signal,AbortSignal.timeout(15000)])}).then(async r=>{
 if(!r.ok)throw Error(String(r.status))
 const v=await r.json()
 if(!Array.isArray(v.rows)||!Array.isArray(v.coverage))throw Error()
 if(!ac.signal.aborted){set(v);warn('')}
 }).catch(e=>{if(!ac.signal.aborted){set(undefined);warn(['401','403'].includes(e.message)?'仅限所有者私有入口':'管理接口不可用')}})
 return ()=>ac.abort()
 },[reload])
 async function mutate(op:string,id:string){
 if(busy)return
 const toggle=op==='enable'||op==='disable'
 const plan=toggle?report?.rows.find(t=>t.uid===id||t.uid+':'+t.revision===id):undefined
 if(!confirm(actions[op]+' '+(plan?.id??id)+'？'+(toggle?(plan?.source==='WD'?'只保存意向，切换前不会启动恢复。':'仅影响后续触发，不中断正在执行的任务。'):op==='cancel'?'取消后不可恢复。':op==='complete'?'仅在已核实结果时确认。':'仅本地条件，不发送邮件。')))return
 lock(true)
 try{
 const r=await consoleFetch(api,{method:'POST',body:new URLSearchParams({form_token:token,op,id}),signal:AbortSignal.timeout(20000)})
 if(!r.ok)throw Error(String(r.status))
 const updated:Report=await r.json()
 if(toggle&&!updated.rows.some(t=>t.uid===plan?.uid&&(t.source==='WD'?t.requested:t.enabled)===(op==='enable')))throw Error('409')
 set(updated);warn(toggle?(plan?.source==='WD'?'意向已保存，执行器仍停用':'已回读确认'+actions[op]+'状态'):'');input('wd-')
 }catch(e){warn(e instanceof Error&&e.message==='403'?'权限或操作范围不允许':e instanceof Error&&e.message==='409'?'计划已变化或结果未确认，请重新读取':'结果未确认，请刷新核实后再操作');set(undefined)}
 finally{lock(false)}
 }
 useEffect(()=>{
 if(!mini)return
 const timer=setInterval(()=>{if(!document.hidden)refresh(n=>n+1)},60000)
 return ()=>clearInterval(timer)
 },[mini])
 return <TaskReport {...{report,error,busy,reload,refresh,mini,past,tab,q,search,filters,filter,since,start,until,end,id,input,token,mutate}}/>
}
export function TaskReport({report,error="",busy=false,reload=0,refresh=()=>{},mini=false,past=false,tab=()=>{},q="",search=()=>{},filters=["","",""],filter=()=>{},since="",start=()=>{},until="",end=()=>{},id="wd-",input=()=>{},token="",mutate=()=>{}}:{report?:Report,error?:string,busy?:boolean,reload?:number,refresh?:(n:number)=>void,mini?:boolean,past?:boolean,tab?:(v:boolean)=>void,q?:string,search?:(v:string)=>void,filters?:string[],filter?:(v:string[])=>void,since?:string,start?:(v:string)=>void,until?:string,end?:(v:string)=>void,id?:string,input?:(v:string)=>void,token?:string,mutate?:(op:string,id:string)=>void}){
 const rows=report?.rows??[],current=rows.filter(t=>!history(t)&&kind(t)!=='脚本')
 const next=current.map(t=>t.next??0).filter(v=>v>Date.now()/1000).sort((a,b)=>a-b)[0]
 const recent=rows.filter(t=>t.historySource!=="actions").flatMap(t=>t.events).filter(e=>e.at>=Date.now()/1000-86400&&e.at<=Date.now()/1000)
 const status=error||(report?report.ok?'管理接口正常':'管理接口可用 · 部分来源异常':'读取中…')
 const connected=rows.some(t=>t.source!=="WD"&&t.state!=="unknown")
 if(mini)return <><div>{status}</div>{report&&<><strong className="big">{connected?current.length:'—'} 已列计划</strong><div>{recent.length?'24h 已知记录 '+recent.length:'24h 无可核实记录'}</div><small>下次 {time(next)}</small></>}<a className="button" href="#service/dotmail">查看自动化 ›</a></>
 const values=(t:Task)=>[labels[t.state]??t.state,kind(t),source(t)]
 const list=rows.filter(t=>inTab(t,past)&&filters.every((v,i)=>!v||values(t)[i]===v)&&[t.id,t.purpose,t.source,t.state,t.trigger,t.command,...values(t)].join(' ').toLowerCase().includes(q.trim().toLowerCase())&&(!(since||until)||[t.created,t.last,t.next,...t.events.map(e=>e.at)].some(v=>v&&(!since||v>=Date.parse(since+'T00:00')/1000)&&(!until||v<=Date.parse(until+'T23:59:59.999')/1000))))
 const write=report?.writable&&validToken(token)
 return <section className="dm37" aria-label="自动化">
 <Metrics items={[["登记任务",report?rows.length:null],["已启用",report?rows.filter(t=>t.enabled===true).length:null],["等待事件",report?current.filter(t=>t.state==="waiting").length:null]]}/><h2>任务清单</h2><div className="dmline"><strong role="status">{status}</strong><button disabled={busy} onClick={()=>refresh(reload+1)}>重新读取</button></div>
 <details><summary>来源与历史统计</summary><p>{report?.coverage.join(' · ')}</p>
 {report&&<p>{recent.length?<>近 24 小时完成 {recent.filter(e=>e.state==='completed').length} · 失败 {recent.filter(e=>e.state==='failed').length}（仅统计已接入记录）。</>:"近 24 小时暂无可核实记录。"}CLI 只记录状态变化，过期时间不代表下一次触发。</p>}</details>{report&&<>
 {write?<details><summary>新建本地条件</summary><p>Windows 提交率低于 85% 持续 60 秒，采样间隔不超过 15 秒，24 小时有效。需手动采样或另行登记触发器。</p><div className="dmline"><input aria-label="任务 ID" value={id} maxLength={64} onChange={e=>input(e.target.value)}/><button disabled={busy||!/^wd-[a-zA-Z0-9_-]{1,61}$/.test(id)||rows.some(t=>t.id===id)} onClick={()=>mutate('add',id)}>新建</button></div></details>:<p>Dotmail 条件只读 · 未授权本地管理或缺少页面校验</p>}
 <div className="dmline">{[false,true].map(v=><button key={+v} aria-pressed={past===v} onClick={()=>tab(v)}>{v?'历史':'当前'} {rows.filter(t=>inTab(t,v)).length}</button>)}</div>
 {past&&<small>按计划展开查看记录。日期仅筛选已载入的计划时间和回执，不搜索 Windows 日志。</small>}
 <details><summary>筛选任务</summary><div className="dmline"><input type="search" aria-label="搜索自动化" placeholder="搜索 ID、用途或来源" value={q} onChange={e=>search(e.target.value)}/>
 {['状态','类型','来源'].map((name,i)=><select key={name} aria-label={name} value={filters[i]} onChange={e=>filter(filters.map((v,j)=>i===j?e.target.value:v))}><option value="">全部{name}</option>{[...new Set(rows.map(t=>values(t)[i]))].map(v=><option key={v}>{v}</option>)}</select>)}
 <label>相关日期从 <input type="date" value={since} onChange={e=>start(e.target.value)}/></label><label>至 <input type="date" value={until} onChange={e=>end(e.target.value)}/></label></div></details>
 {!list.length&&<p>{!rows.length?'无可核实记录，请检查来源':'本分类及筛选条件下暂无记录'}</p>}
 {list.map(t=><article key={t.uid??t.source+t.id}>
 <div className="dmline"><strong>{t.id}</strong><span>{values(t)[0]}</span><small>{kind(t)} · {source(t)} · {t.enabled==null?"启用状态未知":t.enabled?"已启用":"已停用"}</small></div>
 <div className="dmtimes"><span>{t.purpose}</span><span>下次触发 · {time(t.next)}</span><span>最近结果 · {t.outcome??"未核实"}</span></div><p>触发条件 · {t.trigger||'触发方式未知'}{t.expires&&t.expires<Date.now()/1000&&!history(t)?' · 已过有效期，等待 CLI 复核':''}</p>
 {t.uid==='wd:flip2:tcp'&&<div className="dmtimes">
 <div>恢复状态<br/>{t.blocked||'尚未取得状态'}</div>
 <div>最近结果<br/>{t.outcome??'暂无已核实结果'}</div>
 <div>状态更新时间<br/>{time(t.observed)}</div>
 <div>最早重试<br/>{t.enabled&&t.retry?time(t.retry):'未安排'}</div>
 </div>}
 {!past&&<PlanSwitch task={t} allowed={validToken(token)} busy={busy} mutate={mutate}/>}
 <details><summary>版本与执行详情</summary>{t.command&&<code>{t.command}</code>}
 <div className="dmtimes">{[['创建',t.created],[t.source==='WD'?'最近启动意向':'最后采样 / 执行',t.last],['下次触发',t.next],['有效期至',t.expires]].map(([k,v])=><div key={k}>{k}<br/>{time(v as number)}</div>)}</div>
 {t.source==="Windows"&&t.historySource!=="actions"&&t.events.length>0&&<p>最近回执 · {labels[t.events.at(-1)!.state]??"未知"} · 返回码 {t.events.at(-1)?.code??"未知"}</p>}
 {t.state==='failed'&&<p>执行失败 · {t.events.at(-1)?.code??'无错误码'}</p>}
 {t.source==='Windows'?<WindowsHistory key={t.uid+':'+t.historyRevision} task={t}/>:<details><summary>{t.source==='WD'?'恢复状态记录':'执行与状态记录'} {t.events.length?`(${t.events.length})`:"· 无可用回执"}</summary>{t.events.length?[...t.events].reverse().map((e,i)=><p key={i}>{time(e.at)} · {labels[e.state]??e.state} {e.code!=null?'返回码 '+e.code:''}</p>):'暂无可用记录'}</details>}
 {t.body&&<details><summary>查看审核版本</summary>{t.path}<p>仅显示已审核版本的安全行，其他内容隐藏。</p><pre>{t.body}</pre></details>}
 </details>{write&&t.managed&&t.source==='CLI'&&t.id.startsWith('wd-')&&['waiting','ready'].includes(t.state)&&<div className="dmline">{['tick','cancel',...t.state==='ready'?['complete']:[]].map(op=><button key={op} disabled={busy} onClick={()=>mutate(op,t.id)}>{actions[op]}</button>)}</div>}
 </article>)}
 <div className="ios-grid"><section className="ios-panel"><h2>自动恢复</h2>{rows.find(t=>t.uid==='wd:flip2:tcp')?.purpose??'未读取到恢复计划'}</section><section className="ios-panel"><h2>历史执行</h2>{recent.length?[...recent].sort((a,b)=>b.at-a.at).slice(0,4).map((e,i)=><p key={i}>{time(e.at)} · {labels[e.state]??e.state}</p>):'近 24 小时暂无可核实记录'}<button onClick={()=>tab(true)}>查看历史</button></section></div></>}
 </section>
}
export function AutomationTile(){return <Dotmail mini/>}



export function PlanSwitch({task:t,allowed,busy,mutate}:{task:Task,allowed:boolean,busy:boolean,mutate:(op:string,id:string)=>void}){
 if(t.protected||t.uid==='windows:e4ef5a116aae3c98fa6a7908e13e647fea62b4725d54dc4bf034f685f907e198')return <small>切换前保护原生执行器，暂不可启停</small>
 const wd=t.uid==='wd:flip2:tcp'
 const value=wd?t.requested:t.enabled
 if(!wd&&t.source!=='Windows')return <small>此登记来源不支持独立启停，取消不会保留为暂停状态。</small>
 if(!wd&&(!t.revision||!t.uid))return <small>{t.purpose?.includes('原生执行器')?'切换前保护原生执行器，暂不可启停':'计划身份或权限未核实，无法启停'}</small>
 if(typeof value!=='boolean')return <small>开关状态未知，请重新读取</small>
 const key=wd?t.uid!:t.uid+':'+t.revision
 return <div className="dmline">
 <button role="switch" aria-label={t.id+(wd?' 恢复意向':' 自动化')} aria-checked={value} disabled={!allowed||busy}
 onClick={()=>mutate(value?'disable':'enable',key)}>{wd?'恢复意向':'自动化'} · {value?'开':'关'}</button>
 <small>{!allowed&&'缺少操作权限或页面校验 · '}{wd?'仅保存意向，执行器仍停用':'停用不打断当前执行'}</small>
 </div>
}

type ActionHistory={status:'ok'|'partial'|'empty'|'unavailable'|'stale',events:{at:number,code:number}[]}
export async function readActions(key:string,signal:AbortSignal,request=consoleFetch):Promise<ActionHistory>{
 const r=await request(api+'/history/'+encodeURIComponent(key),{cache:'no-store',signal})
 if(r.status===409)return {status:'stale',events:[]}
 if(!r.ok)throw Error()
 const v=await r.json()
 if(!['ok','partial','empty','unavailable'].includes(v.status)||!Array.isArray(v.events)||v.events.length>100||
    !v.events.every((x:Event)=>Number.isSafeInteger(x.at)&&Number.isSafeInteger(x.code)))throw Error()
 return v
}
export function ActionLog({data}:{data:ActionHistory}){
 const description={ok:'最近的动作记录',partial:'仅显示部分记录，最多 100 条',empty:'可读日志中无匹配记录',unavailable:'操作日志不可用，请稍后重试',stale:'任务定义已变化，请重新读取计划'}
 return <><p role="status">{description[data.status]} · 动作返回码不代表整个任务的结果。历史按任务路径匹配，可能包含旧版本。</p>
 {data.events.map((e,i)=><p key={i}>{time(e.at)} · 动作返回码 {e.code}</p>)}</>
}
function WindowsHistory({task:t}:{task:Task}){
 const [open,expand]=useState(false),[data,set]=useState<ActionHistory>()
 const key=t.uid&&t.historyRevision?t.uid+':'+t.historyRevision:undefined
 useEffect(()=>{
  if(!open||!key)return
  const ac=new AbortController()
  set(undefined)
  readActions(key,AbortSignal.any([ac.signal,AbortSignal.timeout(8000)])).then(v=>{if(!ac.signal.aborted)set(v)})
   .catch(()=>{if(!ac.signal.aborted)set({status:'unavailable',events:[]})})
  return ()=>ac.abort()
 },[open,key])
 const known=t.historySource==='actions'
 return <details onToggle={e=>expand(e.currentTarget.open)}><summary>执行与状态记录 · {key?'展开读取动作历史':known?'已登记动作':'执行历史未知'}</summary>
 {data?<ActionLog data={data}/>:key?<p>读取中…</p>:!known&&<p>未取得可核实的任务版本</p>}
 {known&&(!key||data?.status==='unavailable')&&<><p>登记动作记录，仅供参考</p>{[...t.events].reverse().map((e,i)=><p key={i}>{time(e.at)} · 动作返回码 {e.code}</p>)}</>}
 </details>
}
