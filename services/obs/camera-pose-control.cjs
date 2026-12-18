
'use strict';
const fs=require('node:fs'),path=require('node:path'),cp=require('node:child_process');
const camMode=require('./camera-resolution.cjs');
const nap=ms=>new Promise(r=>setTimeout(r,ms));
const layout=(p,high=false)=>{
 if(![0,90,180,270].includes(p))throw Error('Unknown camera pose');
 const rotation=(450-p)%360;
 const [w,h]=camMode.size(high);
 return {rotation,w:rotation%180?h:w,h:rotation%180?w:h};
};
function attach({root,adb,log,high=false}){
 let process=null,current=null,retryAt=0,lastSwitch=0;
 const lock=path.join(root,'camera-live','orientation-switch.flag');
 const posejar=path.join(root,'camera-pose','camera-pose.jar');
 function watch(addr){
  if(!addr)return;
  if(process?.addr===addr)return;
  if(process){process.kill();process=null;current=null;}
  if(Date.now()<retryAt)return;
  retryAt=Date.now()+4000;
  let buf='';
  const ch=cp.spawn(adb,['-s',addr,'shell','CLASSPATH=/data/local/tmp/dot-camera-pose.jar app_process /system/bin dot.camera.Pose 120'],{windowsHide:true,stdio:['ignore','pipe','ignore']});
  ch.addr=addr;process=ch;
  ch.stdout.on('data',d=>{
   if(process!==ch)return;
   buf+=d.toString('ascii');
   for(let n;(n=buf.indexOf('\n'))>=0;){
    const m=/^POSE (0|90|180|270)$/.exec(buf.slice(0,n).trim());buf=buf.slice(n+1);
    if(m)current=Number(m[1]);
   }
   if(buf.length>4096)buf='';
  });
  ch.on('error',()=>{if(process===ch)process=null;});
  ch.on('exit',()=>{if(process===ch)process=null;});
 }
 function stop(){if(process)process.kill();process=null;}
 async function ready(r,req,active){
  for(let i=0;i<40;i++){if((await r.req(req)).outputActive===active)return;await nap(125);}
  throw Error(req+' failed to reach '+active);
 }
 async function source(r,id,rotation){
  if(id==null)return;
  await r.req('SetSceneItemTransform',{sceneName:r.scene,sceneItemId:id,sceneItemTransform:{positionX:r.m.w/2,positionY:r.m.h/2,rotation,scaleX:1,scaleY:1,cropLeft:0,cropTop:0,cropRight:0,cropBottom:0,boundsType:'OBS_BOUNDS_NONE',alignment:0}});
 }
 async function set(r,d,id,rotation=d.rotation){
  const before=await r.req('GetVideoSettings');
  if(before.baseWidth!==d.w||before.baseHeight!==d.h||before.outputWidth!==d.w||before.outputHeight!==d.h){
   await r.req('SetVideoSettings',{baseWidth:d.w,baseHeight:d.h,outputWidth:d.w,outputHeight:d.h});
   const v=await r.req('GetVideoSettings');
   if(v.baseWidth!==d.w||v.baseHeight!==d.h||v.outputWidth!==d.w||v.outputHeight!==d.h)throw Error('OBS did not apply canvas size');
  }
  r.m.w=d.w;r.m.h=d.h;
  await source(r,id,rotation);
  for(const [sceneItemId,positionX,positionY] of [[r.noticeId,d.w/2,d.h/2],[r.clockId,24,d.h-24],[r.tempId,d.w-24,d.h-24]]){
   if(sceneItemId!=null)await r.req('SetSceneItemTransform',{sceneName:r.scene,sceneItemId,sceneItemTransform:{positionX,positionY}});
  }
 }
 function ownedTarget(){
  // Camera publishing credentials and private relay endpoint are configured outside this snapshot.
  return null;
 }
 async function startOwned(r){
   try{
   const ss=await r.req('GetStreamServiceSettings');
   if(ownedTarget()&&ss.streamServiceSettings?.server===ownedTarget()&&!(await r.req('GetStreamStatus')).outputActive)await r.req('StartStream');
  }catch(e){log('cameraPoseStreamRetry',{message:e.message});}
 }
 async function prime(r,addr){
  if(!addr)return;
  watch(addr);
  for(let i=0;current==null&&i<14;i++)await nap(200);
  if(current!=null){const d=layout(current,high);await set(r,d,null);r.pose=current;}
 }
 async function change(r,id){
  if(current==null||current===r.pose||Date.now()-lastSwitch<12000)return;
  lastSwitch=Date.now();
  const next=current,d=layout(next,high),previous=r.pose;
  if(d.w===r.m.w&&d.h===r.m.h){await source(r,id,d.rotation);r.pose=next;return;}
  const old={w:r.m.w,h:r.m.h,rotation:previous==null?0:layout(previous,high).rotation};
  const rec=(await r.req('GetRecordStatus')).outputActive;
  const stream=(await r.req('GetStreamStatus')).outputActive;
  if(stream&&(!ownedTarget()||(await r.req('GetStreamServiceSettings')).streamServiceSettings?.server!==ownedTarget()))return;
  if(!rec)return;
  await r.requireDOutput?.();
  fs.writeFileSync(lock,String(Date.now()));
  try{
   // Stop streaming first; the supervisor honors the switch marker.
   try {
    await r.req('StopRecord'); await ready(r,'GetRecordStatus',false);
    if(stream){await r.req('StopStream');await ready(r,'GetStreamStatus',false);}
    await set(r,d,id);
    await r.requireDOutput?.();
    await r.req('StartRecord');await ready(r,'GetRecordStatus',true);
    r.pose=next;
    log('cameraPoseSwitch',{pose:next,width:d.w,height:d.h});
   }catch(e){
    log('cameraPoseRollback',{message:e.message});
    if(!(await r.req('GetRecordStatus')).outputActive){
     await set(r,old,id);
     await r.requireDOutput?.();
    await r.req('StartRecord');await ready(r,'GetRecordStatus',true);
    }
    r.pose=previous;
   }
   if(stream)try{if(!(await r.req('GetStreamStatus')).outputActive)await r.req('StartStream');}
   catch(e){log('cameraPoseStreamRetry',{message:e.message});}
  }finally{try{fs.unlinkSync(lock);}catch{}}
 }
 return {watch,stop,prime,change,startOwned,source,get pose(){return current;}};
}
module.exports={layout,attach};
