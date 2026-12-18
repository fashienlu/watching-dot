
<script setup>
import {ArrowDown,Clock,RefreshRight,VideoPause,VideoPlay} from '@element-plus/icons-vue';
const props=defineProps({row:Object,canControl:Boolean,busy:Boolean});
defineEmits(['command','history']);
const controls=[['start','启动',VideoPlay],['stop','停止',VideoPause],['restart','重启',RefreshRight]];
function blocked(op){const s=props.row.status;return props.busy||s==='waiting_login'||(op==='start'&&s==='healthy')||(op==='stop'&&s==='stopped');}
</script>
<template>
 <div class="actions" :aria-label="row.name+'操作'">
  <el-button-group class="desktop-controls" v-if="canControl">
   <el-button v-for="[op,label,Icon] in controls" :key="op" size="small" :icon="Icon" :disabled="blocked(op)" @click="$emit('command',row,op)">{{label}}</el-button>
  </el-button-group>
  <el-button class="desktop-controls history-button" size="small" :icon="Clock" @click="$emit('history',row)">历史</el-button>
  <el-dropdown class="compact-controls" trigger="click" @command="op=>op==='history'?$emit('history',row):$emit('command',row,op)">
   <el-button size="small">操作<el-icon class="el-icon--right"><ArrowDown/></el-icon></el-button>
   <template #dropdown><el-dropdown-menu>
    <template v-if="canControl"><el-dropdown-item v-for="[op,label,Icon] in controls" :key="op" :command="op" :icon="Icon" :disabled="blocked(op)">{{label}}</el-dropdown-item></template>
    <el-dropdown-item command="history" :divided="canControl" :icon="Clock">状态历史</el-dropdown-item>
   </el-dropdown-menu></template>
  </el-dropdown>
 </div>
</template>