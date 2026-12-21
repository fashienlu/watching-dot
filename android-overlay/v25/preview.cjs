const fs=require("fs"),path=require("path"),esbuild=require("esbuild"),{chromium}=require("playwright-core");
const candidate=path.resolve(process.argv[2]),baseline=path.resolve(process.argv[3]);
const sizes=[[408,971,'light'],[320,660,'dark'],[408,971,'dark']];
const fixture=`
import React from 'react';
import {createRoot} from 'react-dom/client';
import {NativeModules} from 'react-native';
import App from './App';
const bodies=['收到了，我来整理。','周末行程.txt','把这份路线也存下来吧。','第二站可以去海边，下午四点有一班车。','我想在海边看日落。','那就把散步安排在晚饭前。','上午先去博物馆怎么样？','好，留出两小时看展。','我们周六出发吧。'];
NativeModules.WdNativeStatus={readPower:async()=>true,readSyncPermissions:async()=>JSON.stringify({paired:true,listen:false,post:true}),readHistory:async()=>JSON.stringify({status:'ready',rows:Array.from({length:80},(_,i)=>({id:String(90-i),kind:i===1?'attachment':'text',source:i%2||i===0?'Big':'Android',body:bodies[i%bodies.length]}))})};
NativeModules.WdTransfer={pull:async()=>'refreshed'};
createRoot(document.getElementById('root')).render(<App/>);`;
(async()=>{
const browser=await chromium.launch({channel:'msedge',headless:true});
try{
for(const [version,src] of [['before',baseline],['after',candidate]]){
const result=esbuild.buildSync({stdin:{contents:fixture,loader:'tsx',resolveDir:src},write:false,bundle:true,alias:{'react-native':require.resolve('react-native-web'),'react-native-safe-area-context':path.resolve('area.js'),react:path.resolve('node_modules/react'),'react-dom':path.resolve('node_modules/react-dom')},define:{'process.env.NODE_ENV':'"production"','__DEV__':'false'},jsx:'automatic'});
for(const [width,height,colorScheme] of sizes){
const p=await browser.newPage({viewport:{width,height},colorScheme,reducedMotion:width===320?'reduce':'no-preference',deviceScaleFactor:width===408?3:2});
p.on('pageerror',e=>console.log(e.message));
await p.route('**/*',r=>r.abort());
await p.setContent('<html><meta charset=utf-8><style>body{margin:0}#root{height:100vh;display:flex;flex-direction:column}</style><div id="root"></div></html>');
await p.addScriptTag({content:result.outputFiles[0].text});
await p.waitForTimeout(650);
const snap=async(name)=>p.screenshot({path:version+'-'+width+'-'+colorScheme+'-'+name+'.png'});
await snap('chat');if(width===408&&colorScheme==='light'){
 const stats=await p.evaluate(async()=>{
 const list=Array.from(document.querySelectorAll('div')).find(e=>e.scrollHeight>e.clientHeight+500&&['auto','scroll'].includes(getComputedStyle(e).overflowY));
 if(!list)throw Error('No scroll container');
 const frames=[];let last=0;
 const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve));
 for(let i=0;i<300;i++){
   const t=await frame();
   if(i>=30)frames.push(t-last);
   last=t;
   list.scrollTop=20*Math.abs(i%90-45);
 }
 list.scrollTop=0;
 frames.sort((a,b)=>a-b);
 return {n:frames.length,p95:frames[Math.floor(frames.length*.95)],long25:frames.filter(t=>t>25).length,scrollHeight:list.scrollHeight};
 });
 console.log(version,stats);
}

const press=async text=>p.getByText(text,{exact:true}).first().click({timeout:2000});
await press('菜单');await p.waitForTimeout(350);await snap('drawer');await press('关闭');await p.waitForTimeout(300);await press('设置');await p.waitForTimeout(300);await snap('settings');
console.log(version,width,colorScheme,await p.evaluate(()=>document.documentElement.scrollWidth));
await p.close();
}
}
}finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
