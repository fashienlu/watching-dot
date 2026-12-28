import {useDarkTheme} from './theme-mode'
import {consoleFetch} from './console-session.ts'
import {NativeSelect,NativeSelectOption} from './components/ui/native-select';import {Slider} from './components/ui/slider';import {Input,Collapse} from './shadcn-controls'
import React,{useEffect,useRef,useState} from 'react'
import {init,use,type EChartsType} from 'echarts/core'
import {LineChart} from 'echarts/charts'
import {GridComponent,LegendComponent,TooltipComponent} from 'echarts/components'
import {CanvasRenderer} from 'echarts/renderers'
import {parseHistory,splitCpu,formatResourceValue,type History,type Metric} from './resource-data'
use([LineChart,GridComponent,LegendComponent,TooltipComponent,CanvasRenderer])
export default function Resources(){
 const dark=useDarkTheme()
 const [metric,setMetric]=useState<Metric>('cpu'),[minutes,setMinutes]=useState('15'),[raw,setRaw]=useState('3'),[threshold,setThreshold]=useState(3)
 const [history,setHistory]=useState<History>(),[error,setError]=useState('')
 const view=useRef<HTMLDivElement>(null),chart=useRef<EChartsType|null>(null)
 useEffect(()=>{
  const stop=new AbortController();let busy=false;setHistory(undefined);setError('')
  async function refresh(){if(busy||document.hidden)return;busy=true
   try{const q=new URLSearchParams({metric,minutes});const r=await consoleFetch('/api/resources/history?'+q,{cache:'no-store',credentials:'same-origin',signal:AbortSignal.any([stop.signal,AbortSignal.timeout(6500)])})
    if(!r.ok)throw Error('无法读取采样（HTTP '+r.status+'）')
    const data=parseHistory(await r.json());if(!stop.signal.aborted){setHistory(data);setError('')}
   }catch(e){if(!stop.signal.aborted){setError(e instanceof Error?e.message:'无法读取采样');setHistory(undefined)}}finally{busy=false}}
  void refresh();const timer=setInterval(refresh,10000);document.addEventListener('visibilitychange',refresh)
  return()=>{stop.abort();clearInterval(timer);document.removeEventListener('visibilitychange',refresh)}
 },[metric,minutes])
 const other=metric==='cpu'&&history?splitCpu(history,threshold).other:[]
 useEffect(()=>{if(!view.current)return;const c=init(view.current)
  const resize=new ResizeObserver(()=>c.resize());resize.observe(view.current);chart.current=c
  return()=>{resize.disconnect();c.dispose();chart.current=null}
 },[])
 useEffect(()=>{const c=chart.current;if(!c)return;if(!history?.points.length){c.clear();return}
  const g=splitCpu(history,threshold)
  const keys=metric==='cpu'?[...g.major,...(g.other.length?['__other__']:[])]:[...new Set(history.points.flatMap(p=>Object.keys(p.v)))]
  const unit=metric==='memMiB'||metric==='vramMiB'?' MiB':metric==='cpu'||metric==='gpu'?'%':' KiB/s'
 
  c.setOption({animation:false,color:dark?['#f5f5f5','#54d7bd','#ffbc73','#c2a9ff','#ff95a2','#cee78d']:['#333333','#007c69','#a45100','#7650c1','#b52853','#5c781c'],textStyle:{color:getComputedStyle(view.current!).color},grid:{top:52,left:12,right:16,bottom:14,containLabel:true},legend:{top:5,itemWidth:20,itemHeight:10,pageIconColor:dark?"#d0d0d0":"#444444",pageIconInactiveColor:dark?"#666666":"#9a9a9a",pageTextStyle:{color:getComputedStyle(view.current!).color},bottom:'auto',type:'scroll',textStyle:{color:getComputedStyle(view.current!).color}},tooltip:{trigger:'axis',renderMode:'richText',valueFormatter:(v:unknown)=>formatResourceValue(v,unit)},xAxis:{type:'time',axisLine:{lineStyle:{color:dark?"#929292":"#65707c"}},axisLabel:{hideOverlap:true,fontSize:12,color:getComputedStyle(view.current!).color}},yAxis:{type:'value',min:0,splitLine:{lineStyle:{color:dark?"#404040":"#d3d8dd"}},axisLabel:{fontSize:12,color:getComputedStyle(view.current!).color,formatter:(v:number)=>formatResourceValue(v,unit)}},series:keys.map(id=>({id,name:id==='__other__'?'其他':history.labels[id],type:'line',lineStyle:{width:2.5},showSymbol:false,connectNulls:false,data:history.points.map(p=>[p.t,metric==='cpu'?g.value(p,id):p.v[id]??null])}))},true)
 },[history,metric,threshold,dark])
 const choice='min-h-11 rounded-lg border border-wd-line bg-wd-card px-2'
 return <section aria-labelledby="wd-resource-heading"><h2 id="wd-resource-heading" className="mb-3 text-xl font-semibold">资源图表</h2><div className="flex flex-wrap items-center gap-3">
 <label>指标 <NativeSelect className={choice} value={metric} onChange={e=>setMetric(e.target.value as Metric)}><NativeSelectOption value="cpu">CPU</NativeSelectOption><NativeSelectOption value="memMiB">内存</NativeSelectOption><NativeSelectOption value="gpu">GPU</NativeSelectOption><NativeSelectOption value="vramMiB">显存</NativeSelectOption></NativeSelect></label>
 <label>时段 <NativeSelect className={choice} value={minutes} onChange={e=>setMinutes(e.target.value)}><NativeSelectOption value="15">15 分钟</NativeSelectOption><NativeSelectOption value="60">60 分钟</NativeSelectOption></NativeSelect></label>
 </div>{metric==='cpu'&&<div className="mt-3 flex flex-wrap items-center gap-2"><label htmlFor="threshold-slider">CPU 合并阈值</label><Slider id="threshold-slider" aria-label="CPU 合并阈值" className="w-28" min={0} max={100} step={0.1} value={[threshold]} onValueChange={([v])=>{setThreshold(v);setRaw(String(v))}}/><Input className={choice+' w-24'} aria-label="CPU 合并阈值" type="number" inputMode="decimal" min="0" max="100" step="0.1" value={raw} onChange={e=>{setRaw(e.target.value);if(e.target.value!==''&&e.target.validity.valid)setThreshold(+e.target.value)}} onBlur={()=>setRaw(String(threshold))}/><span>%</span></div>}
 <div ref={view} className="mt-4 h-80 w-full rounded-2xl border border-wd-line bg-wd-card" role="img" aria-label="资源图表"/>
 {error?<p className="mt-2" role="alert">{error}</p>:<p className="mt-2" role="status">{history?history.points.length+' 个采样点':'加载中…'}</p>}
 {other.length>0&&<Collapse className="mt-2" items={[{key:"other",label:"其他包含 "+other.length+" 项",children:<ul>{other.map(k=><li key={k}>{history?.labels[k]??k}</li>)}</ul>}]}/>}</section>
}
