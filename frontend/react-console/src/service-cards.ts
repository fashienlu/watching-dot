import type {Service} from './status.ts'
export const fixedDevice=(id:string)=>['obs-camera','relay','tv','zte','zte-native','zte-camera','tv-adb','thunderbird-tv'].includes(id)
const hidden=new Set(['ssh','sshd','tailscale','easytier','piulink','qlink'])
const clipboardServiceIds=new Set(['clipboard','clipboard-sync','wd-clipboard','wd-clipboard-sync','clipboard-agent','auto-clipboard'])
const clipboardServiceNames=new Set(['剪贴板同步','剪切板同步','剪貼簿同步','clipboard sync','clipboard synchronization'])
function isClipboardSync(s:Service){
 return clipboardServiceIds.has(s.id.trim().toLowerCase().replace(/_/g,'-')) ||
  clipboardServiceNames.has(s.name.trim().toLowerCase())
}
const dav=new Set(['webdav-c','webdav-d'])
export function stateText(s:Service):{text:string;tone:'ok'|'error'|'muted'}{
 if(s.status==='healthy'||s.status==='running')return {text:s.id==='webdav'?'管理正常':'运行中',tone:'ok'}
 if(['stopped','disabled','inactive'].includes(s.status))return {text:'未运行',tone:'muted'}
 if(!['degraded','offline','error','failed','unhealthy','fault'].includes(s.status))return {text:'状态未确认',tone:'muted'}
 return {text:'异常',tone:'error'}
}
export function serviceCards(rows:Service[]){
 const visible=rows.filter(s=>!fixedDevice(s.id)&&!hidden.has(s.id)&&!isClipboardSync(s))
 const mounts=visible.filter(s=>dav.has(s.id))
 const others=visible.filter(s=>!dav.has(s.id)&&s.id!=='webdav')
 const hasDesktop=others.some(s=>s.id==='obs-desktop')
 const cards=others.filter(s=>!hasDesktop||s.id!=='obs-notifier'||s.parentId!=='obs-desktop').map(s=>({
   s:s.id==='receiver'?{...s,name:'Flip2 推送'}:s,
   mounts:[] as Service[],
   children:s.id==='obs-desktop'?others.filter(c=>c.id==='obs-notifier'&&c.parentId==='obs-desktop').map(c=>({...c,name:'OBS Notifier'})):[]
 }))
 const manager=visible.find(s=>s.id==='webdav')
 if(manager||mounts.length){
   cards.unshift({s:manager??{id:'webdav',name:'WebDAV 管理',status:'unknown',label:'管理状态未确认'},mounts,children:[]})
 }
 return cards
}
export function countStates(rows:Service[]){
 const counts={ok:0,error:0,muted:0,unknown:0}
 for(const s of rows){
  if(fixedDevice(s.id))continue
  const {tone}=stateText(s)
  counts[tone==='muted'&&!['stopped','disabled','inactive'].includes(s.status)?'unknown':tone]++
 }
 return counts
}
