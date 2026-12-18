<script setup>
import {ElSlider} from 'element-plus'
import 'element-plus/theme-chalk/el-slider.css'
import 'element-plus/theme-chalk/el-tooltip.css'
function editThreshold(event,commit=false){
 const field=event.target
 if(field.validity.valid && Number.isFinite(field.valueAsNumber)){
  cpuThreshold.value=field.valueAsNumber
 }
 if(commit) field.value=String(cpuThreshold.value)
}
import {computed,ref,shallowRef,onMounted,onBeforeUnmount,watch,nextTick} from 'vue';
import {init,use} from 'echarts/core';
import {LineChart} from 'echarts/charts';
import {GridComponent,TooltipComponent} from 'echarts/components';
import {SVGRenderer} from 'echarts/renderers';
use([LineChart,GridComponent,TooltipComponent,SVGRenderer]);
const chartEl=ref(), metric=ref('cpu'), minutes=ref('15'), cpuThreshold=ref(3), error=ref(''), points=shallowRef([]), pending=ref(false), otherMembers=shallowRef([]);
const modes={cpu:{label:'CPU · 整机占比',unit:'%'},memMiB:{label:'内存 · 私有内存',unit:' MiB'},gpu:{label:'GPU · 视频引擎',unit:'%'}};
const otherId='__other_processes__';
const important=new Set(['obs-desktop:main','obs-camera:main']);
const limits=computed(()=>({cpu:{mean:Infinity,peak:cpuThreshold.value,hint:'窗口内峰值低于 '+cpuThreshold.value+'%'},memMiB:{mean:80,peak:150,hint:'均值低于 80 MiB，且峰值低于 150 MiB'}}));
const inks=[
 ['#2355a2','#91b9f1'],['#75458c','#d2a5ea'],['#17687c','#86c9db'],['#805476','#deabc9'],['#495380','#b3baf2'],['#456587','#a8cbe8'],['#626a79','#999999']]
const ids=['obs-desktop:main','obs-camera:main','receiver:main','relay:main','webdav-c:main','webdav-d:main']
const lines=shallowRef([]),focus=ref(''),hidden=ref([]),now=ref(Date.now())
const index=k=>k===otherId?6:ids.includes(k)?ids.indexOf(k):[...k].reduce((h,c)=>h*31+c.charCodeAt(0)>>>0,0)%6
const shade=(k,dark)=>inks[index(k)][Number(dark)]
const dash=k=>k===otherId?'dotted':k.includes(':mux')||[1,3,5].includes(index(k))?'dashed':'solid'
function toggle(k){
 hidden.value=hidden.value.includes(k)?hidden.value.filter(x=>x!==k):[...hidden.value,k]
 if(focus.value===k)focus.value=''
 render()
}
function highlight(k){focus.value=focus.value===k?'':k;render()}
const latest=computed(()=>points.value.findLast(p=>Object.values(p.v).some(hasNumber))?.t)
const axisFmt=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',hour:'2-digit',minute:'2-digit',hour12:false});
const clockFmt=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
let chart, resize, theme, timer, seq=0, labels={}, closed=false;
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
 if(!points.value.length){chart.clear();lines.value=[];otherMembers.value=[];return;}
 const pts=points.value;
 const dark=document.documentElement.classList.contains('dark');
 const axis=dark?'#c4c4c4':'#526783', grid=dark?'#363636':'#e4ebf4';
 const {single,minor}=organize(pts);
 const keys=minor.length?[...single,otherId]:single; if(!keys.length){chart.clear();lines.value=[];return}
 if(!keys.includes(focus.value))focus.value=''
 lines.value=keys.map(k=>({k,name:k===otherId?'其他':labels[k]||k,ink:shade(k,dark),dash:dash(k),value:k===otherId?aggregate(pts.at(-1).v,minor)[0]:pts.at(-1).v[k]}))
 function line(key){
  const data=[];let old=0;
  for(const x of pts){
   if(old&&x.t-old>24000)data.push([old+10000,null]);
   const value=key===otherId?aggregate(x.v,minor):[hasNumber(x.v[key])?x.v[key]:null];
   data.push([x.t,...value]);old=x.t;
  }
  return {id:key,name:key===otherId?'其他':labels[key]||key,type:'line',data,showSymbol:pts.length<4,symbolSize:5,connectNulls:false,z:focus.value===key?5:key===otherId?1:3,lineStyle:{width:focus.value===key?3.6:key===otherId?1.7:focus.value?1.8:2.2,color:shade(key,dark),type:dash(key),opacity:focus.value&&focus.value!==key ? .84 : 1},itemStyle:{color:shade(key,dark)},emphasis:{focus:'series',lineStyle:{width:3.5}},animation:false};
 }
 chart.setOption({
  animation:false,grid:{left:52,right:20,top:34,bottom:45},
  tooltip:{backgroundColor:dark?'#252525':'#fff',borderColor:grid,textStyle:{color:axis},trigger:'axis',renderMode:'richText',confine:true,axisPointer:{type:'line',...(dark?{lineStyle:{color:'#929292',type:'dashed'}}:{})},formatter:tooltip},
  xAxis:{type:'time',axisLabel:{formatter:v=>axisFmt.format(v),hideOverlap:true,color:axis},axisLine:{lineStyle:{color:grid}},min:Math.min(pts[0].t-6000,pts[pts.length-1].t-45000),max:Math.max(pts.at(-1).t,pts[0].t+12000)},
  yAxis:{type:'value',min:0,name:modes[metric.value].unit.trim(),splitLine:{lineStyle:{color:grid}},axisLabel:{color:axis},nameTextStyle:{color:axis}},
  series:keys.filter(k=>!hidden.value.includes(k)).map(line)
 },{replaceMerge:['series'],lazyUpdate:true});
}
async function load(reset=false){
 const id=++seq,pull=reset?0:(points.value.at(-1)?.t||0);pending.value=true;if(reset){points.value=[];otherMembers.value=[];distinct.clear();labels={};focus.value="";hidden.value=[];lines.value=[];chart?.clear();}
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
  now.value=Date.now();error.value='';await nextTick();render();
 }catch(e){if(id===seq&&!closed)error.value=e.message||'暂时无法读取曲线。';}
 finally{if(id===seq)pending.value=false;}
}
onMounted(()=>{
 chart=init(chartEl.value,null,{renderer:'svg'});
 resize=new ResizeObserver(()=>{if(!closed)chart.resize();});resize.observe(chartEl.value);
 theme=new MutationObserver(render);theme.observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
 load(true);timer=setInterval(()=>{now.value=Date.now();if(!document.hidden&&!pending.value)load();},10000);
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
    <div v-if="metric==='cpu'" class="cpu-limit" role="group" aria-label="CPU 合并阈值">
     <label for="cpu-percent">合并阈值</label>
     <ElSlider v-model="cpuThreshold" :min="0" :max="100" :step="0.1" aria-label="CPU 合并阈值百分比" :format-tooltip="n=>n+'%'" />
     <input id="cpu-percent" type="number" inputmode="decimal" required min="0" max="100" step="0.1" :value="cpuThreshold" aria-label="CPU 合并阈值百分比数值" title="0–100，最多一位小数" @input="editThreshold($event)" @blur="editThreshold($event,true)" @keydown.enter.prevent="$event.target.blur()" />%
    </div>
    <el-select v-model="minutes" size="small" aria-label="时间范围"><el-option label="最近 15 分钟" value="15"/><el-option label="最近 1 小时" value="60"/></el-select>
   </div>
  </div></template>
  <el-alert v-if="error" :title="error" type="warning" :closable="false" show-icon/>
  <div class="sample-strip" role="status">
   <strong>{{modes[metric].label}} ({{modes[metric].unit.trim()}})</strong>
   <span :class="{delayed:error||latest&&now-latest>24000}">{{latest?(error?'更新失败，保留旧数据':now-latest>24000?'采样已过期':'最后采样')+' '+clockFmt.format(latest):pending?'正在读取':error?'读取失败':'暂无采样'}}</span>
  </div>
  <div class="series-list" aria-label="进程图例">
   <div v-for="l of lines" :key="l.k" class="trace" :class="{chosen:focus===l.k}">
    <button :aria-pressed="!hidden.includes(l.k)" :aria-label="l.name+' 显示曲线'" @click="toggle(l.k)"><i :style="{borderTopColor:l.ink,borderTopStyle:l.dash}"></i><span>{{l.name}}</span><b>{{hasNumber(l.value)?l.value.toFixed(1)+modes[metric].unit:'—'}}</b></button>
    <button :aria-label="'突出'+l.name" :aria-pressed="focus===l.k" :disabled="hidden.includes(l.k)" @click="highlight(l.k)">{{focus===l.k?'还原':'突出'}}</button>
   </div>
  </div>
  <div class="resource-chart-shell"><div ref="chartEl" class="resource-chart" role="img" :aria-label="modes[metric].label+'，按进程分色时间曲线'"></div><div class="chart-empty" v-if="!latest || lines.every(l=>hidden.includes(l.k))">{{latest?'曲线已隐藏，点击图例恢复':pending?'正在读取…':error?'读取失败':'暂无该指标的采样'}}</div></div>
  <p class="table-note">{{modes[metric].label}}。<template v-if="limits[metric]">小进程并入「其他」：{{limits[metric].hint}}，达到阈值后单列。录屏、监控主进程始终单列。</template><template v-else>有 GPU 数据的进程始终分别显示。</template>缺测不计入，点击图例可隐藏曲线。</p>
  <details v-if="otherMembers.length" class="table-note other-members"><summary>「其他」包含 {{otherMembers.length}} 项</summary><ul><li v-for="item in otherMembers" :key="item.id">{{item.label}}</li></ul><span>每个时间点只合计实际采到的进程，悬停可看该点参与项数。</span></details>
 </el-card>
</template>
<style scoped>
.cpu-limit{display:flex;align-items:center;gap:7px;width:min(310px,100%);min-width:0;font-size:13px;white-space:nowrap;color:var(--el-text-color-primary)}
.cpu-limit .el-slider{flex:1;min-width:0;margin:0 9px;height:40px}
.cpu-limit input{box-sizing:border-box;width:74px;height:36px;padding:0 5px;border:1px solid var(--el-border-color);border-radius:7px;background:var(--el-fill-color-blank);color:inherit;font-size:16px;text-align:right}
.cpu-limit input:invalid{border-color:var(--el-color-danger)}
.cpu-limit input:focus-visible,.cpu-limit :deep([role=slider]:focus-visible){outline:2px solid var(--el-color-primary);outline-offset:2px}

.other-members summary{cursor:pointer;font-weight:650;color:var(--el-text-color-primary)}
.other-members ul{display:flex;flex-wrap:wrap;gap:6px 18px;padding-inline-start:20px;margin:9px 0 6px}
.other-members li{overflow-wrap:anywhere}
</style>
