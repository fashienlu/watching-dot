'use strict';
const transient=new Set(['EPERM','EBUSY','EACCES']);
const sleep=ms=>Atomics.wait(new Int32Array(new SharedArrayBuffer(4)),0,0,ms);
function make(fs,file,onError,wait=sleep){let serial=0,lastNotice=-Infinity;return data=>{const tmp=file+'.'+process.pid+'.'+(++serial)+'.tmp';try{fs.writeFileSync(tmp,data,{flag:'wx'});for(const delay of [20,50,100,0]){try{fs.renameSync(tmp,file);return true;}catch(e){if(!transient.has(e.code)||!delay)throw e;wait(delay);}}}catch(e){if(Date.now()-lastNotice>30000){lastNotice=Date.now();try{onError(e);}catch{}}return false;}finally{try{fs.unlinkSync(tmp);}catch{}}};}
module.exports={make};
