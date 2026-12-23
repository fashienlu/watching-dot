export type Note={version:string,title:string,date:string,items:string[],publishedAt?:string|null}
export type Release={version:string,publishedAt?:string|null,notes?:Note[]}
export const isVersion=(v:unknown):v is string=>typeof v==='string'&&/^v\d{1,6}(?:\.\d{1,6}){0,3}$/.test(v)
function validNote(x:unknown):x is Note {
 if(!x||typeof x!=='object')return false
 const n=x as Note
 return isVersion(n.version)&&typeof n.title==='string'&&n.title.length<=160&&typeof n.date==='string'&&n.date.length<=100&&Array.isArray(n.items)&&n.items.length<=30&&n.items.every(s=>typeof s==='string'&&s.length<=1000)
}
function notNewer(v:string,current:string){
 const a=v.slice(1).split('.').map(Number),b=current.slice(1).split('.').map(Number)
 for(let i=0;i<4;i++){if((a[i]??0)!==(b[i]??0))return(a[i]??0)<(b[i]??0)}return true
}
export function actualDate(s:unknown):string|undefined{
 if(typeof s!=='string'||!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\+08:00$/.test(s))return undefined
 const d=new Date(s);if(!Number.isFinite(d.valueOf()))return undefined
 const local=new Date(d.valueOf()+8*3600000).toISOString().slice(0,19)
 return local===s.slice(0,19)?s.slice(0,19).replace('T',' ')+'（北京时间）':undefined
}
export function visibleNotes(release:Release|undefined,fallback:Note[]):Note[]{
 if(!release||!isVersion(release.version))return []
 const server=release.notes
 const useServer=Array.isArray(server)&&server.length>0&&server.length<=100&&server.every(validNote)&&new Set(server.map(n=>n.version)).size===server.length&&server.some(n=>n.version===release.version)
 return (useServer?server:fallback).filter(n=>notNewer(n.version,release.version))
}
