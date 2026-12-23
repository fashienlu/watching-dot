import React,{useState,useRef,useEffect} from 'react'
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
 const [data,setData]=useState<Report>(),[error,setError]=useState(''),[rev,reload]=useState(0)
 useEffect(()=>{
  const a=new AbortController()
  setError('');setData(undefined)
  let pending=false
  async function read(){
   if(a.signal.aborted||pending||document.hidden)return
   const end=preset==='custom'?Date.parse(to+'+08:00'):now(),begin=preset==='custom'?Date.parse(from+'+08:00'):end-presetHours[preset]*3600000
   if(!Number.isFinite(begin+end)||end<=begin||end-begin>366*86400000){setError('请选择有效时间范围（最长366天）');return}
   const unit=({'5m':300000,'15m':900000,'1h':3600000,'1d':86400000} as Record<string,number>)[interval]
   if(unit&&Math.ceil((end-begin)/unit)>2500){setError('数据桶太多，请选择更长统计间隔或缩短时间范围。');return}
   pending=true
   try{const r=await api('/statistics',{config:JSON.stringify({from:begin,to:end,keys:ids,models:selected,interval})},a.signal);if(!a.signal.aborted){setData(r);setError('')}}
   catch{if(!a.signal.aborted)setError('统计数据读取失败')}finally{pending=false}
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
 return <section className="space-y-4 text-sm">
 <div className="flex flex-wrap gap-3 items-center"><BarChart3/> 用量统计 · 北京时间（UTC+8）
 <label>时间范围 <select className="rounded-lg border border-wd-line bg-wd-card p-2" value={preset} onChange={e=>choose(e.target.value as Preset)}><option value="5h">近5小时</option><option value="24h">近24小时</option><option value="7d">近7天</option><option value="custom">自定义</option></select></label>
 <button aria-label="刷新统计" onClick={()=>reload(v=>v+1)}><RefreshCw size={16}/></button></div>
 {preset==='custom'&&<div className="flex flex-wrap gap-2"><label>开始 <input aria-label="开始时间" type="datetime-local" value={from} onChange={e=>setFrom(e.target.value)}/></label><label>结束 <input aria-label="结束时间" type="datetime-local" value={to} onChange={e=>setTo(e.target.value)}/></label></div>}
 <details><summary>筛选 · {ids.length||'全部'} Key · {selected.length||'全部'} 模型</summary>
 <div className="flex flex-wrap gap-3 py-2"><KeyRound size={16}/>{[...names].map(([id,name])=><label key={id}><input type="checkbox" checked={ids.includes(id)} onChange={()=>setIds(toggle(ids,id))}/> {name}</label>)}</div>
 <div className="flex flex-wrap gap-3">{modelChoices.map(m=><label key={m}><input type="checkbox" checked={selected.includes(m)} onChange={()=>setSelected(toggle(selected,m))}/> {modelLabel(m)}</label>)}</div>
 <button onClick={()=>{setIds([]);setSelected([])}}>清除筛选</button></details>
 {!data&&!error&&<p role="status">正在读取统计…</p>}{error&&<p role="alert">{error}</p>}
 {data&&<><label><input type="checkbox" checked={data.tips} onChange={async e=>{try{await api('/statistics-tips',{config:JSON.stringify({enabled:e.target.checked})});reload(rev+1)}catch{setError('提示设置未保存')}}}/> 额度温馨提示 · 不限制使用</label>
 <article className="rounded-xl border border-wd-line p-3 space-y-2"><h3 className="font-semibold">额度余量随时间图</h3>
 <p>共享账号的官方 5 小时与周额度，不受 Key / 模型筛选影响。仅展示实际观测时间点，跨刷新断线，不补造数据。</p>
 {data.quotaHistory===undefined?<p role="alert">当前代理未提供历史额度快照。</p>:<><QuotaTrend history={history}/>{history.map((a,i)=><p className="text-xs opacity-75" key={a.account}>账号 {i+1}：{a.observations} 个真实观测点{a.sampled?'（长时间范围抽样展示）':''}</p>)}</>}
 {!data.accounts.length&&<p>此时间范围没有账号额度记录</p>}
 {data.accounts.map((a,i)=><section key={i} className="rounded-lg border border-wd-line p-3 space-y-2"><strong>账号 {i+1} · 最新观测 {new Date(a.at).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})}</strong><p><Clock3 size={16}/> 五小时 {label(a.snapshot.five)}</p><p><CalendarDays size={16}/> 本周 {label(a.snapshot.week)}</p></section>)}</article>
 <article className="rounded-xl border border-wd-line p-3 space-y-2"><h3 className="font-semibold">Token 用量随时间图</h3><div className="flex flex-wrap gap-3">
 <label>统计间隔 <select className="rounded-lg border border-wd-line bg-wd-card p-2" value={interval} onChange={e=>setIntervalChoice(e.target.value)}><option value="auto">自动</option><option value="5m">5分钟</option><option value="15m">15分钟</option><option value="1h">1小时</option><option value="1d">1日</option></select></label>
 <label>指标 <select className="rounded-lg border border-wd-line bg-wd-card p-2" value={metric} onChange={e=>setMetric(e.target.value as Metric)}>{Object.entries(metricLabels).map(([m,name])=><option key={m} value={m}>{name}</option>)}</select></label>
 <label>分组 <select className="rounded-lg border border-wd-line bg-wd-card p-2" value={group} onChange={e=>setGroup(e.target.value as Group)}><option value="total">汇总</option><option value="key">按 Key</option><option value="model">按模型</option></select></label></div>
 <p>根据请求开始时间分桶{data.bucketMs?'（每 '+intervalLabel(data.bucketMs)+'）':''}。官方与估算分开，未知 Token 不计入图表。</p>
 {data.timeline===undefined?<p role="alert">当前代理未提供 Token 时间序列。</p>:<TokenTrend rows={timeline} metric={metric} group={group} names={names}/>}</article>
 {!groups.length?<p>此范围内暂无请求</p>:<>
 <p>请求 {sum(r=>r.requests)} · 成功 {sum(r=>r.success)} · 失败 {sum(r=>r.failed)} · 429 {sum(r=>r.limited)} · 并发 {sum(r=>r.concurrent)} · 平均 {Math.round(sum(r=>r.ms)/sum(r=>r.requests))} ms</p>
 
 {['official','estimated','unknown'].map((kind,i)=>{
 const rows=groups.filter(r=>r.kind===kind);if(!rows.length)return null
 const n=(f:(r:Row)=>number)=>rows.reduce((s,r)=>s+f(r),0)
 if(i===2)return <p key={kind}>用量未知 · {n(r=>r.requests)} 次</p>
 const total=n(r=>r.totalTokens)
 return <article key={kind} className="rounded-xl border p-3"><strong>{i===0?'官方':'估算'} · {total.toLocaleString()} Token</strong>
 <div className="my-2 flex h-2 overflow-hidden rounded-full">{[n(r=>r.inputTokens-r.cachedInputTokens),n(r=>r.cachedInputTokens),n(r=>r.outputTokens-r.reasoningOutputTokens),n(r=>r.reasoningOutputTokens)].map((v,j)=><div key={j} style={{width:100*v/Math.max(1,total)+'%',background:['#777777','#53bcaf','#ec9955','#a783dc'][j]}}/>)}</div>
 输入 {n(r=>r.inputTokens)}（含缓存 {n(r=>r.cachedInputTokens)}） · 输出 {n(r=>r.outputTokens)}（含推理 {n(r=>r.reasoningOutputTokens)}）
 <p>公开价格估算 · {n(r=>r.unknownPrice)?'部分或全部未知':'$'+n(r=>r.usd).toFixed(6)} · 仅供参考</p></article>
 })}
 </>}</>}
 </section>
}