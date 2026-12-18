<script setup>
import {Bell,Connection,FolderOpened,Link,VideoCamera} from '@element-plus/icons-vue';
defineProps({row:Object});
defineEmits(['detail']);
const dav=id=>{const u=new URL(location.href);u.protocol='https:';u.port=id==='webdav-c'?'18443':'18444';u.pathname='/';u.search='';u.hash='';return u.href;};
</script>
<template>
 <div v-if="['receiver','obs-desktop','obs-camera','relay','obs-notifier','webdav-c','webdav-d'].includes(row.id)" class="service-extras">
  <el-button v-if="row.id==='receiver'" size="small" :icon="Bell" type="primary" link @click="$emit('detail','notices',row)">收到的通知</el-button>
  <template v-else-if="row.id==='obs-desktop'||row.id==='obs-camera'">
   <el-button size="small" :icon="FolderOpened" type="primary" link @click="$emit('detail','recordings',row)">录像目录</el-button>
   <el-button v-if="row.id==='obs-desktop'" size="small" :icon="FolderOpened" type="primary" link @click="$emit('detail','replay',row)">回放目录</el-button>
   <el-button v-if="row.id==='obs-desktop'" size="small" :icon="VideoCamera" type="primary" link @click="$emit('detail','desktop-live',row)">录屏直播</el-button>
  </template>
  <el-button v-else-if="row.id==='relay'" size="small" :icon="VideoCamera" type="primary" link tag="a" href="/api/services/relay/player" target="_blank" rel="noopener noreferrer">打开直播</el-button>
  <el-button v-else-if="row.id==='obs-notifier'" size="small" :icon="Connection" type="primary" link @click="$emit('detail','notifier',row)">连接详情</el-button>
  <el-button v-else size="small" :icon="Link" type="primary" link tag="a" :href="dav(row.id)" target="_blank" rel="noopener noreferrer">打开 WebDAV</el-button>
 </div>
</template>