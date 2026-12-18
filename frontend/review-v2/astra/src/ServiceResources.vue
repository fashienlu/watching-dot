<script setup>
const props=defineProps({data:Object,available:Boolean});
const metric=(v,unit,digits)=>Number.isFinite(v)?v.toFixed(digits)+unit:'—';
</script>
<template><span class="service-resources" :class="{unmeasured:!available||!data}" aria-label="Argus 资源开销">
 <template v-if="available&&data">
  <span title="占整机 CPU，辅助写盘进程并入对应 OBS"><b>CPU</b> {{metric(data.cpu,'%',1)}}</span>
  <span title="进程私有内存，不是总工作集"><b>内存</b> {{metric(data.memMiB,' MiB',0)}}</span>
  <span v-if="data.gpu!==null&&data.gpu!==undefined" :title="data.gpuEngine||'OBS 主进程使用最忙的视频引擎'"><b>GPU</b> {{metric(data.gpu,'%',1)}}</span>
 </template>
 <template v-else><span>资源 —</span></template>
</span></template>