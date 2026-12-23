import {parentPort,workerData} from 'node:worker_threads'
import * as store from './request-content-store.js'
try{
 store.init(workerData.file,{known:workerData.known})
 parentPort.postMessage({type:'ready',policy:store.snapshotPolicy()})
 parentPort.on('message',msg=>{
  const {id,op,args=[]}=msg
  try{
   let value
   switch(op){
    case 'record':value=store.record(...args);break
    case 'resolved':store.updateResolved(...args);value=null;break
    case 'disabled':store.countDisabled(...args);value=null;break
    case 'dropped':store.countQueueDropped(...args);value=null;break
    case 'settings':value=store.settings(...args);break
    case 'configure':value={value:store.configure(...args),policy:store.snapshotPolicy()};break
    case 'list':value=store.list(...args);break
    case 'detail':value=store.detail(...args);break
    case 'shutdown':store.close();parentPort.postMessage({id,ok:true,value:null});parentPort.close();return
    default:throw RangeError()
   }
   parentPort.postMessage({id,ok:true,value})
  }catch(e){parentPort.postMessage({id,ok:false,error:e instanceof RangeError?'range':'unavailable'})}
 })
}catch{parentPort.postMessage({type:'unavailable'});parentPort.close()}
