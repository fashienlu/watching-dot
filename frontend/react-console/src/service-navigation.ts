export type ServicePrefs={order:string[];pinned:string[];hidden?:string[]}
const valid=(id:unknown):id is string=>id==='_resources'||typeof id==='string'&&/^[a-z0-9][a-z0-9-]{0,79}$/.test(id)
const unique=(v:unknown)=>Array.isArray(v)?[...new Set(v.filter(valid))].slice(0,128):[]
export function parseServicePrefs(raw:unknown):ServicePrefs{
 const o=raw&&typeof raw==='object'?raw as Partial<ServicePrefs>:{}
 return {order:unique(o.order),pinned:unique(o.pinned),hidden:unique(o.hidden)}
}
export function readServicePrefs():ServicePrefs{try{return parseServicePrefs(JSON.parse(localStorage.getItem('wd.services.preferences.v1')||'{}'))}catch{return {order:[],pinned:[]}}}
export function orderedServiceIds(ids:string[],p:ServicePrefs){
 const allowed=new Set(ids), base=[...new Set([...p.order.filter(id=>allowed.has(id)),...ids])]
 const pinned=new Set(p.pinned);return [...base.filter(id=>pinned.has(id)),...base.filter(id=>!pinned.has(id))]
}
export function toggleServicePin(p:ServicePrefs,id:string):ServicePrefs{return {...p,pinned:p.pinned.includes(id)?p.pinned.filter(x=>x!==id):[...p.pinned,id]}}
export function moveService(p:ServicePrefs,ids:string[],id:string,delta:-1|1):ServicePrefs{
 const order=orderedServiceIds(ids,p),i=order.indexOf(id),j=i+delta
 if(i<0||j<0||j>=order.length||p.pinned.includes(id)!==p.pinned.includes(order[j]))return p
 // Swap only the two visible neighbours. Offline and other-group slots stay put.
 const base=[...new Set([...p.order,...ids])]
 const a=base.indexOf(id),b=base.indexOf(order[j])
 ;[base[a],base[b]]=[base[b],base[a]]
 return {...p,order:base}
}
export function serviceIdFromHash(hash:string){if(['#chat','#messages','#history'].includes(hash))return 'receiver';const m=hash.match(/^#service\/([a-z0-9][a-z0-9-]{0,79})$/);return m?.[1]}
export function serviceHash(id:string){return '#service/'+id}
export const serviceDisplayName=(id:string,name:string)=>id==='receiver'?'消息':name


export function toggleTile(p:ServicePrefs,id:string):ServicePrefs{
 const hidden=p.hidden??[]
 return {...p,hidden:hidden.includes(id)?hidden.filter(x=>x!==id):[...hidden,id]}
}
export const visibleTiles=(ids:string[],p:ServicePrefs)=>orderedServiceIds(ids,p).filter(id=>!p.hidden?.includes(id))
