const {chromium}=require('playwright-core'),fs=require('fs'),path=require('path'),assert=require('node:assert/strict')
const [dir,out]=process.argv.slice(2)
;(async()=>{
 const b=await chromium.launch({channel:'msedge'})
 try{
 const p=await b.newPage({viewport:{width:1280,height:800}})
 p.setDefaultTimeout(4000)
 let calls=0,operation,errors=[]
 p.on('pageerror',e=>errors.push(e.name))
 await p.route('**/*',r=>{
  const u=new URL(r.request().url())
  if(u.host!=='wd.invalid')return r.abort()
  if(u.pathname==='/')return r.fulfill({contentType:'text/html',body:fs.readFileSync(path.join(dir,'index.html'),'utf8').replace('{{FORM_TOKEN}}','x'.repeat(48)).replace('{{WD_STYLE_NONCE}}','y'.repeat(32))})
  if(u.pathname==='/api/status')return r.fulfill({json:{at:Date.now(),controls:['demo'],services:[{id:'demo',name:'验收服务',status:'healthy',label:'运行正常'}],operation}})
  if(u.pathname==='/api/services/demo/action'&&r.request().method()==='POST'){
   calls++
   if(calls===1)return r.fulfill({status:503,body:'{}'})
   operation={id:'demo',action:'restart',at:Date.now(),state:'done'}
   return r.fulfill({json:operation})
  }
  const f=path.resolve(dir,'.'+u.pathname)
  return f.startsWith(path.resolve(dir)+path.sep)&&fs.existsSync(f)&&fs.statSync(f).isFile()?r.fulfill({path:f}):r.fulfill({status:503,body:'{}'})
 })
 await p.goto('https://wd.invalid/')
 const menu=p.locator('.wd-toggle'),tip=p.getByRole('tooltip')
 await menu.hover()
 await tip.waitFor()
 await p.mouse.move(30,340,{steps:15})
 await tip.waitFor({state:'hidden'})
 await p.keyboard.press('Tab')
 await tip.waitFor()
 await p.keyboard.press('Escape')
 await tip.waitFor({state:'hidden'})
 console.log('Tooltip hover and Tab/Escape passed')
 const restart=p.getByRole('button',{name:'重启',exact:true}).first()
 const modal=p.getByRole('dialog')
 await restart.focus();await p.keyboard.press('Enter')
 await modal.waitFor();await p.waitForTimeout(400)
 await p.screenshot({path:path.join(out,'confirm.png')})
 assert.equal(calls,0)
 await p.keyboard.press('Escape');await modal.waitFor({state:'hidden'})
 assert.equal(calls,0)
 console.log('Modal cancel passed')
 const run=async()=>{await restart.click();await modal.getByRole('button',{name:'重启',exact:true}).click()}
 await run()
 const failure=p.getByRole('alert').filter({hasText:'服务未确认操作'})
 await failure.waitFor()
 await p.waitForTimeout(4100)
 assert(await failure.isVisible());assert.equal(calls,1)
 console.log('Persistent Alert passed')
 await run()
 const toast=p.locator('.wd-toast')
 await toast.waitFor()
 assert.equal(await toast.innerText(),'重启已确认')
 await toast.waitFor({state:'hidden',timeout:5000})
 assert.equal(calls,2);assert.equal(errors.length,0)
 console.log('Toast timeout and no duplicate writes passed')
 }finally{await b.close()}
})()



