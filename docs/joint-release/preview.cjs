const {chromium}=require('playwright-core'),fs=require('fs'),path=require('path'),assert=require('node:assert/strict')
const [base,release,out]=process.argv.slice(2)
;(async()=>{
const b=await chromium.launch({channel:'msedge'})
try{
for(const [dir,width,dark,reduce] of [[base,390,false,false],[release,390,false,false],[release,1280,false,false],[release,320,true,true],[release,390,true,false]]){
 const id=(dir===base?'old':'new')+width+(dark?'-dark':'')
 const p=await b.newPage({viewport:{width,height:820},colorScheme:dark?'dark':'light',reducedMotion:reduce?'reduce':'no-preference'})
 p.setDefaultTimeout(4000)
 let errors=[],writes=0
 p.on('pageerror',e=>errors.push(e.name))
 await p.route('**/*',r=>{
 const u=new URL(r.request().url()),f=path.resolve(dir,'.'+(u.pathname==='/'?'/index.html':u.pathname))
 if(r.request().method()!=='GET')writes++
 if(u.pathname==='/')return r.fulfill({contentType:'text/html',body:fs.readFileSync(f,'utf8').replace('{{FORM_TOKEN}}','x'.repeat(48)).replace('{{WD_STYLE_NONCE}}','y'.repeat(32))})
 if(u.pathname==='/api/resources/history')return r.fulfill({json:{labels:{sample:'合成采样'},points:Array.from({length:60},(_,i)=>({t:Date.now()-(60-i)*15000,v:{sample:15+Math.sin(i/5)*8}}))}})
 if(u.pathname==='/api/status')return r.fulfill({json:{at:Date.now(),controls:Array.from({length:32},(_,i)=>'sample-'+i),services:Array.from({length:32},(_,i)=>({id:'sample-'+i,name:['桌面录屏','文件服务','设备监控','消息服务'][i%4]+' · '+(i+1),status:'healthy',label:'运行正常'}))}})
 return u.host==='wd.invalid'&&f.startsWith(path.resolve(dir)+path.sep)&&fs.existsSync(f)&&fs.statSync(f).isFile()?r.fulfill({path:f}):r.fulfill({status:503,body:'{}'})
 })
 await p.goto('https://wd.invalid/')
 await p.getByText('桌面录屏 · 1',{exact:false}).first().waitFor()
 const shot=async suffix=>{await p.waitForTimeout(300);await p.screenshot({path:path.join(out,id+suffix+'.png')})}
 assert.equal(await p.getByText(/当前页面无法核验/).count(),0)
 await shot('')
 const metrics=await p.evaluate(async()=>{
 const delta=[],max=document.documentElement.scrollHeight-innerHeight
 let last
 for(let i=0;i<=60;i++){const t=await new Promise(requestAnimationFrame);if(last)delta.push(t-last);last=t;scrollTo(0,max*i/60)}
 return {max,overflow:document.documentElement.scrollWidth-innerWidth,p95:delta.sort((a,b)=>a-b)[56].toFixed(1),slow:delta.filter(n=>n>25).length,blur:[...document.querySelectorAll('*')].filter(e=>getComputedStyle(e).backdropFilter!=='none').map(e=>e.className)}
 })
 await shot('-end')
 if(dir===release&&width<992)assert((await p.locator('.wd-toggle').boundingBox()).y<0)
 await p.evaluate(()=>scrollTo(0,0))
 if(dir===release){
 const btn=p.locator('.wd-toggle')
 await btn.click()
 const start=await p.locator('.wd-sidebar').evaluate(e=>getComputedStyle(e).transform)
 await shot('-toggle')
 const motion=await p.locator('.wd-sidebar').evaluate(e=>getComputedStyle(e).transitionDuration)
 if(width<992)await p.keyboard.press('Escape')
 else await btn.click()
 await p.waitForTimeout(300)
 const nav=width<992?'.wd-mobile-nav [role=tab]':'.wd-sidebar a'
 await p.locator(nav).last().click()
 await p.locator('.wd-refresh').waitFor({state:'hidden'})
 await p.locator(nav).first().click()
 await p.locator('.wd-refresh').waitFor()
 await p.waitForTimeout(450)
 console.log(id,start,await p.locator('.wd-sidebar').evaluate(e=>getComputedStyle(e).transform),motion,await p.evaluate(()=>document.getAnimations().length))
 }
 console.log(id,JSON.stringify(metrics),errors,writes)
 assert.equal(metrics.overflow,0);assert(metrics.max>0);assert(!errors.length&&!writes)
 await p.close()
}
}finally{await b.close()}
})()
