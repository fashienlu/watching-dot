
<script setup>
import {computed,ref,shallowRef,onMounted,onBeforeUnmount,defineAsyncComponent} from 'vue';
import zhCn from 'element-plus/es/locale/lang/zh-cn';
import {ArrowUp,Bell,CircleCheck,Clock,Connection,FolderOpened,Grid,Link,Lock,Monitor,RefreshRight,Search,Iphone,SwitchButton,User,VideoCamera,Warning} from '@element-plus/icons-vue';
import ServiceUnit from './ServiceUnit.vue';
import AppearanceMenu from './AppearanceMenu.vue';
const ServiceDetailDrawer=defineAsyncComponent(()=>import('./ServiceDetailDrawer.vue'));
const ResourcesChart=defineAsyncComponent(()=>import('./ResourcesChart.vue'));
const FlipTools=defineAsyncComponent(()=>import('./FlipTools.vue'));
const TvTools=defineAsyncComponent(()=>import('./TvTools.vue'));
const token=document.querySelector('meta[name=console-form]')?.content||'';
const login=document.documentElement.dataset.view==='login';
const devicePage=location.pathname==='/zte-tools';
const nav=ref(devicePage?'zte':['#history','#resources','#flip','#tv','#zte'].includes(location.hash)?location.hash.slice(1):'overview');
const username=ref('LOCAL_USER'),password=ref('');
const rows=shallowRef([]),controls=shallowRef([]),operation=shallowRef(null), resources=shallowRef(null);
const time=ref(null),stamp=ref(Date.now()),fetching=ref(false),sending=ref(false),error=ref(''),actionError=ref('');
const query=ref(''),scope=ref('all');
const pages={zte:{title:'中兴手机',desc:'查看和操作手机主屏、运行 ADB 诊断、双向传输文件。'},tv:{title:'雷鸟电视',desc:'使用局域网 ADB 诊断、访问共享文件或临时控制电视主屏。'},flip:{title:'MIX Flip 2',desc:'按需访问文件、使用 ADB 工具或开启手机画面。'},overview:{title:'服务总览',desc:'查看服务是否在线，管理录屏、监控和数据接收。'},resources:{title:'资源趋势',desc:'比较每个进程的 CPU、内存与 GPU 视频引擎占用。'},history:{title:'状态历史',desc:'查询过去 90 天的服务状态和操作记录。'}};
const groupInfo=[{key:'capture',name:'录制与监控',note:'屏幕录制、摄像头监控和各自的关联服务',icon:VideoCamera},{key:'storage',name:'文件共享',note:'通过 WebDAV 访问 Big 的磁盘',icon:FolderOpened},{key:'connections',name:'接收与集成',note:'设备接收端和其他服务',icon:Connection}];
const serviceDetailOpen=ref(false), serviceDetail=shallowRef(null);
function openDetail(kind,row){serviceDetail.value={kind,row};serviceDetailOpen.value=true;}
const drawer=ref(false),selected=shallowRef(null),mobile=ref(matchMedia('(max-width: 1020px)').matches);
const globalRows=shallowRef([]),globalTotal=ref(0),globalPage=ref(1),serviceId=ref(''),kind=ref(''),from=ref(''),to=ref(''),globalError=ref(''),historyBusy=ref(false);
const oneRows=shallowRef([]),oneTotal=ref(0),onePage=ref(1),oneError=ref(''),oneBusy=ref(false);
let globalSeq=0, oneSeq=0, interval, disposed=false;
const canReturn=ref(false);
const checkScroll=()=>{canReturn.value=window.scrollY>430;};
function returnTop(){window.scrollTo({top:0,behavior:matchMedia('(prefers-reduced-motion: reduce)').matches?'auto':'smooth'});}
const obsWindowIds=['obs-camera','obs-desktop'];
const windows=shallowRef({'obs-camera':'unknown','obs-desktop':'unknown'}), windowBusy=ref(false), windowHint=ref('');
const mq=matchMedia('(max-width: 1020px)'), onResize=()=>mobile.value=mq.matches;
const types=[['healthy','正常'],['offline','未运行'],['degraded','功能未就绪'],['waiting_login','等待登录'],['unknown','检查失败'],['stopped','已手动停止'],['action_start','已启动'],['action_stop','已停止'],['action_restart','已重启'],['action_error','操作未确认']];
const tag=s=>s==='healthy'||['action_start','action_restart'].includes(s)?'success':s==='offline'||s==='action_error'?'danger':s==='degraded'||s==='unknown'?'warning':'info';
const issue=s=>!['healthy','stopped'].includes(s.status);
// Presentation only. Preserve the original IDs for actions, resource readings and history.
const overviewRows=computed(()=>{
 const endpoints=rows.value.filter(r=>r.id==='webdav-c'||r.id==='webdav-d')
 if(!endpoints.length)return rows.value
 const up=endpoints.filter(r=>r.status==='healthy').length
 const missing=endpoints.length!==2
 const status=missing?'unknown':up===2?'healthy':endpoints.every(r=>r.status==='stopped')?'stopped':up?'degraded':'offline'
 const label=missing?'状态不全':up===2?'正常':status==='stopped'?'已停止':up?'部分运行':'需关注'
 const dav={id:'webdav-group',name:'WebDAV 网盘',status,label,drives:endpoints.slice().sort((x,y)=>x.id.localeCompare(y.id)),detail:endpoints.map(d=>d.name+' '+d.detail+' '+(d.id==='webdav-c'?'C盘 C:\\ 18443':'D盘 D:\\ 18444')).join(' ')}
 return [...rows.value.filter(r=>!endpoints.includes(r)).map(r=>endpoints.some(d=>d.id===r.parentId)?{...r,parentId:dav.id}:r),dav]
})
const stats=computed(()=>[{label:'全部服务',value:overviewRows.value.length,Icon:Grid,tone:'blue'},{label:'运行正常',value:overviewRows.value.filter(x=>x.status==='healthy').length,Icon:CircleCheck,tone:'green'},{label:'需关注',value:overviewRows.value.filter(issue).length,Icon:Warning,tone:'orange'}]);
const byId=computed(()=>new Map(rows.value.map(s=>[s.id,s])));
const tree=computed(()=>{
 const nativeCamera=overviewRows.value.some(r=>r.id==='obs-camera'&&r.mode==='zte-native');
 const nodes=new Map(overviewRows.value.filter(r=>!(nativeCamera&&r.id==='relay'&&r.parentId==='obs-camera')).map(r=>[r.id,{...r,children:[]}]));
 const roots=[];
 for(const s of nodes.values()){const parent=nodes.get(s.parentId);if(parent)parent.children.push(s);else roots.push(s);}
 const q=query.value.trim().toLocaleLowerCase();
 const trim=n=>{
  const child=n.children.map(trim).filter(Boolean);
  const matches=(!q||n.name.toLocaleLowerCase().includes(q)||(n.detail||'').toLocaleLowerCase().includes(q))&&(scope.value==='all'||(scope.value==='healthy'?n.status==='healthy':issue(n)));
  if(matches&&scope.value==='all')return n;
  return matches||child.length?{...n,children:child}:null;
 };
 return roots.map(trim).filter(Boolean);
});
const groupKey=row=>row.id.startsWith('obs-')?'capture':row.id.startsWith('webdav-')?'storage':'connections';
const groups=computed(()=>groupInfo.map(g=>({...g,items:tree.value.filter(row=>groupKey(row)===g.key)})).filter(g=>g.items.length));
const fmt=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
const dateText=ms=>ms?fmt.format(ms):'—';
const stale=computed(()=>time.value&&stamp.value-time.value>20000);
const resourceLive=computed(()=>resources.value?.status==="ready"&&resources.value.at&&stamp.value-resources.value.at<24000);
const resourceLabel=computed(()=>resourceLive.value?"资源采样 "+dateText(resources.value.at).slice(-8):resources.value?.at?"资源采样已过期":time.value?"暂无资源采样":"等待读取资源");
const blocked=computed(()=>sending.value||operation.value?.state==='working');
import {plan,execute,live} from './queue.js'
const jobs=ref([]),running=ref(false),batchMode=ref(''),proposal=ref([]),batchBox=ref(null)
const phases=computed(()=>Object.fromEntries([...jobs.value.filter(live).map(j=>[j.id,j.state]),...(operation.value?.state==='working'?[[operation.value.id,'处理中']]:[])]))
const snapshot=s=>({...s,scope:s.controls.filter(id=>['webdav-c','webdav-d'].includes(id)&&s.services.some(r=>r.id===id)),scopeKnown:true})
const local=()=>snapshot({controls:controls.value,services:rows.value})
function act(row,op){
 if(stale.value||phases.value[row.id])return
 enqueue(plan(local(),op,jobs.value,row.id))
}
function prepare(op){
 batchMode.value=op
 proposal.value=plan(local(),op,jobs.value)
 batchBox.value.showModal()
}
async function enqueue(list){
 if(!list.length)return
 if(!running.value)jobs.value=[]
 jobs.value.push(...list)
 if(running.value)return
 running.value=true
 try{
  await execute(jobs.value,{
   status:async()=>snapshot(await request('/api/status')),
   post:j=>request('/api/services/'+encodeURIComponent(j.id)+'/action',{method:'POST',body:new URLSearchParams({action:j.op,form_token:token})}),
   wait:()=>new Promise(r=>setTimeout(r,1100)),closed:()=>disposed
  })
 }finally{running.value=false;refresh()}
}

const operationLabel=computed(()=>operation.value?(byId.value.get(operation.value.id)?.name||'服务')+'：'+operation.value.message:'');
async function request(url,opts){
 const r=await fetch(url,{cache:'no-store',...opts});
 if(r.status===401){location.assign('/');throw Error('登录已过期');}
 if(!r.ok)throw Error(r.status>=500?'控制台暂不可用':(await r.text()).slice(0,160));
 return r.json();
}
async function refresh(){
 stamp.value=Date.now();if(fetching.value||login||disposed)return;
 fetching.value=true;
 try{
  const r=await request('/api/status');if(r.error)throw Error(r.error);
  if(r.at){time.value=r.at;rows.value=r.services;controls.value=r.controls??[];}operation.value=r.operation;resources.value=r.resources;
  error.value='';
 }catch(e){error.value=e.message||'读取状态失败';}finally{fetching.value=false;}
}
async function syncWindows(row=null,visible=false){
 if(windowBusy.value||!obsWindowIds.some(id=>byId.value.has(id)))return;
 windowBusy.value=true; if(row)windowHint.value='';
 try{
  const response=await request(row?'/api/services/'+row.id+'/window':'/api/windows/query',{method:'POST',body:new URLSearchParams({window:row?(visible?'show':'hide'):'query',form_token:token})});
  windows.value={...windows.value,...response.states};
  if(row&&!response.ok)windowHint.value='Windows 未确认窗口状态，请刷新后再试。';
 }catch(e){if(row)windowHint.value=e.message;else windows.value={'obs-desktop':'missing','obs-camera':'missing'};}
 finally{windowBusy.value=false;}
}
async function refreshPage(){await refresh();await syncWindows();}
const destinations=[['overview','服务总览',Grid],['resources','资源曲线',Connection],['history','状态历史',Clock],['flip','Flip 2',Iphone],['tv','雷鸟电视',Monitor],['zte','中兴手机',Iphone]]
const primaryNav=[...destinations.slice(0,3),['devices','设备',Iphone]]
const deviceActive=computed(()=>destinations.slice(3).some(([k])=>k===nav.value))
const compactQuery=matchMedia('(max-width: 759px), (max-height: 550px)')
const compact=ref(compactQuery.matches),picker=ref(null)
function restoreNav(){const bar=document.querySelector('mdui-navigation-bar');if(bar)bar.value=deviceActive.value?'devices':nav.value}
function goTab(key){if(key==='devices'){picker.value.showModal();return}selectNav(key)}
function adapt(){compact.value=compactQuery.matches;picker.value?.close()}
onMounted(()=>compactQuery.addEventListener('change',adapt))
onBeforeUnmount(()=>compactQuery.removeEventListener('change',adapt))

function selectNav(v){
 if(v==='logout')return;
 if(devicePage&&v!=='zte'){location.assign('/'+(v==='overview'?'':'#'+v));return;}
 nav.value=v;window.scrollTo(0,0);if(location.hash!=='#'+v)history.replaceState(null,'','#'+v);
 if(v==='history'){refresh();loadGlobal(false);}else if(v==='overview')refreshPage();
}
async function loadGlobal(reset=true){
 if(reset)globalPage.value=1;
 const sequence=++globalSeq;historyBusy.value=true;globalError.value='';
 try{
  const parms=new URLSearchParams({paged:'1',page:String(globalPage.value),size:'20'});
  if(serviceId.value)parms.set('id',serviceId.value);
  if(kind.value)parms.set('kind',kind.value);
  const start=from.value?Date.parse(from.value+'T00:00:00+08:00'):null, end=to.value?Date.parse(to.value+'T00:00:00+08:00')+86400000-1:null;
  if(start!==null&&end!==null&&start>end)throw Error('开始日期不能晚于结束日期。');
  if(Number.isFinite(start))parms.set('from',String(start));
  if(Number.isFinite(end))parms.set('to',String(end));
  const h=await request('/api/history?'+parms);if(sequence!==globalSeq)return;
  globalRows.value=h.records;globalTotal.value=h.total;
 }catch(e){if(sequence===globalSeq)globalError.value=e.message||'读取历史失败';}
 finally{if(sequence===globalSeq)historyBusy.value=false;}
}
function clearGlobal(){serviceId.value='';kind.value='';from.value='';to.value='';return loadGlobal();}
async function loadOne(){
 if(!selected.value)return;const sequence=++oneSeq;oneBusy.value=true;oneError.value='';
 try{const h=await request('/api/history?'+new URLSearchParams({paged:'1',id:selected.value.id,page:String(onePage.value),size:'15'}));if(sequence!==oneSeq)return;oneRows.value=h.records;oneTotal.value=h.total;}
 catch(e){if(sequence===oneSeq)oneError.value=e.message;}
 finally{if(sequence===oneSeq)oneBusy.value=false;}
}
function open(row){selected.value=row;onePage.value=1;oneRows.value=[];oneTotal.value=0;drawer.value=true;loadOne();}
function goGlobal(){serviceId.value=selected.value.id;kind.value='';from.value='';to.value='';globalPage.value=1;drawer.value=false;selectNav('history');}
onMounted(()=>{if(!login){window.addEventListener('scroll',checkScroll,{passive:true});checkScroll();mq.addEventListener('change',onResize);if(!['flip','tv','zte'].includes(nav.value))refresh().then(()=>{if(nav.value==='history')loadGlobal();else if(nav.value==='overview')syncWindows();});interval=setInterval(()=>{if(!document.hidden&&!['flip','tv','zte'].includes(nav.value))refresh();},5000);}});
onBeforeUnmount(()=>{disposed=true;clearInterval(interval);window.removeEventListener('scroll',checkScroll);mq.removeEventListener('change',onResize);});
</script>

<template>
 <el-config-provider :locale="zhCn">
  <div v-if="login" class="auth-shell">
   <el-card shadow="never" class="auth-card">
    <div class="auth-brand"><div class="auth-symbol"><el-icon :size="25"><Monitor/></el-icon></div><AppearanceMenu/></div>
    <p class="eyebrow">WATCHING DOT · BIG</p><h1>登录控制台</h1>
    <el-form action="/login" method="post" label-position="top">
     <input name="form_token" type="hidden" :value="token">
     <el-form-item label="账号"><el-input v-model="username" name="username" :prefix-icon="User" autocomplete="username" required/></el-form-item>
     <el-form-item label="密码"><el-input v-model="password" name="password" :prefix-icon="Lock" type="password" autocomplete="current-password" required maxlength="128"/></el-form-item>
     <el-button type="primary" native-type="submit" size="large" class="auth-submit">登录</el-button>
    </el-form>
    <p class="auth-foot">仅限 Big、局域网和私网访问</p>
   </el-card>
  </div>
  <el-container v-else class="shell material" :class="{compact}">
   <mdui-navigation-rail v-if="!compact" class="nav" :value="nav" alignment="start" @change="selectNav($event.target.value)" aria-label="工作区">
    <span slot="top" class="emblem" aria-hidden="true"><span class="orbit"></span></span>
    <mdui-navigation-rail-item role="button" tabindex="0" @keydown.enter.prevent.stop="!$event.repeat && $event.currentTarget.click()" @keydown.space.prevent.stop="!$event.repeat && $event.currentTarget.click()" v-for="[key,label,Icon] in destinations" :key="key" :value="key" :aria-current="key===nav?'page':undefined">
     <el-icon slot="icon" :size="23"><component :is="Icon"/></el-icon>{{label}}
    </mdui-navigation-rail-item>
   </mdui-navigation-rail>
   <mdui-navigation-bar v-else ref="bar" class="nav" label-visibility="labeled" :value="deviceActive?'devices':nav" aria-label="工作区">
    <mdui-navigation-bar-item role="button" tabindex="0" @keydown.enter.prevent.stop="!$event.repeat && $event.currentTarget.click()" @keydown.space.prevent.stop="!$event.repeat && $event.currentTarget.click()" v-for="[key,label,Icon] in primaryNav" :key="key" :value="key" :aria-current="key===(deviceActive?'devices':nav)?'page':undefined" @click="goTab(key)">
     <el-icon slot="icon" :size="22"><component :is="Icon"/></el-icon>{{label}}
    </mdui-navigation-bar-item>
   </mdui-navigation-bar>
   <dialog class="batch-box device-sheet" ref="picker" aria-label="选择设备" @close="restoreNav">
    <h2>选择设备</h2>
    <mdui-button v-for="[key,label,Icon] in destinations.slice(3)" :key="key" :variant="nav===key?'tonal':'text'" @click="selectNav(key);picker.close()"><el-icon slot="icon"><component :is="Icon"/></el-icon>{{pages[key].title}}</mdui-button>
    <mdui-button variant="outlined" @click="picker.close()">取消</mdui-button>
   </dialog>
   <el-main class="workspace">
    <div class="workspace-inner">
    <mdui-top-app-bar variant="small" class="m3bar">
     <mdui-top-app-bar-title><h1><span class="product">Watching Dot</span>{{pages[nav].title}}</h1></mdui-top-app-bar-title>
     <div class="page-tools">
      <mdui-button-icon v-if="['overview','history'].includes(nav)" aria-label="刷新" title="刷新" :loading="nav==='overview'?fetching:historyBusy" @click="nav==='overview'?refreshPage():loadGlobal(false)"><el-icon :size="22"><RefreshRight/></el-icon></mdui-button-icon>
      <AppearanceMenu/>
      <form action="/logout" method="post"><input name="form_token" type="hidden" :value="token"><button class="exit" type="submit" aria-label="退出登录" title="退出登录"><el-icon :size="20"><SwitchButton/></el-icon></button></form>
     </div>
    </mdui-top-app-bar>
    <p v-if="nav!=='overview'" class="sub intro">{{pages[nav].desc}}</p>


    <template v-if="nav==='overview'">

     <el-alert v-if="error||stale" :title="error||'状态超过 20 秒未更新，下方显示的是上次结果。'" type="warning" show-icon :closable="false"/>
     <el-alert v-if="windowHint" :title="windowHint" type="warning" show-icon :closable="true" @close="windowHint=''"/>
          <dialog ref="batchBox" aria-labelledby="batchTitle" class="batch-box">
       <h2 id="batchTitle">{{batchMode==='start'?'开启':'重启'}}全部可控常驻服务</h2>
       <p>按依赖顺序逐项执行。刷新页面会取消未发出的操作。</p>
       <ul><li v-for="j of proposal" :key="j.id">{{j.name}}　{{j.why|| (j.op==='start'?'将启动':'将重启')}}</li></ul>
       <el-button autofocus @click="batchBox.close()">取消</el-button>
       <el-button type="primary" :disabled="!proposal.some(live)||!!stale" @click="batchBox.close();enqueue(proposal.filter(j=>!phases[j.id]))">确认{{batchMode==='start'?'开启':'重启'}} {{proposal.filter(live).length}} 项</el-button>
     </dialog>
     <div v-if="jobs.length" role="status" class="queue">
       <div v-for="(j,i) in jobs" :key="i">{{j.name}}　{{j.state}}　{{j.why}}</div>
       <el-button v-if="!running" link @click="jobs=[]">收起结果</el-button>
     </div>
<el-alert v-if="actionError||operationLabel" :title="actionError||operationLabel" :type="actionError||operation?.state==='error'?'error':operation?.state==='done'?'success':'info'" show-icon :closable="false"/>
     <div class="tools-row">
     <mdui-segmented-button-group v-if="time" class="stats" selects="single" :value="scope" @change="scope=$event.target.value||'all';$event.target.value=scope" aria-label="筛选服务">
      <mdui-segmented-button v-for="(s,i) in stats" :key="s.label" :value="['all','healthy','attention'][i]">{{['全部','正常','需关注'][i]}} <b>{{s.value}}</b></mdui-segmented-button>
     </mdui-segmented-button-group>
     <section class="service-filter" aria-label="查找和筛选服务">
      <div><h2>服务清单</h2><p class="sub">{{time ? "检查于 "+dateText(time) : error ? "检查失败" : "正在读取状态"}}　{{resourceLabel}}</p></div>
      <div class="table-tools">      <el-dropdown trigger="click" @command="prepare">
       <el-button aria-label="批量操作" :disabled="!!stale||!controls.length">批量</el-button>
       <template #dropdown><el-dropdown-menu><el-dropdown-item command="start">一键开启全部服务</el-dropdown-item><el-dropdown-item command="restart">一键重启全部服务</el-dropdown-item></el-dropdown-menu></template>
      </el-dropdown>
<el-input v-model="query" :prefix-icon="Search" clearable placeholder="查找服务" aria-label="查找服务"/></div>
     </section></div>
     <section v-for="group in groups" :key="group.key" class="service-section" :aria-label="group.name">
      <header class="section-heading"><el-icon :size="19"><component :is="group.icon"/></el-icon><div><h2>{{group.name}}</h2><p>{{group.note}}</p></div></header>
      <div class="service-grid">
       <ServiceUnit v-for="row in group.items" :key="row.id" :node="row" :controls="controls" :phases="phases" :stale="Boolean(stale)" :resource-live="Boolean(resourceLive)" :resources="resources" :windows="windows" :window-busy="windowBusy" @command="act" @history="open" @window="syncWindows" @detail="openDetail"/>
      </div>
     </section>
     <el-empty v-if="!groups.length" :description="fetching?'正在读取服务状态…':error?'状态读取失败，请刷新':rows.length?'没有匹配的服务':'暂无服务'" :image-size="90"/>
     <p class="resource-note">Argus 每 10 秒采样。CPU 为整机占比，内存为私有内存，GPU 为 OBS 视频引擎占用。</p>
    </template>

    <ResourcesChart v-else-if="nav==='resources'"/>
    <FlipTools v-else-if="nav==='flip'" :token="token"/>
    <TvTools v-else-if="nav==='tv' || nav==='zte'" :key="nav" :device="nav" :token="token"/>
    <template v-else>
     <el-card shadow="never" class="table-card">
      <template #header><div class="card-head"><div><h2>全局记录</h2><p class="sub">时间按北京时间显示</p></div></div></template>
      <el-form label-position="top" class="filters" @submit.prevent="loadGlobal()">
       <el-form-item label="服务"><el-select v-model="serviceId" clearable placeholder="全部服务"><el-option v-for="r in rows" :key="r.id" :label="r.name" :value="r.id"/></el-select></el-form-item>
       <el-form-item label="开始日期"><el-input type="date" v-model="from" aria-label="开始日期"/></el-form-item>
       <el-form-item label="结束日期"><el-input type="date" v-model="to" aria-label="结束日期"/></el-form-item>
       <el-form-item label="状态类型"><el-select v-model="kind" clearable placeholder="全部状态"><el-option v-for="[k,label] in types" :key="k" :label="label" :value="k"/></el-select></el-form-item>
       <div class="filter-actions"><el-button type="primary" native-type="submit" :loading="historyBusy">查询</el-button><el-button @click="clearGlobal">重置</el-button></div>
      </el-form>
      <el-alert v-if="globalError" :title="globalError" type="warning" show-icon :closable="false"/>
      <el-table v-if="!mobile" :data="globalRows" empty-text="没有符合条件的记录">
       <el-table-column label="时间" width="190"><template #default="{row}">{{dateText(row.at)}}</template></el-table-column>
       <el-table-column label="服务" min-width="180"><template #default="{row}">{{byId.get(row.id)?.name||row.id}}</template></el-table-column>
       <el-table-column label="状态" width="165"><template #default="{row}"><el-tag :type="tag(row.status)" round>{{row.label}}</el-tag></template></el-table-column>
      </el-table>
      <ul v-else class="mobile-history"><li v-for="(row,i) in globalRows" :key="row.at+'-'+i"><div><strong>{{byId.get(row.id)?.name||row.id}}</strong><small>{{dateText(row.at)}}</small></div><el-tag :type="tag(row.status)" round>{{row.label}}</el-tag></li><li v-if="!globalRows.length">没有符合条件的记录</li></ul>
      <div class="pagination"><el-pagination v-model:current-page="globalPage" :total="globalTotal" :page-size="20" :pager-count="5" :layout="mobile?'prev, pager, next':'total, prev, pager, next'" @current-change="loadGlobal(false)"/></div>
     </el-card>
    </template>
    </div>
   </el-main>
   <Transition name="return-fab"><el-button v-if="canReturn" class="back-to-top" circle :icon="ArrowUp" aria-label="返回顶部" title="返回顶部" @click="returnTop"/></Transition>
   <ServiceDetailDrawer v-if="serviceDetail" v-model="serviceDetailOpen" :entry="serviceDetail" :mobile="mobile" :token="token"/>
   <el-drawer v-model="drawer" :title="(selected?.name||'服务')+' · 状态历史'" :size="mobile?'100%':'570px'" destroy-on-close>
    <p class="drawer-summary">{{selected?.detail}}</p>
    <div class="drawer-tools"><el-button :icon="RefreshRight" :loading="oneBusy" @click="loadOne">刷新</el-button><el-button type="primary" plain @click="goGlobal">在全局历史筛选</el-button></div>
    <el-alert v-if="oneError" :title="oneError" type="warning" :closable="false" show-icon/>
    <el-timeline v-if="oneRows.length" class="service-timeline"><el-timeline-item v-for="(r,i) in oneRows" :key="r.at+'-'+i" :timestamp="dateText(r.at)" :type="tag(r.status)"><el-tag :type="tag(r.status)" effect="light">{{r.label}}</el-tag></el-timeline-item></el-timeline>
    <el-empty v-else :image-size="76" :description="oneBusy?'正在读取状态历史':'该服务暂无记录'"/>
    <el-pagination v-if="oneTotal>15" v-model:current-page="onePage" :total="oneTotal" :page-size="15" :pager-count="5" layout="prev, pager, next" @current-change="loadOne"/>
   </el-drawer>
  </el-container>
 </el-config-provider>
</template>
