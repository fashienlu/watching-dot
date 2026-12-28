import type {Entry} from './conversation.ts'
export type NoticeFilters={app:string;peer:string;type:string;state:string;q:string;from:string;to:string;order:'newest'|'oldest'}
export const emptyNoticeFilters:NoticeFilters={app:'',peer:'',type:'',state:'',q:'',from:'',to:'',order:'newest'}
export const phase=(e:Entry)=>e.capture?({posted:'发布',updated:'更新',removed:'移除'})[e.capture.state]:''
export const noticeAt=(e:Entry)=>e.publishedAt??e.at
function noticeKindParts(e:Entry){
 const raw=e.notificationType?.trim()
 if(!raw)return {type:'类型未提供',state:''}
 const m=/^(实时|常驻|前台服务) · (.+)$/u.exec(raw)
 const base=m?.[2]??raw
 return {type:base.split(' / ',1)[0],state:m?.[1]??''}
}
export const noticeType=(e:Entry)=>noticeKindParts(e).type

function parseDay(s:string){
 if(!/^\d{4}-\d{2}-\d{2}$/u.test(s))return undefined
 const [y,m,d]=s.split('-').map(Number)
 const date=new Date(y,m-1,d)
 if(date.getFullYear()!==y||date.getMonth()!==m-1||date.getDate()!==d)return undefined
 return date
}
export function noticeRange(f:NoticeFilters){
 const start=f.from?parseDay(f.from):undefined,end=f.to?parseDay(f.to):undefined
 if((f.from&&!start)||(f.to&&!end)||(start&&end&&start>end))return undefined
 if(end)end.setDate(end.getDate()+1)
 return {from:start?start.getTime()/1000:-Infinity,to:end?end.getTime()/1000:Infinity}
}
export function selectNotices(entries:Entry[],hidden:ReadonlySet<string>,f:NoticeFilters){
 const range=noticeRange(f);if(!range)return []
 const q=f.q.trim().toLocaleLowerCase()
 return entries.filter(e=>{
  if(e.out||e.kind!=='notification'||hidden.has(e.app))return false
  const at=noticeAt(e),kind=noticeKindParts(e)
  return (!f.app||e.app===f.app)&&(!f.peer||e.peer===f.peer)&&(!f.type||f.type===kind.type)&&(!f.state||f.state===kind.state||f.state===phase(e))&&at>=range.from&&at<range.to&&
   (!q||[e.app,e.appLabel??e.capture?.appLabel??"",e.title??'',e.body,phase(e),e.notificationType??''].some(value=>value.toLocaleLowerCase().includes(q)))
 }).sort((a,b)=>(f.order==='newest'?-1:1)*(noticeAt(a)-noticeAt(b)||a.seq-b.seq))
}

export type NoticeGroup='none'|'date'|'app'|'type'
export function noticeGroups(rows:Entry[],mode:NoticeGroup){
 const groups=new Map<string,{label:string;rows:Entry[]}>()
 for(const e of rows){
  const key=mode==='none'?'':mode==='app'?e.app||'未知应用':mode==='type'?noticeType(e):
   new Date(noticeAt(e)*1000).toLocaleDateString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit'})
  let section=groups.get(key)
  if(!section){section={label:key,rows:[]};groups.set(key,section)}
  section.rows.push(e)
 }
 return [...groups.values()]
}
