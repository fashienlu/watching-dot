import assert from 'node:assert/strict';
import {Window} from 'happy-dom';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
process.on('uncaughtException', e=>{process.stderr.write(e.name+': '+e.message+'\n'+String(e.stack).split('\n').slice(1,4).join('\n')+'\n');process.exit(1);});
const window=new Window({url:'https://127.0.0.1:18446/#resources',width:1300,height:860});
const {document}=window;
document.documentElement.dataset.view='dashboard';
document.head.innerHTML='<meta name="console-form" content="fixture-token">';
document.body.innerHTML='<div id="app"></div>';
// Simulate the Vite CSS chunk load; the DOM fixture has no HTTPS asset server.
const appendHead=document.head.appendChild.bind(document.head);
document.head.appendChild=node=>{const linked=appendHead(node);if(node.tagName==='LINK'&&node.rel==='stylesheet')queueMicrotask(()=>node.dispatchEvent(new window.Event('load')));return linked;};
for(const k of ['window','document','navigator','location','history','Element','HTMLElement','HTMLInputElement','HTMLCanvasElement','HTMLTextAreaElement','HTMLSelectElement','HTMLButtonElement','SVGElement','Document','ShadowRoot','CSS','DOMRect','DOMParser','MutationObserver','Node','ResizeObserver','CustomEvent','Event','MouseEvent','getComputedStyle','requestAnimationFrame','cancelAnimationFrame','matchMedia']){
 const v={window,document}[k]??window[k];if(v!==undefined)Object.defineProperty(globalThis,k,{configurable:true,writable:true,value:typeof v==='function'&&['matchMedia','getComputedStyle','requestAnimationFrame','cancelAnimationFrame'].includes(k)?v.bind(window):v});
}
Object.defineProperty(window.HTMLElement.prototype,'clientWidth',{configurable:true,get(){return this.classList.contains('resource-chart')?720:300;}});
Object.defineProperty(window.HTMLElement.prototype,'clientHeight',{configurable:true,get(){return this.classList.contains('resource-chart')?340:24;}});
window.HTMLCanvasElement.prototype.getContext=()=>({font:'',measureText:s=>({width:String(s).length*7})});
const calls=[],at=Date.now(),labels={'obs-desktop:main':'录屏 · OBS','obs-camera:main':'监控 · OBS','obs-desktop:mux1':'录屏 · 写盘','receiver:main':'折叠屏接收端','relay:main':'峰值设备'};
let poll=null,stage=0;const nativeInterval=globalThis.setInterval;
globalThis.setInterval=(fn,delay,...args)=>{if(delay===10000)poll=fn;return nativeInterval(fn,delay,...args);};
globalThis.fetch=async url=>{
 const q=new URL(url,window.location);calls.push(q);
 const metric=q.searchParams.get('metric');
 const initial=[1,2,3,4,5].map(i=>({t:at-(5-i)*10000,v:metric==='gpu'?
  {'obs-desktop:main':.2,'obs-camera:main':1.1,'receiver:main':.1}:
  {'obs-desktop:main':.2,'obs-camera:main':i+2,...(i<4?{'obs-desktop:mux1':0.1*i}:{}),...(i<3?{'receiver:main':.2}:{}),'relay:main':i===3?3.1:.1}
 }));
 const points=q.searchParams.has('after')&&stage===1?[{t:at+10000,v:{'obs-desktop:main':.2,'obs-camera:main':4,'obs-desktop:mux1':.2,'receiver:main':3.2,'relay:main':.1}}]:q.searchParams.has('after')&&stage===2?[{t:at+20000,v:{'obs-desktop:main':.2,'obs-camera:main':4,'obs-desktop:mux1':.2,'receiver:main':.1}}]:initial;
 const rangeStart=stage===2&&q.searchParams.has('after')?at+15000:at-900000;
 return {ok:true,status:200,json:()=>Promise.resolve(q.pathname==='/api/status'?{at,services:[],operation:null,controls:[]}:{labels,points,metric,start:rangeStart})};
};
const code=/\/console-ui\/assets\/(index-[A-Za-z0-9_-]+\.js)/.exec(readFileSync(resolve(process.env.BIG_UI_DIST||'dist','index.html'),'utf8'))[1];
await import(pathToFileURL(resolve(process.env.BIG_UI_DIST||'dist','assets',code)).href);
await new Promise(r=>setTimeout(r,650));
assert.ok(document.body.textContent.includes('进程资源曲线'));
assert.ok(calls.some(q=>q.pathname==='/api/resources/history'&&q.searchParams.get('metric')==='cpu'));
const svg=()=>document.querySelector('.resource-chart svg');
const members=()=>[...document.querySelectorAll('.other-members li')].map(x=>x.textContent);
const inLegend=label=>[...svg().querySelectorAll('text')].some(x=>x.textContent===label);
const settle=(ms=300)=>new Promise(r=>setTimeout(r,ms));
assert.ok(svg());
let inks=new Set([...svg().querySelectorAll('path')].map(x=>x.getAttribute('stroke')));
assert.ok(inks.size>3);
assert.ok(inLegend('录屏 · OBS'),'main stream remains despite low mean');
assert.ok(inLegend('监控 · OBS'));
assert.ok(inLegend('峰值设备'),'spike must keep its own line');
assert.ok(inLegend('其他'));
assert.ok(!inLegend('录屏 · 写盘'));
assert.deepEqual(members().sort(),['录屏 · 写盘','折叠屏接收端'].sort());
assert.ok(document.body.textContent.includes('峰值低于 3%'));
const cpuPick=label=>[...document.querySelectorAll('.chart-tools label')].find(x=>x.textContent.trim()===label)?.querySelector('input');
assert.equal(cpuPick('3%')?.checked,true);
cpuPick('5%').click();await settle();
assert.ok(document.body.textContent.includes('峰值低于 5%'));
assert.ok(!inLegend('峰值设备'),'the 3.1% spike is now below the selected cutoff');
assert.ok(members().includes('峰值设备'));
cpuPick('3%').click();await settle();
assert.ok(inLegend('峰值设备'),'3.1% spike is independent again at 3%');
assert.ok(poll);
stage=1;poll();await settle();
assert.ok(inLegend('折叠屏接收端'),'promote after an incremental spike');
assert.deepEqual(members(),['录屏 · 写盘']);
stage=2;poll();await settle();
assert.ok(inLegend('折叠屏接收端'),'remain independent after spike rolls out of the chosen window');
const gpu=[...document.querySelectorAll('.chart-tools label')].find(x=>x.textContent.trim()==='GPU');
assert.ok(gpu?.querySelector('input'));
gpu.querySelector('input').click();
await settle(600);
assert.ok(calls.some(q=>q.searchParams.get('metric')==='gpu'));
assert.ok(inLegend('折叠屏接收端'),'all measured GPU sources independent');
assert.ok(!inLegend('其他')&&!members().length);
console.log('Chart grouped low lines, preserved spikes, promoted and retained an incremental spike, and left GPU ungrouped');
window.close();process.exit(0);
