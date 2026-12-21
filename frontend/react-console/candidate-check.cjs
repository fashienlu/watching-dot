const {chromium}=require('playwright-core')
const fs=require('node:fs')
const path=require('node:path')
const assert=require('node:assert/strict')
const dist=path.resolve(__dirname,'dist')
const out=path.resolve(__dirname,'../../docs/web-candidate')
fs.mkdirSync(out,{recursive:true})
const rows=[
 ['obs-desktop','桌面录屏','healthy'],['web-share','文件共享','stopped'],
 ['receiver','Flip 2 推送','healthy'],['codex-proxy','Codex Proxy','healthy'],
 ['sync','媒体归档','degraded'],['backup','本地备份','running']
].map(([id,name,status])=>({id,name,status,label:'合成服务'}))
async function run(browser,width,dark,reduce){
 const page=await browser.newPage({viewport:{width,height:860},colorScheme:dark?'dark':'light',reducedMotion:reduce?'reduce':'no-preference',serviceWorkers:'block'})
 page.setDefaultTimeout(6500)
 let disabled=false,writes=0,calls=0,status='healthy',errors=[]
 page.on('pageerror',e=>errors.push(e.name))
 await page.route('**/*',route=>{
   const u=new URL(route.request().url())
   if(u.host!=='wd.invalid')return route.abort()
   if(route.request().method()!=='GET'){writes++;return route.fulfill({status:405})}
   if(u.pathname==='/')return route.fulfill({contentType:'text/html',body:fs.readFileSync(path.join(dist,'index.html'),'utf8').replace('{{FORM_TOKEN}}','x'.repeat(48)).replace('{{WD_STYLE_NONCE}}','y'.repeat(32))})
   if(u.pathname.startsWith('/api/')){
     calls++
     if(disabled)return route.fulfill({status:403,headers:{'X-WD-Console':'disabled'},body:'{}'})
     if(u.pathname==='/api/wd/v1/admin/devices')return route.fulfill({json:{devices:[{id:'demo-a',label:'演示设备 A',status:'paired'},{id:'demo-b',label:'演示设备 B',status:'paired'},{id:'unpaired',status:'retired'}]}})
     if(u.pathname==='/api/wd/v1/admin/display-policy')return route.fulfill({json:{hidden:[]}})
     if(u.pathname==='/api/wd/v1/admin/events')return route.fulfill({json:{events:[],nextAfter:0}})
     if(u.pathname==='/api/status')return route.fulfill({json:{at:Date.now(),services:[{...rows[0],status},...rows.slice(1)],controls:['obs-desktop','web-share','sync','backup']}})
     if(u.pathname==='/api/resources/history')return route.fulfill({json:{labels:{worker:'归档任务',screen:'桌面录屏'},points:Array.from({length:60},(_,i)=>({t:Date.now()-(60-i)*15000,v:{worker:12+Math.cos(i/5)*8,screen:30+Math.sin(i/6)*10}}))}})
     if(u.pathname==='/api/codex-proxy/admin')return route.fulfill({status:403,body:'{}'})
     return route.fulfill({status:503,body:'{}'})
   }
   const file=path.resolve(dist,'.'+u.pathname)
   return file.startsWith(dist+path.sep)&&fs.existsSync(file)&&fs.statSync(file).isFile()?route.fulfill({path:file}):route.fulfill({status:404})
 })
 const shot=async name=>{
   await page.waitForTimeout(260)
   assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth-innerWidth),0,name+' overflow')
   await page.screenshot({path:path.join(out,name+'-'+width+'.png')})
 }
 await page.goto('https://wd.invalid/')
 await page.locator('.wd-service-card').first().waitFor()
 await page.getByText('60 个采样点').waitFor()
 await shot('services')
 assert.ok(await page.locator('[data-wd-service=sync] button[data-action=start]').isDisabled())
 if(reduce)assert.equal(await page.locator('.wd-sidebar').evaluate(e=>getComputedStyle(e).transitionDuration),'0s')
 const stop=page.locator('[data-wd-service=obs-desktop] button[data-action=stop]')
 await stop.click()
 await page.getByRole('dialog').waitFor()
 await shot('confirm')
 status='stopped'
 await page.evaluate(()=>window.dispatchEvent(new Event('pageshow')))
 await page.getByText('当前状态已变更，请取消并刷新后重试。').waitFor()
 assert.ok(await page.getByText('确认停止').isDisabled())
 await page.getByRole('button',{name:'取消',exact:true}).click()
 await page.locator('[data-wd-service=codex-proxy] [data-slot=accordion-trigger]').click()
 await page.locator('[aria-label="Codex Proxy 专属设置"] [role=alert]').first().waitFor()
 assert.equal(await page.locator('.wd-service-card').count(),6)
 await page.locator('[data-wd-service=codex-proxy] [data-slot=accordion-trigger]').click()
 const messages=page.locator('[data-wd-service=receiver] [data-slot=accordion-trigger]')
 await messages.click()
 await page.getByText('打开互通对话',{exact:true}).click()
 const peer=page.getByLabel('选择已配对设备')
 await peer.waitFor()
 assert.equal(await peer.inputValue(),'')
 assert.equal(await peer.locator('option').count(),3)
 assert.equal(await page.locator('textarea').count(),0)
 await peer.selectOption('demo-a')
 const text=page.locator('textarea')
 await text.fill('synthetic')
 const file=page.locator('input[type=file]')
 await file.setInputFiles({name:'fixture.txt',mimeType:'text/plain',buffer:Buffer.from('demo')})
 await peer.selectOption('demo-b')
 await page.getByText('保留草稿',{exact:true}).click()
 assert.equal(await peer.inputValue(),'demo-a')
 assert.equal(await text.inputValue(),'synthetic')
 await peer.selectOption('demo-b')
 await page.getByText('清除并切换',{exact:true}).click()
 assert.equal(await peer.inputValue(),'demo-b')
 assert.equal(await text.inputValue(),'')
 assert.equal(await file.inputValue(),'')
 await messages.click()
 await page.locator('#wd-resource-heading').evaluate(e=>e.scrollIntoView({block:'start'}))
 await shot('chart')
 await page.evaluate(()=>window.scrollTo(0,0))
 if(width<992){
   await page.locator('.wd-mobile-nav [role=tab]').last().click()
   await page.locator('.wd-device-card').first().waitFor()
   await shot('tools')
   await page.getByText('查看屏幕',{exact:true}).first().click()
   await page.getByRole('alertdialog').waitFor()
 }else{
   await page.locator('[data-wd-service=backup] button[data-action=restart]').click()
   await page.getByRole('dialog').waitFor()
 }
 disabled=true
 await page.evaluate(()=>document.dispatchEvent(new Event('visibilitychange')))
 await page.getByRole('heading',{name:'Web 控制台已关闭'}).waitFor()
 assert.equal(await page.locator('button,form,meta[name=console-form],[role=dialog],[role=alertdialog]').count(),0)
 const stopped=calls
 disabled=false
 await page.evaluate(()=>window.dispatchEvent(new Event('pageshow')))
 await shot('disabled')
 if(width===390)await page.waitForTimeout(5200)
 assert.equal(stopped,calls)
 assert.equal(writes,0)
 assert.deepEqual(errors,[])
 console.log({width,dark,reduce,calls,writes,errors,locked:true})
 await page.close()
}
;(async()=>{
 const browser=await chromium.launch({channel:'msedge'})
 try{
   for(const args of [[390,false,false],[1280,false,false],[320,true,true]])await run(browser,...args)
 }finally{await browser.close()}
})()
