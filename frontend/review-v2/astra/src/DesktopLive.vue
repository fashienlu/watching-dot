<script setup>
import {ref,nextTick,onMounted,onBeforeUnmount} from 'vue';
import {VideoPlay,VideoPause} from '@element-plus/icons-vue';
const props=defineProps({token:String});
const active=ref(false),video=ref(null),note=ref(''),info=ref(null),changing=ref(false);
let timer;
async function status(){if(document.hidden)return;try{const r=await fetch('/api/services/obs-desktop/live/status',{cache:'no-store'});if(r.ok)info.value=await r.json();}catch{}}
async function toggle(){if(changing.value||!info.value)return;changing.value=true;try{const wanted=!info.value.enabled;const r=await fetch('/api/services/obs-desktop/live/control',{method:'POST',body:new URLSearchParams({mode:wanted?'on':'off',form_token:props.token})});if(!r.ok)throw Error('未能修改推流，请刷新后再试。');const x=await r.json();if(!x.enabled)stop(true);await status();}catch(e){note.value=e.message;}finally{changing.value=false;}}
let player,epoch=0;
const src='/api/services/obs-desktop/live/index.m3u8';
function stop(clear=false){
 ++epoch;player?.destroy();player=null;
 if(video.value){video.value.pause();video.value.removeAttribute('src');video.value.load();}
 active.value=false;if(clear)note.value='';
}
async function start(){
 const seq=++epoch;note.value='正在连接 Big 本机直播…';active.value=true;await nextTick();
 try{
  const v=video.value;if(!v||epoch!==seq)return;
  const {default:Hls}=await import('hls.js');if(epoch!==seq)return;
  if(!Hls.isSupported()){
   if(v.canPlayType('application/vnd.apple.mpegurl')){v.src=src;await v.play().catch(()=>{});return;}
   throw new Error('当前浏览器不支持 HLS 播放。');
  }
  player=new Hls({enableWorker:false,lowLatencyMode:false,backBufferLength:10,maxBufferLength:12});
  player.on(Hls.Events.ERROR,(_event,details)=>{if(details.fatal&&epoch===seq){stop();note.value='直播暂未就绪。可以稍后重试。';}});
  player.on(Hls.Events.MANIFEST_PARSED,()=>{if(epoch===seq)v.play().catch(()=>{});});
  player.loadSource(src);player.attachMedia(v);
 }catch(e){if(epoch===seq){stop();note.value=e.message||'无法打开直播。';}}
}
function playing(){note.value='';}
onMounted(()=>{status();timer=setInterval(status,4500);});
onBeforeUnmount(()=>{clearInterval(timer);stop();});
</script>
<template>
 <div class="desktop-live">
  <p class="sub">这是 Big 的双屏录屏直播，只有登录 Watching Dot 才能播放。播放器默认静音；停止推流不会停止录制或回放。</p>
  <video v-if="active" ref="video" controls muted autoplay playsinline preload="none" @playing="playing" aria-label="Big 双屏录屏直播"></video>
  <div v-if="info" class="live-controls"><el-tag :type="info.active?'success':'info'">{{info.active?'正在推流':info.enabled?'等待录屏推流':'推流关闭'}}</el-tag><el-button size="small" :loading="changing" @click="toggle">{{info.enabled?'停止推流':'开启推流'}}</el-button></div>
  <el-alert v-if="note" :title="note" type="info" show-icon :closable="false"/>
  <el-button v-if="!active" :disabled="!info?.active" type="primary" :icon="VideoPlay" @click="start">开始观看</el-button>
  <el-button v-else :icon="VideoPause" @click="stop(true)">结束观看</el-button>
 </div>
</template>
<style scoped>
.desktop-live{display:grid;gap:13px;justify-items:start}.desktop-live>p{line-height:1.65}.live-controls{display:flex;align-items:center;gap:9px}.desktop-live video{width:100%;max-height:62dvh;background:#101521;aspect-ratio:32/9;border-radius:9px;display:block}.desktop-live>.el-alert{width:100%}
</style>