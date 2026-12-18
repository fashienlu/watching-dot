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
const services=[
 {id:'obs-camera',name:'监控',status:'healthy',label:'正常',detail:'正在录制',parentId:null},
 {id:'relay',name:'摄像头推流',status:'offline',label:'未运行',detail:'没有输入',parentId:'obs-camera'},
 {id:'obs-desktop',name:'录屏',status:'healthy',label:'正常',detail:'正在录制',parentId:null},
 {id:'obs-notifier',name:'OBSNotifier',status:'healthy',label:'已连接',detail:'跟随录屏',parentId:'obs-desktop'}];
globalThis.fetch=async url=>{
 paths.push(String(url));const target=new URL(url,window.location);
 const data=target.pathname.startsWith('/api/windows/')||target.pathname.endsWith('/window')?{ok:true,states:{'obs-desktop':'hidden','obs-camera':'hidden'}}:target.pathname==='/api/status'?{at:Date.now(),services,controls:['obs-camera','relay','obs-desktop'],operation:null,resources:{status:'ready',at:Date.now(),services:{'obs-camera':{cpu:6.4,memMiB:640,gpu:15.7},relay:{cpu:0.2,memMiB:33,gpu:null}}}}:{total:1,records:[{at:Date.now(),id:target.searchParams.get('id')||'obs-camera',status:'action_stop',label:'已停止'}]};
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
 const svc=Array.from(document.querySelectorAll('button.service-link')).find(x=>x.textContent.includes('摄像头推流'));assert.ok(svc);
 assert.ok([...document.querySelectorAll('.service-resources')].some(x=>x.textContent.includes('6.4%')&&x.textContent.includes('640 MiB')&&x.textContent.includes('15.7%')));
 const switches=[...document.querySelectorAll('[role="switch"]')];assert.equal(switches.length,2);
 const cameraSwitch=switches.find(x=>String(x.getAttribute('aria-label')).includes('监控'));assert.ok(cameraSwitch);
 cameraSwitch.click();await settle();assert.ok(paths.some(u=>u.endsWith('/api/services/obs-camera/window')));
 assert.ok(svc.closest('.service-dependents').closest('.service-unit').getAttribute('aria-label')==='监控');
 assert.ok(document.querySelector('[aria-label="录制与监控"]'));
 assert.ok(svc.parentElement.querySelector('svg'));assert.ok(!svc.parentElement.textContent.includes('LIVE'));
 svc.click();await settle();assert.ok(paths.some(u=>u.includes('/api/history?')&&u.includes('id=relay')));assert.ok(document.body.textContent.includes('摄像头推流 · 状态历史'));
 const advanced=Array.from(document.querySelectorAll('button')).find(x=>x.textContent.includes('在全局历史筛选'));assert.ok(advanced);advanced.click();await settle();assert.ok(document.body.textContent.includes('全局记录'));for(const value of ['服务','开始日期','结束日期','状态类型'])assert.ok(document.body.textContent.includes(value));assert.ok(document.body.textContent.includes('已停止'));
 console.log((narrow?'Narrow workspace':'Desktop workspace')+' rendered: vector icons, child service history, global filters');
}
assert.deepEqual(err,[]);
window.close();process.exit(0);
