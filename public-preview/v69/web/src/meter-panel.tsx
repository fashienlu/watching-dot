import React,{useState,useEffect,useRef} from 'react'
import InfoHint from './info-hint'
import './meter-responsive.css'
import {BarChart3,Clock3,CalendarDays,RefreshCw,KeyRound} from 'lucide-react'
import {TokenTrend,QuotaTrend} from './meter-charts'
import {type AccountHistory,type TokenPoint,type Metric,type Group,metricLabels,intervalLabel,modelLabel} from './meter-history'
type W={remaining:number;reset:number|null}|null
type Row={day:number;key:string;model:string|null;kind:string;requests:number;success:number;failed:number;limited:number;ms:number;concurrent:number;inputTokens:number;cachedInputTokens:number;outputTokens:number;reasoningOutputTokens:number;totalTokens:number;usd:number;unknownPrice:number}
type LiveQuota={status:string;checkedAt:string|null;fiveHour:{remainingPercent:number;resetsAt:number}|null;weekly:{remainingPercent:number;resetsAt:number}|null}
type Report={liveQuota?:LiveQuota|null;quotaRefreshPending?:boolean;groups:Row[];tips:boolean;accounts:{at:number;snapshot:{five:W;week:W}}[];bucketMs?:number;timeline?:TokenPoint[];quotaHistory?:AccountHistory[];observedModels?:string[]}
const local=(ms:number)=>new Date(ms+8*3600000).toISOString().slice(0,16)
const now=()=>Math.ceil(Date.now()/60000)*60000
const presetHours={'5h':5,'24h':24,'7d':168} as const
type Preset=keyof typeof presetHours|'custom'
const relative=(reset:number)=>{const h=Math.max(0,(reset-Date.now()/1000)/3600);if(h<1)return '不足1小时后刷新';const n=Math.round(h);return '约'+Math.floor(n/24)+'天'+n%24+'小时后刷新'}
const label=(w:W,week=false)=>w?w.remaining+'% 剩余 · '+(w.reset?(week?relative(w.reset):new Date(w.reset*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})+' 刷新'):'刷新时间未知'):'不可用'
export default function MeterPanel({api,keys,models}:{api:(path:string,fields:Record<string,string>,signal?:AbortSignal)=>Promise<any>;keys:{id:string;label:string}[];models:string[]}){
 const [from,setFrom]=useState(local(now()-86400000)),[to,setTo]=useState(local(now()))
 const [preset,setPreset]=useState<Preset>('24h'),[interval,setIntervalChoice]=useState('auto'),[metric,setMetric]=useState<Metric>('totalTokens'),[group,setGroup]=useState<Group>('total')
 const [ids,setIds]=useState<string[]>([]),[selected,setSelected]=useState<string[]>([])
 const [data,setData]=useState<Report>(),[error,setError]=useState(''),[loading,setLoading]=useState(true),[rev,reload]=useState(0),[quotaBusy,setQuotaBusy]=useState(false)
 const refreshQuota=useRef(false)
 useEffect(()=>{
  const a=new AbortController()
  setError('');setLoading(true)
  let pending=false;let timer2:number|undefined
  async function read(){
   if(a.signal.aborted||pending||document.hidden)return
   const end=preset==='custom'?Date.parse(to+'+08:00'):now(),begin=preset==='custom'?Date.parse(from+'+08:00'):end-presetHours[preset]*3600000
   if(!Number.isFinite(begin+end)||end<=begin||end-begin>366*86400000){setError('请选择有效时间范围（最长366天）');setLoading(false);return}
   const unit=({'5m':300000,'15m':900000,'1h':3600000,'1d':86400000} as Record<string,number>)[interval]
   if(unit&&Math.ceil((end-begin)/unit)>2500){setError('数据桶太多，请选择更长统计间隔或缩短时间范围。');return}
   pending=true;setLoading(true)
   try{const force=refreshQuota.current;refreshQuota.current=false;const r:Report=await api('/statistics',{config:JSON.stringify({from:begin,to:end,keys:ids,models:selected,interval,...(force?{refreshQuota:true}:{})})},a.signal);if(!a.signal.aborted){setData(r);setError('');setQuotaBusy(!!r.quotaRefreshPending);if(r.quotaRefreshPending)timer2=window.setTimeout(read,1200)}}
   catch{if(!a.signal.aborted){setError('读取失败');setQuotaBusy(false)}}finally{pending=false;if(!a.signal.aborted)setLoading(false)}
  }
  void read();const timer=window.setInterval(read,30000)
  const visible=()=>{if(!document.hidden)void read()};document.addEventListener('visibilitychange',visible)
  return()=>{a.abort();window.clearInterval(timer);if(timer2)window.clearTimeout(timer2);document.removeEventListener('visibilitychange',visible)}
 },[from,to,preset,interval,ids,selected,rev,api])
 const groups=data?.groups??[];const timeline=data?.timeline??[];const history=data?.quotaHistory??[];const modelChoices=[...new Set([...models,...(data?.observedModels??[]),...selected])]
 const toggle=(v:string[],id:string)=>v.includes(id)?v.filter(x=>x!==id):[...v,id]
 const sum=(f:(r:Row)=>number)=>groups.reduce((n,r)=>n+f(r),0)
 const names=new Map([...keys.map(k=>[k.id,k.label] as [string,string])] as [string,string][])
 const choose=(p:Preset)=>{if(p!=='custom'){const end=now();setFrom(local(end-presetHours[p]*3600000));setTo(local(end))}setPreset(p)}
 return <section className="wd-proxy-meter text-sm" aria-label="代理用量统计" aria-busy={loading}>
  <header className="wd-meter-header">
   <div className="wd-meter-heading"><BarChart3 size={20} aria-hidden="true"/><div><h2>调用统计</h2></div></div>
   <div className="wd-meter-header-controls">
    <label className="wd-meter-control"><span>时间范围</span><select aria-label="时间范围" value={preset} onChange={e=>choose(e.target.value as Preset)}><option value="5h">近5小时</option><option value="24h">近24小时</option><option value="7d">近7天</option><option value="custom">自定义</option></select></label>
    <button type="button" className="wd-meter-button" aria-label="刷新统计" onClick={()=>reload(v=>v+1)}><RefreshCw size={16} aria-hidden="true"/><span>刷新</span></button>
   </div>
  </header>
  {preset==='custom'&&<div className="wd-meter-control-grid"><label className="wd-meter-control"><span>开始时间</span><input aria-label="开始时间" type="datetime-local" value={from} onChange={e=>setFrom(e.target.value)}/></label><label className="wd-meter-control"><span>结束时间</span><input aria-label="结束时间" type="datetime-local" value={to} onChange={e=>setTo(e.target.value)}/></label></div>}
  <details className="wd-meter-filters"><summary><span>筛选</span><span className="wd-meter-filter-summary">{ids.length||'全部'} Key · {selected.length||'全部'} 模型</span></summary>
   <div className="wd-meter-filter-body">
    <fieldset className="wd-meter-filter-group"><legend><KeyRound size={16} aria-hidden="true"/> Key</legend><div className="wd-meter-options">{[...names].map(([id,name])=><label key={id} className={name.length>24?"wd-meter-check wd-meter-check-wide":"wd-meter-check"}><input type="checkbox" checked={ids.includes(id)} onChange={()=>setIds(toggle(ids,id))}/><span>{name}</span></label>)}</div></fieldset>
    <fieldset className="wd-meter-filter-group"><legend>模型</legend><div className="wd-meter-options">{modelChoices.map(m=><label key={m} className="wd-meter-check"><input type="checkbox" checked={selected.includes(m)} onChange={()=>setSelected(toggle(selected,m))}/><span>{modelLabel(m)}</span></label>)}</div></fieldset>
    <button type="button" className="wd-meter-button wd-meter-clear" onClick={()=>{setIds([]);setSelected([])}}>清除筛选</button>
   </div>
  </details>
  {!data&&!error&&<p role="status">正在读取统计。</p>}{loading&&data&&<p role="status" className="wd-meter-help">正在刷新，暂显示上一统计结果。</p>}{error&&<p role="alert">{error}{data?"（暂显示上一统计结果）":""}</p>}
  <article className="wd-meter-card"><div className="flex flex-wrap items-center justify-between gap-2"><div className="flex items-center gap-1"><h3>额度</h3><InfoHint label="额度">同一上游额度由所有 Key 共享。点击刷新查询当前额度。</InfoHint></div><button type="button" className="wd-meter-button" aria-label="刷新额度" disabled={quotaBusy} onClick={()=>{refreshQuota.current=true;setQuotaBusy(true);reload(v=>v+1)}}><RefreshCw size={16}/>{quotaBusy?'刷新中':'刷新'}</button></div>
   {data?.liveQuota?.checkedAt?<section className="wd-meter-account"><strong>更新时间 {new Date(data.liveQuota.checkedAt).toLocaleString('zh-CN',{hour12:false})}</strong><p className="wd-meter-icon-line"><Clock3 size={16}/><span>5 小时 {label(data.liveQuota.fiveHour?{remaining:data.liveQuota.fiveHour.remainingPercent,reset:data.liveQuota.fiveHour.resetsAt}:null)}</span></p><p className="wd-meter-icon-line"><CalendarDays size={16}/><span>周 {label(data.liveQuota.weekly?{remaining:data.liveQuota.weekly.remainingPercent,reset:data.liveQuota.weekly.resetsAt}:null,true)}</span></p></section>:<div className="wd-meter-account-grid">{(data?.accounts??[]).map((a,i)=><section key={i} className="wd-meter-account"><strong>{(data?.accounts.length??0)>1?'额度来源 '+(i+1)+' · ':''}更新时间 {new Date(a.at).toLocaleString('zh-CN',{hour12:false})}</strong><p className="wd-meter-icon-line"><Clock3 size={16}/><span>5 小时 {label(a.snapshot.five)}</span></p><p className="wd-meter-icon-line"><CalendarDays size={16}/><span>周 {label(a.snapshot.week,true)}</span></p></section>)}</div>}
   {data?.liveQuota?.status==='unknown'&&<p role="status" className="text-xs text-muted-foreground">实时额度暂不可用</p>}{!data?.accounts.length&&!data?.liveQuota?.checkedAt&&<p className="text-sm text-muted-foreground">暂无额度数据</p>}</article>
  {data&&<>
  <article className="wd-meter-card"><div className="flex items-center gap-1"><h3>额度图表</h3><InfoHint label="额度图表">显示官方额度历史，不受 Key 或模型筛选影响；仅记录真实采样值。</InfoHint></div>
   {data.quotaHistory===undefined?<p role="alert">暂无额度历史。</p>:<><QuotaTrend history={history}/></>}
   {!data.accounts.length&&<p>暂无额度历史</p>}

  </article>
  <article className="wd-meter-card"><div className="flex items-center gap-1"><h3>Token 用量</h3><InfoHint label="Token 用量">按请求开始时间统计；上游未报告的 Token 不计为零。</InfoHint></div>
   <div className="wd-meter-control-grid">
    <label className="wd-meter-control"><span>统计间隔</span><select aria-label="统计间隔" value={interval} onChange={e=>setIntervalChoice(e.target.value)}><option value="auto">自动</option><option value="5m">5分钟</option><option value="15m">15分钟</option><option value="1h">1小时</option><option value="1d">1天</option></select></label>
    <label className="wd-meter-control"><span>指标</span><select aria-label="Token 指标" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>{Object.entries(metricLabels).map(([m,name])=><option key={m} value={m}>{name}</option>)}</select></label>
    <label className="wd-meter-control"><span>分组</span><select aria-label="Token 分组" value={group} onChange={e=>setGroup(e.target.value as Group)}><option value="total">总体</option><option value="key">按 Key</option><option value="model">按模型</option></select></label>
   </div>

   {data.timeline===undefined?<p role="alert">暂无 Token 数据。</p>:<TokenTrend rows={timeline} metric={metric} group={group} names={names}/>}
  </article>
  {!groups.length?<p>暂无数据</p>:<>
   <dl className="wd-meter-summary-grid">{[['请求',sum(r=>r.requests)],['成功',sum(r=>r.success)],['失败',sum(r=>r.failed)],['429',sum(r=>r.limited)],['并发',sum(r=>r.concurrent)],['平均耗时',Math.round(sum(r=>r.ms)/Math.max(1,sum(r=>r.requests)))+' ms']].map(([name,value])=><div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}</dl>
   {['official','estimated','unknown'].map((kind,i)=>{
    const rows=groups.filter(r=>r.kind===kind);if(!rows.length)return null
    const n=(f:(r:Row)=>number)=>rows.reduce((s,r)=>s+f(r),0)
    if(i===2)return <p key={kind}>用量未知 · {n(r=>r.requests)} 次</p>
    const total=n(r=>r.totalTokens)
    return <article key={kind} className="wd-meter-card"><h3>{i===0?'官方':'估算'} · {total.toLocaleString()} Token</h3>
     <div className="wd-meter-token-bar">{[n(r=>r.inputTokens-r.cachedInputTokens),n(r=>r.cachedInputTokens),n(r=>r.outputTokens-r.reasoningOutputTokens),n(r=>r.reasoningOutputTokens)].map((v,j)=><div key={j} style={{width:100*v/Math.max(1,total)+'%',background:['#777777','#53bcaf','#ec9955','#a783dc'][j]}}/>)}</div>
     <div className="wd-meter-account-grid"><p>输入 {n(r=>r.inputTokens).toLocaleString()}（缓存 {n(r=>r.cachedInputTokens).toLocaleString()}）</p><p>输出 {n(r=>r.outputTokens).toLocaleString()}（推理 {n(r=>r.reasoningOutputTokens).toLocaleString()}）</p></div>
     <p>模型价格估算 · {n(r=>r.unknownPrice)?'部分或全部未知':'$'+n(r=>r.usd).toFixed(6)} · 仅供参考</p>
    </article>
   })}
  </>}</>}
 </section>
}
