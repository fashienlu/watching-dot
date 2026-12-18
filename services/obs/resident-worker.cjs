if (process.env.WATCHING_DOT_LOCAL_SOURCE_RUN !== 'yes') throw Error('Source export is disabled by default');

const fs=require('fs'), p=require('path'), cp=require('child_process'), net=require('net'), c=require('crypto');
const rootPlaceholder=()=>require('path').resolve('C:/WATCHING_DOT_LOCAL/obs-dual-capture');
const home=process.env.USERPROFILE, old=p.join(rootPlaceholder(),'obs-vendor-install','portable'), root=rootPlaceholder(), runId=new Date().toISOString().replace(/[:.]/g,'-');

const target='C:\\WATCHING_DOT_LOCAL\\Recordings\\Managed';
const D_FLOOR=5*1024**3;
const dStaging=p.join(target,'.recorder-staging');
const runName=/^\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}-\d{3}Z$/;
const mediaName=/^(Replay[ _-]+)?(Desktop|Camera)-\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2}(?:[ _-]+\d+)?\.mkv$/i;
function exactFolder(folder){
 const stat=fs.lstatSync(folder);
 if(!stat.isDirectory()||stat.isSymbolicLink()||fs.realpathSync.native(folder).toLowerCase()!==folder.toLowerCase())throw Error('Recording path redirected');
 return folder;
}
function writableFolder(folder){
 exactFolder(folder);
 const filename=p.join(folder,'.obs-direct-probe-'+process.pid+'-'+c.randomBytes(8).toString('hex')+'.tmp');
 let fd;
 try{fd=fs.openSync(filename,'wx');fs.writeSync(fd,Buffer.of(1));}
 finally{if(fd!==undefined){fs.closeSync(fd);fs.unlinkSync(filename);}}
}
function secureMake(folder){
 try{fs.mkdirSync(folder);}catch(e){if(e.code!=='EEXIST')throw e;}
 return exactFolder(folder);
}
function isRole(name){return name==='Desktop'||name==='Camera';}
function directFolder(name){
 if(!isRole(name))throw Error('Unexpected OBS storage role');
 exactFolder(target);exactFolder(dStaging);
 const base=exactFolder(p.join(target,name));writableFolder(base);
 if(name==='Desktop')writableFolder(p.join(base,'Replay'));
 const run=runId;
 if(!runName.test(run))throw Error('Unexpected recording run folder');
 const runFolder=secureMake(p.join(dStaging,run));
 const folder=secureMake(p.join(runFolder,name));writableFolder(folder);
 return folder;
}
function sameFile(a,b){return a.isFile()&&b.isFile()&&!a.isSymbolicLink()&&!b.isSymbolicLink()&&a.ino===b.ino&&a.birthtimeMs===b.birthtimeMs&&a.mtimeMs===b.mtimeMs&&a.size===b.size;}
function moveClosed(src,dst,size){
 const statement="$ErrorActionPreference='Stop'; $a=$env:OBS_MOVE_SOURCE; $b=$env:OBS_MOVE_DEST; if([IO.Path]::GetPathRoot($a) -ine [IO.Path]::GetPathRoot($b)){throw 'Cross-volume move not allowed'}; $h=[IO.File]::Open($a,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Delete); try{if($h.Length -ne [Int64]$env:OBS_MOVE_SIZE){throw 'Recording size changed'}; [IO.File]::Move($a,$b)}finally{$h.Dispose()}";
 return new Promise((resolve,reject)=>cp.execFile('powershell.exe',['-NoProfile','-NonInteractive','-Command',statement],{encoding:'utf8',timeout:6000,windowsHide:true,env:{...process.env,OBS_MOVE_SOURCE:src,OBS_MOVE_DEST:dst,OBS_MOVE_SIZE:String(size)}},e=>e?reject(e):resolve()));
}
async function archiveDirect(r,final=false){
 const role=r.m.name;if(!isRole(role))throw Error('Invalid archive role');
 const medium=exactFolder(p.join(target,role));
 const replay=role==='Desktop'?exactFolder(p.join(medium,'Replay')):null;
 const staged=exactFolder(dStaging), left=new Map();
 const runs=(await fs.promises.readdir(staged,{withFileTypes:true})).filter(x=>x.isDirectory()&&runName.test(x.name));
 for(const entry of runs){
  const run=p.join(staged,entry.name), folder=p.join(run,role);
  let files;
  try{
   exactFolder(run);exactFolder(folder);
   files=(await fs.promises.readdir(folder,{withFileTypes:true})).flatMap(x=>{
    const t=x.isFile()&&mediaName.exec(x.name);
    return t&&t[2].toLowerCase()===role.toLowerCase()&&(!t[1]||replay)?[{name:x.name,replay:!!t[1]}]:[];
   });
  }catch(e){if(e.code==='ENOENT')continue;throw e;}
  const current=folder.toLowerCase()===r.folder.toLowerCase();
  const newest=current&&!final?files.filter(x=>!x.replay).map(x=>x.name).sort().at(-1):null;
  for(const file of files){
   if(file.name===newest)continue;
   const src=p.join(folder,file.name), dst=p.join(file.replay?replay:medium,file.name);
   try{
    const st=await fs.promises.lstat(src);
    if(!st.isFile()||st.isSymbolicLink()||st.nlink!==1||!st.size)continue;
    left.set(src,st);
    const prev=r.directCarry.get(src);
    if(!final&&(!prev||!sameFile(prev,st)||Date.now()-st.mtimeMs<3500))continue;
    if(fs.existsSync(dst))continue;
    const recheck=await fs.promises.lstat(src);
    if(!sameFile(st,recheck))continue;
    await moveClosed(src,dst,st.size);
    left.delete(src);log('archivedOnD',{file:dst,bytes:st.size});
   }catch(e){if(!['ENOENT','EEXIST'].includes(e.code)){const last=r.moveWarnings.get(src)||0;if(Date.now()-last>60000){r.moveWarnings.set(src,Date.now());log('archiveMoveDeferred',{role,file:file.name,code:e.code||'verification'});}}}
  }
  if(!current){try{await fs.promises.rmdir(folder);await fs.promises.rmdir(run);}catch(e){if(!['ENOTEMPTY','ENOENT','EACCES','EPERM'].includes(e.code))throw e;}}
 }
 r.directCarry=left;
}

async function archive(final=false){for(const r of a)await archiveDirect(r,final);}

const adb=p.join(process.env.LOCALAPPDATA,'Android/Sdk/platform-tools/adb.exe'), scr=p.join('C:/WATCHING_DOT_LOCAL','vendor','scrcpy.exe');
const sleep=ms=>new Promise(r=>setTimeout(r,ms)), log=(kind,data)=>(console.log(JSON.stringify({kind,...data})),fs.appendFileSync(p.join(root,'resident-worker.jsonl'),JSON.stringify({kind,...data})+'\n')), modes=[{name:'Desktop',port:28615,w:3840,h:1080,fps:30,bitrate:8000,audio:2},{name:'Camera',port:28616,w:1920,h:1080,fps:15,bitrate:4000,audio:1}];
const exe='obs64.exe', minFree=3*1024**3, device='PHONE_ADDRESS_NOT_CONFIGURED', port=28618, pipe='\\\\.\\pipe\\DotObsDual28617';
let grab; let a=[], sockets=[], servers=[], child, streamBytes=0, streamLog='', audioPeak={}, captureStats=[];
const hash=s=>c.createHash('sha256').update(s).digest('base64');
const write=(f,s)=>{fs.mkdirSync(p.dirname(f),{recursive:true});fs.writeFileSync(f,s);};
const query=(cmd)=>cp.execFileSync('powershell.exe',['-NoProfile','-Command',cmd],{windowsHide:true,encoding:'utf8',timeout:6000}).trim();
function setup(m){
 const dir=p.join(root,m.name), d=p.join(dir,'config/obs-studio'), folder=directFolder(m.name), outputPath=folder.replace(/\\/g,'/');
 for(const key of ['bin','data','obs-plugins']) if(!fs.existsSync(p.join(dir,key)))fs.cpSync(p.join(old,key),p.join(dir,key),{recursive:true});
 const u=p.join(d,'user.ini');write(u,'[General]\nFirstRun=true\n[Basic]\nProfile='+m.name+'\nProfileDir='+m.name+'\n[BasicWindow]\nPreviewEnabled=true\nSysTrayEnabled=true\nSysTrayWhenStarted=true\n');
 const isPC=m.name==='Desktop'; const desktopX264=isPC&&fs.existsSync(p.join(root,'desktop-x264-trial.flag'));
 write(p.join(d,'basic/profiles',m.name,'basic.ini'),[
 '[General]','Name='+m.name,'','[Video]','BaseCX='+m.w,'BaseCY='+m.h,'OutputCX='+(isPC&&m.w===3840&&m.h===1080?2880:m.w),'OutputCY='+(isPC&&m.w===3840&&m.h===1080?810:m.h),'FPSType=1','FPSInt='+m.fps,'','[Audio]','SampleRate=48000','ChannelSetup=Stereo','','[Output]','Mode=Advanced','FilenameFormatting='+m.name+'-%CCYY-%MM-%DD_%hh-%mm-%ss','','[AdvOut]','RecType=Standard','RecFilePath='+outputPath,'FFOutputToFile=true','FFFilePath='+outputPath,'RecFormat2=mkv','RecEncoder='+(desktopX264?'obs_x264':'h264_texture_amf'),'RecAudioEncoder=ffmpeg_aac','RecTracks='+(isPC?7:1),'Track1Bitrate=128','Track2Bitrate=128','Track3Bitrate=128','RecSplitFile=true','RecSplitFileType=Time','RecSplitFileTime=30','RecRB='+isPC,'RecRBTime=60','RecRBSize=160','RecRBPrefix=Replay','RecRBStreamOutput=false','','[SimpleOutput]','FilePath='+outputPath,'','[Hotkeys]','ReplayBuffer={"ReplayBuffer.Save":[{"shift":true,"control":true,"alt":true,"key":"OBS_KEY_S"}]}'].join('\n')+'\n');
 write(p.join(d,'basic/profiles',m.name,'recordEncoder.json'),JSON.stringify(desktopX264?{rate_control:'CBR',bitrate:m.bitrate,preset:'veryfast',profile:'high',keyint_sec:2}:{rate_control:'CBR',bitrate:m.bitrate,preset:'balanced',keyint_sec:2,pre_analysis:false}));
 const pass=c.randomBytes(21).toString('hex');write(p.join(d,'plugin_config/obs-websocket/config.json'),JSON.stringify({server_enabled:true,server_port:m.port,auth_required:true,server_password:pass,alerts_enabled:false,first_load:false}));
 const pcb=cp.spawn(p.join(dir,'bin/64bit',exe),['--portable','--multi','--disable-shutdown-check','--minimize-to-tray','--profile',m.name],{cwd:p.join(dir,'bin/64bit'),windowsHide:false,stdio:'ignore'});
 pcb.on('error',e=>log('obsSpawn',{name:m.name,error:e.message}));return {dir,d,folder,pcb,pass,m,directCarry:new Map(),moveWarnings:new Map()};
}
async function connect(r){
 for(let attempt=0;attempt<24;attempt++){
 const ws=new WebSocket('ws://127.0.0.1:'+r.m.port), pending=new Map();let n=0;
 const ready=await new Promise(resolve=>{
 ws.addEventListener('error',()=>resolve(false),{once:true});setTimeout(()=>resolve(false),1500).unref();
 ws.addEventListener('message',e=>{const f=JSON.parse(e.data);if(f.op===0){const {salt,challenge}=f.d.authentication;ws.send(JSON.stringify({op:1,d:{rpcVersion:1,authentication:hash(hash(r.pass+salt)+challenge),eventSubscriptions:0}}));}
 if(f.op===2)resolve(true);
 if(f.op===5&&f.d.eventType==='InputVolumeMeters')for(const i of f.d.eventData.inputs){if(i.inputName.startsWith('Dot '))audioPeak[i.inputName]=Math.max(audioPeak[i.inputName]??0,...i.inputLevelsMul.flat().filter(Number.isFinite));}
 if(f.op===7){const v=pending.get(f.d.requestId);if(v){pending.delete(f.d.requestId);f.d.requestStatus.result?v.resolve(f.d.responseData??{}):v.reject(Error(f.d.requestType+': '+JSON.stringify(f.d.requestStatus)));}}});});
 if(ready){r.ws=ws;r.req=(requestType,requestData={})=>new Promise((resolve,reject)=>{const requestId='r'+ ++n;pending.set(requestId,{resolve,reject});ws.send(JSON.stringify({op:6,d:{requestType,requestId,requestData}}));setTimeout(()=>{if(pending.delete(requestId))reject(Error(requestType+' timeout'))},5000).unref();});return r;}
 ws.close();await sleep(500);
 }throw Error(r.m.name+' OBS not ready');
}
async function input(r,scene,name,kind,settings,track){
 const list=(await r.req('GetInputList')).inputs;
 let x;
 if(list.some(i=>i.inputName===name)){
 await r.req('SetInputSettings',{inputName:name,inputSettings:settings,overlay:false});
 try{x=await r.req('GetSceneItemId',{sceneName:scene,sourceName:name});}
 catch{x=await r.req('CreateSceneItem',{sceneName:scene,sourceName:name,sceneItemEnabled:true});}
 }else{x=await r.req('CreateInput',{sceneName:scene,inputName:name,inputKind:kind,inputSettings:settings,sceneItemEnabled:true});}
 if(track)await r.req('SetInputAudioTracks',{inputName:name,inputAudioTracks:{1:true,2:track===2,3:track===3,4:false,5:false,6:false}});
 return x.sceneItemId;
}
async function listen(what,handler){
 const s=net.createServer(sock=>{sockets.push(sock);sock.on('error',()=>{});handler(sock);});servers.push(s);
 await new Promise((res,rej)=>{s.once('error',rej);typeof what==='string'?s.listen(what,res):s.listen(what,'127.0.0.1',res);});
}
async function state(r,request,prop){
 for(let i=0;i<30;i++){const s=await r.req(request);if(s[prop])return s;await sleep(220);}throw Error(r.m.name+' not active: '+request);
}

const role=process.argv[2], splitOwned=process.argv[3]==='split-task';
const transfer=p.join(root,'owned-'+role+'.flag');
const notifier=role==='Desktop'?require('./start-desktop-obs-notifier.cjs'):null;
function syncNotifier(){try{log('desktopNotifier',{role,state:notifier()});}catch(e){log('desktopNotifierStartFailed',{role,code:e.code||'start failed'});}}
let nextNotify=0;
const camMode=require('./camera-resolution.cjs');
const permanent2k=role==='Camera'&&fs.existsSync(p.join(root,'camera-2k-permanent.flag'));
const camera2k=role==='Camera'&&(permanent2k||camMode.enabled());
const bounded2k=camera2k&&!permanent2k?camMode.boundedTrial():null;
const [captureW,captureH]=camMode.size(camera2k);
if(camera2k)Object.assign(modes.find(m=>m.name==='Camera'),{w:captureW,h:captureH,bitrate:6000});
if(!['Desktop','Camera'].includes(role))throw Error('Unknown role');
const pose=role==='Camera'?require('./camera-pose-control.cjs').attach({root,adb,log,high:camera2k}):null;
const roleHold=p.join('C:/WATCHING_DOT_LOCAL','service-console','data',role==='Camera'?'obs-camera.hold':'obs-desktop.hold');
const enabled=()=>!fs.existsSync(p.join(root,'paused.flag'))&&!fs.existsSync(roleHold);
const statFile=p.join(root,'status-'+role+'.json');
const cameraStatusWriter=role==='Camera'?require('./write-camera-status.cjs').make(fs, statFile, e=>log('cameraStatusWriteDeferred',{code:e.code,at:new Date().toISOString()})):null;
const status=(state,extra={})=>{const record=JSON.stringify({state,ts:new Date().toISOString(),recordStorage:'D',...extra});if(cameraStatusWriter){cameraStatusWriter(record);return;}const tmp=statFile+'.tmp';write(tmp,record);fs.renameSync(tmp,statFile);};
function free(dir){const z=fs.statfsSync(dir);return z.bsize*z.bavail;}
let pressureAttempt=0;
function purgeDesktopPressure(){
 return new Promise(resolve=>cp.execFile(process.execPath,[p.join(root,'recording-retention.cjs'),'--apply'],{encoding:'utf8',timeout:28000,windowsHide:true,maxBuffer:262144},(error,out)=>{
  log('recordingPressureRequest',{role,exit:error?.code??0,ran:out?.length>0});resolve();
 }));
}
async function requireDReserve(where){
 if(free(target)>=D_FLOOR)return;
 if(role==='Desktop'&&Date.now()-pressureAttempt>=30000){pressureAttempt=Date.now();await purgeDesktopPressure();}
 for(let i=0;i<4;i++){if(free(target)>=D_FLOOR)return;if(i<3)await new Promise(r=>setTimeout(r,700));}
 throw Error('D storage below 5 GiB during '+where+'; no C fallback');
}
async function requireDOutput(r){
 exactFolder(r.folder);
 const response=await r.req('GetRecordDirectory');
 const reported=response?.recordDirectory;
 if(typeof reported!=='string'||!p.win32.isAbsolute(reported)||p.resolve(reported).toLowerCase()!==r.folder.toLowerCase()||!p.resolve(reported).toLowerCase().startsWith(dStaging.toLowerCase()+p.sep))throw Error('OBS output directory is not the approved D recording directory');
}

async function serialFor(i){
 return new Promise((done)=>cp.execFile(adb,['-s',i,'shell','getprop','ro.serialno'],{windowsHide:true,encoding:'utf8',timeout:4800},(err,out)=>done(!err&&out.trim()==='320147087450')));
}
async function cameraAddress(){
 if(await serialFor(device))return device;
 const devices=await new Promise(done=>cp.execFile(adb,['devices'],{windowsHide:true,encoding:'utf8',timeout:4000},(err,out)=>done(err?'':out)));
 const alias=devices.split(/\r?\n/).map(x=>x.trim().split(/\s+/)).find(([x,state])=>x?.startsWith('adb-320147087450-')&&x.endsWith('._adb-tls-connect._tcp')&&state==='device')?.[0];
 if(alias&&await serialFor(alias))return alias;
 const av=(args)=>new Promise(done=>cp.execFile(adb,args,{windowsHide:true,encoding:'utf8',timeout:5000},(e,s)=>done(e?'':s)));
 const mdns=await av(['mdns','services']);
 const discovered=mdns.split(/\r?\n/).map(x=>x.trim().split(/\s+/)).find(([n,type,address])=>n?.startsWith('adb-320147087450-')&&type?.includes('_adb-tls-connect._tcp')&&/^(?:192\.168\.3\.\d{1,3}):\d{1,5}$/.test(address??''))?.[2];
 for(const endpoint of new Set([discovered,device].filter(Boolean))){
  await av(['connect',endpoint]);
  if(await serialFor(endpoint))return endpoint;
 }

 throw Error('ZTE is not available through an already authorised ADB connection');
}
async function initDesktop(pc){
 const sceneName=pc.scene;
 const v=await pc.req('GetVideoSettings');
 if(v.baseWidth!==3840||v.baseHeight!==1080)throw Error('Unexpected Desktop canvas');
 const names=[{name:'Dot Desktop DXGI Main',x:1920,device:/LOCAL_MONITOR_MAIN/},{name:'Dot Desktop DXGI Side',x:0,device:/LOCAL_MONITOR_SIDE/}];
 const mainId=await input(pc,sceneName,names[0].name,'monitor_capture',{method:1,capture_cursor:true});
 const ids=(await pc.req('GetInputPropertiesListPropertyItems',{inputName:names[0].name,propertyName:'monitor_id'})).propertyItems;
 for(const m of names){
  const pair=ids.filter(x=>x.itemEnabled&&m.device.test(x.itemName));
  if(pair.length!==1)throw Error('Desktop monitor missing or ambiguous: '+m.name);
  m.settings={method:1,monitor_id:pair[0].itemValue,capture_cursor:true};
  m.id=await input(pc,sceneName,m.name,'monitor_capture',m.settings);
  await pc.req('SetSceneItemTransform',{sceneName,sceneItemId:m.id,sceneItemTransform:{positionX:m.x,positionY:0,alignment:5,boundsType:'OBS_BOUNDS_SCALE_INNER',boundsAlignment:0,boundsWidth:1920,boundsHeight:1080}});
  await pc.req('SetSceneItemEnabled',{sceneName,sceneItemId:m.id,sceneItemEnabled:true});
 }
 for(const z of (await pc.req('GetSceneItemList',{sceneName})).sceneItems.filter(x=>/^(?:Dot Dual Display|Dot Display [12])$/.test(x.sourceName))){
  if(z.sourceName==='Dot Dual Display'){
   await pc.req('RemoveSceneItem',{sceneName,sceneItemId:z.sceneItemId});
  }else{
   await pc.req('SetSceneItemEnabled',{sceneName,sceneItemId:z.sceneItemId,sceneItemEnabled:false});
  }
 }
 for(const m of names){
  let ready=false;
  for(let attempt=0;attempt<24;attempt++){
   const t=(await pc.req('GetSceneItemTransform',{sceneName,sceneItemId:m.id})).sceneItemTransform;
   if(t.sourceWidth>0&&t.sourceHeight>0){ready=true;break;}
   await sleep(250);
  }
  if(!ready)throw Error('Desktop monitor did not initialize: '+m.name);
 }
 await input(pc,sceneName,'Dot PC sound','wasapi_output_capture',{device_id:'default'},2);
 await input(pc,sceneName,'Dot PC microphone','wasapi_input_capture',{device_id:'default'},3);
}
async function initCamera(cam,addr){
 let sink,first=[], firstSize=0, established=false, connections=0;
 await listen(0,s=>{
  connections++;
  if(established||firstSize>6e6){s.destroy();return;}
  if(sink)sink.destroy();
  sink=s;for(const chunk of first)s.write(chunk);
  s.on('close',()=>{if(sink===s)sink=null;});
 });
 const capPort=servers.at(-1).address().port;
 await listen(pipe,s=>{s.on('data',chunk=>{
  streamBytes+=chunk.length;
  if(!established&&firstSize<=6e6){first.push(chunk);firstSize+=chunk.length;}
  if(sink&&!sink.destroyed){
   const dest=sink;
   if(!dest.write(chunk)){
    s.pause();const resume=()=>{dest.removeListener('drain',resume);dest.removeListener('close',resume);if(!s.destroyed)s.resume();};
    dest.once('drain',resume);dest.once('close',resume);
   }
  }
 });});
 child=cp.spawn(scr,['-s',addr,'--video-source=camera','--camera-id=0','--camera-size='+captureW+'x'+captureH,'--camera-fps='+cam.m.fps,'--video-bit-rate='+cam.m.bitrate+'K','--audio-source=mic','--audio-codec=aac','--audio-bit-rate=96K','--require-audio','--no-playback','--no-window','--no-control','--record-format=mkv','--record='+pipe],{windowsHide:true,env:{...process.env,ADB:adb}});
 for(const io of [child.stdout,child.stderr])io.on('data',b=>{streamLog=(streamLog+b).slice(-1200);});
 child.on('error',e=>log('cameraError',{message:e.message}));
 for(let k=0;k<35&&streamBytes<20000&&child.exitCode===null;k++)await sleep(250);
 if(streamBytes<20000){log('cameraInputNotReady',{bytes:streamBytes,diagnostic:streamLog});throw Error('ZTE camera stream did not reach the local bridge');}
 // Recreate only the camera input so OBS does not reuse a stale ffmpeg session.
 const prev=(await cam.req('GetInputList')).inputs.find(v=>v.inputName===sourceCamera);
 const previousSource=sourceCamera; sourceCamera='Dot ZTE Feed '+capPort;
 const i=await input(cam,cam.scene,sourceCamera,'ffmpeg_source',{is_local_file:false,input:'tcp://127.0.0.1:'+capPort,input_format:'matroska',hw_decode:false,buffering_mb:1,ffmpeg_options:'probesize=65536 analyzeduration=350000 fpsprobesize=2',clear_on_media_end:true,close_when_inactive:false,restart_on_activate:false,reconnect_delay_sec:2});
 let ok=false;
 for(let n=0;n<72;n++){
  await sleep(450);
  if(camera2k&&n%6===0){const h=await cameraThermal(addr);if((bounded2k||permanent2k)?camMode.emergency(h):camMode.trip(h,0))throw Error('2K thermal guard during startup');}
  const v=await cam.req('GetSceneItemTransform',{sceneName:cam.scene,sceneItemId:i});
  if(streamBytes>=20000&&v.sceneItemTransform.sourceWidth===captureW&&v.sceneItemTransform.sourceHeight===captureH){ok=true;break;}
  if(child.exitCode!==null)break;
 }
 if(!ok){if(prev)try{await cam.req('RemoveInput',{inputName:previousSource});}catch{} log('cameraInputNotReady',{bytes:streamBytes,connections,header:first[0]?.subarray(0,4).toString('hex'),diagnostic:streamLog});throw Error('No usable video reached OBS from the ZTE');} established=true; first=[]; if(prev)try{await cam.req('RemoveInput',{inputName:previousSource});}catch{}
 cam.feedId=i; await pose.source(cam,i,require("./camera-pose-control.cjs").layout(cam.pose??90,camera2k).rotation);
}

async function resetCameraTransport(){
 const oldChild=child;child=null;
 if(oldChild&&oldChild.exitCode===null&&oldChild.signalCode===null)oldChild.kill();
 for(const s of sockets.splice(0))s.destroy();
 const list=servers.splice(0);
 await Promise.all(list.map(s=>new Promise(resolve=>{try{s.close(resolve);}catch{resolve();}})));
 streamBytes=0;streamLog='';
}
async function cameraThermal(addr){
 const result=await new Promise(resolve=>cp.execFile(adb,['-s',addr,'shell','dumpsys battery; dumpsys thermalservice'],{windowsHide:true,encoding:'utf8',timeout:4500,maxBuffer:2e6},(err,out)=>resolve(err?'':out)));
 const temp=result.match(/^\s*temperature:\s*(-?\d+)/mi);
 const state=result.match(/^\s*Thermal Status:\s*(\d+)/mi);
 return {batteryC:temp?Number(temp[1])/10:null,thermal:state?Number(state[1]):null};
}
const cameraHold=p.join(root,'camera-cooldown.flag'), cameraResume=p.join(root,'camera-resume-when-cool.flag');

let sourceCamera='Dot ZTE rear and mic'; const sourceClock='Dot Camera Recording Clock', sourceNotice='Dot Camera Status', sourceTemp='Dot Camera Battery Temperature';
const thermalLabel='\u9ad8\u6e29\u4fdd\u62a4', noHeatLabel='\u6e29\u5ea6\u76d1\u6d4b\u4e2d\u65ad', noFeedLabel='\u6444\u50cf\u5934\u672a\u8fde\u63a5';
const timeFormat=new Intl.DateTimeFormat('sv-SE',{timeZone:'Asia/Shanghai',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'});
const cameraClock=(at=new Date())=>'\u5f55\u50cf\u65f6\u95f4  '+timeFormat.format(at);
const term=(key)=>({
 'temperature telemetry unavailable':'\u8fde\u7eed\u4e24\u6b21\u672a\u53d6\u5f97\u6e29\u5ea6\u6570\u636e',
 'battery temperature limit':'\u7535\u6c60\u6e29\u5ea6\u8fbe\u5230 39\u00b0C',
 'android thermal severity':'Android \u53d1\u70ed\u7b49\u7ea7\u8fbe\u5230 2',
 'thermal limit':'\u8fbe\u5230\u6e29\u63a7\u9608\u503c',
 'fast temperature rise':'\u7ea6\u534a\u5206\u949f\u5185\u5347\u6e29\u81f3\u5c11 1.2\u00b0C',
 'waiting for safe camera startup':'\u7b49\u5f85\u964d\u6e29\u81f3 36\u00b0C',
 'waiting for valid temperature':'\u7b49\u5f85\u6709\u6548\u6e29\u5ea6\u6570\u636e',
 'startup thermal severity':'\u7b49\u5f85 Android \u53d1\u70ed\u7b49\u7ea7\u4f4e\u4e8e 2'
})[key]??key;
function heldReason(){
 const raw=fs.readFileSync(cameraHold,'utf8').trim();
 try{return JSON.parse(raw);}catch{return {why:raw};}
}
function noticeFor(label,why){return label+'\n'+term(why);}
async function enableCameraItem(r,name,visible){
 let id;try{id=(await r.req('GetSceneItemId',{sceneName:r.scene,sourceName:name})).sceneItemId;}catch(e){if(name===sourceCamera&&!visible)return;throw e;}
 await r.req('SetSceneItemEnabled',{sceneName:r.scene,sceneItemId:id,sceneItemEnabled:visible});
}
async function cameraText(r,label){
 const kinds=(await r.req('GetInputKindList')).inputKinds;
 const kind=kinds.find(x=>/^text_gdiplus_v[0-9]+$/.test(x))??kinds.find(x=>x==='text_gdiplus');
 if(!kind)throw Error('OBS text source unavailable');
 async function make(name,value,size,x,y,align){
  const id=await input(r,r.scene,name,kind,{text:value,font:{face:'Microsoft YaHei',size,style:'Bold',flags:1},outline:true,outline_size:3,color:0xffffff,outline_color:0});
  await r.req('SetSceneItemTransform',{sceneName:r.scene,sceneItemId:id,sceneItemTransform:{positionX:x,positionY:y,alignment:align,scaleX:1,scaleY:1,boundsType:'OBS_BOUNDS_NONE'}});
  return id;
 }
 r.noticeId=await make(sourceNotice,label,72,r.m.w/2,r.m.h/2,0);
 r.clockId=await make(sourceClock,cameraClock(),32,24,r.m.h-24,9);
 r.tempId=await make(sourceTemp,'\u7535\u6c60\u6e29\u5ea6  --',32,r.m.w-24,r.m.h-24,10);
}
async function cameraLayers(r,notice){
 const items=(await r.req('GetSceneItemList',{sceneName:r.scene})).sceneItems;
 // The camera can be created after the overlays; ensure text is always painted above it.
 await r.req('SetSceneItemIndex',{sceneName:r.scene,sceneItemId:r.noticeId,sceneItemIndex:items.length-1});
 await r.req('SetSceneItemIndex',{sceneName:r.scene,sceneItemId:r.clockId,sceneItemIndex:items.length-1});
 await r.req('SetSceneItemIndex',{sceneName:r.scene,sceneItemId:r.tempId,sceneItemIndex:items.length-1});
 if(notice)await r.req('SetInputSettings',{inputName:sourceNotice,inputSettings:{text:notice},overlay:true});
 await enableCameraItem(r,sourceCamera,!notice);
 await enableCameraItem(r,sourceNotice,!!notice);
}
async function keepCameraWindow(r){
 const obsolete=(await r.req('GetInputList')).inputs.filter(i=>i.inputName.startsWith('Dot ZTE Feed '));
 for(const i of obsolete) await r.req('RemoveInput',{inputName:i.inputName});
 await cameraText(r,noFeedLabel);
 await cameraLayers(r,fs.existsSync(cameraHold)?thermalLabel:noFeedLabel);
 try{await pose.prime(r,await cameraAddress());}catch(e){log('cameraPoseUnavailable',{message:e.message});}
 let nextPoseStream=0;
 let heat={batteryC:null,thermal:null},addr=null,tempAddr=null,shownTemp='',last=0,misses=0,lastTemp=0,badTemp=0,thermalHistory=[],retryAt=0,lastStatus=0,health='waiting_phone',reason='',clockBusy=false;
 async function readHeat(endpoint,paint=true){
  const z=await cameraThermal(endpoint);
  heat=z;
  const value='\u7535\u6c60\u6e29\u5ea6  '+(Number.isFinite(z.batteryC)?z.batteryC.toFixed(1)+'\u00b0C':'--');
  if(paint&&value!==shownTemp){
   await r.req('SetInputSettings',{inputName:sourceTemp,inputSettings:{text:value},overlay:true});
   shownTemp=value;
  }
  return z;
 }
 function alive(){return r.pcb.exitCode===null&&r.pcb.signalCode===null&&r.ws.readyState===1;}
 async function placeholder(label){
  // Stop the phone capture before any OBS UI or recording calls on the trip path.
  await resetCameraTransport();
  addr=null;last=0;misses=0;badTemp=0;thermalHistory=[];
  await cameraLayers(r,label);
 }
 const timer=setInterval(async()=>{
  if(clockBusy||!alive())return;
  clockBusy=true;
  try{
   await r.req('SetInputSettings',{inputName:sourceClock,inputSettings:{text:cameraClock()},overlay:true});
   const value='\u7535\u6c60\u6e29\u5ea6  '+(Number.isFinite(heat.batteryC)?heat.batteryC.toFixed(1)+'\u00b0C':'--');
   if(value!==shownTemp){await r.req('SetInputSettings',{inputName:sourceTemp,inputSettings:{text:value},overlay:true});shownTemp=value;}
  }
  catch(e){log('cameraClockError',{message:e.message});}
  finally{clockBusy=false;}
 },1000);
 timer.unref();
 try{
   await requireDOutput(r);
   r.record=true;await r.req('StartRecord');await state(r,'GetRecordStatus','outputActive');
   while(enabled()&&!finish){
    if(!alive())throw Error('Camera OBS closed');
    if(bounded2k&&Date.now()>=bounded2k.until){log('camera2kObservationEnd',{at:new Date().toISOString(),reason:'time budget reached'});camMode.rollback();throw Error('Bounded 2K observation completed; returning to 1080p');}
    await requireDReserve('recording');
    if(addr&&Date.now()-lastTemp>=4500){
     lastTemp=Date.now();heat=await readHeat(addr,false);
     const valid=Number.isFinite(heat.batteryC)&&Number.isFinite(heat.thermal);
     badTemp=valid?0:badTemp+1;
     const now=Date.now();thermalHistory=thermalHistory.filter(x=>now-x.at<=31000);
     const oldest=thermalHistory[0];const rise=valid&&oldest&&now-oldest.at>=18000?heat.batteryC-oldest.c:0;
     if(valid)thermalHistory.push({at:now,c:heat.batteryC});
     if(bounded2k)fs.appendFileSync(p.join(root,'camera-2k-observation.jsonl'),JSON.stringify({at:new Date(now).toISOString(),trial:bounded2k.id,...heat,rise,recording:r.record,streamBytes})+'\n');
     const why=badTemp>=2?'temperature telemetry unavailable':valid&&heat.batteryC>=39?'battery temperature limit':valid&&heat.thermal>=2?'android thermal severity':rise>=1.2?'fast temperature rise':null;
     if(why){
      const label=badTemp>=2?noHeatLabel:thermalLabel;
      // A stuck or failed OBS control call must never keep the camera running.
      const stopped=resetCameraTransport();
      write(cameraHold,JSON.stringify({why,...heat,rise,at:new Date().toISOString()}));log('cameraThermalHold',{...heat,why,rise});
      if(camera2k&&!permanent2k)camMode.rollback();
      await stopped;await placeholder(noticeFor(label,why));
      health='cooldown';reason=why;retryAt=Date.now()+15000;
      if(camera2k&&!permanent2k)throw Error('2K trial stopped by standard thermal protection');
     } else if(camera2k&&!permanent2k&&!bounded2k&&camMode.trip(heat,rise)){
      camMode.rollback();await resetCameraTransport();log('camera2kRollback',{...heat,rise,at:new Date().toISOString()});
      throw Error('2K trial stopped early; returning to 1080p after cooling');
     }
    }
    if(addr){
     pose.watch(addr);
     try{await pose.change(r,r.feedId);}catch(e){log('cameraPoseFailed',{message:e.message});}
     misses=last===streamBytes?misses+1:0; last=streamBytes;
     if(!child||child.exitCode!==null||child.signalCode!==null||misses>=4||['OBS_MEDIA_STATE_ERROR','OBS_MEDIA_STATE_ENDED','OBS_MEDIA_STATE_STOPPED'].includes((await r.req('GetMediaInputStatus',{inputName:sourceCamera})).mediaState)){
      health='waiting_phone';reason='camera stream disconnected';
      await placeholder(noFeedLabel);retryAt=Date.now()+8000;
     }
    }
    if(!addr&&Date.now()>=retryAt){
     const held=fs.existsSync(cameraHold), resume=fs.existsSync(cameraResume);
     if(held&&!resume){
      if(health!=='cooldown'){
       reason=heldReason().why;
       await placeholder(noticeFor(reason==='temperature telemetry unavailable'?noHeatLabel:thermalLabel,reason));health='cooldown';
      }
            if(!tempAddr)try{tempAddr=await cameraAddress();}catch{}
      if(tempAddr){
       const h=await readHeat(tempAddr);
       if(h.batteryC===null&&h.thermal===null)tempAddr=null;
      }
      retryAt=Date.now()+5000;
     }else{
      retryAt=Date.now()+10000;
      try{
       const next=await cameraAddress();
       tempAddr=next;heat=await readHeat(next);
       if(heat.batteryC===null||heat.thermal===null||heat.batteryC>36||heat.thermal>=2){
        const invalid=heat.batteryC===null||heat.thermal===null;
                reason=invalid?'waiting for valid temperature':heat.thermal>=2?'startup thermal severity':'waiting for safe camera startup';
        await placeholder(noticeFor(invalid?noHeatLabel:thermalLabel,reason));health='cooldown';
        retryAt=Date.now()+15000;
       }else{
        await initCamera(r,next);
        await cameraLayers(r,null);
        if(resume)fs.unlinkSync(cameraResume);
        if(held)fs.unlinkSync(cameraHold);
        addr=next;health='active';reason='';last=streamBytes;misses=0;lastTemp=Date.now();
        thermalHistory=[{at:lastTemp,c:heat.batteryC}];
       }
      }catch(e){
       await placeholder(held?thermalLabel:noFeedLabel); health=held?'cooldown':'waiting_phone';reason=e.message;
       retryAt=Date.now()+8000;
       if(held){ reason=heldReason().why;await cameraLayers(r,noticeFor(reason==='temperature telemetry unavailable'?noHeatLabel:thermalLabel,reason)); }
       log('cameraStreamStatus',{message:e.message});
       if(camera2k&&!permanent2k){camMode.rollback();await resetCameraTransport();throw e;}
      }
     }
    }
    const rec=await r.req('GetRecordStatus');
    if(!rec.outputActive){r.record=false;throw Error('Camera recording stopped');}
    if(Date.now()-lastStatus>=2500){
     await archive();
     if(Date.now()>=nextPoseStream){nextPoseStream=Date.now()+8000;await pose.startOwned(r);}
     status(health,{reason,recording:true,seconds:Math.floor(rec.outputDuration/1000),bytes:rec.outputBytes,streamBytes,replay:false,...heat});
     lastStatus=Date.now();
    }
    await sleep(1000);
   }
 }finally{clearInterval(timer);pose.stop();await resetCameraTransport();}
}


let finish=false, failing=null;
process.on('SIGINT',()=>{finish=true;});
process.on('SIGTERM',()=>{finish=true;});
async function main(){
 while((fs.existsSync(roleHold)||!splitOwned&&fs.existsSync(transfer))&&!finish)await sleep(800);
 if(finish)return;
 status('starting');
 if(role==='Camera'){
  const probe=p.join(root,'camera-probe.flag');
  if(fs.existsSync(probe)&&Date.now()-fs.statSync(probe).mtimeMs<120000)throw Error('Camera quality probe in progress');
 }

 if(!enabled())return;
 exactFolder(target);exactFolder(dStaging);
 await requireDReserve('startup');

 const r=setup(modes.find(x=>x.name===role));a=[r];
 log('managedWorker',{role,pid:r.pcb.pid});await connect(r);await sleep(2800);
 const sp=await r.req('GetSpecialInputs');for(const n of Object.values(sp).filter(x=>typeof x==='string'&&x))await r.req('SetInputMute',{inputName:n,inputMuted:true});
 r.requireDOutput=()=>requireDOutput(r);
 r.scene=(await r.req('GetSceneList')).currentProgramSceneName;
 if(!r.scene)throw Error('No usable scene');
 if(role==='Camera'){await keepCameraWindow(r);return;} await initDesktop(r);
 if(!enabled())return;
 if(notifier){syncNotifier();for(let i=0;i<4;i++){try{if(notifier.status()==='connected')break;}catch{}await sleep(650);}nextNotify=Date.now()+30000;}
 await requireDOutput(r);
   r.record=true;await r.req('StartRecord');await state(r,'GetRecordStatus','outputActive');
 if(role==='Desktop'){r.replay=true;await r.req('StartReplayBuffer');await state(r,'GetReplayBufferStatus','outputActive');}
 let last=streamBytes, misses=0, nextArchiveRetry=0;
 while(enabled()&&!finish){
  const rec=await r.req('GetRecordStatus');
  if(!rec.outputActive||r.pcb.exitCode!==null)throw Error('OBS recording stopped');
  if(role==='Desktop'){
   if(Date.now()>=nextNotify){nextNotify=Date.now()+30000;syncNotifier();}
   if(!(await r.req('GetReplayBufferStatus')).outputActive){await requireDOutput(r);await r.req('StartReplayBuffer');await state(r,'GetReplayBufferStatus','outputActive');}
   const flag=p.join(root,'save-replay.flag');
   if(fs.existsSync(flag)){
    fs.unlinkSync(flag);await r.req('SaveReplayBuffer');log('saveReplayRequested',{});
   }
  }else{
   if(child.exitCode!==null)throw Error('ZTE capture disconnected');
   misses=last===streamBytes?misses+1:0;last=streamBytes;
   if(misses>=4)throw Error('ZTE stream stalled');
   const flag=p.join(root,'restart-camera-test.flag');
   if(fs.existsSync(flag)){fs.unlinkSync(flag);throw Error('Requested camera-only recovery check');}
  }
  await requireDReserve('recording');
  if(Date.now()>=nextArchiveRetry){
   try{await archive();}catch(e){nextArchiveRetry=Date.now()+30000;log('archiveDeferred',{role,code:e.code||'archive verification',message:e.message});}
  }
  status('active',{seconds:Math.floor(rec.outputDuration/1000),bytes:rec.outputBytes,frames:role==='Camera'?streamBytes:undefined,replay:r.replay===true});
  await sleep(4000);
 }
}
main().catch(e=>{failing=e;if(camera2k&&!permanent2k)camMode.rollback();process.exitCode=1;log('error',{role,message:e.message});}).finally(async()=>{
 try{
 for(const r of a){
  if(r.replay&&r.req)try{await r.req('StopReplayBuffer');}catch{}
  if(r.record&&r.req)try{await r.req('StopRecord');r.record=false;}catch{}
  if(r.ws)r.ws.close();
 }
 if(a.some(r=>!r.record))try{await sleep(700);await archive(true);}catch(e){log('archiveError',{role,message:e.message});}
 }finally{
  if(notifier)try{notifier.stop()}catch{}
  for(const s of sockets)s.destroy();for(const s of servers)s.close();
  if(child&&!child.killed)child.kill();if(grab&&!grab.killed)grab.kill();
  for(const r of a){if(!r.pcb.killed)r.pcb.kill();const f=p.join(r.d,'plugin_config/obs-websocket/config.json');const x=JSON.parse(fs.readFileSync(f));x.server_enabled=false;delete x.server_password;write(f,JSON.stringify(x));}
  status(failing?'retrying':'paused',failing?{reason:failing.message}:{});
 }
});
