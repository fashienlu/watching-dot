const {spawn,execFileSync}=require('node:child_process')
const fs=require('node:fs'),path=require('node:path')
const readline=require('node:readline'),https=require('node:https')
const {createHash}=require('node:crypto'),assert=require('node:assert/strict')
const {once}=require('node:events')
const exe=path.resolve(process.argv[2])
const tmp=fs.mkdtempSync(path.join(process.env.WD_TEST_ROOT || process.cwd(),'wd-isolated-'))
const openssl=process.env.OPENSSL || 'C:/Program Files/Git/usr/bin/openssl.exe'
const crypto=(args,input)=>execFileSync(openssl,args.split(' '),{input,stdio:['pipe','pipe','ignore'],windowsHide:true})
const pem=crypto('req -newkey rsa:2048 -nodes -x509 -subj /CN=localhost -addext subjectAltName=IP:127.0.0.1 -days 1 -keyout -').toString()
const get=label=>pem.split('-----BEGIN '+label+'-----')[1].split('-----END')[0].replace(/\s/g,'')
const key=Buffer.from(get('PRIVATE KEY'),'base64'),cert=Buffer.from(get('CERTIFICATE'),'base64')
const ca='-----BEGIN CERTIFICATE-----\n'+cert.toString('base64')+'\n-----END CERTIFICATE-----'
const child=spawn(exe,['--desktop-preview'],{env:{...process.env,LOCALAPPDATA:tmp},windowsHide:true,stdio:['pipe','pipe','inherit']})
const lines=readline.createInterface({input:child.stdout})[Symbol.asyncIterator]()
async function command(op,values={}){
 child.stdin.write(JSON.stringify({op,...values})+'\n')
 const line=await lines.next()
 assert(!line.done,'backend stopped')
 return JSON.parse(line.value)
}
function request(route,status,headers={},data){
 const body=data===undefined?null:Buffer.isBuffer(data)?data:Buffer.from(typeof data==='string'?data:JSON.stringify(data))
 return new Promise((resolve,reject)=>{
 const req=https.request({hostname:'127.0.0.1',port:29468,path:route,method:body?'POST':'GET',ca,agent:false,
 headers:{...(body?{'content-length':body.length,'content-type':'application/json'}:{}),...headers}},res=>{
 const chunks=[]
 res.on('data',x=>chunks.push(x))
 res.on('end',()=>{if(res.statusCode!==status)return reject(Error(route.split('/').slice(0,5).join('/')+' expected '+status+' got '+res.statusCode))
 const bytes=Buffer.concat(chunks)
 resolve({headers:res.headers,bytes,json:()=>JSON.parse(bytes),cookie:()=>res.headers['set-cookie'][0].split(';')[0]})})
 })
 req.on('error',reject);req.setTimeout(8000,()=>req.destroy(Error('timeout')));req.end(body)
 })
}
let browser
async function browserSession(){
 const {chromium}=require('playwright-core')
 const spki=new (require('node:crypto').X509Certificate)(cert).publicKey.export({format:'der',type:'spki'})
 const pin=createHash('sha256').update(spki).digest('base64')
 browser=await chromium.launch({channel:'msedge',args:['--ignore-certificate-errors-spki-list='+pin]})
 const page=await browser.newPage({viewport:{width:1220,height:820},serviceWorkers:'block'})
 page.setDefaultTimeout(12000)
 await page.route('**/*',r=>new URL(r.request().url()).origin==='https://127.0.0.1:29468'?r.continue():r.abort())
 return page
}
async function run(){
 const init=await command('init',{key:key.toString('base64'),cert:cert.toString('base64')})
 assert(init.ok&&!init.web)
 assert.equal((await request('/',403)).headers['x-wd-console'],'disabled')
 const access=await command('web',{enabled:true})
 await request('/api/status',401)
 const form=(await request('/',200)).cookie()
 const token=form.split('=')[1]
 const auth=(await request('/login',303,{cookie:form,'content-type':'application/x-www-form-urlencoded'},new URLSearchParams({username:access.user,password:access.password,form_token:token}).toString())).cookie()
 const admin={cookie:form+'; '+auth,'x-wd-csrf':token,origin:'https://127.0.0.1:29468'}
 const html=(await request('/',200,admin)).bytes.toString()
 assert(!html.includes('{{FORM_TOKEN}}')&&!html.includes('{{WD_STYLE_NONCE}}'))
 await request(html.match(/src="\.(\/assets\/[^"]+\.js)"/)[1],200,admin)
 const route='/api/services/obs-desktop/action'
 await request(route,403,{...admin,'content-type':'application/x-www-form-urlencoded'},'action=start&form_token=invalid')
 assert((await command('action',{id:'obs-desktop',action:'start'})).ok)
 assert((await request('/api/status',200,admin)).json().services.some(s=>s.id==='obs-desktop'&&s.status==='healthy'))
 await request(route,202,{...admin,'content-type':'application/x-www-form-urlencoded'},'action=stop&form_token='+token)
 await new Promise(r=>setTimeout(r,700))
 assert((await command('status')).snapshot.services.some(s=>s.id==='obs-desktop'&&s.status==='stopped'))
 console.log('PASS authenticated React entry, CSRF rejection, shared service queue')
 const base='/api/wd/v1/'
 const {invite}=(await request(base+'admin/pairing',201,admin,{scopes:['events:read','file:read','file:write'],ttlSeconds:600})).json()
 const paired=(await request(base+'pair',200,{},{invite})).json()
 const device={authorization:'Bearer '+paired.token}
 for(const [write,read,sender,recipient,id] of [['device/files','admin/files',device,admin,'up'],['admin/devices/'+paired.device+'/files','device/files',admin,device,'down']]){
  for(const extra of [1,0]){
   const bytes=Buffer.alloc(8388608+extra,41)
   const meta={id,name:'fixture.bin',size:bytes.length,sha256:createHash('sha256').update(bytes).digest('hex')}
   const response=await request(base+write,extra?413:200,{...sender,'content-type':'application/octet-stream','x-wd-file-meta':Buffer.from(JSON.stringify(meta)).toString('base64url')},extra?bytes.subarray(0,1):bytes)
   if(!extra)assert((await request(base+read+'/'+response.json().attachment.file_id,200,recipient)).bytes.equals(bytes))
  }
 }
 console.log('PASS isolated pairing, 8 MiB bidirectional exact bytes, limit +1 rejected')
 const page=process.env.WD_BROWSER_CHECK?await browserSession():null
 if(page){
   await page.goto('https://127.0.0.1:29468/')
   await page.locator('[name=username]').fill(access.user)
   await page.locator('[name=password]').fill(access.password)
   await page.locator('button[type=submit]').click()
   await page.locator('[data-wd-service=receiver]').waitFor()
   await page.screenshot({path:'integrated.png'})
 }
 assert(!(await command('web',{enabled:false})).web)
 if(page){
   await page.locator('section[role=alert] h1').waitFor()
   assert.equal(await page.locator('form,button,meta[name=console-form]').count(),0)
   await page.screenshot({path:'revoked.png'})
   console.log('PASS Edge login, live React render, disabled page removes controls')
 }
 await request('/api/status',403,admin)
 await request(base+'admin/events',403,admin)
 await request(base+'device/events',200,device)
 assert((await command('status')).ok)
 await command('web',{enabled:true})
 await request('/api/status',401,admin)
 console.log('PASS disabled Web leaves authenticated device and GUI active, stale session rejected')
 const exit=once(child,'exit')
 await command('exit')
 assert.equal((await exit)[0],0)
 await assert.rejects(request('/',200),{code:'ECONNREFUSED'})
 console.log('PASS child exit releases listener')
}
run().catch(e=>{console.error(e.message);process.exitCode=1}).finally(async()=>{child.stdin.end();await browser?.close()})
