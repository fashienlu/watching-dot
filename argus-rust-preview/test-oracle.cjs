const fs=require('node:fs'),cp=require('node:child_process'),path=require('node:path'),assert=require('node:assert/strict');
const {DatabaseSync}=require('node:sqlite');
const mode=process.argv[2]||'ready';
const dir=path.join(__dirname,'fixtures'), now=1797230000000;
const net=path.join(dir,'netstat.txt'), mock=path.join(dir,'mock.cjs');
const exe=path.join(__dirname,'target','release','argus-collector-preview.exe');
if(!process.argv.includes('--worker')){
 for(const m of ['ready','error','stale']){
  const args=['--fixture-once',process.execPath,mock,net,'107',String(now)];
  const options={cwd:__dirname,encoding:'utf8',env:{...process.env,ARGUS_FIXTURE:m}};
  const actual=JSON.parse(cp.execFileSync(exe,args,options));
  const expected=JSON.parse(cp.execFileSync(process.execPath,[__filename,m,'--worker'],options));
  assert.deepEqual(actual.out,expected);
  const s=actual.out.snapshot;
  assert.equal(s.status,m==='stale'?'unavailable':'ready');
  if(m!=='stale'){assert.equal(s.services['obs-desktop'].processes,3);assert.equal(s.services['obs-camera'].cpu,null);}
  console.log('legacy worker JSON and SQLite parity: '+m);
 }
 for (const [mode,flag,expected] of [['rust-good',true,true],['rust-good',false,false],['rust-spoof',true,false],['rust-wrongpid',true,false],['ready',true,true]]) {
  const args=['--fixture-once',process.execPath,mock,net,'107',String(now),...(flag?['--recognize-runtime-rust']:[])];
  const actual=JSON.parse(cp.execFileSync(exe,args,{cwd:__dirname,encoding:'utf8',env:{...process.env,ARGUS_FIXTURE:mode}}));
  assert.equal(Boolean(actual.out.snapshot.services.receiver),expected);
  console.log('receiver PID/path fixture: '+mode+' accepted='+expected);
 }
 return;
}
const t=fs.mkdtempSync(path.join(__dirname,'build-tmp','node-oracle-'));
fs.mkdirSync(path.join(t,'data'));
const dbPath=path.join(t,'data','argus-resource-history.sqlite');
const db=new DatabaseSync(dbPath);
db.exec('PRAGMA journal_mode=WAL; CREATE TABLE resource_samples(at INTEGER PRIMARY KEY, series TEXT NOT NULL)');
db.prepare("INSERT INTO resource_samples(at,series) VALUES(?,'{}')").run(now-86400001);db.close();
for(const name of ['argus-metrics.cjs','argus-monitor-worker.cjs'])fs.copyFileSync(path.join(__dirname,'..',name),path.join(t,name));
const spawn=cp.spawn;
cp.spawn=(e,a,o)=>{assert.match(e,/Argus[\\/]argus\.exe$/);assert.deepEqual(a,['--mcp']);return spawn(process.execPath,[mock],o)};
cp.execFile=(e,a,o,callback)=>{assert.match(e,/netstat\.exe$/);assert.deepEqual(a,['-ano','-p','tcp']);setImmediate(()=>callback(null,fs.readFileSync(net,'utf8')));};
const read=fs.readFileSync;
fs.readFileSync=(p,...args)=>String(p).endsWith('desktop-notifier.pid')?'107':read(p,...args);
Date.now=()=>now;
require(path.join(t,'argus-monitor-worker.cjs'));
const out=path.join(t,'data','argus-live.json');
let attempts=0;
const timer=setInterval(()=>{
 const snapshot=JSON.parse(read(out,'utf8'));
 if(snapshot.status==='loading'&&++attempts<50)return;
 clearInterval(timer);
 const c=new DatabaseSync(dbPath,{readOnly:true});
 const history=c.prepare('SELECT at,series FROM resource_samples ORDER BY at').all().map(r=>({at:r.at,series:JSON.parse(r.series)}));
 c.close();
 console.log(JSON.stringify({snapshot,history}));process.exit(snapshot.status==='loading'?1:0);
},100);
