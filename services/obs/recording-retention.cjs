if (process.env.WATCHING_DOT_LOCAL_SOURCE_RUN !== 'yes') throw Error('Source export is disabled by default');
const fs=require('node:fs'),p=require('node:path'),cp=require('node:child_process');
const BASE='C:\\WATCHING_DOT_LOCAL\\Recordings\\Managed', UNIT=1024**3, H=3600000, apply=process.argv.includes('--apply');
const fixture=process.argv.includes('--fixture'), root=fixture?p.join(__dirname,'retention-fixture-js'):BASE;
const floor=5*UNIT, migrateOnly=process.argv.includes('--migrate-replay-only');
const simulated=process.argv.find(x=>x.startsWith('--fixture-free='));
if(simulated&&!fixture)throw Error('Cannot simulate D space in production');
let simFree=simulated?Number(simulated.split('=')[1]):null;
if(simFree!==null&&(!Number.isSafeInteger(simFree)||simFree<0))throw Error('Invalid fixture free');
const rules=[
 ['Camera',/^Camera-\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}(?:[ _-]+\d+)?\.mkv$/i,24],
 ['Desktop',/^Desktop-\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}(?:[ _-]+\d+)?\.mkv$/i,2],
 ['Desktop/Replay',/^Replay[ _-]+Desktop-\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}(?:[ _-]+\d+)?\.mkv$/i,336],
];
function captureTime(name){
 const v=/-([0-9]{4})-([0-9]{2})-([0-9]{2})_([0-9]{2})-([0-9]{2})-([0-9]{2})(?:[ _-]+[0-9]+)?\.mkv$/i.exec(name);
 if(!v)return NaN;const [y,m,d,h,min,sec]=v.slice(1).map(Number);
 const t=new Date(y,m-1,d,h,min,sec);
 return t.getFullYear()===y&&t.getMonth()===m-1&&t.getDate()===d&&t.getHours()===h&&t.getMinutes()===min&&t.getSeconds()===sec?t.getTime():NaN;
}
function free(){if(simFree!==null)return simFree;const x=fs.statfsSync(root);return x.bavail*x.bsize;}
function verifyDir(dir){const q=fs.lstatSync(dir);if(q.isSymbolicLink()||!q.isDirectory()||fs.realpathSync.native(dir).toLowerCase()!==dir.toLowerCase())throw Error('Unexpected directory or redirect');}
function log(line){const v=JSON.stringify({at:new Date().toISOString(),...line});console.log(v);if(apply&&!fixture&&(line.deleted||line.error||line.belowFloor))fs.appendFileSync(p.join(__dirname,'retention.log'),v+'\n');}
const lock=p.join(__dirname,fixture?'retention-fixture.lock':'retention-apply.lock');
let fd,finished=false;
function acquire(){
 try{fd=fs.openSync(lock,'wx');}
 catch(e){
  if(e.code!=='EEXIST')throw e;
  try{
   const st=fs.lstatSync(lock);
   if(st.isFile()&&!st.isSymbolicLink()&&Date.now()-st.mtimeMs>300000){
    const pid=Number(fs.readFileSync(lock,'utf8'));
    let dead=false;
    if(Number.isInteger(pid)&&pid>0){try{process.kill(pid,0);}catch(k){dead=k.code==='ESRCH';}}
    const a=fs.lstatSync(lock);
    if(dead&&a.ino===st.ino&&a.mtimeMs===st.mtimeMs){fs.unlinkSync(lock);fd=fs.openSync(lock,'wx');}
   }
  }catch(ex){if(!['ENOENT','EEXIST'].includes(ex.code))throw ex;}
  if(fd===undefined)return false;
 }
 fs.writeSync(fd,String(process.pid));return true;
}
const ps="& { $ErrorActionPreference='Stop'; $f=$env:OBS_RETENTION_FILE; $fi=[IO.FileInfo]::new($f); if(($fi.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw 'redirected media'}; $h=[IO.File]::Open($f,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Delete); try{ $fi.Refresh(); $when=([DateTimeOffset]$fi.LastWriteTimeUtc).ToUnixTimeMilliseconds(); if($h.Length -ne [Int64]$env:OBS_RETENTION_BYTES -or [Math]::Abs($when-[Int64]$env:OBS_RETENTION_MTIME) -gt 2){throw 'changed media'}; [IO.File]::Delete($f) }finally{$h.Dispose()} }";
const ps64=Buffer.from(ps,'utf16le').toString('base64');
const actual=new Set();
function deleteOne(e,reason){
 if(actual.has(e.filepath))return false;
 if(!apply){log({candidate:e.name,bytes:e.st.size,reason});actual.add(e.filepath);if(simFree!==null)simFree+=e.st.size;return true;}
 try{
  verifyDir(p.dirname(e.filepath));
  const st=fs.lstatSync(e.filepath);
  if(!st.isFile()||st.isSymbolicLink()||st.nlink!==1||st.ino!==e.st.ino||st.birthtimeMs!==e.st.birthtimeMs||st.mtimeMs!==e.st.mtimeMs||st.size!==e.st.size||Date.now()-st.mtimeMs<120000)return false;
  cp.execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-EncodedCommand',ps64],{windowsHide:true,timeout:3500,stdio:'pipe',env:{...process.env,OBS_RETENTION_FILE:e.filepath,OBS_RETENTION_BYTES:String(st.size),OBS_RETENTION_MTIME:String(Math.trunc(st.mtimeMs))}});
  if(fs.existsSync(e.filepath))throw Error('Deletion not confirmed');
  actual.add(e.filepath);if(simFree!==null)simFree+=e.st.size;log({deleted:e.name,bytes:st.size,reason});return true;
 }catch(ex){if(ex.code!=='ENOENT')log({error:ex.code||'in-use or changed',file:e.name,reason});return false;}
}
try{
 verifyDir(root);for(const name of ['Camera','Desktop'])verifyDir(p.join(root,name));
 if((apply||migrateOnly)&&!acquire()){log({busy:true});finished=true;}
 if(!finished){
  const desktop=p.join(root,'Desktop'), replay=p.join(desktop,'Replay');
  if(!fs.existsSync(replay)&&(apply||migrateOnly))fs.mkdirSync(replay);
  if(fs.existsSync(replay))verifyDir(replay);
  if(apply||migrateOnly){
   let moved=0,pending=0;
   for(const d of fs.readdirSync(desktop,{withFileTypes:true})){
    if(!d.isFile()||!rules[2][1].test(d.name))continue;
    const src=p.join(desktop,d.name),dst=p.join(replay,d.name), st=fs.lstatSync(src);
    if(!st.isFile()||st.isSymbolicLink()||st.nlink!==1||!st.size||fs.existsSync(dst)){pending++;continue;}
    try{fs.linkSync(src,dst);try{fs.unlinkSync(src);}catch(e){fs.unlinkSync(dst);throw e;}moved++;}
    catch(e){pending++;log({migrationError:e.code||'move failed',file:d.name});}
   }
   if(moved||pending||migrateOnly)log({replayMigrated:moved,replayPending:pending});
   if(migrateOnly){finished=true;if(pending)process.exitCode=2;}
  }
  if(!finished){
   const now=Date.now(), all=[];
   for(const [dir,pattern,hours] of rules){
    const folder=dir==='Desktop/Replay'&&!fs.existsSync(replay)?desktop:p.join(root,dir);
    for(const d of fs.readdirSync(folder,{withFileTypes:true})){
     if(!d.isFile()||!pattern.test(d.name))continue;
     const filepath=p.join(folder,d.name), recordedAt=captureTime(d.name);let st;
     try{st=fs.lstatSync(filepath);}catch(e){if(e.code==='ENOENT')continue;throw e;}
     if(!st.isFile()||st.isSymbolicLink()||st.nlink!==1||!st.size||!Number.isFinite(recordedAt)||now-recordedAt<120000||now-st.mtimeMs<120000)continue;
     all.push({dir,filepath,name:d.name,st,recordedAt,hours});
    }
   }
   all.sort((a,b)=>a.recordedAt-b.recordedAt||a.name.localeCompare(b.name));
   let hypot=free();
   if(hypot<floor){
    for(const e of all){
     if((apply?free():hypot)>=floor)break;
     if(e.dir==='Desktop'&&deleteOne(e,'space-under-5GiB')&&!apply)hypot+=e.st.size;
    }
   }
   for(const e of all)if(now-e.recordedAt>=e.hours*H)deleteOne(e,'age');
   const remaining=free();log({freeGiB:Math.round(remaining/UNIT*100)/100,belowFloor:remaining<floor,floorGiB:5,mode:apply?'apply':'dry run'});
  }
 }
}catch(e){log({error:e.message});process.exitCode=1}
finally{if(fd!==undefined){try{fs.closeSync(fd)}finally{try{fs.unlinkSync(lock)}catch(e){if(e.code!=='ENOENT')throw e;}}}}
