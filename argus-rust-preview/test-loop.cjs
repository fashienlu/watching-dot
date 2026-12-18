const fs=require('node:fs'), cp=require('node:child_process'), path=require('node:path'), assert=require('node:assert/strict');
const {DatabaseSync}=require('node:sqlite');
const root=__dirname, work=path.join(root,'build-tmp'), fixtures=path.join(root,'fixtures');
const net=path.join(fixtures,'netstat.txt'), mock=path.join(fixtures,'mock.cjs');
const name='loop-'+Date.now();
const dest=path.join(work,name);
const base=path.join(work,name+'-old');
const rmark=path.join(work,name+'-rust.try');
const nmark=path.join(work,name+'-node.try');
const end='45000';
function args(label){return ['--fixture-loop',label,process.execPath,mock,net,'107',end]}
function history(dest){
 const db=new DatabaseSync(path.join(dest,'argus-resource-history.sqlite'),{readOnly:true});
 const rr=db.prepare('SELECT at,series FROM resource_samples ORDER BY at').all().map(r=>({at:r.at,series:JSON.parse(r.series)}));
 db.close();
 return rr;
}
function launch(exe,a,marker){
 return new Promise((ok,no)=>cp.execFile(exe,a,{cwd:root,encoding:'utf8',env:{...process.env,ARGUS_FIXTURE:'loop',ARGUS_MARKER:marker}},(e,out,err)=>e?no(Error(String(e)+' '+err)):ok(JSON.parse(out))));
}
async function compare(){
 const exe=path.join(root,'target','release','argus-collector-preview.exe');
 const rust=await launch(exe,args(name),rmark);
 const old=await launch(process.execPath,[__filename,'worker',base],nmark);
 assert.equal(rust.unavailable,1);
 assert.equal(rust.ready,2);
 assert.equal(rust.historyRows,2);
 assert.equal(rust.attemptsMs.length,3);
 for(let i=0;i<3;i++) assert.ok(Math.abs(rust.attemptsMs[i]-old.attemptsMs[i])<=300,[rust.attemptsMs,old.attemptsMs]);
 assert.deepEqual(rust.attemptsMs.map((n,i)=>n-[1500,30000,40000][i]).map(n=>Math.abs(n)<300),[true,true,true]);
 assert.deepEqual(old.states,['loading','unavailable','ready']);
 const rh=history(dest), nh=history(path.join(base,'data'));
 assert.deepEqual(rh.map(r=>r.series),nh.map(r=>r.series));
 console.log('controlled clock legacy parity: first poll 1.5 s, one unavailable, backoff skips 10/20 s, recovery at 30/40 s, identical two history rows');
 const restarted=await launch(exe,args(name),rmark);
 const after=history(dest);
 assert.deepEqual(after.slice(0,2),rh);
 assert.ok(restarted.historyRows>=5);
 console.log('restart: previous two SQLite rows exact; new rows appended');
}
function worker(){
 const dir=process.argv[3]; fs.mkdirSync(dir); const data=path.join(dir,'data');fs.mkdirSync(data);
 for(const n of ['argus-monitor-worker.cjs','argus-metrics.cjs'])fs.copyFileSync(path.join(root,'..',n),path.join(dir,n));
 const originalNow=Date.now, start=originalNow();
 const timer=setInterval, timeout=setTimeout, elapsed=()=>4*(originalNow()-start);
 global.setInterval=(f,ms,...a)=>timer(f,[10000,1200].includes(ms)?ms/4:ms,...a);
 global.setTimeout=(f,ms,...a)=>timeout(f,ms===1500?ms/4:ms,...a);
 Date.now=()=>start+elapsed();
 const spawn=cp.spawn;
 cp.spawn=(e,a,o)=>spawn(process.execPath,[mock],o);
 cp.execFile=(e,a,o,cb)=>setImmediate(()=>cb(null,fs.readFileSync(net,'utf8')));
 const read=fs.readFileSync;
 fs.readFileSync=(p,...a)=>String(p).endsWith('desktop-notifier.pid')?'107':read(p,...a);
 const attemptsMs=[],states=[];
 const actualSend=cp.spawn;
 cp.spawn=(...a)=>{
  const c=actualSend(...a); const write=c.stdin.write.bind(c.stdin);
  c.stdin.write=(d,...rest)=>{if(JSON.parse(d).method==='initialize')attemptsMs.push(elapsed()); return write(d,...rest);};return c;
 };
 const counter=new Map();
 const setint=global.setInterval;
 global.setInterval=(f,ms,...a)=>setint(()=>{if(ms===10000)counter.set('cycle',elapsed());f();},ms,...a);
 // First failed collector creates a new process on recovery. The same third poll is
 // observed via tool call, minus the fixed first 500 ms handshake only on new sessions.
 const observe=cp.spawn;
 cp.spawn=(...a)=>{
  const c=observe(...a);const write=c.stdin.write.bind(c.stdin);
  let own=false;
  c.stdin.write=(d,...tail)=>{const j=JSON.parse(d);if(j.params?.name==='get_overview'){if(own)attemptsMs.push(counter.get('cycle'));own=true;}return write(d,...tail);};
  return c;
 };
 require(path.join(dir,'argus-monitor-worker.cjs'));
 timer(()=>{const s=JSON.parse(read(path.join(data,'argus-live.json'),'utf8')).status;if(states.at(-1)!==s)states.push(s)},25);
 timeout(()=>{console.log(JSON.stringify({attemptsMs,states}));process.exit(0);},Number(end)/4);
}
if(process.argv[2]==='worker')worker();else compare().catch(e=>{console.error(e);process.exitCode=1});
