import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { createServer } from 'vite'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'

process.env.VITE_WD_TRUSTED_MAGICDNS = 'host.example.ts.net'
const vite = await createServer({
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => vite.close())
const { Overview, ServiceTitle } = await vite.ssrLoadModule('/src/overview.tsx')
const { Button, Segmented } = await vite.ssrLoadModule('/src/shadcn-controls.tsx')
const render = (Component, props) => renderToStaticMarkup(createElement(Component, props))

test('overview retains zero and groups counts in running, error, stopped order', () => {
  const html = render(Overview, { counts: { ok: 4, muted: 2, error: 0, unknown: 1 }, at: 123456 })
  assert.equal(html.match(/<dd[^>]*>\d+<\/dd>/g).map(v=>v.match(/\d+/)[0]).join(','), '4,0,2,1')
  assert.ok(html.includes(new Date(123456).toISOString()))
})
test('unknown services retain a fallback icon and a safely escaped name', () => {
  const html = render(ServiceTitle, { id: 'demo', name: '<demo>' })
  assert.match(html, /<svg/)
  assert.match(html, /&lt;demo&gt;/)
  assert.match(html, /id="wd-service-demo"/)
})
test('blocked actions and pending tabs are actually disabled', () => {
  assert.match(render(Button, { disabled: true, children: 'Stop' }), /<button[^>]* disabled/)
  const html = render(Segmented, { value:'services', disabled:true, options:[
    { label:'Services', value:'services' }, { label:'Tools', value:'devices' },
  ]})
  assert.equal(html.match(/<button[^>]* disabled/g)?.length, 2)
  assert.equal(html.match(/aria-selected="true"/g)?.length, 1)
})
test('public ingress appears first only from confirmed receipt, not stale snapshot',async()=>{
 const {InventoryPanel}=await vite.ssrLoadModule('/src/codex-proxy.tsx')
 const data={supportedModels:['gpt-6-luna'],config:{defaultModel:'gpt-6-luna',effortByModel:{'gpt-6-luna':'low'},runtime:'pool'},publicIngress:{configured:true,url:'https://host.example.ts.net:8443/codex/v1',verifiedAtUnixMs:Date.now(),isRealtime:false}}
 const confirmed=render(InventoryPanel,{status:data,stale:false})
 const pub=confirmed.indexOf('https://host.example.ts.net:8443/codex/v1')
 assert.ok(pub>=0);assert.ok(!confirmed.includes('http://127.0.0.1:18451/v1'));assert.match(confirmed,/gpt-6-luna/);assert.match(confirmed,/默认思考强度/);assert.doesNotMatch(confirmed,/模型强度配置|可配置思考强度/);assert.match(confirmed,/运行模式/)
 const stale=render(InventoryPanel,{status:data,stale:true})
 assert.ok(!stale.includes('https://host.example.ts.net:8443/codex/v1'))
 assert.ok(stale.includes('http://127.0.0.1:18451/v1'))
})

const {AutomationTile,Dotmail,TaskReport}=await vite.ssrLoadModule('/src/dotmail.tsx')
const {InventoryView,watchInventory}=await vite.ssrLoadModule('/src/adb-inventory.tsx')
test('widget 37 links to private service, detail retains Dotmail and read-only adapters',()=>{
 assert.match(render(AutomationTile,{}),/href="#service\/dotmail"/)
 assert.match(render(Dotmail,{}),/aria-label="自动化"/)
 const report={ok:false,writable:false,coverage:['枚举不完整'],rows:[
 {id:'Flip2',source:'WD',enabled:false,trigger:'事件',state:'disabled',events:[]},
 {id:'native',source:'Windows',command:'pwsh [参数隐藏]',trigger:'定时 / PT1M',state:'scheduled',events:[]},
 {id:'wd-abc',source:'CLI',state:'waiting',managed:true,events:[]}]}
 const html=render(TaskReport,{report})
 for(const value of ['WD 内部恢复','Windows 调度器','Dotmail 登记','执行历史未知','枚举不完整','参数隐藏','PT1M'])assert.ok(html.includes(value))
 assert.doesNotMatch(html,/采样一次|取消任务|新建本地条件/)
 assert.match(render(TaskReport,{report,mini:true}),/3 已列计划/)
})
test('inventory mixed, stale, unknown, empty, denied',()=>{
 const rows=['device','offline','unauthorized','recovery'].map((state,i)=>({id:String(i),state}))
 const view=(fresh,items)=>render(InventoryView,{data:{fresh,at:100,rows:items}})
 for(const label of ['在线','离线','未授权','recovery'])assert.ok(view(true,rows).includes(label))
 assert.match(view(false,rows),/上次成功快照/)
 assert.doesNotMatch(view(false,[]),/当前没有/)
 assert.match(view(true,[]),/当前没有/)
 assert.match(render(InventoryView,{}),/状态未知/)
 assert.match(render(InventoryView,{denied:true}),/私有入口/)
})

test('private inventory polling serializes reads, aborts on exit, stops on denial',async()=>{
 let calls=0,signal,updates=0,denied=false
 const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms))
 const stop=watchInventory(()=>updates++,()=>{},async(url,init)=>{
  assert.equal(url,'/api/adb/inventory')
  calls++;signal=init.signal
  await sleep(30)
  return Response.json({fresh:true,rows:[]})
 },1)
 await sleep(8)
 assert.equal(calls,1)
 stop()
 assert.equal(signal.aborted,true)
 await sleep(40)
 assert.equal(updates,0)
 const close=watchInventory(()=>{},()=>{denied=true},async()=>{calls++;return new Response(null,{status:403})},1)
 await sleep(10)
 close()
 assert.ok(denied)
 assert.equal(calls,2)
})

test('automation switches distinguish intent, native setting and unsupported registry',()=>{
 const report={coverage:[],ok:true,writable:false,rows:[
 {uid:'wd:flip2:tcp',id:'Flip2',source:'WD',requested:true,enabled:false,state:'disabled',events:[]},
 {uid:'windows:abc',revision:'def',id:'nightly',source:'Windows',enabled:false,state:'disabled',events:[]},
 {id:'rule',source:'CLI',state:'waiting',events:[]}]}
 const view=render(TaskReport,{report,token:'a'.repeat(43)})
 assert.equal(view.match(/role="switch"/g).length,2)
 assert.match(view,/恢复意向 · 开/)
 assert.match(view,/执行器仍停用/)
 assert.match(view,/自动化 · 关/)
 assert.match(view,/不支持独立启停/)
 assert.match(render(TaskReport,{report}),/缺少操作权限/)
})

test('private automation entry reports recovery evidence separately from effective state',()=>{
 const row={uid:'wd:flip2:tcp',id:'Flip2',source:'WD',requested:true,enabled:false,state:'disabled',observed:100,last:80,retry:140,blocked:'回执超时，等待核对，禁止重试',outcome:'已登记启动意向，等待回执',events:[{at:80,state:'等待任务回执'}]}
 const html=render(TaskReport,{report:{ok:true,coverage:[],rows:[row],writable:false}})
 for(const label of [row.blocked,row.outcome,'未安排','最近启动意向','恢复状态记录','执行器仍停用'])assert.ok(html.includes(label),label)
 assert.doesNotMatch(html,/已恢复|执行成功/)
})

test('fixed device tiles link to separate read-only detail pages', async t => {
  globalThis.matchMedia = () => ({ matches: false })
  globalThis.document = { querySelector: () => null }
  t.after(() => { delete globalThis.matchMedia; delete globalThis.document })
  const { FixedTiles, FixedDetail } = await vite.ssrLoadModule('/src/fixed-devices.tsx')
  const home = render(FixedTiles, {})
  assert.match(home, /href="#fixed\/tv"/)
  assert.match(home, /href="#fixed\/zte"/)
  assert.match(home, /首页显示/)
  const tv = render(FixedDetail, {tv:true})
  assert.match(tv, /正在检测屏幕/)
  assert.doesNotMatch(tv, /<video|<img|遥控/)
  const camera = render(FixedDetail, {tv:false})
  assert.match(camera, /观看直播/)
  assert.match(camera, /录像/)
  assert.doesNotMatch(camera, /启动中兴监控|重启中兴监控/)
})
