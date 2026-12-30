// A missing manager health field from a legacy API is unknown, not a mount failure.
export function projectWebDav(rows) {
 const manager=rows.find(r=>r.id==='webdav-manager')
 const drives=rows.filter(r=>r.id==='webdav-c'||r.id==='webdav-d')
 if(!manager&&!drives.length)return rows
 const dav={...(manager??{id:'webdav-manager',name:'WebDAV 管理',status:'unknown',label:'管理状态未确认',detail:'旧版接口未提供管理状态'}),drives:drives.slice().sort((a,b)=>a.id.localeCompare(b.id))}
 return [...rows.filter(r=>r!==manager&&!drives.includes(r)).map(r=>drives.some(d=>d.id===r.parentId)?{...r,parentId:dav.id}:r),dav]
}
