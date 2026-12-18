<script setup>
import {ref,computed,onMounted,onBeforeUnmount} from 'vue';
import {ArrowUp,ArrowDown,ArrowLeft,ArrowRight,RefreshRight,Monitor,Iphone} from '@element-plus/icons-vue';
import DeviceFiles from './DeviceFiles.vue';
const props=defineProps({token:String,device:{type:String,default:'tv',validator:v=>['tv','zte'].includes(v)}});
const zte=props.device==='zte';
const label=zte?'中兴手机':'电视';
const online=ref(false), checking=ref(false), name=ref(zte?'中兴手机':'雷鸟 75S68A'), android=ref(''), view=ref('remote'), error=ref(''), feedback=ref(''), busy=ref(false);
const consent=ref(false), expiry=ref(0), clock=ref(Date.now()), preview=ref(''), continuous=ref(false), cmd=ref('version'), report=ref(null);
const left=computed(()=>Math.max(0,Math.ceil((expiry.value-clock.value)/1000)));
const options={version:'Android 版本',display:'显示尺寸',uptime:'开机时长',storage:'共享存储容量',power:'屏幕状态'};
const buttons=(zte?[['home','主页'],['back','返回'],['menu','最近任务'],['softer','音量 −'],['louder','音量 +']]:[['home','主页'],['back','返回'],['menu','菜单'],['input','信号源'],['play','播放 / 暂停'],['softer','音量 −'],['louder','音量 +'],['mute','静音']]);
let epoch=0,timer,closing=false,dead=false,waiting=false,lastFrame=0;
async function request(path,args,extra={}){
 const r=await fetch('/api/'+props.device+'/'+path,{credentials:'same-origin',cache:'no-store',...(args?{method:'POST',body:new URLSearchParams({...args,form_token:props.token})}:{}),...extra});
 if(!r.ok)throw Error((await r.json().catch(()=>null))?.error||'电视暂不可用。');return r;
}
async function inspect(){
 checking.value=true;
 try{const x=await (await request('status')).json();online.value=x.online;name.value=zte?'中兴手机':x.name;android.value=x.android||'';error.value=x.reason||'';}
 catch(e){online.value=false;error.value=e.message;}finally{checking.value=false;}
}
function clearFrame(){if(preview.value)URL.revokeObjectURL(preview.value);preview.value='';}
function close(keepalive=false){
 if(closing)return;
 const had=expiry.value>0||waiting;
 ++epoch;expiry.value=0;consent.value=false;continuous.value=false;clearFrame();
 if(!had)return;
 closing=true;
 request('remote/close',{},{keepalive}).catch(()=>{}).finally(()=>{closing=false;});
}
async function enable(){
 if(!online.value||!consent.value||busy.value||closing)return;
 const seq=++epoch;waiting=true;busy.value=true;error.value='';feedback.value='';
 try{
  const x=await (await request('remote/enable',{consent:props.device+'-primary-90s'})).json();
  if(dead||document.hidden||epoch!==seq||view.value!=='remote'){request('remote/close',{},{keepalive:true}).catch(()=>{});return;}
  clock.value=Date.now();expiry.value=x.expires;consent.value=false;
 }catch(e){if(epoch===seq&&!dead)error.value=e.message;}finally{waiting=false;busy.value=false;}
 if(zte&&epoch===seq&&left.value&&!dead&&!document.hidden){continuous.value=true;frame();}
}
function change(mode){if(mode===view.value)return;if(view.value==='remote')close();view.value=mode;error.value='';feedback.value='';}
async function task(fn){
 if(busy.value)return;
 busy.value=true;error.value='';feedback.value='';
 try{await fn();}catch(e){if(!dead)error.value=e.message;}finally{busy.value=false;}
}
function key(value){if(!left.value)return;return task(async()=>{await request('remote/key',{key:value});feedback.value='按键已发送';});}
function keyboard(event){
 const map={ArrowLeft:'left',ArrowRight:'right',ArrowUp:'up',ArrowDown:'down',Escape:'back'};
 if(!map[event.key]||event.repeat||event.ctrlKey||event.altKey||event.metaKey||!left.value)return;
 event.preventDefault();key(map[event.key]);
}
function frame(){
 if(!left.value)return;
 const seq=epoch;lastFrame=Date.now();
 return task(async()=>{try{const b=await (await request('remote/frame')).blob();if(seq!==epoch||!left.value||dead)return;clearFrame();preview.value=URL.createObjectURL(b);}catch(e){continuous.value=false;throw e;}});
}
let touchStart=null;
function coords(e){
 const r=e.currentTarget.getBoundingClientRect(),unit=v=>Math.max(0,Math.min(1,v)).toFixed(6);
 return {x:unit((e.clientX-r.left)/r.width),y:unit((e.clientY-r.top)/r.height)};
}
function startTouch(e){
 if(!zte||!left.value||busy.value||e.button!==0)return;
 touchStart={...coords(e),id:e.pointerId};e.currentTarget.setPointerCapture(e.pointerId);
}
function stopTouch(e){
 if(!touchStart||touchStart.id!==e.pointerId)return;
 const first=touchStart;touchStart=null;
 if(!zte||!left.value||busy.value)return;
 const end=coords(e),kind=Math.hypot(first.x-end.x,first.y-end.y)<0.035?'tap':'swipe';
 return task(async()=>{await request('remote/touch',{kind,x:first.x,y:first.y,endX:end.x,endY:end.y});feedback.value='触控已发送';});
}
function diagnose(){return task(async()=>{report.value=await (await request('diagnostics',{command:cmd.value})).json();});}
const visibility=()=>{if(document.hidden)close(true);};
const bye=()=>close(true);
onMounted(()=>{inspect();timer=setInterval(()=>{clock.value=Date.now();if(expiry.value&&!left.value)close();else if(continuous.value&&left.value&&!busy.value&&!document.hidden&&clock.value-lastFrame>=2000)frame();},500);document.addEventListener('visibilitychange',visibility);window.addEventListener('pagehide',bye);});
onBeforeUnmount(()=>{dead=true;clearInterval(timer);close(true);document.removeEventListener('visibilitychange',visibility);window.removeEventListener('pagehide',bye);});
</script>
<template>
 <section class="tv-workbench" :class="{'phone-workbench':zte}" :aria-label="label+'工具'">
  <header class="tv-head"><span class="tv-icon"><el-icon><Iphone v-if="zte"/><Monitor v-else/></el-icon></span><div><h2>{{name}}</h2><p>Big 局域网 ADB · {{android?'Android '+android:'等待设备版本'}}</p></div><el-tag :type="online?'success':'info'" round>{{online?'已连接':checking?'检查中':'未连接'}}</el-tag><el-button :icon="RefreshRight" :loading="checking" size="small" @click="inspect">检查连接</el-button></header>
  <nav class="tv-tabs" :aria-label="label+'连接方式'"><el-button :type="view==='remote'?'primary':'default'" @click="change('remote')">{{zte?'主屏':'电视主屏'}}</el-button><el-button :type="view==='adb'?'primary':'default'" @click="change('adb')">{{zte?'ADB':'ADB 命令'}}</el-button><el-button :type="view==='files'?'primary':'default'" @click="change('files')">文件传输</el-button></nav>
  <el-alert v-if="error" :title="error" type="warning" show-icon :closable="false"/>
  <div v-if="view==='remote'" class="tv-pane">
   <div><h3>{{label}}主屏</h3><p>不创建虚拟屏。授权后可使用按键和刷新画面{{zte?'，在截图上点击或滑动可操作手机':''}}。离开即结束会话。</p></div>
   <div v-if="!left" class="tv-confirm"><label><input type="checkbox" v-model="consent"> 允许临时查看和控制{{label}}的主屏</label><el-button :disabled="!online||!consent" :loading="busy" type="primary" @click="enable">授权 90 秒</el-button></div>
   <template v-else>
    <div class="tv-active"><el-tag type="warning">主屏已授权 · {{left}} 秒</el-tag><el-button size="small" type="danger" plain @click="close()">立即断开</el-button></div>
    <div class="tv-remote-zone" tabindex="0" :aria-label="zte?'手机按键':'电视方向键'" @keydown="keyboard">
     <div v-if="!zte" class="tv-dpad"><el-button class="up" :icon="ArrowUp" aria-label="上" @click="key('up')" :disabled="busy"/><el-button class="left" :icon="ArrowLeft" aria-label="左" @click="key('left')" :disabled="busy"/><el-button class="ok" type="primary" @click="key('ok')" :disabled="busy">确定</el-button><el-button class="right" :icon="ArrowRight" aria-label="右" @click="key('right')" :disabled="busy"/><el-button class="down" :icon="ArrowDown" aria-label="下" @click="key('down')" :disabled="busy"/></div>
     <div class="tv-buttons"><el-button v-for="[id,label] in buttons" :key="id" size="small" :disabled="busy" @click="key(id)">{{label}}</el-button></div>
    </div>
    <div class="tv-preview"><el-button :loading="busy" :icon="Monitor" @click="frame">{{preview?'刷新当前画面':'查看当前画面'}}</el-button><label><input type="checkbox" v-model="continuous"> 每 2 秒刷新</label><span aria-live="polite">{{feedback}}</span></div>
    <img v-if="preview" :src="preview" :alt="label+'当前主屏画面'" class="tv-image" :class="{touchable:zte}" :draggable="false" @pointerdown="startTouch" @pointerup="stopTouch" @pointercancel="touchStart=null">
   </template>
  </div>
  <div v-else-if="view==='adb'" class="tv-pane">
   <div><h3>ADB 只读诊断</h3><p>只执行列出的诊断命令，不在网页开放任意命令行。</p></div>
   <div class="tv-action"><label>命令 <select v-model="cmd" aria-label="电视诊断命令"><option v-for="(v,k) in options" :value="k" :key="k">{{v}}</option></select></label><el-button size="small" type="primary" :disabled="!online" :loading="busy" @click="diagnose">执行</el-button></div>
   <div class="tv-console" v-if="report"><code>$ {{report.command}}</code><pre>{{report.output}}</pre></div>
  </div>
  <DeviceFiles v-else :device="device" :token="token"/>
 </section>
</template>
<style scoped>
.tv-workbench{display:grid;gap:13px;min-width:0}.tv-head,.tv-pane{border:1px solid var(--el-border-color-light);border-radius:14px;padding:15px;background:var(--el-bg-color-overlay)}.tv-head,.tv-active,.tv-confirm,.tv-action,.tv-preview{display:flex;align-items:center;gap:10px;flex-wrap:wrap}.tv-head>div{flex:1;min-width:130px}.tv-head h2,.tv-pane h3{margin:0;font-size:16px}.tv-head p,.tv-pane p,.tv-preview span{font-size:12px;color:var(--el-text-color-secondary);margin:4px 0 0;line-height:1.55}.tv-icon{display:grid;place-items:center;width:42px;height:42px;border-radius:11px;color:var(--el-color-primary);background:var(--el-color-primary-light-9);font-size:22px}.tv-tabs,.tv-buttons{display:flex;gap:7px;flex-wrap:wrap}.tv-tabs .el-button+.el-button,.tv-buttons .el-button+.el-button,.tv-dpad .el-button+.el-button{margin-left:0}.tv-pane{display:grid;gap:12px}.tv-dpad{display:grid;grid-template-columns:repeat(3,54px);grid-template-rows:repeat(3,37px);gap:5px}.tv-dpad .up{grid-area:1/2}.tv-dpad .left{grid-area:2/1}.tv-dpad .ok{grid-area:2/2}.tv-dpad .right{grid-area:2/3}.tv-dpad .down{grid-area:3/2}.tv-remote-zone{display:flex;align-items:center;gap:20px;flex-wrap:wrap}.tv-image{width:100%;max-width:960px;display:block;border-radius:9px}.tv-image.touchable{touch-action:none;user-select:none;max-width:400px;cursor:crosshair}.tv-confirm{padding:10px;border:1px solid var(--el-border-color);border-radius:8px}.tv-confirm label,.tv-action label{font-size:13px}.tv-action select{font:inherit;padding:5px 8px;margin-left:4px;color:var(--el-text-color-primary);background:var(--el-bg-color);border:1px solid var(--el-border-color);border-radius:6px}.tv-console{padding:12px;border-radius:8px;background:#122039;color:#d9ebff;font-size:12px;overflow:auto}.tv-console pre{white-space:pre-wrap}
</style>