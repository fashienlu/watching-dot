// Archive start strings are device-local wall-clock time, not UTC/ISO instants.
// Never infer a clip duration or coverage from file size or another clip's start.
export type ArchiveEntry={start:string;bytes:number;playbackId?:string}
export type ArchiveListing={count:number;entries:ArchiveEntry[]}
export function parseStart(start:string):{date:string;slot:number}|undefined {
 const m=/^(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2}):(\d{2})$/.exec(start)
 if(!m)return
 const [y,mo,d,h,min,s]=m.slice(1).map(Number)
 const leap=y%4===0&&(y%100!==0||y%400===0)
 const days=[31,leap?29:28,31,30,31,30,31,31,30,31,30,31]
 if(y<1||mo<1||mo>12||d<1||d>days[mo-1]||h>23||min>59||s>59)return
 return {date:start.slice(0,10),slot:h*2+(min>=30?1:0)}
}
export function archiveDates(entries:ArchiveEntry[]):string[]{return [...new Set(entries.map(e=>parseStart(e.start)?.date).filter((x):x is string=>!!x))].sort().reverse()}
export function slotLabel(slot:number):string {const n=slot*30;return `${String(Math.floor(n/60)).padStart(2,'0')}:${String(n%60).padStart(2,'0')}`}
export function archiveDay(listing:ArchiveListing,date:string){
 const rows=listing.entries.filter(e=>parseStart(e.start)?.date===date).sort((a,b)=>b.start.localeCompare(a.start))
 const dates=archiveDates(listing.entries)
 // Backend returns newest 240 rows only: oldest listed day may be incomplete.
 const oldest=dates.at(-1)
 const incomplete=listing.count>listing.entries.length&&(!oldest||date<=oldest)
 const cutoff=oldest===date&&rows.length?parseStart(rows[rows.length-1].start)!.slot:48
 const slots=Array.from({length:48},(_,index)=>{
  const entries=rows.filter(e=>parseStart(e.start)?.slot===index)
  return {index,entries,playable:entries.filter(e=>!!e.playbackId).length,unknown:!entries.length&&incomplete&&index<cutoff}
 })
 return {rows,slots,incomplete}
}
export function archiveRange(rows:ArchiveEntry[],from:number,to:number):ArchiveEntry[]{
 if(!Number.isInteger(from)||!Number.isInteger(to)||from<0||to>48||from>=to)return []
 return rows.filter(row=>{const s=parseStart(row.start)?.slot;return s!==undefined&&s>=from&&s<to})
}
