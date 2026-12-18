<script setup>
import {computed,ref,shallowRef,onMounted,onBeforeUnmount,watch,nextTick} from 'vue';
import {init,use} from 'echarts/core';
import {LineChart} from 'echarts/charts';
import {GridComponent,TooltipComponent,LegendComponent} from 'echarts/components';
import {SVGRenderer} from 'echarts/renderers';
use([LineChart,GridComponent,TooltipComponent,LegendComponent,SVGRenderer]);
const chartEl=ref(), metric=ref('cpu'), minutes=ref('15'), cpuThreshold=ref(3), error=ref(''), points=shallowRef([]), pending=ref(false), otherMembers=shallowRef([]);
const modes={cpu:{label:'CPU · 整机占比',unit:'%'},memMiB:{label:'内存 · 私有内存',unit:' MiB'},gpu:{label:'GPU · 视频引擎',unit:'%'}};
const otherId='__other_processes__';
const important=new Set(['obs-desktop:main','obs-camera:main']);
const limits=computed(()=>({cpu:{mean:Infinity,peak:cpuThreshold.value,hint:'窗口内峰值低于 '+cpuThreshold.value+'%'},memMiB:{mean:80,peak:150,hint:'均值低于 80 MiB，且峰值低于 150 MiB'}}));
const colors={[otherId]:'#697686','obs-camera:main':'#a9630b','obs-desktop:main':'#2568bf','obs-camera:mux1':'#b92d7e','obs-desktop:mux1':'#00867d','relay:main':'#6845a0','receiver:main':'#c23b25','webdav-c:main':'#277d3d','webdav-d:main':'#68758a','obs-notifier:main':'#377caa'};
const extra=['#d43e70','#58717a','#208046','#704b10','#4086aa'];
const palette=k=>colors[k]||extra[[...k].reduce((a,b)=>a+b.charCodeAt(0),0)%extra.length];
const darkLight=(hex,dark)=>dark?'#'+hex.slice(1).match(/../g).map(x=>Math.round(parseInt(x,16)*.58+255*.42).toString(16).padStart(2,'0')).join(''):hex;
const axisFmt=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',hour:'2-digit',minute:'2-digit',hour12:false});
const clockFmt=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
let chart, resize, theme, timer, seq=0, labels={}, selectedLegend={}, closed=false;
const distinct=new Set();
const hasNumber=v=>typeof v==='number'&&Number.isFinite(v);
function organize(pts){
 const tally=new Map(), limit=limits.value[metric.value];
 for(const x of pts)for(const [key,v] of Object.entries(x.v)){
  if(!hasNumber(v))continue;
  const s=tally.get(key)||{sum:0,peak:0,count:0};tally.set(key,s);
  s.sum+=v;s.peak=Math.max(s.peak,v);s.count++;
 }
 const single=[], minor=[];
 for(const [key,s] of tally){
  if(!limit||important.has(key)||distinct.has(key)||s.sum/s.count>=limit.mean||s.peak>=limit.peak){distinct.add(key);single.push(key);}
  else minor.push(key);
 }
 otherMembers.value=minor.map(id=>({id,label:labels[id]||id})).sort((a,b)=>a.label.localeCompare(b.label,'zh-CN'));
 return {single,minor};
}
function aggregate(v,minor){let sum=0,count=0;for(const id of minor)if(hasNumber(v[id])){sum+=v[id];count++;}return [count?Math.round(sum*100)/100:null,count];}
const plain=value=>String(value??'').replace(/[{}|\r\n]/g,' ');
function tooltip(rows){
 if(!rows?.length)return '';
 const first=rows[0]?.data?.[0]??rows[0].axisValue,unit=modes[metric.value].unit;
 const body=rows.filter(row=>hasNumber(row.data?.[1])).map(row=>plain(row.seriesName)+'：'+row.data[1].toFixed(1)+unit+(row.seriesId===otherId?'（'+row.data[2]+' 项实测合计）':''));
 return [Number.isFinite(first)?clockFmt.format(first):'',...(body.length?body:['此时间暂无采样'])].join('\n');
}
function render(){
 if(!chart)return;
 if(!points.value.length){chart.clear();otherMembers.value=[];return;}
 const pts=points.value;
 const dark=document.documentElement.classList.contains('dark');
 const axis=dark?'#a9bad1':'#526783', grid=dark?'#36445b':'#e4ebf4';
 const {single,minor}=organize(pts);
 const keys=minor.length?[...single,otherId]:single;
 function line(key){
  const data=[];let old=0;
  for(const x of pts){
   if(old&&x.t-old>24000)data.push([old+10000,null]);
   const value=key===otherId?aggregate(x.v,minor):[hasNumber(x.v[key])?x.v[key]:null];
   data.push([x.t,...value]);old=x.t;
  }
  return {id:key,name:key===otherId?'其他':labels[key]||key,type:'line',data,showSymbol:pts.length<4,symbolSize:5,connectNulls:false,lineStyle:{width:2,color:darkLight(palette(key),dark),type:key.includes(':mux')?'dashed':'solid'},itemStyle:{color:darkLight(palette(key),dark)},emphasis:{focus:'series'},animation:false};
 }
 chart.setOption({
  animation:false,grid:{left:52,right:20,top:59,bottom:45},
  legend:{type:'scroll',top:7,left:10,right:11,selected:selectedLegend,textStyle:{fontSize:11,color:axis}},
  tooltip:{backgroundColor:dark?'#222e43':'#fff',borderColor:grid,textStyle:{color:axis},trigger:'axis',renderMode:'richText',confine:true,axisPointer:{type:'line'},formatter:tooltip},
  xAxis:{type:'time',axisLabel:{formatter:v=>axisFmt.format(v),hideOverlap:true,color:axis},axisLine:{lineStyle:{color:grid}},min:Math.min(pts[0].t-6000,pts[pts.length-1].t-45000),max:Math.max(Date.now(),pts[0].t+12000)},
  yAxis:{type:'value',min:0,name:modes[metric.value].unit.trim(),splitLine:{lineStyle:{color:grid}},axisLabel:{color:axis},nameTextStyle:{color:axis}},
  series:keys.map(line)
 },{replaceMerge:['series'],lazyUpdate:true});
}
async function load(reset=false){
 const id=++seq,pull=reset?0:(points.value.at(-1)?.t||0);pending.value=true;if(reset){points.value=[];otherMembers.value=[];distinct.clear();labels={};selectedLegend={};chart?.clear();}
 try{
  const args=new URLSearchParams({metric:metric.value,minutes:minutes.value});
  if(pull)args.set('after',String(pull));
  const r=await fetch('/api/resources/history?'+args,{cache:'no-store'});
  if(r.status===401){location.assign('/');return;}
  if(!r.ok)throw Error('暂时无法读取 Argus 历史。');
  const data=await r.json();if(id!==seq||closed)return;
  labels={...labels,...(data.labels??{})};
  const held=reset?[]:points.value.filter(x=>x.t>=data.start);
  const joined=new Map([...held,...data.points].map(x=>[x.t,x]));
  points.value=[...joined.values()].sort((a,b)=>a.t-b.t);
  error.value='';await nextTick();render();
 }catch(e){if(id===seq&&!closed)error.value=e.message||'暂时无法读取曲线。';}
 finally{if(id===seq)pending.value=false;}
}
onMounted(()=>{
 chart=init(chartEl.value,null,{renderer:'svg'});
 chart.on('legendselectchanged',e=>{selectedLegend=e.selected;});
 resize=new ResizeObserver(()=>{if(!closed)chart.resize();});resize.observe(chartEl.value);
 theme=new MutationObserver(render);theme.observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
 load(true);timer=setInterval(()=>{if(!document.hidden&&!pending.value)load();},10000);
});
watch([metric,minutes],()=>load(true));
watch(cpuThreshold,()=>{if(metric.value==='cpu'){distinct.clear();render();}});
onBeforeUnmount(()=>{closed=true;clearInterval(timer);resize?.disconnect();theme?.disconnect();chart?.dispose();});
</script>

<template>
 <el-card shadow="never" class="table-card resource-chart-card">
  <template #header><div class="card-head"><div><h2>进程资源曲线</h2><p class="sub">Argus 每 10 秒采样 · 北京时间</p></div>
   <div class="chart-tools">
    <el-radio-group v-model="metric" size="small" aria-label="资源指标"><el-radio-button value="cpu">CPU</el-radio-button><el-radio-button value="memMiB">内存</el-radio-button><el-radio-button value="gpu">GPU</el-radio-button></el-radio-group>
    <el-radio-group v-if="metric==='cpu'" v-model="cpuThreshold" size="small" aria-label="CPU 合并阈值"><el-radio-button :value="3">3%</el-radio-button><el-radio-button :value="5">5%</el-radio-button></el-radio-group>
    <el-select v-model="minutes" size="small" aria-label="时间范围"><el-option label="最近 15 分钟" value="15"/><el-option label="最近 1 小时" value="60"/></el-select>
   </div>
  </div></template>
  <el-alert v-if="error" :title="error" type="warning" :closable="false" show-icon/>
  <div class="resource-chart-shell"><div ref="chartEl" class="resource-chart" role="img" :aria-label="modes[metric].label+'，按进程分色时间曲线'"></div><div class="chart-empty" v-if="!points.some(x=>Object.keys(x.v).length)">{{pending?'正在读取…':'暂无该指标的采样'}}</div></div>
  <p class="table-note">{{modes[metric].label}}。<template v-if="limits[metric]">小进程并入「其他」：{{limits[metric].hint}}；超过阈值后单列。录屏、监控主进程始终单列。</template><template v-else>有 GPU 数据的进程始终分别显示。</template>缺测不计入，点击图例可隐藏曲线。<span v-if="points.length"> 最新 {{clockFmt.format(points[points.length-1].t)}}。</span></p>
  <details v-if="otherMembers.length" class="table-note other-members"><summary>「其他」包含 {{otherMembers.length}} 项</summary><ul><li v-for="item in otherMembers" :key="item.id">{{item.label}}</li></ul><span>每个时间点只合计实际采到的进程，悬停可看该点参与项数。</span></details>
 </el-card>
</template>
<style scoped>
.other-members summary{cursor:pointer;font-weight:650;color:var(--el-text-color-primary)}
.other-members ul{display:flex;flex-wrap:wrap;gap:6px 18px;padding-inline-start:20px;margin:9px 0 6px}
.other-members li{overflow-wrap:anywhere}
</style>