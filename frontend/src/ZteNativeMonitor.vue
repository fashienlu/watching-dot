<script setup>
import {computed,nextTick,onBeforeUnmount,onMounted,ref} from 'vue';
import {FolderOpened,VideoCamera} from '@element-plus/icons-vue';
import ServiceActions from './ServiceActions.vue';
const props=defineProps({row:Object,busy:Boolean});
const emit=defineEmits(['history']);
const api='/api/services/obs-camera/native/';
const token=document.querySelector('meta[name=console-form]')?.content||'';
const info=ref(null),pending=ref(false),error=ref(''),video=ref(null),playing=ref(false),folder=ref(false),note=ref('');
let timer,player,epoch=0,alive=true,reading=false;
const canControl=computed(()=>!!token&&info.value?.online===true&&typeof info.value?.enabled==='boolean'&&info.value?.stale!==true&&!['pending','queued','running'].includes(info.value?.receipt?.state));
const controlsRow=computed(()=>({...props.row,status:info.value?.enabled?'healthy':'stopped'}));
const age=computed(()=>{const raw=info.value?.lastSeen;const d=typeof raw==='number'?new Date(raw):new Date(raw||'invalid');return isNaN(d.getTime())?'未收到':d.toLocaleTimeString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false});});
const dir=computed(()=>typeof info.value?.directory==='string'&&/^D:\\/i.test(info.value.directory)?info.value.directory:'');
const captureLabels={recording:'正在录像',active:'正在录像',cooling:'温控暂停',stopped:'已停止',waiting_safe:'等待安全温度',starting:'正在启动',error:'异常'};
async function request(path,action){
 const abort=new AbortController(),timeout=setTimeout(()=>abort.abort(),8000);
 try{
 const r=await fetch(api+path,{cache:'no-store',credentials:'same-origin',signal:abort.signal,...(action!==undefined?{method:'POST',body:new URLSearchParams({form_token:token,...(action?{action}:{})})}:{})});
 if(!r.ok)throw Error(r.status===401?'请先登录 Watching Dot。':r.status===409?'设备当前无法执行这个操作。':'中兴监控服务暂不可用。');
 return r.status===204?null:await r.json();
 }finally{clearTimeout(timeout);}
}
async function refresh(){
 if(reading||document.hidden)return;reading=true;
 try{const state=await request('status');if(!alive)return;info.value=state;if(state?.receipt?.message&&!['pending','queued','running'].includes(state.receipt.state))note.value='';if(playing.value&&(state?.live!==true||state?.stale===true))stopPlayer();}
 catch{if(!alive)return;info.value=null;if(playing.value)stopPlayer();}finally{reading=false;}
}
async function command(_row,action){
 if(pending.value||!canControl.value||!['start','stop','restart'].includes(action))return;
 pending.value=true;error.value='';note.value='';
 try{await request('control',action);note.value='指令已发送，等待手机确认。';await refresh();}
 catch(e){error.value=e.message;}finally{pending.value=false;}
}
async function openFolder(){
 if(!token||!dir.value||pending.value)return;pending.value=true;error.value='';note.value='';
 try{await request('directory','');note.value='已请求在 Big 上打开录像目录。';}catch(e){error.value=e.message;}finally{pending.value=false;}
}
async function copyFolder(){try{await navigator.clipboard.writeText(dir.value);note.value='已复制路径。';}catch{error.value='无法自动复制，请选中路径手动复制。';}}
function stopPlayer(){++epoch;player?.destroy();player=null;if(video.value){video.value.pause();video.value.removeAttribute('src');video.value.load();}playing.value=false;}
async function startPlayer(){
 if(!token||(info.value?.live!==true||info.value?.stale===true)||playing.value)return;
 const seq=++epoch;error.value='';playing.value=true;await nextTick();
 try{
  const v=video.value,{default:Hls}=await import('hls.js');if(!v||seq!==epoch)return;
  const source=api+'live/index.m3u8';
  if(Hls.isSupported()){
   player=new Hls({enableWorker:false,lowLatencyMode:false,backBufferLength:8,maxBufferLength:12});
   player.on(Hls.Events.ERROR,(_e,d)=>{if(d.fatal&&seq===epoch){stopPlayer();error.value='直播暂不可播放，请稍后重试。';}});
   player.loadSource(source);player.attachMedia(v);
  }else if(v.canPlayType('application/vnd.apple.mpegurl')){v.src=source;v.play().catch(()=>{});}
  else throw Error('浏览器不支持 HLS。');
 }catch(e){if(seq===epoch){stopPlayer();error.value=e.message;}}
}
onMounted(()=>{refresh();timer=setInterval(refresh,4500);});
onBeforeUnmount(()=>{alive=false;clearInterval(timer);stopPlayer();});
</script>
<template>
 <div class="zte-native">
  <div class="zte-state" aria-label="中兴监控状态">
   <el-tag :type="info?.online===true?'success':'info'">{{info?.online===true?'手机在线':info?.online===false?'手机不在线':'状态未确认'}}</el-tag>
   <el-tag :type="info?.enabled===true?'success':'info'">{{info?.enabled===true?'监控已启用':info?.enabled===false?'监控已关闭':'启用状态未确认'}}</el-tag>
   <el-tag :type="info?.capture==='cooling'?'warning':'info'">{{captureLabels[info?.capture]||'采集未确认'}}</el-tag>
   <el-tag :type="info?.live===true?'success':'info'">{{info?.live===true?'正在推流':info?.live===false?'未推流':'推流未确认'}}</el-tag>
   <span v-if="Number.isFinite(info?.thermal?.batteryC)">电池 {{ info.thermal.batteryC.toFixed(1) }}℃</span>
   <span>最近上报：{{age}}</span>
  </div>
  <div class="zte-tools">
   <el-button size="small" type="primary" link :icon="VideoCamera" :disabled="!token||info?.live!==true||info?.stale===true" @click="playing?stopPlayer():startPlayer()">{{playing?'关闭直播画面':'打开直播'}}</el-button>
   <el-button size="small" link :icon="FolderOpened" @click="folder=!folder">录像目录</el-button>
  </div>
  <video v-if="playing" ref="video" controls muted autoplay playsinline aria-label="中兴摄像头直播"/>
  <div v-if="folder" class="zte-folder">
   <p>显示的是 Big 电脑的录像目录。</p>
   <el-input v-if="dir" readonly :model-value="dir" aria-label="Big 录像目录"/>
   <p v-else>还未确认 D 盘目录。</p>
   <el-button size="small" :disabled="!dir||!token||pending" @click="openFolder">在 Big 打开</el-button>
   <el-button size="small" :disabled="!dir" @click="copyFolder">复制路径</el-button>
  </div>
  <p v-if="info?.receipt?.message" aria-live="polite">{{info.receipt.message}}</p>
  <p v-if="note" aria-live="polite">{{note}}</p>
  <el-alert v-if="error" type="warning" :title="error" :closable="false" show-icon/>
  <ServiceActions :row="controlsRow" :can-control="canControl" :busy="pending||busy" @command="command" @history="row=>emit('history',row)"/>
 </div>
</template>
<style scoped>
.zte-native{display:grid;gap:9px;padding:10px 12px;min-width:0}
.zte-state,.zte-tools{display:flex;align-items:center;gap:6px;flex-wrap:wrap}
.zte-native video{width:100%;max-height:60vh;background:#101521;border-radius:8px}
.zte-native p{margin:4px 0}.zte-folder{display:grid;gap:6px;justify-items:start}
</style>