import {useDarkTheme} from './theme-mode'
import React,{useRef,useEffect,useMemo} from 'react'
import {init,use} from 'echarts/core'
import {BarChart,LineChart} from 'echarts/charts'
import {GridComponent,TooltipComponent,LegendComponent} from 'echarts/components'
import {CanvasRenderer} from 'echarts/renderers'
import {type AccountHistory,type TokenPoint,type Metric,type Group,cnTime,tokenLines,quotaLines} from './meter-history'
use([BarChart,LineChart,GridComponent,TooltipComponent,LegendComponent,CanvasRenderer])
const lightColors=['#323232','#168373','#a65b10','#7650c1','#b52853','#647f20','#8f5440','#787878'];const darkColors=['#f3f3f3','#54d7bd','#ffbc73','#c2a9ff','#ff95a2','#cee78d','#ed9f83','#a0a0a0']
export function TokenTrend({rows,metric,group,names}:{rows:TokenPoint[];metric:Metric;group:Group;names:Map<string,string>}){
 const ref=useRef<HTMLDivElement>(null)
 const dark=useDarkTheme()
 const lines=useMemo(()=>tokenLines(rows,metric,group,names),[rows,metric,group,names])
 useEffect(()=>{
  if(!ref.current||!lines.length)return
  const c=init(ref.current),color=getComputedStyle(ref.current).color,colors=dark?darkColors:lightColors
  c.setOption({animation:false,color:colors,textStyle:{color},tooltip:{trigger:'axis',renderMode:'richText',formatter:(raw:unknown)=>{const points=(Array.isArray(raw)?raw:[raw]) as {seriesName:string;value:[number,number]}[];return points.length?[cnTime(points[0].value[0]),...points.map(p=>p.seriesName+'：'+p.value[1].toLocaleString()+' Token')].join('\n'):''}},legend:{top:4,type:'scroll',textStyle:{color}},grid:{left:10,right:15,top:46,bottom:14,containLabel:true},xAxis:{type:'time',axisLabel:{hideOverlap:true,color,formatter:cnTime}},yAxis:{type:'value',min:0,axisLabel:{color}},series:lines.map((line,i)=>({type:'bar',id:line.id,name:line.name,data:line.data,barMaxWidth:24,itemStyle:{color:group==='total'?(line.kind==='official'?colors[0]:'#df924b'):colors[i%colors.length],opacity:line.kind==='estimated'?.62:1}}))})
  const ro=new ResizeObserver(()=>c.resize());ro.observe(ref.current);return()=>{ro.disconnect();c.dispose()}
 },[lines,group,dark])
 return lines.length?<div ref={ref} role="img" aria-label="Token 用量随时间图" style={{height:258}}/>:<p className="py-5 opacity-80">当前筛选范围没有已知 Token 记录。</p>
}
export function QuotaTrend({history}:{history:AccountHistory[]}){
 const ref=useRef<HTMLDivElement>(null)
 const dark=useDarkTheme()
 const lines=useMemo(()=>quotaLines(history).filter(l=>l.data.some(p=>p[1]!==null)),[history])
 useEffect(()=>{
  if(!ref.current||!lines.length)return
  const c=init(ref.current),color=getComputedStyle(ref.current).color,colors=dark?darkColors:lightColors
  c.setOption({animation:false,color:colors,textStyle:{color},tooltip:{trigger:'axis',renderMode:'richText',formatter:(raw:unknown)=>{const points=(Array.isArray(raw)?raw:[raw]) as {seriesName:string;value:[number,number|null,number|null]}[];if(!points.length)return '';return [cnTime(points[0].value[0]),...points.filter(p=>p.value[1]!==null).map(p=>p.seriesName+'：'+p.value[1]+'%，刷新 '+(p.value[2]?cnTime(p.value[2]*1000):'未知'))].join('\n')}},legend:{top:4,type:'scroll',textStyle:{color}},grid:{left:10,right:15,top:46,bottom:14,containLabel:true},xAxis:{type:'time',axisLabel:{hideOverlap:true,color,formatter:cnTime}},yAxis:{type:'value',min:0,max:100,axisLabel:{formatter:'{value}%',color}},series:lines.map(l=>({type:'line',id:l.id,name:l.name,data:l.data,encode:{x:0,y:1},showSymbol:true,symbolSize:5,smooth:false,connectNulls:false,lineStyle:{width:2,type:l.window==='week'?'dashed':'solid'}}))})
  const ro=new ResizeObserver(()=>c.resize());ro.observe(ref.current);return()=>{ro.disconnect();c.dispose()}
 },[lines,dark])
 return lines.length?<div ref={ref} role="img" aria-label="5小时与周额度余量随时间图" style={{height:258}}/>:<p className="py-5 opacity-80">此范围尚无已验证账号额度快照。</p>
}
