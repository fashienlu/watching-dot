const {chromium}=require('playwright-core'),fs=require('fs'),path=require('path'),assert=require('assert/strict')
;(async()=>{
const b=await chromium.launch({channel:'msedge'})
try {
 for(const width of [320,390,1280]){
 const p=await b.newPage({viewport:{width,height:800},colorScheme:width===390?'dark':'light',reducedMotion:width===320?'reduce':'no-preference'})
 p.setDefaultTimeout(3500)
 let calls=0,posts=0,errors=[]
 p.on('pageerror',e=>errors.push(e.message))
 await p.route('**/*',r=>{
 const u=new URL(r.request().url()),file=path.join(process.argv[2],u.pathname==='/'?'index.html':u.pathname)
 if(r.request().method()!=='GET') posts++
 if(u.pathname==='/api/status'){calls++;return r.fulfill({json:{at:Date.now(),services:[{id:'obs',name:'QA Studio',status:'healthy',label:'QA online'}]}})}
 return u.host==='wd.invalid'&&fs.existsSync(file)&&fs.statSync(file).isFile()?r.fulfill({path:file}):r.fulfill({status:503,body:'{}'})
 })
 await p.goto('https://wd.invalid/')
 await p.getByText('QA Studio',{exact:false}).first().waitFor()
 const count=calls;await p.locator('.wd-refresh').click()
 await p.waitForTimeout(400);assert(calls>count)
 await p.locator('.wd-toggle').click()
 if(width<992){
 await p.locator('.wd-sidebar a').last().click()
 await p.locator('.wd-refresh').waitFor({state:'hidden'})
 await p.locator('.wd-mobile-nav [role=tab]').first().click()
 await p.locator('.wd-toggle').click()
 await p.keyboard.press('Escape')
 assert.equal(await p.locator('.wd-toggle').getAttribute('aria-expanded'),'false')
 }else{
 await p.locator('.wd-toggle').click()
 await p.locator('.wd-sidebar a').last().click()
 await p.locator('.wd-sidebar a').first().click()
 }
 await p.locator('.wd-refresh').waitFor()
 await p.waitForTimeout(500)
 console.log(width,calls,posts,errors.length,await p.evaluate(()=>[document.documentElement.scrollWidth,document.getAnimations().length]))
 await p.close()
 }
}finally{await b.close()}
})()
