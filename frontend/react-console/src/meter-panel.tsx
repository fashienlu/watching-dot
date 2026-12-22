import React,{useState,useRef,useEffect} from 'react'
import {BarChart3,Clock3,CalendarDays,RefreshCw,KeyRound} from 'lucide-react'
import {init,use} from 'echarts/core'
import {BarChart,LineChart} from 'echarts/charts'
import {GridComponent,TooltipComponent,LegendComponent} from 'echarts/components'
import {CanvasRenderer} from 'echarts/renderers'
use([BarChart,LineChart,GridComponent,TooltipComponent,LegendComponent,CanvasRenderer])
type W={remaining:number;reset:number|null}|null
type Row={day:number;key:string;model:string|null;kind:string;requests:number;success:number;failed:number;limited:number;ms:number;concurrent:number;inputTokens:number;cachedInputTokens:number;outputTokens:number;reasoningOutputTokens:number;totalTokens:number;usd:number;unknownPrice:number}
type Report={groups:Row[];tips:boolean;accounts:{at:number;snapshot:{five:W;week:W}}[]}
const iso=(ms:number)=>new Date(ms).toISOString().slice(0,10)
const label=(w:W)=>w?w.remaining+'% 剩余 · '+(w.reset?new Date(w.reset*1000).toLocaleString()+' 刷新':'刷新时间未知'):'不可用'
function Trend({rows}:{rows:Row[]}){
 const ref=useRef<HTMLDivElement>(null)
 useEffect(()=>{
  if(!ref.current)return
  const chart=init(ref.current)
  const days=[...new Set(rows.map(r=>r.day))].sort((a,b)=>a-b)
  const series=(kind:string)=>days.map(d=>{const data=rows.filter(r=>r.kind===kind&&r.day===d);return data.length?data.reduce((a,b)=>a+b.totalTokens,0):null})
  chart.setOption({tooltip:{trigger:'axis',renderMode:'richText'},legend:{top:0},grid:{left:8,right:12,top:42,bottom:8,containLabel:true},xAxis:{type:'category',data:days.map(iso)},yAxis:{type:'value'},series:[{type:'bar',name:'官方 Token',data:series('official'),color:'#3877ed'},{type:'bar',name:'估算 Token',data:series('estimated'),color:'#df924b'}]})
  const ro=new ResizeObserver(()=>chart.resize());ro.observe(ref.current);return()=>{ro.disconnect();chart.dispose()}
 },[rows])
 return <div ref={ref} style={{height:236}}/>
}
export default function MeterPanel({api,keys,models}:{api:(path:string,fields:Record<string,string>,signal?:AbortSignal)=>Promise<any>;keys:{id:string;label:string}[];models:string[]}){
 const [from,setFrom]=useState(iso(Date.now()-6*86400000)),[to,setTo]=useState(iso(Date.now()))
 const [ids,setIds]=useState<string[]>([]),[selected,setSelected]=useState<string[]>([])
 const [data,setData]=useState<Report>(),[error,setError]=useState(''),[rev,reload]=useState(0)
 useEffect(()=>{
  const a=new AbortController()
  setError('');setData(undefined)
  const begin=Date.parse(from),end=Date.parse(to)+86400000
  if(!Number.isFinite(begin+end)||end<=begin||end-begin>366*86400000){setError('请选择 1 至 366 天');return}
  api('/statistics',{config:JSON.stringify({from:begin,to:end,keys:ids,models:selected})},a.signal).then(r=>{if(!a.signal.aborted)setData(r)}).catch(()=>{if(!a.signal.aborted)setError('统计暂不可用')})
  return()=>a.abort()
 },[from,to,ids,selected,rev,api])
 const groups=data?.groups??[]
 const toggle=(v:string[],id:string)=>v.includes(id)?v.filter(x=>x!==id):[...v,id]
 const sum=(f:(r:Row)=>number)=>groups.reduce((n,r)=>n+f(r),0)
 const names=new Map([...keys.map(k=>[k.id,k.label] as [string,string])] as [string,string][])
 return <section className="space-y-4 text-sm">
 <div className="flex flex-wrap gap-3 items-center"><BarChart3/> 用量统计 · UTC
 <input aria-label="开始日" type="date" value={from} onChange={e=>setFrom(e.target.value)}/><input aria-label="结束日" type="date" value={to} onChange={e=>setTo(e.target.value)}/>
 <button aria-label="刷新统计" onClick={()=>reload(rev+1)}><RefreshCw size={16}/></button></div>
 <details><summary>筛选 · {ids.length||'全部'} Key · {selected.length||'全部'} 模型</summary>
 <div className="flex flex-wrap gap-3 py-2"><KeyRound size={16}/>{[...names].map(([id,name])=><label key={id}><input type="checkbox" checked={ids.includes(id)} onChange={()=>setIds(toggle(ids,id))}/> {name}</label>)}</div>
 <div className="flex flex-wrap gap-3">{models.map(m=><label key={m}><input type="checkbox" checked={selected.includes(m)} onChange={()=>setSelected(toggle(selected,m))}/> {m}</label>)}</div>
 <button onClick={()=>{setIds([]);setSelected([])}}>清除筛选</button></details>
 {error&&<p role="alert">{error}</p>}
 {data&&<><label><input type="checkbox" checked={data.tips} onChange={async e=>{try{await api('/statistics-tips',{config:JSON.stringify({enabled:e.target.checked})});reload(rev+1)}catch{setError('提示设置未保存')}}}/> 额度温馨提示 · 不限制使用</label>
 <p>账户共享额度 · 选定时段末次快照，无法精确分摊给各 Key</p>
 {!data.accounts.length&&<p>五小时及周额度不可用</p>}
 {data.accounts.map((a,i)=><article key={i} className="rounded-xl border p-3 space-y-2"><strong>账户 {i+1} · {new Date(a.at).toLocaleString()}</strong><p><Clock3 size={16}/> 五小时 {label(a.snapshot.five)}</p><p><CalendarDays size={16}/> 本周 {label(a.snapshot.week)}</p></article>)}
 {!groups.length?<p>此范围内暂无请求</p>:<>
 <p>请求 {sum(r=>r.requests)} · 成功 {sum(r=>r.success)} · 失败 {sum(r=>r.failed)} · 429 {sum(r=>r.limited)} · 并发 {sum(r=>r.concurrent)} · 平均 {Math.round(sum(r=>r.ms)/sum(r=>r.requests))} ms</p>
 <Trend rows={groups}/>
 {['official','estimated','unknown'].map((kind,i)=>{
 const rows=groups.filter(r=>r.kind===kind);if(!rows.length)return null
 const n=(f:(r:Row)=>number)=>rows.reduce((s,r)=>s+f(r),0)
 if(i===2)return <p key={kind}>用量未知 · {n(r=>r.requests)} 次</p>
 const total=n(r=>r.totalTokens)
 return <article key={kind} className="rounded-xl border p-3"><strong>{i===0?'官方':'估算'} · {total.toLocaleString()} Token</strong>
 <div className="my-2 flex h-2 overflow-hidden rounded-full">{[n(r=>r.inputTokens-r.cachedInputTokens),n(r=>r.cachedInputTokens),n(r=>r.outputTokens-r.reasoningOutputTokens),n(r=>r.reasoningOutputTokens)].map((v,j)=><div key={j} style={{width:100*v/Math.max(1,total)+'%',background:['#397ae8','#53bcaf','#ec9955','#a783dc'][j]}}/>)}</div>
 输入 {n(r=>r.inputTokens)}（含缓存 {n(r=>r.cachedInputTokens)}） · 输出 {n(r=>r.outputTokens)}（含推理 {n(r=>r.reasoningOutputTokens)}）
 <p>公开价格估算 · {n(r=>r.unknownPrice)?'部分或全部未知':'$'+n(r=>r.usd).toFixed(6)} · 仅供参考</p></article>
 })}
 </>}</>}
 </section>
}