const {chromium}=require('playwright-core'),fs=require('fs'),path=require('path');
(async()=>{
 if(process.argv.length!==4)throw Error('Pass baseline and candidate dist paths'); const b=await chromium.launch({channel:'msedge',headless:true});
 try{
 for(const dir of process.argv.slice(2)){
 const p=await b.newPage({viewport:{width:390,height:800}});
 const after=dir===process.argv[3];
 await p.route('**/*',r=>{
 const u=new URL(r.request().url()),file=path.join(dir,u.pathname==='/'?'index.html':u.pathname);
 return u.host==='wd.invalid'&&fs.existsSync(file)&&fs.statSync(file).isFile()?r.fulfill({path:file}):r.fulfill({status:503,body:'{}'})
 });
 await p.goto('https://wd.invalid/');await p.waitForSelector('.wd-mobile-nav',{timeout:4000});
 await p.waitForTimeout(500);
 console.log(dir,await p.locator('.wd-mobile-nav').boundingBox(),await p.locator('header button').first().boundingBox());
 const c=await p.context().newCDPSession(p);await c.send('Performance.enable');
 const metrics=async()=>Object.fromEntries((await c.send('Performance.getMetrics')).metrics.map(x=>[x.name,x.value]));
 const a=await metrics();await p.waitForTimeout(1500);const z=await metrics();
 console.log('idle task ms,layout,style',...['TaskDuration','LayoutCount','RecalcStyleCount'].map(k=>+((z[k]-a[k])*(k==='TaskDuration'?1000:1)).toFixed(2)));
 console.log(await p.evaluate(async()=>{
 const root=document.querySelector('main')||document.querySelector('.wd-page');
 for(let i=0;i<160;i++){let d=document.createElement('p');d.textContent='Test row '+i;d.style.padding='12px';root.appendChild(d)}
 const run=async f=>{let last,dt=[];for(let i=0;i<91;i++){let t=await new Promise(requestAnimationFrame);if(last)dt.push(t-last);last=t;f(i)}return [dt.sort((a,b)=>a-b)[85].toFixed(1),dt.filter(x=>x>25).length]};
 const scroll=await run(i=>window.scrollTo(0,i*12));
 const toggle=document.querySelector('.wd-toggle');
 const drawer=toggle?await run(i=>{if(i%25===0)toggle.click()}):null;
  await new Promise(r=>setTimeout(r,350));
 const tabs=await run(i=>{if(i%25===0)document.querySelectorAll('.wd-mobile-nav [role=tab]')[i%50===0?1:0].dispatchEvent(new MouseEvent('mousedown',{bubbles:true,button:0}))});
 await new Promise(r=>setTimeout(r,400));
 return {scroll,drawer,tabs,animations:document.getAnimations().length};
 }));
 if(after){
 await p.emulateMedia({reducedMotion:'reduce',colorScheme:'dark'});
 await p.setViewportSize({width:320,height:680});
 await p.waitForTimeout(300);
 console.log('320',await p.locator('.wd-mobile-nav').boundingBox(),await p.locator('.wd-refresh').boundingBox());
 await p.locator('.wd-toggle').click({timeout:2000});await p.keyboard.press('Escape');
 await p.setViewportSize({width:1280,height:800});await p.waitForTimeout(300);
 console.log('desktop',await p.locator('.wd-sidebar').boundingBox(),await p.locator('.wd-page').boundingBox());
 }
 await p.close()
 }
 }finally{await b.close()}
})()
