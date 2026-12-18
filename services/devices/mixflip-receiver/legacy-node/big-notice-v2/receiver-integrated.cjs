'use strict';
const http = require('node:http');
const https = require('node:https');
const { timingSafeEqual, createHash } = require('node:crypto');
const { DatabaseSync } = require('node:sqlite');
const { spawnSync }=require('node:child_process');
const { createV2Router }=require('./receiver-v2.cjs');
const { execFile, spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { once } = require('node:events');
const network=require('./private-routes.cjs');

const MAX_REQUEST = 4096;
const LIMIT = 4096;
const RETENTION = 7 * 24 * 60 * 60 * 1000;
const ID = /^[A-Za-z0-9][A-Za-z0-9._-]{15,95}$/;
const TOKEN = /^[A-Za-z0-9_-]{43}$/;
const APP_ID = 'MixFlip.Companion.Notices';
const PS = path.join(process.env.SystemRoot || 'C:\\Windows','System32','WindowsPowerShell','v1.0','powershell.exe');
function isTailnet(ip) {
  const a = ip.split('.').map(Number);
  return /^100\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(ip) && a.every(n => n <= 255) && a[1] >= 64 && a[1] <= 127;
}
async function verifiedTailnetBind(ip) {
  if (!isTailnet(ip)) return false;
  return new Promise(resolve => execFile(PS,['-NoProfile','-NonInteractive','-Command',
    "$r=Get-NetIPAddress -AddressFamily IPv4 -IPAddress '"+ip+"' -ErrorAction Stop; if(@($r | Where-Object { $_.InterfaceAlias -eq 'Tailscale' }).Count -eq 1) {exit 0}; exit 1"],
    { windowsHide:true,timeout:5000 }, err => resolve(!err)));
}
const KDE_EXE = 'C:\\Program Files\\KDE Connect\\bin\\SnoreToast.exe';
const KDE_SHA = '8f691157b3aefe158f7746cd99562bcf00cf09e060289026ebc1c5aa981e13e7';
function hasKdeReceipt(historyPath, tag) {
  let db; try {
    db=new DatabaseSync(historyPath,{readOnly:true,timeout:150});
    const sql='SELECT 1 FROM Notification n JOIN NotificationHandler h ON n.HandlerId=h.RecordId WHERE h.PrimaryId=? AND n.Tag=? LIMIT 1';
    return Boolean(db.prepare(sql).get(APP_ID,tag));
  } catch { return false; } finally { if(db)db.close(); }
}
function kdeToast({id,title,body}) {
  try{
    if(createHash('sha256').update(fs.readFileSync(KDE_EXE)).digest('hex')!==KDE_SHA)return Promise.resolve('not_registered');
  }catch{return Promise.resolve('not_registered');}
  const state=process.env.LOCALAPPDATA;
  if(!state)return Promise.resolve('not_registered');
  const history=path.join(state,'Microsoft','Windows','Notifications','wpndatabase.db');
  const tag=createHash('sha256').update(id).digest('hex').slice(0,16);
  if(hasKdeReceipt(history,tag))return Promise.resolve('accepted_by_windows');
  return new Promise(resolve=>{
    // Prefix literals so app-supplied text is never parsed as a CLI option.
    const child=spawn(KDE_EXE,['-appID',APP_ID,'-id',tag,'-silent','-t','\u200b'+title,'-m','\u200b'+body],{windowsHide:true,stdio:'ignore'});
    let done=false; const finish=result=>{if(!done){done=true;clearInterval(poll);clearTimeout(limit);resolve(result);}};
    const watchEnd=setTimeout(()=>{if(child.exitCode===null&&!child.killed)child.kill();},20000);watchEnd.unref();
    const poll=setInterval(()=>{if(hasKdeReceipt(history,tag))finish('accepted_by_windows');},180);
    const limit=setTimeout(()=>finish('unknown'),4200);
    child.on('error',()=>finish('failed'));
    child.on('close',code=>{if(hasKdeReceipt(history,tag))finish('accepted_by_windows');else if(code===1||code===2||code===3||code===4||code===5)finish('unknown');else if(code!==0)finish('failed');});
  });
}
function toast({id,title,body}) {
  const backend=process.env.MIXFLIP_NOTICE_TOAST || 'disabled';
  if(backend==='kde')return kdeToast({id,title,body});
  const helper={classic:'mixflip-toast.exe','app-sdk':'mixflip-toast-next.exe',tray:'mixflip-tray.exe'}[backend];
  if(typeof helper!=='string')return Promise.resolve('not_registered');
  return new Promise((resolve,reject) => {
    const child=spawn(path.join(__dirname,'../big-notice','bin',helper), [], { windowsHide:true,stdio:['pipe','pipe','ignore'] });
    let value = '', settled = false;
    const finish=(err,status) => { if(settled)return;settled=true;clearTimeout(timer);err ? reject(err) : resolve(status); };
    const timer=setTimeout(()=>{ child.kill(); finish(new Error('toast timeout')); },8500);
    child.stdout.setEncoding('utf8');
    child.stdout.on('data',s=>{ if(value.length<256)value+=s; });
    child.on('error',()=>finish(new Error('toast launch failed')));
    child.on('close',()=> {
      const status=value.trim();
      if(['accepted_by_windows','tray_displayed','suppressed','not_registered','unknown','failed'].includes(status))finish(null,status);
      else finish(new Error('toast response invalid'));
    });
    child.stdin.on('error',()=>{});
    child.stdin.end(Buffer.from(JSON.stringify({appId:APP_ID,title,body,tag:createHash('sha256').update(id).digest('hex').slice(0,16)})).toString('base64'));
  });
}
function send(res, status, obj) {
  if (res.destroyed || res.writableEnded) return;
  res.writeHead(status, {'Content-Type':'application/json; charset=utf-8','Cache-Control':'no-store'});
  res.end(JSON.stringify(obj));
}
function validText(x, max) {
  return typeof x === 'string' && x.trim().length > 0 && Array.from(x).length <= max &&
    !/[\u0000-\u0008\u000b-\u001f\u007f\u202a-\u202e\u2066-\u2069]|\p{Surrogate}/u.test(x);
}
const prep = ({tokens,dbFile,notify=toast,peer=null,maxPerMinute=8,tls=null,v2Options=null,routePolicy=null}) => {
  if(!Array.isArray(tokens)||!tokens.length||tokens.length>8||tokens.some(t=>typeof t!=='string'||!TOKEN.test(t)))
    throw new Error('Expected a 32-byte base64url pairing token');
  const secret=tokens.map(t=>Buffer.from(t,'ascii'));
  const db=new DatabaseSync(dbFile);
  db.exec("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA busy_timeout=2000; CREATE TABLE IF NOT EXISTS notices (id TEXT PRIMARY KEY, digest TEXT NOT NULL, created INTEGER NOT NULL, toast TEXT NOT NULL); CREATE INDEX IF NOT EXISTS by_created ON notices(created);");
  const prune=db.prepare('DELETE FROM notices WHERE created < ? AND toast != ?');
  const count=db.prepare('SELECT count(*) AS n FROM notices');
  const find=db.prepare('SELECT digest, toast FROM notices WHERE id=?');
  const insert=db.prepare("INSERT INTO notices (id,digest,created,toast) VALUES (?,?,?,'pending')");
  const mark=db.prepare('UPDATE notices SET toast=? WHERE id=? AND toast=?');
  // Do not blindly replay a potentially displayed pre-crash toast. Tell the sender its Windows outcome is unknown.
  db.exec("UPDATE notices SET toast='unknown' WHERE toast='pending'");
  const buckets = new Map();
  let inFlight=0;
  function auth(req) {
    const raw=req.headers.authorization;
    if(typeof raw!=='string'||!raw.startsWith('Bearer ')||!TOKEN.test(raw.slice(7)))return -1;
    const incoming=Buffer.from(raw.slice(7),'ascii');let which=-1;
    secret.forEach((key,index)=>{ if(timingSafeEqual(key,incoming))which=index; });
    return which;
  }
  const permitted=req=>routePolicy?routePolicy.peer(req.socket.localAddress,req.socket.remoteAddress):(!peer||req.socket.remoteAddress===peer);
  const v2=v2Options?createV2Router({...v2Options,authorize:req=>permitted(req)&&auth(req)>=0,
      notify:async e=>{const short=(x,n)=>Array.from(String(x||"")).slice(0,n).join("");
          return await notify({id:e.id,title:short(e.title||e.appLabel||e.source,96),body:short(e.body||"通知内容由系统提供。",512)})==='accepted_by_windows';
      }}):null;
  const options={headersTimeout:5000,requestTimeout:v2?180000:7500,keepAliveTimeout:1000,maxHeaderSize:4096,connectionsCheckingInterval:1000};
  const listener=async (req,res)=>{
    try {
      if(routePolicy&&req.method==='GET'&&req.url==='/v2/routes'){
        if(!permitted(req))return send(res,403,{error:'peer_not_allowed'});
        if(auth(req)<0)return send(res,401,{error:'unauthorized'});
        return send(res,200,{service:'big-main',port:routePolicy.port,addresses:routePolicy.addresses()});
      }
      if(v2&&v2(req,res))return;
      if(req.method!=='POST'||req.url!=='/v1/notices')return send(res,404,{error:'not_found'});
      if(!permitted(req))return send(res,403,{error:'peer_not_allowed'});
      const key=auth(req);if(key<0)return send(res,401,{error:'unauthorized'});
      const contentType=req.headers['content-type'];
      if(typeof contentType!=='string'||!/^application\/json(?:\s*;\s*charset=utf-8)?$/i.test(contentType))return send(res,415,{error:'json_required'});
      const len=req.headers['content-length'];
      if(typeof len!=='string'||!/^\d{1,4}$/.test(len)||+len<1)return send(res,411,{error:'content_length_required'});
      if(+len>MAX_REQUEST)return send(res,413,{error:'request_too_large'});
      const now=Date.now();
      let bucket=buckets.get(key);if(!bucket||now-bucket.start>60000){bucket={start:now,n:0};buckets.set(key,bucket);}
      if(++bucket.n>maxPerMinute){res.setHeader('Retry-After',String(Math.max(1,Math.ceil((60000-(now-bucket.start))/1000))));return send(res,429,{error:'rate_limited'});}
      if(inFlight>=16)return send(res,503,{error:'busy'});
      inFlight++;
      try{
        const chunks=[];let size=0;
        for await (const chunk of req){size+=chunk.length;if(size>MAX_REQUEST||size>+len)return send(res,413,{error:'request_too_large'});chunks.push(chunk);}
        if(size!==+len)return send(res,400,{error:'incomplete'});
        let n;try{n=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(Buffer.concat(chunks)));}catch{return send(res,400,{error:'invalid_json'});}
        if(!n || Array.isArray(n) || typeof n!=='object' || Object.keys(n).sort().join(',')!=='body,id,title' ||
           typeof n.id!=='string' || !ID.test(n.id) || !validText(n.title,96) || !validText(n.body,512))
          return send(res,400,{error:'invalid_notice'});
        const digest=createHash('sha256').update(JSON.stringify([n.title,n.body])).digest('hex');
        let result;
        db.exec('BEGIN IMMEDIATE');
        try{
          prune.run(now-RETENTION,'pending');
          const known=find.get(n.id);
          if(known)result=known.digest===digest?{status:200,data:{id:n.id,receipt:'duplicate',toast:known.toast}}:{status:409,data:{error:'id_conflict'}};
          else if(count.get().n>=LIMIT)result={status:503,data:{error:'receipt_store_full'}};
          else insert.run(n.id,digest,now);
          db.exec('COMMIT');
        }catch(e){db.exec('ROLLBACK');throw e;}
        if(result)return send(res,result.status,result.data);
        let outcome;
        try{outcome=await notify(n);}catch{outcome='failed';}
        if(!['accepted_by_windows','tray_displayed','suppressed','not_registered','unknown','failed'].includes(outcome))outcome='failed';
        try{mark.run(outcome,n.id,'pending');}catch{outcome='unknown';}
        send(res,201,{id:n.id,receipt:'accepted',toast:outcome});
      } finally { inFlight--; }
    } catch{send(res,500,{error:'receiver_error'});}
  };
  const server=tls?https.createServer({...options,...tls,minVersion:'TLSv1.2'},listener):http.createServer(options,listener);
  server.maxConnections=24;
  server.openSibling=()=>{const sibling=https.createServer({...options,...tls,minVersion:'TLSv1.2'},listener);sibling.maxConnections=24;return sibling;};
  server.on('close',()=>{db.close();if(v2)void v2.close();});
  return server;
};
function directPairAllowed(bind,peer) {
  return typeof bind==="string" && typeof peer==="string" && bind!==peer && isTailnet(bind) && isTailnet(peer);
}
async function run() {
  const bind=process.env.MIXFLIP_NOTICE_BIND?.trim() || '127.0.0.1';
  const automatic=bind==='main-private';
  const peer=automatic?null:(process.env.MIXFLIP_NOTICE_PEER?.trim() || null);
  if(process.platform!=='win32')throw new Error('Windows receiver required');
  let tls=null;
  if(bind!=='127.0.0.1'){
    if(!automatic&&(!directPairAllowed(bind,peer)||!(await verifiedTailnetBind(bind))))throw new Error('Direct private access requires a verified local interface and one explicit peer');
    const cert=process.env.MIXFLIP_NOTICE_CERT_FILE,key=process.env.MIXFLIP_NOTICE_KEY_FILE;
    if(!cert||!key)throw new Error('Direct tailnet bind requires certificate and key files');
    tls={cert:fs.readFileSync(cert),key:fs.readFileSync(key)};
  }
  const tokenFile=process.env.MIXFLIP_NOTICE_TOKEN_FILE;
  if(!tokenFile)throw new Error('MIXFLIP_NOTICE_TOKEN_FILE must name the user ACL-protected token file');
  const source=fs.readFileSync(tokenFile,'utf8').trim();
  const state=path.join(os.homedir(),'AppData','Local','MixFlip.Notices');
  fs.mkdirSync(state,{recursive:true});
  const port=Number(process.env.MIXFLIP_NOTICE_PORT||49190);
  if(!Number.isInteger(port)||port<1024||port>65535)throw new Error('Invalid bind port');
  const inbox=process.env.MIXFLIP_V2_INBOX;
  const mode=process.env.MIXFLIP_V2_FORWARD==='all'?'all':'off';
  const banner=process.env.MIXFLIP_V2_BANNERS==='desktop'?'desktop':'quiet';
  const eventRetentionDays=Number(process.env.MIXFLIP_V2_RETENTION_DAYS||30);
  const active=new Map();let routes=automatic?await network.inventory():[];
  const routePolicy=automatic?{port,peer:(local,remote)=>network.peerAllowed(routes,local,remote),
    addresses:()=>routes.filter(r=>r.kind!=='local'&&active.has(r.ip)).map(r=>r.ip)}:null;
  const server=prep({tokens:[source],dbFile:path.join(state,'receipts.sqlite3'),peer,tls,routePolicy,
    v2Options:inbox?{inbox,notificationMode:mode,bannerMode:banner,eventRetentionDays,
        verifyProvisionedAcl:resolved=>{
          if(path.resolve(inbox).toLowerCase()!==path.resolve(resolved).toLowerCase())return false;
          const out=spawnSync('pwsh.exe',['-NoProfile','-NonInteractive','-File',path.join(__dirname,'New-V2Inbox.ps1'),'-Inbox',resolved],
            {windowsHide:true,encoding:'utf8',timeout:16000,maxBuffer:8192});
          return out.status===0 && String(out.stdout).trim()==='V2_PRIVATE_INBOX_ACL_VERIFIED';
        }}:null});
  if(!automatic){
    server.listen(port,bind);await once(server,'listening');
    process.on('SIGINT',()=>server.close());process.on('SIGTERM',()=>server.close());return;
  }
  server.listen(port,'127.0.0.1');await once(server,'listening');
  let scanning=false,closing=false;
  async function sync(next){
    routes=next;
    for(const [ip,s] of active)if(!next.some(r=>r.ip===ip)){active.delete(ip);s.close();s.closeIdleConnections();}
    for(const route of next){
      if(route.kind==='local'||active.has(route.ip))continue;
      const sibling=server.openSibling();
      try{sibling.listen(port,route.ip);await once(sibling,'listening');active.set(route.ip,sibling);}
      catch{try{sibling.close()}catch{}}
    }
  }
  await sync(routes);
  const sweep=setInterval(async()=>{
    if(scanning||closing)return;
    scanning=true;
    try{await sync(await network.inventory())}catch{}finally{scanning=false;}
  },20000);sweep.unref();
  function end(){
    closing=true;clearInterval(sweep);
    for(const s of active.values()){s.close();s.closeAllConnections();}
    server.close();server.closeAllConnections();
  }
  process.once('SIGINT',end);process.once('SIGTERM',end);
  process.stdout.write('MixFlip Notices: private network listeners ready\n');
}
if(require.main===module)run().catch(()=>{process.stderr.write('MixFlip Notices startup failed (check pairing files, private interfaces, and port).\n');process.exitCode=1;});
module.exports={prep,isTailnet,verifiedTailnetBind,hasKdeReceipt,directPairAllowed};
