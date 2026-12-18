if (process.env.WATCHING_DOT_LOCAL_SOURCE_RUN !== 'yes') throw Error('Source export is disabled by default');

'use strict';
const fs=require('node:fs'), p=require('node:path'), c=require('node:crypto'), net=require('node:net');
const {spawn,execFile}=require('node:child_process');
const here=__dirname, root=p.dirname(here), home=p.resolve(root,'..');
const wsConfig=p.join(root,'Desktop/config/obs-studio/plugin_config/obs-websocket/config.json');
const profile=p.join(root,'Desktop/config/obs-studio/basic/profiles/Desktop');
const encoderPath=p.join(profile,'streamEncoder.json'), servicePath=p.join(profile,'service.json');
const marker=p.join(here,'owner.json'), configPath=p.join(here,'mediamtx.yml'), flag=p.join(here,'enabled.flag');
const desktopHold=p.join('C:/WATCHING_DOT_LOCAL','service-console/data/obs-desktop.hold');
const media=p.join(root,'camera-live/mediamtx.exe');
const expected={server:'rtmp://127.0.0.1:19563/desktop',key:'',use_auth:false};
const mode='rtmp_custom', profileJSON=JSON.stringify({rate_control:'CBR',bitrate:2400,keyint_sec:2,preset:'ultrafast',profile:'baseline',tune:'zerolatency'});
const listenPorts=[19563,48988], networkInputs=['127.0.0.1:19563','127.0.0.1:48988'];
const cfg=[
 'logLevel: info','logDestinations: [stdout]','logStructured: false','rtsp: false','webrtc: false','srt: false','moq: false','api: false','metrics: false','pprof: false','playback: false','rtmp: true','rtmpEncryption: "no"','rtmpAddress: 127.0.0.1:19563','hls: true','hlsAddress: 127.0.0.1:48988','hlsEncryption: false','hlsAllowOrigins: []','hlsAlwaysRemux: false','hlsVariant: fmp4','hlsSegmentCount: 4','hlsSegmentDuration: 1s','hlsMuxerCloseAfter: 25s','authMethod: internal','authInternalUsers:','  - user: any','    pass:','    ips: [127.0.0.1/32]','    permissions:','      - action: publish','        path: desktop','      - action: read','        path: desktop','paths:','  desktop:','    source: publisher','    overridePublisher: false','    record: false',''].join('\n');
const blankPrior={streamServiceType:'rtmp_common',streamServiceSettings:{}};
let relay=null, ws=null, stop=false, state=null, busy=false,statusAt=0;
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const read=f=>JSON.parse(fs.readFileSync(f,'utf8'));
function write(f,obj){fs.writeFileSync(f,typeof obj==='string'?obj:JSON.stringify(obj));}
function owned(s){return s.streamServiceType===mode&&s.streamServiceSettings?.server===expected.server&&String(s.streamServiceSettings?.key??'')==='';}
function blank(s){return s.streamServiceType===blankPrior.streamServiceType&&Object.keys(s.streamServiceSettings||{}).every(k=>['_desktop_live_restore','_benchmark_restore'].includes(k)&&Object.keys(s.streamServiceSettings[k]||{}).length===0);}
function enabled(){try { const f=fs.lstatSync(flag);return f.isFile()&&!f.isSymbolicLink(); }catch{return false;}}
function record(stateCode){const now=Date.now();if(state===stateCode&&now-statusAt<5800)return;state=stateCode;statusAt=now;const f=p.join(here,'status.json'), tmp=f+'.next';write(tmp,{at:now,active:state==='streaming',reason:state,state,mode:'native-x264-2400',url:state==='streaming'?'/desktop/':null});fs.renameSync(tmp,f);}
function exe(exe,args){return new Promise((r,j)=>execFile(exe,args,{windowsHide:true,encoding:'utf8',timeout:5500},(e,x)=>e?j(e):r(x)));}
function dial(port){return new Promise(r=>{const s=net.connect(port,'127.0.0.1');const end=success=>{s.destroy();r(success);};s.once('error',()=>end(false));s.once('connect',()=>end(true));s.setTimeout(500,()=>end(false));});}
async function checkedPorts(pid){
 const rows=(await exe('netstat.exe',['-ano'])).split(/\r?\n/).map(s=>s.trim().split(/\s+/)).filter(x=>x.at(-1)===String(pid));
 return networkInputs.every(a=>rows.some(r=>r[0]==='TCP'&&r[1]===a))&&rows.every(r=>r[0]==='TCP'&&networkInputs.includes(r[1]));
}
function stopRelay(){if(relay){try{relay.kill();}catch{}relay=null;}}
async function startRelay(){
 if(relay&&!relay.exitCode&&relay.exitCode===null&&!relay.killed)return;
 if((await Promise.all(listenPorts.map(dial))).some(Boolean))throw Error('ports in use');
 if(!fs.existsSync(configPath))fs.writeFileSync(configPath,cfg,{flag:'wx'});
 if(fs.readFileSync(configPath,'utf8')!==cfg)throw Error('relay config changed');
 const file=p.join(here,'relay.log');
 if(fs.existsSync(file)&&fs.statSync(file).size>5*1024*1024)fs.renameSync(file,p.join(here,'relay.previous.log'));
 const f=fs.openSync(file,'a');
 try{relay=spawn(media,[configPath],{cwd:here,env:Object.fromEntries(Object.entries(process.env).filter(([k])=>!/^MTX_/i.test(k))),windowsHide:true,stdio:['ignore',f,f]});relay.on('error',()=>{});}finally{fs.closeSync(f);}
 try{
  for(let i=0;i<22;i++){if((await Promise.all(listenPorts.map(dial))).every(Boolean)&&await checkedPorts(relay.pid))return;await wait(150);}
  throw Error('local-only listeners not verified');
 }catch(e){stopRelay();throw e;}
}
function rawObs(){
 const x=read(wsConfig);if(x.server_port!==28615||!x.auth_required||!x.server_password)throw Error('managed Desktop WS config mismatch');
 const socket=new WebSocket('ws://127.0.0.1:28615'), pending=new Map();let ready=false,id=0,resolveOpen,rejectOpen;
 const open=new Promise((a,b)=>{resolveOpen=a;rejectOpen=b;});const deadline=setTimeout(()=>{socket.close();rejectOpen(Error('OBS not ready'));},3000);
 const hash=s=>c.createHash('sha256').update(s).digest('base64');
 socket.addEventListener('message',({data})=>{const m=JSON.parse(data),d=m.d;
  if(m.op===0&&d.authentication){const a=d.authentication;socket.send(JSON.stringify({op:1,d:{rpcVersion:1,eventSubscriptions:0,authentication:hash(hash(x.server_password+a.salt)+a.challenge)}}));}
  else if(m.op===2){clearTimeout(deadline);ready=true;resolveOpen();}
  else if(m.op===7){const h=pending.get(d.requestId);if(h){pending.delete(d.requestId);clearTimeout(h.timer);d.requestStatus.result?h.a(d.responseData||{}):h.b(Error(h.type+' '+d.requestStatus.code));}}
 });
 socket.addEventListener('error',()=>{clearTimeout(deadline);rejectOpen(Error('OBS unavailable'));});
 socket.addEventListener('close',()=>{ready=false;for(const r of pending.values()){clearTimeout(r.timer);r.b(Error('OBS disconnected'));}pending.clear();});
 return {close:()=>{if(socket.readyState<2)socket.close();},isClosed:()=>socket.readyState>=2,request:async(type,data)=>{if(!ready)await open;return new Promise((a,b)=>{const requestId=String(++id);const timer=setTimeout(()=>{pending.delete(requestId);b(Error(type+' timeout'));},3500);pending.set(requestId,{a,b,type,timer});socket.send(JSON.stringify({op:6,d:{requestType:type,requestId,...(data?{requestData:data}:{})}}));});}};
}
function client(){if(!ws||ws.isClosed())ws=rawObs();return ws.request;}
async function rollback(q){
 const s=await q('GetStreamServiceSettings'), stream=await q('GetStreamStatus');
 if(!fs.existsSync(marker))return;
 const data=read(marker);if(data.version!==1||data.profile!==profileJSON)throw Error('ownership changed');
 if(!owned(s)&&!blank(s))throw Error('stream service no longer owned');
 if(owned(s)&&(stream.outputActive||stream.outputReconnecting)){
  await q('StopStream');
  for(let i=0;i<30;i++){const t=await q('GetStreamStatus');if(!t.outputActive&&!t.outputReconnecting)break;await wait(130);}
  const t=await q('GetStreamStatus');if(t.outputActive||t.outputReconnecting)throw Error('cannot confirm stop');
 }
 if(owned(s)){await q('SetStreamServiceSettings',{...blankPrior,streamServiceSettings:{_desktop_live_restore:null}});}
 if(!blank(await q('GetStreamServiceSettings')))throw Error('cannot restore blank service');
 const empty=JSON.stringify({settings:{},type:blankPrior.streamServiceType},null,4);write(servicePath,empty);
 const b=servicePath+'.bak';if(fs.existsSync(b)){const old=read(b);if(owned({streamServiceType:old.type,streamServiceSettings:old.settings}))write(b,empty);}
 if(fs.existsSync(encoderPath)){if(fs.readFileSync(encoderPath,'utf8')!==profileJSON)throw Error('encoder file changed');fs.unlinkSync(encoderPath);}
 fs.unlinkSync(marker);
}
async function ensure(){
 if(busy)return;busy=true;
 try{
  const wants=enabled()&&!fs.existsSync(desktopHold);
  if(!wants&&!fs.existsSync(marker)){stopRelay();record('disabled');return;}
  const q=client(), rec=await q('GetRecordStatus');
  if(!wants||!rec.outputActive){try{if(fs.existsSync(marker))await rollback(q);}finally{stopRelay();}record(wants?'awaiting-recording':'disabled');return;}
  const s=await q('GetStreamServiceSettings'), stream=await q('GetStreamStatus');
  if(!blank(s)&&!(fs.existsSync(marker)&&owned(s))){stopRelay();record('occupied');return;}
  if((stream.outputActive||stream.outputReconnecting)&&!(fs.existsSync(marker)&&owned(s))){stopRelay();record('occupied');return;}
  if(!enabled()||fs.existsSync(desktopHold))return;
  if(fs.existsSync(encoderPath)&&(!fs.existsSync(marker)||fs.readFileSync(encoderPath,'utf8')!==profileJSON)){stopRelay();record('encoder-conflict');return;}
  await startRelay();
  if(!enabled()||fs.existsSync(desktopHold)){stopRelay();return;}
  if(!fs.existsSync(marker)){fs.writeFileSync(marker,JSON.stringify({version:1,profile:profileJSON}),{flag:'wx'});}
  if(!fs.existsSync(encoderPath))fs.writeFileSync(encoderPath,profileJSON,{flag:'wx'});
  if(!owned(s)){await q('SetStreamServiceSettings',{streamServiceType:mode,streamServiceSettings:expected});}
  if(!owned(await q('GetStreamServiceSettings')))throw Error('destination verification failed');
  if(!stream.outputActive&&!stream.outputReconnecting){await q('StartStream');}
  const current=await q('GetStreamStatus'); if(current.outputActive&&!current.outputReconnecting&&current.outputBytes>0){record('streaming');}else{record('starting');}
 }catch(e){record('unavailable'); if(!enabled())stopRelay();}
 finally{busy=false;}
}
async function daemon(){
 process.on('SIGINT',()=>{stop=true;});process.on('SIGTERM',()=>{stop=true;});process.on('exit',stopRelay);
 try{while(!stop){await ensure();await wait(3000);}}
 finally{try{if(fs.existsSync(marker))await rollback(client());}catch{}stopRelay();ws?.close();record('disabled');}
}
async function check(){
 if(enabled()||fs.existsSync(marker))throw Error('producer already enabled or owned');
 if(fs.readFileSync(configPath,'utf8')!==cfg)throw Error('config mismatch');
 if(!fs.existsSync(media))throw Error('relay missing');
 if((await Promise.all(listenPorts.map(dial))).some(Boolean))throw Error('ports occupied');
 const q=client();try{const rec=await q('GetRecordStatus'),live=await q('GetStreamStatus');if(!rec.outputActive||live.outputActive)throw Error('unexpected OBS outputs');if(!blank(await q('GetStreamServiceSettings')))throw Error('unexpected standalone stream settings');}finally{ws?.close();}
 console.log('DORMANT READY');
}
module.exports={cfg,expected,enabled,record};
if(require.main===module){(async()=>{if(process.argv[2]==='write-config'){if(!fs.existsSync(configPath))fs.writeFileSync(configPath,cfg,{flag:'wx'});else if(fs.readFileSync(configPath,'utf8')!==cfg)throw Error('config mismatch');}
 else if(process.argv[2]==='check')await check();else if(process.argv[2]==='daemon')await daemon();else throw Error('Unknown action');})().catch(e=>{console.error(e.message);process.exitCode=1;});}
