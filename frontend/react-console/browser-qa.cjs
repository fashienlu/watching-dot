const {chromium}=require(process.env.WD_QA_PLAYWRIGHT || 'playwright-core');
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const crypto=require('node:crypto');
const sha=b=>crypto.createHash('sha256').update(b).digest('hex');
const sample=Buffer.alloc(8*1024*1024,97), sum=sha(sample), fileId='b'.repeat(64), csrf='c'.repeat(48);
const attachment={file_id:fileId,name:'qa-inbound.bin',size:sample.length,sha256:sum};
const root=path.resolve(__dirname,'dist'), epoch=1797872400;
const base={source:'qa-flip2',target:'big',kind:'notification',at:epoch};
const events=[{...base,seq:1,app:'QA Mail',title:'Fixture A',body:'First body',notificationType:'Email',publishedAt:epoch-12},{...base,seq:2,app:'QA Alarm',title:'Fixture B',body:'Second body',notificationType:'Alarm'},{...base,seq:3,kind:'text',body:'First chat fixture'},{...base,seq:4,kind:'text',body:'Most recent fixture'},{...base,seq:5,kind:'attachment',body:'',attachment}];
(async()=>{
 const b=await chromium.launch({executablePath:process.env.WD_QA_BROWSER || undefined,args:['--disable-background-networking']});
 try{
 for(const width of [1360,390]){
 const p=await b.newPage({viewport:{width,height:900},serviceWorkers:'block'});p.setDefaultTimeout(6000);const errs=[]; let sent=0, corrupted=false;p.on('pageerror',x=>errs.push(x.message));
 await p.route('**/*',async r=>{
 const u=new URL(r.request().url());
 if(u.hostname!=='wd-test.invalid')return r.abort();
 if(r.request().method()==='POST'){
   assert.equal(u.pathname,'/api/wd/v1/admin/devices/qa-flip2/files');
   const h=r.request().headers(), meta=JSON.parse(Buffer.from(h['x-wd-file-meta'],'base64url'));
   assert.equal(h['x-wd-csrf'],csrf);assert.equal(meta.size,sample.length);assert.equal(meta.sha256,sum);
   assert.equal(sha(r.request().postDataBuffer()),sum);sent++;
   return r.fulfill({json:{id:meta.id,source:'big',target:'qa-flip2',kind:'attachment',seq:6,attachment:{...attachment,name:meta.name}}});
 }
 if(u.pathname.endsWith('/files/'+fileId))return r.fulfill({contentType:'application/octet-stream',body:corrupted?Buffer.alloc(sample.length,98):sample});
 if(u.pathname==='/api/status')return r.fulfill({json:{at:Date.now(),services:[{id:'receiver',name:'WD QA',status:'healthy'}],controls:[]}});
 if(u.pathname.endsWith('/devices'))return r.fulfill({json:{devices:[{id:'qa-flip2',label:'Flip 2',status:'paired'}]}});
 if(u.pathname.endsWith('/display-policy'))return r.fulfill({json:{hidden:[]}});
 if(u.pathname.endsWith('/events'))return r.fulfill({json:Number(u.searchParams.get('after'))===0?{events,nextAfter:5}:{events:[],nextAfter:5}});
 if(u.pathname.startsWith('/api/'))return r.fulfill({status:503,json:{}});
 const relative=u.pathname.replace(/^\/react\//,'')||'index.html', f=path.resolve(root,relative);
 if(!f.startsWith(root+path.sep)||!fs.existsSync(f))return r.fulfill({status:404,body:'not found'});
 return r.fulfill({path:f});
 });
 await p.goto('https://wd-test.invalid/react/'); await p.evaluate(token=>{const m=document.createElement('meta');m.name='console-form';m.content=token;document.head.prepend(m);},csrf);
 const card=p.locator('[data-wd-service="receiver"]');
 await card.locator('button[aria-expanded="false"]').first().click();
 await p.getByRole('button',{name:'打开历史通知'}).click();
 const rows=p.getByRole('list',{name:'通知记录'});
 await rows.getByText('Fixture A').waitFor();
 assert.equal(await rows.locator('[data-seq]').count(),2);
 await p.getByLabel('通知类型').selectOption('Email');
 assert.equal(await rows.locator('[data-seq]').count(),1);
 await p.getByLabel('通知分组').selectOption('type');
 await rows.getByText('Email · 1 条').waitFor();
 assert.match(await rows.innerText(),/时间：.*标题：Fixture A.*正文：First body/s);
 await p.getByRole('button',{name:'打开互通对话'}).click();
 await p.getByRole('button',{name:'搜索消息',exact:true}).click();
 await p.getByPlaceholder('搜索正文或文件名').fill('First chat');
 await p.getByRole('button',{name:'定位原消息'}).click();
 assert.equal(await p.evaluate(()=>document.activeElement?.dataset.seq),'3');
 await p.getByRole('button',{name:'回到最新消息'}).click();
 assert.equal(await p.evaluate(()=>document.activeElement?.dataset.seq),'5');
 const input=p.locator('input[type=file]');
 await input.setInputFiles({name:'too-large.bin',mimeType:'application/octet-stream',buffer:Buffer.alloc(sample.length+1)});
 await p.getByRole('button',{name:'发送附件',exact:true}).click();
 await p.getByText('请选择文件名有效且不超过 8 MiB 的非空附件。').waitFor(); assert.equal(sent,0);
 await input.setInputFiles({name:'qa-outbound.bin',mimeType:'application/octet-stream',buffer:sample});
 await Promise.all([p.waitForResponse(r=>r.url().endsWith('/devices/qa-flip2/files')&&r.ok()),p.getByRole('button',{name:'发送附件',exact:true}).click()]);
 assert.equal(sent,1);
 let downloadCount=0; p.on("download",()=>downloadCount++); const download=p.waitForEvent('download');
 await p.getByRole('button',{name:'下载附件'}).first().click();
 const result=await download;assert.equal(result.suggestedFilename(),attachment.name);assert.equal(sha(fs.readFileSync(await result.path())),sum);
 corrupted=true;
 await p.getByRole('button',{name:'下载附件'}).first().click();
 await p.getByText(/附件未保存/).first().waitFor(); assert.equal(downloadCount,1);
 assert.deepEqual(errs,[]);
 console.log('PASS width='+width+' notification entry/labels/type/group chat search/jump/latest and byte-verified 8MiB upload/download with rejection');
 await p.close();
 }
 }finally{await b.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
