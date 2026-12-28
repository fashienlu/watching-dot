import type {Entry} from './conversation.ts'
import {emptyNoticeFilters,noticeRange} from './notice-filters.ts'
export type MessageSearch={q:string;kind:'all'|'images'|'files'|'text';from:string;to:string;extension?:string;direction?:''|'sent'|'received'}
export const emptyMessageSearch:MessageSearch={q:'',kind:'all',from:'',to:''}
export const isMessageSearch=(f:MessageSearch)=>!!(f.q.trim()||f.kind!=='all'||f.from||f.to||f.extension?.trim()||f.direction)
export function messageRange(f:MessageSearch){return noticeRange({...emptyNoticeFilters,from:f.from,to:f.to})}
export function messageKind(e:Entry){
 if(e.kind!=='attachment')return e.kind
 return /\.(?:png|jpe?g|gif|webp|avif|heic|heif|bmp|tiff?)$/iu.test(e.attachment?.name??e.body)?'images':'files'
}
export function matchingMessages(entries:readonly Entry[],f:MessageSearch){
 const bounds=messageRange(f);if(!bounds)return []
 const q=f.q.trim().toLocaleLowerCase()
 return entries.filter(e=>e.at>=bounds.from&&e.at<bounds.to&&(f.kind==='all'||messageKind(e)===f.kind)&&(!f.direction||(f.direction==='sent')===e.out)&&(!f.extension?.trim()||(e.kind==='attachment'&&(e.attachment?.name??e.body).toLocaleLowerCase().endsWith('.'+f.extension.trim().replace(/^\./,'').toLocaleLowerCase())))&&
  (!q||[e.body,e.attachment?.name??'',e.title??''].some(s=>s.toLocaleLowerCase().includes(q)))).sort((a,b)=>b.seq-a.seq)
}
export function latestMessage(entries:readonly Entry[]){
 let seq:number|undefined
 for(const e of entries)if(seq===undefined||e.seq>seq)seq=e.seq
 return seq
}
