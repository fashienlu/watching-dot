process.on('uncaughtException', e=>{process.stderr.write(e.name+': '+e.message+'\n'+String(e.stack).split('\n').slice(1,4).join('\n')+'\n');process.exit(1);});
import assert from 'node:assert/strict';
import {Window} from 'happy-dom';
import {readFileSync,readdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const mode=process.argv[2]||'dashboard';
const narrow=process.argv[3]==='narrow';
const window=new Window({url:'https://127.0.0.1:18446/',width:narrow?390:1400,height:850});
const document=window.document;
document.documentElement.dataset.view=mode;
document.head.innerHTML='<meta name="console-form" content="fixture-token">';
document.body.innerHTML='<div id="app"></div>';
for(const key of ['window','document','navigator','location','history','Element','HTMLElement','HTMLInputElement','HTMLTextAreaElement','HTMLSelectElement','HTMLButtonElement','SVGElement','Document','ShadowRoot','CSS','DOMRect','DOMParser','Node','MutationObserver','ResizeObserver','CustomEvent','Event','MouseEvent','getComputedStyle','requestAnimationFrame','cancelAnimationFrame','matchMedia']) {
 const value={window,document}[key]??window[key];
 if(value!==undefined)Object.defineProperty(globalThis,key,{configurable:true,writable:true,value:typeof value==='function'&&['matchMedia','getComputedStyle','requestAnimationFrame','cancelAnimationFrame'].includes(key)?value.bind(window):value});
}
if(narrow){globalThis.matchMedia=(s)=>({matches:s.includes('max-width'),addEventListener(){},removeEventListener(){}});}
const paths=[];
const services=[{id:'receiver',name:'折叠屏助手接收端',status:'healthy',label:'正常',detail:'接收'},
 {id:'obs-camera',name:'监控',status:'healthy',label:'正常',detail:'正在录制',parentId:null},
 {id:'relay',name:'摄像头推流',status:'offline',label:'未运行',detail:'没有输入',parentId:'obs-camera'},
 {id:'obs-desktop',name:'录屏',status:'healthy',label:'正常',detail:'正在录制',parentId:null},
 {id:'obs-notifier',name:'OBSNotifier',status:'healthy',label:'已连接',detail:'跟随录屏',parentId:'obs-desktop'}];
globalThis.fetch=async url=>{
 paths.push(String(url));const target=new URL(url,window.location);
 const data=target.pathname.endsWith('/notices')?{available:true,records:[{at:Date.now(),id:'fixture',app:'Fixture',title:'示例接收消息',body:'用于测试的通知正文'}],hasMore:false,total:1}:target.pathname.endsWith('/directory')?{ok:true,path:'D:\\OBS_Replay\\Managed\\Desktop'}:target.pathname.startsWith('/api/windows/')||target.pathname.endsWith('/window')?{ok:true,states:{'obs-desktop':'hidden','obs-camera':'hidden'}}:target.pathname==='/api/status'?{at:Date.now(),services,controls:['obs-camera','relay','obs-desktop'],operation:null,resources:{status:'ready',at:Date.now(),services:{'obs-camera':{cpu:6.4,memMiB:640,gpu:15.7},relay:{cpu:0.2,memMiB:33,gpu:null}}}}:{total:1,records:[{at:Date.now(),id:target.searchParams.get('id')||'obs-camera',status:'action_stop',label:'已停止'}]};
 return {ok:true,status:200,json:()=>Promise.resolve(data)};
};
const code=/\/console-ui\/assets\/(index-[A-Za-z0-9_-]+\.js)/.exec(readFileSync(resolve(process.env.BIG_UI_DIST||'dist','index.html'),'utf8'))[1];
assert.ok(code);
const err=[];const backup=console.error;console.error=(...x)=>{err.push(x.join(' '));backup(...x);};
await import(pathToFileURL(resolve(process.env.BIG_UI_DIST||'dist','assets',code)).href);
const settle=()=>new Promise(r=>setTimeout(r,220));await settle();
if(mode==='login'){
 const form=document.querySelector('form[action="/login"]');assert.ok(form);assert.equal(form.querySelector('input[name=username]').value,'LOCAL_USER');assert.equal(form.querySelector('input[name=password]').type,'password');assert.equal(form.querySelector('input[name=form_token]').value,'fixture-token');assert.ok(form.querySelector('button[type=submit]'));assert.ok(document.querySelector('.auth-symbol svg'));
 console.log('Element Plus login rendered: native form, field names, token and SVG');
}else{
 const button=label=>[...document.querySelectorAll('button')].find(x=>x.textContent.trim()===label);
 const notify=button('收到的通知');assert.ok(notify);notify.click();await settle();await settle();
 assert.ok(paths.some(u=>u.includes('/receiver/notices?')));assert.ok(document.body.textContent.includes('用于测试的通知正文'));
 const rec=button('录像目录');assert.ok(rec);rec.click();await settle();await settle();
 assert.ok(paths.some(u=>u.endsWith('/directory')));assert.ok(document.body.textContent.includes('已在 Big 上打开资源管理器'));
 assert.ok([...document.querySelectorAll('a')].some(x=>x.href.includes('/api/services/relay/player')));
 console.log((narrow?'Mobile':'Desktop')+' service actions rendered and opened notice/folder content');
}
assert.deepEqual(err,[]);
window.close();process.exit(0);
