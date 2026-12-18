
<script setup>
import {computed,onMounted,onBeforeUnmount,ref} from 'vue';
import {Document,Download,FolderOpened,RefreshRight,Upload} from '@element-plus/icons-vue';
const props=defineProps({device:{type:String,required:true,validator:v=>['flip','tv','zte'].includes(v)},token:{type:String,required:true}});
const endpoint=computed(()=>'/api/device-files/'+props.device);
const deviceLabel=computed(()=>props.device==='tv'?'电视':props.device==='zte'?'中兴手机':'Flip 2');
const roots=ref({}),root=ref(''),folders=ref([]),rows=ref(null),running=ref(false),connected=ref(null),error=ref(''),info=ref(''),truncated=ref(false),limit=ref(16*1024*1024);
const picker=ref(null),chosen=ref(null),overwrite=ref(false),editing=ref(null),newName=ref('');
let closed=false;
const pathText=computed(()=>folders.value.join('/'));
const prettyMiB=computed(()=>Math.round(limit.value/(1024*1024)));
const encode=params=>'?'+new URLSearchParams(params);
const fields=(extra={})=>({root:root.value,path:pathText.value,...extra});
function clearSelection(){chosen.value=null;overwrite.value=false;if(picker.value)picker.value.value='';}
function resetEditor(){editing.value=null;newName.value='';}
function pathHref(name){return endpoint.value+'/download'+encode(fields({name}));}
async function json(action,{method='GET',query,body,headers}={}){
 const response=await fetch(endpoint.value+'/'+action+(query?encode(query):''),{credentials:'same-origin',cache:'no-store',method,body,headers});
 const data=await response.json().catch(()=>null);
 if(!response.ok||!data)throw Error(data?.error||(response.status===401?'请先登录 Watching Dot。':'设备文件请求失败。'));
 return data;
}
async function run(fn,{persistNotice=false}={}){
 if(running.value)return;
 running.value=true;error.value='';if(!persistNotice)info.value='';
 try{await fn();}catch(e){if(!closed)error.value=e.message;}
 finally{if(!closed)running.value=false;}
}
function refresh(){return run(async()=>{
 const status=await json('status');if(closed)return;
 connected.value=status.online;roots.value=status.roots||{};limit.value=status.limit||limit.value;
 connected.value===false&&(error.value=status.reason||'设备未连接。');
 const keys=Object.keys(roots.value);
 if(!keys.includes(root.value)){root.value=keys[0]||'';folders.value=[];rows.value=null;truncated.value=false;clearSelection();resetEditor();}
});}
function setRoot(value){root.value=value;folders.value=[];rows.value=null;truncated.value=false;error.value='';info.value='';clearSelection();resetEditor();}
async function read(){
 const data=await json('list',{query:fields()});
 if(!closed){rows.value=data.entries;truncated.value=data.truncated;}
}
function load(){return run(read);}
function navigate(next){return run(async()=>{const previous=folders.value;folders.value=next;rows.value=null;resetEditor();clearSelection();try{await read();}catch(e){folders.value=previous;throw e;}});}
function choose(e){chosen.value=e.target.files?.[0]||null;overwrite.value=false;info.value='';error.value='';}
function upload(){return run(async()=>{
 const file=chosen.value;
 if(!file)throw Error('请先选择文件。');
 if(file.size>limit.value)throw Error('单个文件最多 '+prettyMiB.value+' MiB。');
 await json('upload',{method:'POST',query:fields({name:file.name,overwrite:overwrite.value?'1':'0'}),headers:{'Content-Type':'application/octet-stream','X-Console-Form':props.token},body:file});
 if(closed)return;info.value='已上传 '+file.name+'。';clearSelection();await read();
});}
function begin(action,oldName=''){editing.value={action,oldName};newName.value=oldName;error.value='';info.value='';}
function mutate(){return run(async()=>{
 const current=editing.value,named=newName.value.trim();
 if(!current||!named)throw Error('请输入名称。');
 await json(current.action,{method:'POST',body:new URLSearchParams(fields({name:named,form_token:props.token,...(current.oldName?{oldName:current.oldName}:{})}))});
 if(closed)return;info.value=current.action==='mkdir'?'已新建文件夹。':'已重命名。';resetEditor();await read();
});}
onMounted(refresh);onBeforeUnmount(()=>{closed=true;});
</script>

<template>
 <section class="device-files" :aria-label="deviceLabel+'共享文件'">
  <header class="df-head"><div><h3>{{deviceLabel}}共享文件</h3><p>可浏览、下载和上传，并能新建文件夹或重命名；不提供删除。单个文件最多 {{prettyMiB}} MiB。</p></div><el-button size="small" :icon="RefreshRight" :disabled="running" @click="refresh">检查连接</el-button></header>
  <el-alert v-if="error" :title="error" type="warning" :closable="false" show-icon/>
  <el-alert v-if="info" :title="info" type="success" :closable="false" show-icon/>
  <template v-if="connected&&root">
   <nav class="df-roots" aria-label="共享目录"><el-button v-for="(label,key) in roots" :key="key" size="small" :disabled="running" :type="root===key?'primary':'default'" :plain="root===key" @click="setRoot(key)">{{label}}</el-button></nav>
   <div class="df-bar"><p>{{[roots[root],...folders].join(' / ')}}</p><div class="df-buttons"><el-button v-if="folders.length" size="small" :disabled="running" @click="navigate(folders.slice(0,-1))">返回上级</el-button><el-button size="small" :icon="RefreshRight" :disabled="running" @click="load">读取目录</el-button><el-button size="small" :icon="FolderOpened" :disabled="running" @click="begin('mkdir')">新建文件夹</el-button></div></div>
   <form v-if="editing" class="df-edit" @submit.prevent="mutate"><label>{{editing.action==='mkdir'?'文件夹名称':'新名称'}} <input v-model="newName" type="text" maxlength="160" required :disabled="running"></label><div class="df-buttons"><el-button size="small" type="primary" native-type="submit" :disabled="running">确认</el-button><el-button size="small" :disabled="running" @click="resetEditor">取消</el-button></div></form>
   <ul v-if="rows?.length" class="df-list"><li v-for="row in rows" :key="row.name">
    <button v-if="row.directory" class="df-row-name" :disabled="running" type="button" @click="navigate([...folders,row.name])"><el-icon><FolderOpened/></el-icon>{{row.name}}</button>
    <span v-else class="df-row-name"><el-icon><Document/></el-icon>{{row.name}}</span>
    <div class="df-buttons"><a v-if="!row.directory" :href="pathHref(row.name)" :download="row.name" class="df-download"><el-icon><Download/></el-icon>下载</a><el-button size="small" :disabled="running" @click="begin('rename',row.name)">重命名</el-button></div>
   </li></ul>
   <p v-else class="df-hint">{{rows?'没有可读文件。':'尚未读取目录，点击「读取目录」。'}}</p>
   <p v-if="truncated" class="df-hint">仅显示首批 200 个文件或文件夹。</p>
   <form class="df-upload" @submit.prevent="upload"><label>选择上传文件 <input ref="picker" type="file" :disabled="running" @change="choose"></label><label class="df-replace"><input v-model="overwrite" type="checkbox" :disabled="running||!chosen"> 允许替换同名文件</label><el-button :icon="Upload" type="primary" native-type="submit" size="small" :disabled="running||!chosen">{{running?'处理中…':'上传到此目录'}}</el-button></form>
  </template>
  <p v-else-if="connected" class="df-hint">设备已连接，但当前没有可访问的共享文件夹。</p>
  <p v-else-if="connected===null" class="df-hint">正在检查设备连接…</p>
 </section>
</template>

<style scoped>
.device-files{min-width:0;display:grid;gap:11px;border:1px solid var(--el-border-color-light);border-radius:13px;background:var(--el-bg-color-overlay);padding:14px;color:var(--el-text-color-primary)}
.df-head,.df-bar,.df-edit,.df-upload,.df-buttons,.df-roots{display:flex;gap:8px;align-items:center;flex-wrap:wrap}.df-head,.df-bar{justify-content:space-between}
.df-head h3{margin:0;font-size:16px}.df-head p,.df-hint{color:var(--el-text-color-secondary);font-size:12px;margin:4px 0 0;line-height:1.55}
.df-bar p{font-size:13px;font-weight:660;overflow-wrap:anywhere}.df-buttons .el-button+.el-button,.df-roots .el-button+.el-button{margin-left:0}
.df-list{list-style:none;padding:0;margin:0;border:1px solid var(--el-border-color-light);border-radius:8px;overflow:auto;max-height:470px}
.df-list li{display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 9px}.df-list li+li{border-top:1px solid var(--el-border-color-lighter)}.df-list li:hover{background:var(--el-fill-color-light)}
.df-row-name{min-width:0;display:flex;align-items:center;gap:6px;overflow-wrap:anywhere;font-size:13px}.df-row-name .el-icon{flex:0 0 auto;color:var(--el-color-primary)}
button.df-row-name{border:0;background:none;text-align:left;color:var(--el-text-color-primary);cursor:pointer;padding:0}button.df-row-name:hover{text-decoration:underline}button.df-row-name:disabled{cursor:default;color:var(--el-text-color-disabled)}
.df-download{display:inline-flex;align-items:center;gap:3px;white-space:nowrap;text-decoration:none;color:var(--el-color-primary);font-size:13px;padding:4px}.df-download:hover{text-decoration:underline}
.df-edit,.df-upload{border:1px solid var(--el-border-color-lighter);border-radius:8px;background:var(--el-fill-color-light);padding:10px;font-size:13px}.df-edit input{border:1px solid var(--el-border-color);border-radius:5px;max-width:100%;padding:5px;color:var(--el-text-color-primary);background:var(--el-bg-color);font:inherit}
.df-upload input[type=file]{width:min(100%,260px);font:inherit}.df-replace{display:flex;align-items:center;gap:4px}
@media(max-width:600px){.device-files{padding:10px}.df-list li{align-items:flex-start}.df-list li .df-buttons{justify-content:flex-end;flex:0 0 auto}.df-head,.df-edit,.df-upload{row-gap:9px}}
</style>
