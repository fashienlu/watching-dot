import {consoleFetch} from './console-session.ts'
import {validToken} from './actions.ts'
import {loadStatus,record} from './status.ts'
const commands={
 start:{endpoint:'/api/services/obs-camera/native/control',status:'/api/services/obs-camera/native/status',fields:{action:'start'},label:'启动中兴监控'},
 stop:{endpoint:'/api/services/obs-camera/native/control',status:'/api/services/obs-camera/native/status',fields:{action:'stop'},label:'停止中兴监控'},
 restart:{endpoint:'/api/services/obs-camera/native/control',status:'/api/services/obs-camera/native/status',fields:{action:'restart'},label:'重启中兴监控'},
 on:{endpoint:'/api/services/obs-desktop/live/control',status:'/api/services/obs-desktop/live/status',fields:{mode:'on'},label:'开启桌面直播'},
 off:{endpoint:'/api/services/obs-desktop/live/control',status:'/api/services/obs-desktop/live/status',fields:{mode:'off'},label:'关闭桌面直播'},
 recordings:{endpoint:'/api/services/obs-desktop/directory',fields:{folder:'recordings'},label:'在 Big 打开录像目录'},
 showWindow:{endpoint:'/api/services/obs-desktop/window',fields:{window:'show'},label:'打开录屏窗口'},
 hideWindow:{endpoint:'/api/services/obs-desktop/window',fields:{window:'hide'},label:'关闭录屏窗口'},
 replay:{endpoint:'/api/services/obs-desktop/directory',fields:{folder:'replay'},label:'在 Big 打开回放目录'},
} as const
export type MediaCommand=keyof typeof commands
export const mediaLabel=(k:MediaCommand)=>commands[k].label
export function mediaAllowed(k:MediaCommand,value:unknown){
 if(!record(value)||value.stale===true||typeof value.enabled!=='boolean')return false
 if(k==='on'||k==='off')return value.enabled===(k==='off')
 if(k==='recordings'||k==='replay'||k==='showWindow'||k==='hideWindow')return false
 return value.online===true&&typeof value.capture==='string'&&value.capture!=='offline'&&value.pending===null&&value.enabled===(k!=='start')
}
export async function controlMedia(k:MediaCommand,csrf:string,signal:AbortSignal,request:typeof fetch=consoleFetch){
 if(!validToken(csrf)||!Object.hasOwn(commands,k))throw Error('missing authorization')
 const plan=commands[k]
 const init={credentials:'same-origin',cache:'no-store',redirect:'error'} as const
 if('status' in plan){
  const fresh=await request(plan.status,{...init,signal:AbortSignal.any([signal,AbortSignal.timeout(6000)])})
  if(!fresh.ok||!mediaAllowed(k,await fresh.json()))throw Error('status changed')
 }else{
  const fresh=await loadStatus(AbortSignal.any([signal,AbortSignal.timeout(6000)]),request),now=Date.now()
  if(fresh.degraded||fresh.at>now+5000||now-fresh.at>=20000)throw Error('status changed')
 }
 const r=await request(plan.endpoint,{...init,method:'POST',body:new URLSearchParams({...plan.fields,form_token:csrf}),signal:AbortSignal.any([signal,AbortSignal.timeout(10000)])})
 if(!r.ok)throw Error('HTTP '+r.status)
 const receipt:unknown=await r.json()
 if(!record(receipt))throw Error('invalid receipt')
 if(k==='showWindow'||k==='hideWindow'){
  const expected=k==='showWindow'?'visible':'hidden'
  if(receipt.ok!==true||!record(receipt.states)||receipt.states['obs-desktop']!==expected)throw Error('invalid receipt')
  return k==='showWindow'?'Big 已确认打开录屏窗口。':'Big 已确认隐藏录屏窗口。'
 }
 if(k==='recordings'||k==='replay'){if(receipt.ok!==true)throw Error('invalid receipt');return 'Big 已确认打开目录。'}
 if(k==='on'||k==='off'){if(receipt.enabled!==(k==='on'))throw Error('invalid receipt');return '推流设置已提交，请以实际直播状态为准。'}
 if(receipt.accepted!==true)throw Error('invalid receipt')
 return '命令已提交，等待手机回执和实际状态更新。'
}
