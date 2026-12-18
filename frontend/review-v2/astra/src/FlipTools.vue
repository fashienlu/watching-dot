
<script setup>
import { computed, onMounted, onBeforeUnmount, ref } from 'vue';
import { Connection, FolderOpened, Iphone, Lock, Monitor, RefreshRight, VideoPlay } from '@element-plus/icons-vue';
import DeviceFiles from './DeviceFiles.vue';
import { matchingRaster, previewPoint } from './flip-preview-geometry.mjs';
const props=defineProps({token:{type:String,required:true}});
const backend='/api/flip';
const tabs=[{id:'files',label:'手机文件',icon:FolderOpened},{id:'virtual',label:'虚拟屏',icon:Monitor},{id:'adb',label:'ADB 命令',icon:Connection},{id:'primary',label:'物理主屏',icon:Lock}];
const mode=ref('files'),status=ref(null),discovery=ref(false),error=ref(''),working=ref(false);
const selectedApp=ref('Calculator'),preview=ref({state:'inactive'}),frame=ref(''),expires=ref(0),image=ref(null),consent=ref(false),gesture=ref(null),now=ref(Date.now());
const virtualStage=ref(null),previewFullscreen=ref(false);
const virtualRatio=computed(()=>preview.value.width>0&&preview.value.height>0?preview.value.width/preview.value.height:612/1456);
async function togglePreviewFullscreen(){
 const stage=virtualStage.value;
 if(!stage||mode.value!=='virtual')return;
 try {
  if(document.fullscreenElement===stage)await document.exitFullscreen();
  else if(!document.fullscreenElement)await stage.requestFullscreen();
 }catch{error.value='无法进入浏览器全屏，可继续使用页面内预览。';}
}
function syncPreviewFullscreen(){
 previewFullscreen.value=!!virtualStage.value&&document.fullscreenElement===virtualStage.value;
 gesture.value=null;
}
const selectedCmd=ref('android-version'),terminal=ref(null);
const cmdNames={'android-version':'Android 版本','build':'系统版本','display-size':'显示分辨率','display-density':'显示密度','uptime':'开机时长','shared-space':'共享盘空间','battery':'电池状态'};
const appNames={Calculator:'计算器',Compass:'指南针',Clock:'时钟'};
const states={inactive:'未开启',starting:'正在建立独立虚拟屏…',live:'虚拟屏在线',closing:'网页画面已关闭，等待手机端自动结束',ended:'会话已结束',failed:'手机未完成虚拟屏启动；请检查授权通知、锁屏或该应用是否已打开'};
const timeLeft=computed(()=>Math.max(0,Math.ceil((expires.value-now.value)/1000)));
const virtualOwned=computed(()=>['live','starting'].includes(preview.value.state));
const isLive=computed(()=>mode.value==='virtual'?preview.value.state==='live':timeLeft.value>0);
let timer,epoch=0,dead=false,ownedVirtual=false,ownedPrimary=false,lastMain=0,lastVirtual=0,polling=false;
const qs=(path,params={})=>backend+path+(Object.keys(params).length?'?'+new URLSearchParams(params):'');
async function request(path,args,params,extra={}){
 const url=qs(path,params);
 const r=await fetch(url,{cache:'no-store',credentials:'same-origin',...(args?{method:'POST',body:new URLSearchParams({...args,form_token:props.token})}:{}),...extra});
 if(!r.ok){
  const response=await r.json().catch(()=>null);
  throw Error(response?.error||(r.status===401?'请先登录 Watching Dot。':'暂时无法完成手机操作。'));
 }
 return r;
}
async function json(path,args,params){return (await request(path,args,params)).json();}
function discardFrame(){
 if(frame.value.startsWith('blob:'))URL.revokeObjectURL(frame.value);
 frame.value='';gesture.value=null;
}
async function discover(){
 if(discovery.value)return;
 discovery.value=true;error.value='';
 try{
  const data=await json('/status');if(dead)return;
  status.value=data;preview.value=data.preview;expires.value=data.primaryExpires;
 }catch(e){if(!dead)error.value=e.message;}
 finally{discovery.value=false;}
}
function select(next){
 if(next===mode.value)return;
 ++epoch;discardFrame();error.value='';mode.value=next;consent.value=false;
 if(next!=='primary'&&ownedPrimary)closePrimary();
 if(next!=='virtual'&&ownedVirtual){ownedVirtual=false;endOnLeave('virtual');}
}
async function action(fn){
 if(working.value)return;
 working.value=true;error.value='';
 try{await fn();}
 catch(e){if(!dead)error.value=e.message;}
 finally{working.value=false;}
}
function startVirtual(){
 return action(async()=>{
  discardFrame();preview.value=await json('/virtual/start',{app:selectedApp.value});ownedVirtual=true;
  if(dead)endOnLeave('virtual');
 });
}
function closeVirtual(){
 discardFrame();ownedVirtual=false;
 return action(async()=>{preview.value=await json('/virtual/close',{});});
}
function enablePrimary(){
 return action(async()=>{
  if(!consent.value)return;
  ++epoch;discardFrame();
  expires.value=(await json('/primary/enable',{consent:'main-display-60s'})).expires;
  consent.value=false;ownedPrimary=true;lastMain=0;
  if(dead||document.hidden||mode.value!=='primary'){ownedPrimary=false;expires.value=0;endOnLeave('primary');}
 });
}
function closePrimary(){
 ++epoch;discardFrame();expires.value=0;consent.value=false;ownedPrimary=false;
 json('/primary/close',{}).catch(e=>{if(!dead&&mode.value==='primary')error.value=e.message;});
}
function endOnLeave(target){
 fetch(backend+'/'+target+'/close',{method:'POST',body:new URLSearchParams({form_token:props.token}),cache:'no-store',credentials:'same-origin',keepalive:true}).catch(()=>{});
}
function runDiagnostic(){
 return action(async()=>{terminal.value=await json('/diagnostics',{command:selectedCmd.value});});
}
async function tick(){
 now.value=Date.now();
 if(document.hidden||dead||polling)return;
 if(mode.value==='virtual'&&(virtualOwned.value||preview.value.state==='closing')){
  if(now.value-lastVirtual<1000)return;lastVirtual=now.value;
  const previous=preview.value;polling=true;
  try{
   const m=await json('/virtual/state');
   if(dead||mode.value!=='virtual')return;
   preview.value=m;
   if(m.state==='live'){
    if(!frame.value||m.sequence!==previous.sequence)frame.value=qs('/virtual/frame',{tick:m.tick,sequence:m.sequence});
   }else if(frame.value)discardFrame();
  }catch(e){if(!dead&&mode.value==='virtual')error.value=e.message;}
  finally{polling=false;}
 }else if(mode.value==='primary'){
  if(timeLeft.value<=0){if(frame.value)discardFrame();return;}
  if(working.value||now.value-lastMain<1450||gesture.value)return;
  lastMain=now.value;polling=true;
  const seq=epoch;
  try{
   const r=await request('/primary/frame');const blob=await r.blob();
   if(dead||seq!==epoch||mode.value!=='primary'||!timeLeft.value)return;
   const old=frame.value;frame.value=URL.createObjectURL(blob);if(old.startsWith('blob:'))URL.revokeObjectURL(old);
  }catch(e){if(!dead&&seq===epoch&&mode.value==='primary'){error.value=e.message;closePrimary();}}
  finally{polling=false;}
 }
}
function point(e){
 const el=image.value;
 if(!el)return null;
 const w=mode.value==='virtual'?preview.value.width:el.naturalWidth, h=mode.value==='virtual'?preview.value.height:el.naturalHeight;
 if(!matchingRaster(el.naturalWidth,el.naturalHeight,w,h))return null;
 return previewPoint(el.getBoundingClientRect(),e.clientX,e.clientY,w,h);
}
function down(e){
 if(mode.value==='virtual'||!isLive.value||working.value||!e.isPrimary||e.button!==0)return;
 const p=point(e);if(!p)return;
 gesture.value={p,client:[e.clientX,e.clientY],key:mode.value};
 image.value?.setPointerCapture?.(e.pointerId);
}
function up(e){
 const g=gesture.value;gesture.value=null;
 if(!g||g.key!==mode.value||!isLive.value)return;
 const p=point(e);if(!p)return;
 const swipe=Math.hypot(e.clientX-g.client[0],e.clientY-g.client[1])>=10;
 action(async()=>json('/'+g.key+'/input',{gesture:swipe?'swipe':'tap',x:g.p[0],y:g.p[1],...(swipe?{x2:p[0],y2:p[1]}:{})}));
}
const visibility=()=>{
 if(document.hidden&&ownedPrimary)closePrimary();
};
onMounted(()=>{discover();timer=setInterval(tick,300);document.addEventListener('visibilitychange',visibility);document.addEventListener('fullscreenchange',syncPreviewFullscreen);});
onBeforeUnmount(()=>{
 dead=true;++epoch;clearInterval(timer);document.removeEventListener('visibilitychange',visibility);document.removeEventListener('fullscreenchange',syncPreviewFullscreen);discardFrame();
 if(ownedVirtual)endOnLeave('virtual');
 if(ownedPrimary)endOnLeave('primary');
});
</script>

<template>
 <section class="flip-workbench" aria-label="Flip 2 按需工具">
  <header class="flip-head">
   <div class="flip-device"><span class="flip-device-icon"><el-icon><Iphone/></el-icon></span><div><h2>Xiaomi MIX Flip 2</h2><p>手机文件、虚拟屏、ADB 命令、物理主屏均按需使用，不会自动打开或控制手机。</p></div></div>
   <div class="flip-status"><el-tag :type="status?.online?'success':'info'" effect="light" round>{{status?.online?'ADB 已连接':discovery?'连接检查中':'ADB 未连接'}}</el-tag><el-button :icon="RefreshRight" :loading="discovery" size="small" @click="discover">检查连接</el-button></div>
  </header>
  <el-alert v-if="status?.reason" :title="status.reason" type="warning" :closable="false" show-icon/>
  <nav aria-label="手机工具" class="flip-tabs"><button v-for="tab in tabs" :key="tab.id" type="button" :aria-pressed="mode===tab.id" @click="select(tab.id)"><el-icon><component :is="tab.icon"/></el-icon>{{tab.label}}</button></nav>
  <el-alert v-if="error" :title="error" type="warning" :closable="false" show-icon/>
  <DeviceFiles v-if="mode==='files'" device="flip" :token="token"/>
  <section v-else-if="mode==='adb'" class="flip-pane">
   <header><h3>ADB 命令 · 只读诊断</h3><p>在 Watching Dot 里从下方选择命令，执行后可查看原始输出。网页不提供任意 shell；如需手动输入其他命令，请在 Big 本机打开终端，先用 <code>adb devices -l</code> 核对设备。</p></header>
   <div class="flip-toolbar"><label>诊断命令 <select v-model="selectedCmd" aria-label="诊断命令"><option v-for="key in status?.diagnostics||Object.keys(cmdNames)" :key="key" :value="key">{{cmdNames[key]||key}}</option></select></label><el-button type="primary" size="small" :disabled="!status?.online" :loading="working" @click="runDiagnostic">执行</el-button></div>
   <div v-if="terminal" class="flip-terminal"><code>$ {{terminal.command}}</code><pre>{{terminal.output}}</pre></div>
  </section>
  <section v-else class="flip-pane">
   <header v-if="mode==='virtual'"><h3>Agent-VScreen 虚拟屏</h3><p>在独立虚拟屏上打开应用并查看画面，约每 5 秒刷新，不操作主屏。这一入口仅预览。</p></header>
   <header v-else><h3>物理主屏</h3><p>默认关闭。主屏查看和触控需单独明确同意，每次最多 60 秒；不会点亮或解锁手机。</p></header>
   <div v-if="mode==='virtual'" class="flip-toolbar">
    <label>启动应用 <select v-model="selectedApp" :disabled="virtualOwned||preview.state==='closing'" aria-label="启动应用"><option v-for="key in status?.targets||Object.keys(appNames)" :key="key" :value="key">{{appNames[key]||key}}</option></select></label>
    <el-button v-if="!virtualOwned" type="primary" :icon="VideoPlay" size="small" :disabled="!status?.virtualAvailable||preview.state==='closing'" :loading="working" @click="startVirtual">启动虚拟屏</el-button>
    <el-button v-else type="warning" plain size="small" :disabled="working" @click="closeVirtual">关闭网页预览</el-button>
   </div>
   <div v-else-if="!timeLeft" class="flip-primary-confirm"><label><input v-model="consent" type="checkbox"> 我明确允许临时查看和触控这部手机的物理主屏</label><el-button type="danger" plain size="small" :disabled="!status?.online||!consent" :loading="working" @click="enablePrimary">授权 60 秒</el-button></div>
   <div v-else class="flip-toolbar"><el-tag type="danger" effect="plain">主屏已授权 · {{timeLeft}} 秒</el-tag><el-button type="danger" size="small" @click="closePrimary">立即撤销</el-button></div>
   <p v-if="mode==='virtual'" class="flip-muted">{{states[preview.state]||states.inactive}}<span v-if="preview.display"> · Display {{preview.display}}</span></p>
   <div v-if="frame" ref="virtualStage" class="flip-view" :class="{'flip-virtual-stage':mode==='virtual'}" :style="{'--virtual-ratio':virtualRatio}">
    <div class="flip-screen">
     <img ref="image" :src="frame" :alt="mode==='virtual'?'虚拟屏画面':'手机主屏画面'" draggable="false" tabindex="0" @pointerdown="down" @pointerup="up" @pointercancel="gesture=null"/>
    </div>
    <div class="flip-view-footer">
     <p v-if="mode==='virtual'">Agent-VScreen 实时快照 · 只读</p><p v-else>主屏可触控 · {{working?'正在发送操作…':'仅显示 Android 允许捕捉的画面'}}</p>
     <el-button v-if="mode==='virtual'" :icon="Monitor" size="small" @click="togglePreviewFullscreen">{{previewFullscreen?'退出全屏':'全屏预览'}}</el-button>
    </div>
   </div>
  </section>
 </section>
</template>

<style scoped>
.flip-workbench{display:grid;gap:12px;min-width:0;color:var(--el-text-color-primary)}
.flip-head,.flip-pane{border:1px solid var(--el-border-color-light);border-radius:14px;background:var(--el-bg-color-overlay);padding:16px}
.flip-head,.flip-device,.flip-status,.flip-toolbar,.flip-buttons,.flip-primary-confirm{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.flip-head,.flip-toolbar{justify-content:space-between}.flip-device-icon{display:grid;place-items:center;width:42px;height:42px;border-radius:12px;background:var(--el-color-primary-light-9);color:var(--el-color-primary);font-size:23px}
.flip-device h2,.flip-pane h3{margin:0;font-size:16px}.flip-device p,.flip-pane header p,.flip-muted,.flip-view p{font-size:12px;margin:4px 0 0;color:var(--el-text-color-secondary);line-height:1.55}
.flip-tabs{display:flex;align-items:center;gap:6px;overflow:auto;padding:2px;scrollbar-width:thin}
.flip-tabs button{display:inline-flex;white-space:nowrap;align-items:center;gap:6px;padding:8px 12px;border:1px solid var(--el-border-color);border-radius:9px;color:var(--el-text-color-regular);background:var(--el-bg-color);cursor:pointer;transition:background-color .15s,color .15s}
.flip-tabs button[aria-pressed=true],.flip-tabs button:hover{background:var(--el-color-primary-light-9);color:var(--el-color-primary);border-color:var(--el-color-primary-light-5)}
.flip-tabs button:focus-visible,.flip-list :is(a,button):focus-visible{outline:2px solid var(--el-color-primary);outline-offset:1px}
.flip-pane{display:grid;gap:12px}.flip-buttons{gap:5px}.flip-buttons .el-button+.el-button{margin-left:0}
.flip-toolbar select{font:inherit;border:1px solid var(--el-border-color);border-radius:6px;padding:5px 9px;background:var(--el-bg-color);color:var(--el-text-color-primary);max-width:100%}
.flip-path{font-size:12px;color:var(--el-text-color-regular);overflow-wrap:anywhere}
.flip-list{list-style:none;margin:0;padding:0;max-height:480px;overflow:auto;border:1px solid var(--el-border-color-light);border-radius:8px}.flip-list li+li{border-top:1px solid var(--el-border-color-light)}
.flip-list :is(a,button){width:100%;display:flex;align-items:center;gap:6px;border:none;background:none;padding:8px 10px;text-align:left;color:var(--el-text-color-primary);cursor:pointer;text-decoration:none;overflow-wrap:anywhere}
.flip-list :is(a,button):hover{background:var(--el-fill-color-light)}.flip-list :is(a,button) span{margin-left:auto;color:var(--el-color-primary);white-space:nowrap;font-size:12px}
.flip-terminal{background:#10203a;color:#d9ebff;border-radius:10px;padding:12px;font-size:12px;overflow:auto}.flip-terminal pre{white-space:pre-wrap}
.flip-primary-confirm{padding:10px;border:1px solid var(--el-color-danger-light-5);border-radius:9px;color:var(--el-text-color-primary)}.flip-primary-confirm label{font-size:13px}
.flip-view-footer{display:flex;align-items:center;justify-content:center;flex-wrap:wrap;gap:8px}
.flip-virtual-stage:not(:fullscreen) .flip-screen img{width:min(100%,calc(65dvh * var(--virtual-ratio)));height:auto}
.flip-virtual-stage:fullscreen{box-sizing:border-box;display:grid;grid-template-rows:minmax(0,1fr) auto;gap:6px;background:#101521;padding:8px}
.flip-virtual-stage:fullscreen .flip-screen{container-type:size;min-width:0;min-height:0;display:grid;place-items:center}
.flip-virtual-stage:fullscreen .flip-screen img{width:min(100cqw,calc(100cqh * var(--virtual-ratio)));max-height:none;height:auto}
.flip-virtual-stage:fullscreen .flip-view-footer p{color:#dde3ee}
.flip-view{text-align:center;border-radius:10px;padding:9px;min-width:0;background:var(--el-fill-color-light)}.flip-view img{display:block;max-width:100%;max-height:65dvh;width:auto;height:auto;margin:auto;border-radius:4px;touch-action:none;user-select:none;cursor:crosshair;background:#102036}
@media(max-width:520px){.flip-head,.flip-pane{padding:11px}.flip-tabs button{font-size:12px;padding:7px 8px}.flip-status{width:100%;justify-content:space-between}}
@media(prefers-reduced-motion:reduce){.flip-tabs button{transition:none}}
</style>
