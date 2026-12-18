<script setup>
import { computed,defineAsyncComponent } from 'vue';
import { Bell, Connection, FolderOpened, Grid, Link, Monitor, VideoCamera } from '@element-plus/icons-vue';
import ServiceActions from './ServiceActions.vue';
import ObsWindowControl from './ObsWindowControl.vue';
import ServiceExtras from './ServiceExtras.vue';
import ServiceResources from './ServiceResources.vue';
const props=defineProps({node:Object,depth:{type:Number,default:0},controls:Array,phases:Object,stale:Boolean,resourceLive:Boolean,resources:Object,windows:Object,windowBusy:Boolean});
const busy=computed(()=>props.phases?.[props.node.id]||'');
const emit=defineEmits(['command','history','window','detail']);
const ZteNativeMonitor=defineAsyncComponent(()=>import('./ZteNativeMonitor.vue'));
const zteNative=computed(()=>props.node.id==='obs-camera'&&props.node.mode==='zte-native');
const Icon=computed(()=>({'webdav-c':FolderOpened,'webdav-d':FolderOpened,receiver:Connection,'obs-camera':VideoCamera,relay:Link,'obs-desktop':Monitor,'obs-notifier':Bell})[props.node.id]||Grid);
const tone=computed(()=>({healthy:'success',offline:'danger',degraded:'warning',unknown:'warning'})[props.node.status]||'info');
</script>
<template>
 <details v-if="node.drives" class="service-unit dav-group" aria-label="WebDAV 网盘">
  <summary class="service-front">
   <span class="service-heading">
    <span class="service-name"><el-icon :size="19"><FolderOpened/></el-icon><strong>WebDAV 网盘</strong></span>
    <el-tag :type="tone" round effect="light"><span :class="['state-dot',tone]" aria-hidden="true"></span>{{node.label}}</el-tag>
   </span>
   <span class="service-description">{{node.drives.map(d=>(d.id==='webdav-c'?'C':'D')+' 盘 · '+d.label).join('　')}}</span>
  </summary>
  <div class="service-dependents">
    <ServiceUnit v-for="child in [...node.drives,...node.children]" :key="child.id" :node="child" :depth="depth+1" :controls="controls" :phases="phases" :stale="stale" :resource-live="resourceLive" :resources="resources" :windows="windows" :window-busy="windowBusy" @command="(row,op)=>emit('command',row,op)" @history="row=>emit('history',row)" @window="(row,visible)=>emit('window',row,visible)" @detail="(kind,row)=>emit('detail',kind,row)"/>
  </div>
 </details>
 <article v-else :class="['service-unit',{'service-child':depth>0}]" :aria-label="node.name">
   <div class="service-front">
    <div class="service-heading">
     <span class="service-name"><el-icon :size="19"><component :is="Icon"/></el-icon><button type="button" class="service-link" @click="emit('history',node)">{{node.name}}</button></span>
     <el-tag :type="tone" round effect="light"><span :class="['state-dot',tone]" aria-hidden="true"></span>{{node.label}}</el-tag>
    </div>
    <p v-if="node.id==='webdav-c'||node.id==='webdav-d'" class="service-description">共享范围 · {{node.id==='webdav-c'?'C:\\ · 18443':'D:\\ · 18444'}} · 沿用现有过滤规则</p>
    <p v-if="node.detail && (node.status!=='healthy'||node.detail!=='最近一次检查正常')" class="service-description" :title="node.detail">{{node.detail}}</p>
    <ServiceResources :data="resources?.services?.[node.id]" :available="resourceLive"/>
   </div>
   <ZteNativeMonitor v-if="zteNative" :row="node" :busy="!!busy||stale" @history="row=>emit('history',row)"/>
   <div class="service-capabilities" v-else-if="['receiver','obs-camera','obs-desktop','webdav-c','webdav-d','relay','obs-notifier'].includes(node.id)">
    <ServiceExtras :row="node" @detail="(kind,row)=>emit('detail',kind,row)"/>
    <ObsWindowControl v-if="['obs-camera','obs-desktop'].includes(node.id)" :row="node" :window-state="windows[node.id]" :busy="windowBusy" @toggle="(row,visible)=>emit('window',row,visible)"/>
   </div>
   <div v-if="!zteNative" class="service-footer"><span v-if="busy" role="status" class="phase">{{busy}}</span><ServiceActions :row="node" :can-control="controls.includes(node.id)" :busy="!!busy||stale" @command="(row,op)=>emit('command',row,op)" @history="row=>emit('history',row)"/></div>
   <div v-if="node.children?.length" class="service-dependents">
    <p v-if="depth===0" class="dependent-label">关联服务</p>
    <ServiceUnit v-for="child in node.children" :key="child.id" :node="child" :depth="depth+1" :controls="controls" :phases="phases" :stale="stale" :resource-live="resourceLive" :resources="resources" :windows="windows" :window-busy="windowBusy" @command="(row,op)=>emit('command',row,op)" @history="row=>emit('history',row)" @window="(row,visible)=>emit('window',row,visible)" @detail="(kind,row)=>emit('detail',kind,row)"/>
   </div>
 </article>
</template>
