<script setup>
import {computed,ref,shallowRef,watch,defineAsyncComponent} from 'vue';
import {Bell,CopyDocument,FolderOpened,RefreshRight,Search} from '@element-plus/icons-vue';
const DesktopLive=defineAsyncComponent(()=>import('./DesktopLive.vue'));
const props=defineProps({modelValue:Boolean,entry:Object,mobile:Boolean,token:String});
const emit=defineEmits(['update:modelValue']);
const running=ref(false),note=ref(''),bad=ref(''),query=ref(''),rows=shallowRef([]),more=ref(false),count=ref(null),page=ref(1);
const amount=20;
let serial=0;
const title=computed(()=>{
 const a=props.entry;if(!a)return '服务详情';
 return a.kind==='desktop-live'?'录屏直播':a.kind==='notices'?'折叠屏 · 接收箱':a.kind==='notifier'?'OBSNotifier · 连接详情':a.row.name+(a.kind==='replay'?' · 回放目录':' · 录像目录');
});
const folder=computed(()=>{
 const a=props.entry;if(!a)return '';
 return 'D:\\OBS_Replay\\Managed\\'+(a.row.id==='obs-camera'?'Camera':a.kind==='replay'?'Desktop\\Replay':'Desktop');
});
const formatter=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
function time(v){const ms=typeof v==='number'?v:Date.parse(v);return Number.isFinite(ms)?formatter.format(ms):'时间未记录';}
async function api(url,options){
 const r=await fetch(url,{cache:'no-store',...options});if(r.status===401){location.assign('/');throw Error('需要登录');}
 if(!r.ok)throw Error(r.status>=500?'服务暂不可用，请稍后再试。':(await r.text()).slice(0,150));
 return r.json();
}
async function notices(reset=false){
 if(reset)page.value=1;
 const ticket=++serial;running.value=true;bad.value='';
 try{
  const q=new URLSearchParams({q:query.value.trim(),limit:String(amount),offset:String((page.value-1)*amount)});
  const r=await api('/api/services/receiver/notices?'+q);if(ticket!==serial)return;
  rows.value=Array.isArray(r.records)?r.records:[];more.value=Boolean(r.hasMore);
  count.value=Number.isSafeInteger(r.total)?r.total:null;
  if(!r.available)bad.value='接收箱暂不可用，没有从其他来源补数据。';
 }catch(e){if(ticket===serial)bad.value=e.message;}finally{if(ticket===serial)running.value=false;}
}
async function openFolder(){
 if(running.value||!props.entry?.row)return;
 running.value=true;note.value='';bad.value='';
 try{
  await api('/api/services/'+props.entry.row.id+'/directory',{method:'POST',body:new URLSearchParams({folder:props.entry.kind,form_token:props.token})});
  note.value='已在 Big 上打开资源管理器。';
 }catch(e){bad.value=e.message;}finally{running.value=false;}
}
async function copy(){
 try{await navigator.clipboard.writeText(folder.value);note.value='已复制目录路径。';}catch{bad.value='浏览器无法自动复制，可选中上面的路径手动复制。';}
}
watch(()=>props.entry, a=>{
 ++serial;running.value=false;note.value='';bad.value='';query.value='';rows.value=[];count.value=null;more.value=false;page.value=1;
 if(a?.kind==='notices')notices();
 else if(a?.kind==='recordings'||a?.kind==='replay')openFolder();
},{immediate:true

});
</script>
<template>
 <el-drawer :model-value="modelValue" @update:model-value="v=>$emit('update:modelValue',v)" :title="title" :size="mobile?'100%':'620px'" destroy-on-close>
  <el-alert v-if="bad" type="warning" :title="bad" :closable="false" show-icon/>
  <el-alert v-if="note" type="success" :title="note" :closable="false" show-icon/>
  <DesktopLive v-if="entry?.kind==='desktop-live'&&modelValue" :token="token"/>
  <template v-else-if="entry?.kind==='desktop-live'"></template>
  <template v-else-if="entry?.kind==='notices'">
   <p class="drawer-summary">显示 Flip 已发到 Big 的通知正文。时间按北京时间显示；此处只读，不改变手机通知。</p>
   <div class="notice-controls">
    <el-input v-model="query" :prefix-icon="Search" maxlength="80" placeholder="搜索应用、标题或内容" clearable @keyup.enter="notices(true)" @clear="notices(true)"/>
    <el-button type="primary" :loading="running" @click="notices(true)">搜索</el-button>
    <el-button :icon="RefreshRight" aria-label="刷新接收箱" :disabled="running" @click="notices(false)"/>
   </div>
   <ul v-if="rows.length" class="notice-list">
    <li v-for="(x,i) in rows" :key="x.id||i">
     <div class="notice-meta"><el-tag type="info" size="small" round>{{x.app||'手机通知'}}</el-tag><span>{{time(x.at)}}</span></div>
     <strong>{{x.title||'无标题'}}</strong>
     <p v-if="x.body">{{x.body}}</p>
    </li>
   </ul>
   <el-empty v-else :description="running?'正在读取…':'没有匹配的通知'" :image-size="75"/>
   <div v-if="page>1||more" class="notice-page"><el-button :disabled="page<=1||running" @click="page--;notices()">上一页</el-button><span>第 {{page}} 页<span v-if="count!==null"> · {{count}} 条</span></span><el-button :disabled="!more||running" @click="page++;notices()">下一页</el-button></div>
  </template>
  <template v-else-if="entry?.kind==='notifier'">
   <p class="drawer-summary">OBSNotifier 只跟随录屏。当前 {{entry.row.label}}，连接 Big 本机的录屏 OBS（端口 28615），不跟随监控。</p>
  </template>
  <template v-else-if="entry">
   <p class="drawer-summary">此按钮打开 Big 上的文件夹，不在网页里下载或改动录像。</p>
   <el-input readonly :model-value="folder" aria-label="保存目录"/>
   <div class="drawer-tools"><el-button type="primary" :icon="FolderOpened" :loading="running" @click="openFolder">在 Big 打开</el-button><el-button :icon="CopyDocument" @click="copy">复制路径</el-button></div>
  </template>
 </el-drawer>
</template>