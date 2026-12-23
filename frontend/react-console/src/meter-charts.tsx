import {useDarkTheme} from './theme-mode'
import React,{useRef,useEffect,useMemo,useState} from 'react'
import {init,use} from 'echarts/core'
import {BarChart,LineChart} from 'echarts/charts'
import {GridComponent,TooltipComponent} from 'echarts/components'
import {CanvasRenderer} from 'echarts/renderers'
import {type AccountHistory,type TokenPoint,type Metric,type Group,cnTime,tokenLines,quotaLines} from './meter-history'
use([BarChart,LineChart,GridComponent,TooltipComponent,CanvasRenderer])
const lightColors=['#323232','#168373','#a65b10','#7650c1','#b52853','#647f20','#8f5440','#787878'];const darkColors=['#f3f3f3','#54d7bd','#ffbc73','#c2a9ff','#ff95a2','#cee78d','#ed9f83','#a0a0a0']
const escapeHtml=(v:unknown)=>String(v).replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!))
const compactToken=(value:number)=>Math.abs(value)>=1e9?`${+(value/1e9).toFixed(1)}B`:Math.abs(value)>=1e6?`${+(value/1e6).toFixed(1)}M`:Math.abs(value)>=1e3?`${+(value/1e3).toFixed(1)}k`:String(value)
const compactTime=(ms:number)=>cnTime(ms).replace(/\s+/,'\n')
export function responsiveChartLayout(width:number){const narrow=width<430;return {splitNumber:Math.max(2,Math.min(7,Math.floor(width/(narrow?95:125)))),compact:narrow,tooltipWidth:Math.max(80,Math.min(340,Math.floor(width-24))),grid:{left:4,right:narrow?8:16,top:12,bottom:narrow?12:10,containLabel:true}}}
function layoutOptions(width:number,color:string,quota:boolean){const m=responsiveChartLayout(width);return {grid:m.grid,xAxis:{type:'time' as const,splitNumber:m.splitNumber,axisLabel:{hideOverlap:true,color,margin:8,fontSize:m.compact?10:12,formatter:m.compact?compactTime:cnTime}},yAxis:{type:'value' as const,min:0,...(quota?{max:100,splitNumber:5}:{}),axisLabel:{color,fontSize:m.compact?10:12,formatter:quota?(v:number)=>`${v}%`:compactToken}},tooltip:{confine:true,extraCssText:`max-width:${m.tooltipWidth}px;white-space:normal;overflow-wrap:anywhere;margin:0;`,position:(point:number[],_params:unknown,_dom:unknown,_rect:unknown,sizes:{contentSize:number[];viewSize:number[]})=>[Math.max(0,Math.min(point[0]+8,sizes.viewSize[0]-sizes.contentSize[0]-4)),Math.max(0,Math.min(point[1]+8,sizes.viewSize[1]-sizes.contentSize[1]-4))]}}}
type LegendItem={id:string;name:string;color:string;week?:boolean;estimated?:boolean}
function Legend({items,hidden,onToggle}:{items:LegendItem[];hidden:Set<string>;onToggle:(id:string)=>void}){return <div className="wd-meter-legend" role="group" aria-label="图例与可见系列">{items.map(item=><button type="button" key={item.id} aria-pressed={!hidden.has(item.id)} onClick={()=>onToggle(item.id)} title={item.name}><span aria-hidden="true" className="wd-meter-legend-swatch" data-week={item.week||undefined} style={{'--wd-series-color':item.color,opacity:item.estimated?.65:1} as React.CSSProperties}/><span>{item.name}</span></button>)}</div>}
function useHidden(){const [hidden,setHidden]=useState<Set<string>>(()=>new Set());return {hidden,onToggle:(id:string)=>setHidden(prev=>{const next=new Set(prev);if(next.has(id))next.delete(id);else next.add(id);return next})}}
function tooltipHTML(title:string,rows:string[]){return `<div class="wd-meter-tooltip" style="max-height:180px;overflow:auto"><div class="wd-meter-tooltip-title">${escapeHtml(title)}</div>${rows.map(v=>`<div>${escapeHtml(v)}</div>`).join('')}</div>`}
function useResponsiveChart(ref:React.RefObject<HTMLDivElement|null>,mounted:boolean,quota:boolean,dark:boolean,makeOption:(width:number,color:string)=>any){
 const chart=useRef<ReturnType<typeof init>|null>(null),latest=useRef(makeOption);latest.current=makeOption
 useEffect(()=>{const el=ref.current;if(!mounted||!el)return;const c=init(el);chart.current=c;const resize=()=>{if(el.clientWidth>0){c.resize();c.setOption(layoutOptions(el.clientWidth,getComputedStyle(el).color,quota),{lazyUpdate:true})}};const ro=new ResizeObserver(resize);ro.observe(el);return()=>{ro.disconnect();c.dispose();chart.current=null}},[mounted,quota])
 useEffect(()=>{const el=ref.current,c=chart.current;if(!el||!c)return;c.setOption(latest.current(el.clientWidth,getComputedStyle(el).color),{notMerge:true,lazyUpdate:true})},[makeOption,mounted,dark])
}
export function TokenTrend({rows,metric,group,names}:{rows:TokenPoint[];metric:Metric;group:Group;names:Map<string,string>}){
 const ref=useRef<HTMLDivElement>(null)
 const dark=useDarkTheme(),{hidden,onToggle}=useHidden()
 const lines=useMemo(()=>tokenLines(rows,metric,group,names),[rows,metric,group,names])
 const colors=dark?darkColors:lightColors
 const items:LegendItem[]=lines.map((l,i)=>({id:l.id,name:l.name,color:group==='total'?(l.kind==='official'?colors[0]:'#df924b'):colors[i%colors.length],estimated:l.kind==='estimated'}))
 useResponsiveChart(ref,lines.length>0,false,dark,(width,color)=>({animation:false,color:colors,textStyle:{color},...layoutOptions(width,color,false),tooltip:{...layoutOptions(width,color,false).tooltip,trigger:'axis',triggerOn:'mousemove|click',renderMode:'html',backgroundColor:dark?'#181818':'#fff',borderColor:dark?'#414141':'#d9d9d9',textStyle:{color},enterable:true,hideDelay:160,formatter:(raw:unknown)=>{const points=(Array.isArray(raw)?raw:[raw]) as {seriesName:string;value:[number,number]}[];return points.length?tooltipHTML(cnTime(points[0].value[0]),points.map(p=>p.seriesName+'：'+p.value[1].toLocaleString()+' Token')):''}},series:lines.flatMap((line,i)=>hidden.has(line.id)?[]:[{type:'bar',id:line.id,name:line.name,data:line.data,barMaxWidth:24,itemStyle:{color:items[i].color,opacity:line.kind==='estimated'?.62:1}}])}))
 return lines.length?<div className="wd-meter-chart"><Legend items={items} hidden={hidden} onToggle={onToggle}/><div ref={ref} role="img" aria-label="Token 用量随时间图" className="wd-meter-chart-canvas"/>{lines.every(x=>hidden.has(x.id))&&<p className="wd-meter-help">所有系列已隐藏，点击图例恢复。</p>}</div>:<p className="wd-meter-help">当前筛选范围没有已知 Token 记录。</p>
}
export function QuotaTrend({history}:{history:AccountHistory[]}){
 const ref=useRef<HTMLDivElement>(null)
 const dark=useDarkTheme(),{hidden,onToggle}=useHidden()
 const lines=useMemo(()=>quotaLines(history).filter(l=>l.data.some(p=>p[1]!==null)),[history])
 const colors=dark?darkColors:lightColors
 const items:LegendItem[]=lines.map((l,i)=>({id:l.id,name:l.name,color:colors[i%colors.length],week:l.window==='week'}))
 useResponsiveChart(ref,lines.length>0,true,dark,(width,color)=>({animation:false,color:colors,textStyle:{color},...layoutOptions(width,color,true),tooltip:{...layoutOptions(width,color,true).tooltip,trigger:'axis',triggerOn:'mousemove|click',renderMode:'html',backgroundColor:dark?'#181818':'#fff',borderColor:dark?'#414141':'#d9d9d9',textStyle:{color},enterable:true,hideDelay:160,formatter:(raw:unknown)=>{const points=(Array.isArray(raw)?raw:[raw]) as {seriesName:string;value:[number,number|null,number|null]}[];if(!points.length)return '';return tooltipHTML(cnTime(points[0].value[0]),points.filter(p=>p.value[1]!==null).map(p=>p.seriesName+'：'+p.value[1]+'%；刷新 '+(p.value[2]?cnTime(p.value[2]*1000):'未知')))}},series:lines.flatMap((l,i)=>hidden.has(l.id)?[]:[{type:'line',id:l.id,name:l.name,data:l.data,encode:{x:0,y:1},showSymbol:true,symbolSize:5,smooth:false,connectNulls:false,itemStyle:{color:items[i].color},lineStyle:{width:2,type:l.window==='week'?'dashed':'solid',color:items[i].color}}])}))
 return lines.length?<div className="wd-meter-chart"><Legend items={items} hidden={hidden} onToggle={onToggle}/><div ref={ref} role="img" aria-label="5小时/周额度余量随时间图" className="wd-meter-chart-canvas"/>{lines.every(x=>hidden.has(x.id))&&<p className="wd-meter-help">所有系列已隐藏，点击图例恢复。</p>}</div>:<p className="wd-meter-help">此范围没有可验证账户额度快照。</p>
}
