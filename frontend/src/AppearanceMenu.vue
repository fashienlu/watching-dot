<script setup>
import {ref,computed,watch,onMounted,onBeforeUnmount} from 'vue';
import {Sunny,Moon,Monitor} from '@element-plus/icons-vue';
const key='watching-dot-theme';
const media=matchMedia('(prefers-color-scheme: dark)');
const read=()=>{try{return window.localStorage.getItem(key)}catch{return null}};
const modes=[{id:'system',name:'跟随系统',Icon:Monitor},{id:'light',name:'浅色',Icon:Sunny},{id:'dark',name:'深色',Icon:Moon}];
const valid=id=>modes.some(x=>x.id===id)?id:'system';
const choice=ref(valid(read())), systemDark=ref(media.matches);
const mode=computed(()=>modes.find(x=>x.id===choice.value));
const changeSystem=e=>{systemDark.value=e.matches};
const changeStorage=e=>{if(e.key===key)choice.value=valid(e.newValue)};
function choose(id){choice.value=valid(id);try{window.localStorage.setItem(key,choice.value)}catch{}}
watch([choice,systemDark],()=>{
 const dark=choice.value==='dark'||(choice.value==='system'&&systemDark.value);
 const root=document.documentElement;root.classList.toggle('dark',dark);root.dataset.theme=dark?'dark':'light';
},{immediate:true});
onMounted(()=>{media.addEventListener('change',changeSystem);window.addEventListener('storage',changeStorage);});
onBeforeUnmount(()=>{media.removeEventListener('change',changeSystem);window.removeEventListener('storage',changeStorage);});
</script>
<template>
 <el-dropdown trigger="click" placement="bottom-end" @command="choose">
  <el-button class="appearance-trigger" :icon="mode.Icon" :aria-label="'外观：'+mode.name" title="切换外观">{{mode.name}}</el-button>
  <template #dropdown><el-dropdown-menu>
   <el-dropdown-item v-for="m in modes" :key="m.id" :command="m.id" :icon="m.Icon">{{m.name}}<span v-if="m.id===choice" class="appearance-current">· 当前</span></el-dropdown-item>
  </el-dropdown-menu></template>
 </el-dropdown>
</template>