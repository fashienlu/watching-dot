import React,{useState,useEffect} from 'react'
import './meter-responsive.css'
import {BarChart3,Clock3,CalendarDays,RefreshCw,KeyRound} from 'lucide-react'
import {TokenTrend,QuotaTrend} from './meter-charts'
import {type AccountHistory,type TokenPoint,type Metric,type Group,metricLabels,intervalLabel,modelLabel} from './meter-history'
type W={remaining:number;reset:number|null}|null
type Row={day:number;key:string;model:string|null;kind:string;requests:number;success:number;failed:number;limited:number;ms:number;concurrent:number;inputTokens:number;cachedInputTokens:number;outputTokens:number;reasoningOutputTokens:number;totalTokens:number;usd:number;unknownPrice:number}
type Report={groups:Row[];tips:boolean;accounts:{at:number;snapshot:{five:W;week:W}}[];bucketMs?:number;timeline?:TokenPoint[];quotaHistory?:AccountHistory[];observedModels?:string[]}
const local=(ms:number)=>new Date(ms+8*3600000).toISOString().slice(0,16)
const now=()=>Math.ceil(Date.now()/60000)*60000
const presetHours={'5h':5,'24h':24,'7d':168} as const
type Preset=keyof typeof presetHours|'custom'
const label=(w:W)=>w?w.remaining+'% 剩余 · '+(w.reset?new Date(w.reset*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})+' 刷新':'刷新时间未知'):'不可用'
export default function MeterPanel({api,keys,models}:{api:(path:string,fields:Record<string,string>,signal?:AbortSignal)=>Promise<any>;keys:{id:string;label:string}[];models:string[]}){
 const [from,setFrom]=useState(local(now()-86400000)),[to,setTo]=useState(local(now()))
 const [preset,setPreset]=useState<Preset>('24h'),[interval,setIntervalChoice]=useState('auto'),[metric,setMetric]=useState<Metric>('totalTokens'),[group,setGroup]=useState<Group>('total')
 const [ids,setIds]=useState<string[]>([]),[selected,setSelected]=useState<string[]>([])
 const [data,setData]=useState<Report>(),[error,setError]=useState(''),[loading,setLoading]=useState(true),[rev,reload]=useState(0)
 useEffect(()=>{
  const a=new AbortController()
  setError('');setLoading(true)
  let pending=false
  async function read(){
   if(a.signal.aborted||pending||document.hidden)return
   const end=preset==='custom'?Date.parse(to+'+08:00'):now(),begin=preset==='custom'?Date.parse(from+'+08:00'):end-presetHours[preset]*3600000
   if(!Number.isFinite(begin+end)||end<=begin||end-begin>366*86400000){setError('请选择有效时间范围（最长366天）');setLoading(false);return}
   const unit=({'5m':300000,'15m':900000,'1h':3600000,'1d':86400000} as Record<string,number>)[interval]
   if(unit&&Math.ceil((end-begin)/unit)>2500){setError('数据桶太多，请选择更长统计间隔或缩短时间范围。');return}
   pending=true;setLoading(true)
   try{const r=await api('/statistics',{config:JSON.stringify({from:begin,to:end,keys:ids,models:selected,interval})},a.signal);if(!a.signal.aborted){setData(r);setError('')}}
   catch{if(!a.signal.aborted)setError('统计数据读取失败')}finally{pending=false;if(!a.signal.aborted)setLoading(false)}
  }
  void read();const timer=window.setInterval(read,30000)
  const visible=()=>{if(!document.hidden)void read()};document.addEventListener('visibilitychange',visible)
  return()=>{a.abort();window.clearInterval(timer);document.removeEventListener('visibilitychange',visible)}
 },[from,to,preset,interval,ids,selected,rev,api])
 const groups=data?.groups??[];const timeline=data?.timeline??[];const history=data?.quotaHistory??[];const modelChoices=[...new Set([...models,...(data?.observedModels??[]),...selected])]
 const toggle=(v:string[],id:string)=>v.includes(id)?v.filter(x=>x!==id):[...v,id]
 const sum=(f:(r:Row)=>number)=>groups.reduce((n,r)=>n+f(r),0)
 const names=new Map([...keys.map(k=>[k.id,k.label] as [string,string])] as [string,string][])
 const choose=(p:Preset)=>{if(p!=='custom'){const end=now();setFrom(local(end-presetHours[p]*3600000));setTo(local(end))}setPreset(p)}
 return <section className="wd-proxy-meter text-sm" aria-label="代理用量统计" aria-busy={loading}>
  <header className="wd-meter-header">
   <div className="wd-meter-heading"><BarChart3 size={20} aria-hidden="true"/><div><h2>调用统计</h2><p>北京时间（UTC+8）</p></div></div>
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
  {data&&<><label className="wd-meter-check wd-meter-notice"><input type="checkbox" checked={data.tips} onChange={async e=>{try{await api('/statistics-tips',{config:JSON.stringify({enabled:e.target.checked})});reload(rev+1)}catch{setError('提示设置未保存')}}}/><span>额度温馨提示 · 默认启用</span></label>
  <article className="wd-meter-card"><h3>额度余量随时间图</h3>
   <p className="wd-meter-help">上游账户的官方 5 小时/周额度，不受 Key / 模型筛选影响。仅展示实际观察时间点，刷新断线，不估算中间数据。</p>
   {data.quotaHistory===undefined?<p role="alert">当前代理未提供历史额度快照。</p>:<><QuotaTrend history={history}/><div className="wd-meter-account-observations">{history.map((a,i)=><p key={a.account}>账户 {i+1}：{a.observations} 次实际观察{a.sampled?'（长时间范围抽样展示）':''}</p>)}</div></>}
   {!data.accounts.length&&<p>此时间范围没有账户额度记录</p>}
   <div className="wd-meter-account-grid">{data.accounts.map((a,i)=><section key={i} className="wd-meter-account"><strong>账户 {i+1} · 最新观察 {new Date(a.at).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})}</strong><p className="wd-meter-icon-line"><Clock3 size={16} aria-hidden="true"/><span>五小时 {label(a.snapshot.five)}</span></p><p className="wd-meter-icon-line"><CalendarDays size={16} aria-hidden="true"/><span>每周 {label(a.snapshot.week)}</span></p></section>)}</div>
  </article>
  <article className="wd-meter-card"><h3>Token 用量随时间图</h3>
   <div className="wd-meter-control-grid">
    <label className="wd-meter-control"><span>统计间隔</span><select aria-label="统计间隔" value={interval} onChange={e=>setIntervalChoice(e.target.value)}><option value="auto">自动</option><option value="5m">5分钟</option><option value="15m">15分钟</option><option value="1h">1小时</option><option value="1d">1天</option></select></label>
    <label className="wd-meter-control"><span>指标</span><select aria-label="Token 指标" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>{Object.entries(metricLabels).map(([m,name])=><option key={m} value={m}>{name}</option>)}</select></label>
    <label className="wd-meter-control"><span>分组</span><select aria-label="Token 分组" value={group} onChange={e=>setGroup(e.target.value as Group)}><option value="total">总体</option><option value="key">按 Key</option><option value="model">按模型</option></select></label>
   </div>
   <p className="wd-meter-help">按请求开始时间分桶{data.bucketMs?'（每 '+intervalLabel(data.bucketMs)+'）':''}；官方与估算区分，未知 Token 不按零计算。</p>
   {data.timeline===undefined?<p role="alert">当前代理未提供 Token 时间序列。</p>:<TokenTrend rows={timeline} metric={metric} group={group} names={names}/>}
  </article>
  {!groups.length?<p>此范围暂无数据</p>:<>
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
