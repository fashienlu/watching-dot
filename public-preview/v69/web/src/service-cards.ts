import type {Service} from './status.ts'
const hidden=new Set(['ssh','sshd','tailscale','easytier','piulink','qlink'])
const clipboardServiceIds=new Set(['clipboard','clipboard-sync','wd-clipboard','wd-clipboard-sync','clipboard-agent','auto-clipboard'])
const clipboardServiceNames=new Set(['剪贴板同步','剪切板同步','剪貼簿同步','clipboard sync','clipboard synchronization'])
function isClipboardSync(s:Service){
 return clipboardServiceIds.has(s.id.trim().toLowerCase().replace(/_/g,'-')) ||
  clipboardServiceNames.has(s.name.trim().toLowerCase())
}
const dav=new Set(['webdav-c','webdav-d'])
export function stateText(s:Service):{text:string;tone:'ok'|'error'|'muted'}{
 if(s.status==='healthy'||s.status==='running')return {text:'运行中',tone:'ok'}
 if(['stopped','disabled','inactive'].includes(s.status))return {text:'未运行',tone:'muted'}
 return {text:'异常',tone:'error'}
}
export function serviceCards(rows:Service[]){
 const visible=rows.filter(s=>!hidden.has(s.id)&&!isClipboardSync(s))
 const mounts=visible.filter(s=>dav.has(s.id))
 const relay=visible.find(s=>s.id==='relay')
 const others=visible.filter(s=>!dav.has(s.id)&&s.id!=='webdav'&&s.id!=='relay')
 const hasDesktop=others.some(s=>s.id==='obs-desktop')
 const cards=others.filter(s=>!hasDesktop||s.id!=='obs-notifier').map(s=>({
   s:s.id==='receiver'?{...s,name:'Flip2 推送'}:s,
   mounts:[] as Service[],relay:s.id==='obs-camera'?relay:undefined,
   children:s.id==='obs-desktop'?others.filter(c=>c.id==='obs-notifier'&&c.parentId==='obs-desktop').map(c=>({...c,name:'OBS Notifier'})):[]
 }))
 if(mounts.length){
   const states=mounts.map(stateText)
   const status=states.some(x=>x.tone==='error')?'degraded':states.some(x=>x.tone==='ok')?'healthy':'stopped'
   cards.unshift({s:visible.find(s=>s.id==='webdav')??{id:'webdav',name:'WebDAV',status,label:''},mounts,children:[],relay:undefined})
 }
 return cards
}