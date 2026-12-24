import { test, after } from 'node:test'
import assert from 'node:assert/strict'
import { createServer } from 'vite'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'

const vite = await createServer({
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
})
after(() => vite.close())
const { Overview, ServiceTitle } = await vite.ssrLoadModule('/src/overview.tsx')
const { Button, Segmented } = await vite.ssrLoadModule('/src/shadcn-controls.tsx')
const render = (Component, props) => renderToStaticMarkup(createElement(Component, props))

test('overview retains zero and groups counts in running, error, stopped order', () => {
  const html = render(Overview, { counts: { ok: 4, muted: 2, error: 0 }, at: 123456 })
  assert.equal(html.match(/<dd[^>]*>\d+<\/dd>/g).map(v=>v.match(/\d+/)[0]).join(','), '4,0,2')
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
 const data={supportedModels:[],publicIngress:{configured:true,url:'https://wd-example.invalid:8443/codex/v1',verifiedAtUnixMs:Date.now(),isRealtime:false}}
 const confirmed=render(InventoryPanel,{status:data,stale:false})
 const pub=confirmed.indexOf('https://wd-example.invalid:8443/codex/v1')
 assert.ok(pub>=0 && pub<confirmed.indexOf('http://127.0.0.1:18451/v1'))
 const stale=render(InventoryPanel,{status:data,stale:true})
 assert.ok(!stale.includes('https://wd-example.invalid:8443/codex/v1'))
 assert.ok(stale.includes('http://127.0.0.1:18451/v1'))
})
