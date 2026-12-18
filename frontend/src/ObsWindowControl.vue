<script setup>
import {Monitor} from '@element-plus/icons-vue';
const props=defineProps({row:Object,windowState:String,busy:Boolean});
defineEmits(['toggle']);
const title=()=>props.windowState==='visible'?'收起窗口':'打开窗口';

</script>
<template><span class="obs-window-switch"><el-icon><Monitor/></el-icon><span>窗口</span><el-switch :model-value="windowState==='visible'" :loading="busy" :disabled="busy||windowState==='missing'||windowState==='unknown'" inline-prompt active-text="开" inactive-text="关" :aria-label="row.name+'：'+title()" :title="title()" @update:model-value="v=>$emit('toggle',row,v)"/></span></template>