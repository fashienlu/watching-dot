if (process.env.WATCHING_DOT_LOCAL_SOURCE_RUN !== 'yes') throw Error('Source export is disabled by default');

const fs=require('fs'),p=require('path'),cp=require('child_process');
const root=__dirname, node=process.execPath, selected=process.argv[2], workers=new Map(), retries=new Map();
if(selected&&!['Desktop','Camera'].includes(selected))throw Error('Invalid role');
const roles=selected?[selected]:['Desktop','Camera'];
const wait=n=>new Promise(r=>setTimeout(r,n));
function trace(msg){try{fs.appendFileSync(p.join(root,selected?'resident-supervisor-'+selected+'.log':'resident-supervisor.log'),new Date().toISOString()+' '+msg+'\n');}catch{}}
function spawn(role){
 const child=cp.spawn(node,[p.join(root,'resident-worker.cjs'),role,...(selected?['split-task']:[])],{cwd:root,stdio:'ignore',windowsHide:true});
 workers.set(role,child);trace(role+' launch pid='+child.pid);
 function exit(code){
  if(workers.get(role)!==child)return;
  workers.delete(role);
  retries.set(role,Date.now()+(code?30000:6000));
  trace(role+' exit code='+code);
 }
 child.once('exit',exit);child.once('error',()=>exit(1));
}
async function loop(){
 trace('supervisor started');
 while(true){
  if(!fs.existsSync(p.join(root,'paused.flag'))){
   for(const r of roles)if((selected||!fs.existsSync(p.join(root,'owned-'+r+'.flag')))&&!workers.has(r)&&(retries.get(r)??0)<=Date.now())spawn(r);
  }
  await wait(3500);
 }
}
loop().catch(e=>{trace('fatal '+e.message);process.exitCode=1});
