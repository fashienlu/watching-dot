import {consoleFetch} from './console-session.ts'
import {record} from './status.ts'
import {validToken} from './actions.ts'
const path='/api/wd/v1/admin/windows-banners'
export async function banners(signal:AbortSignal,request:typeof fetch=consoleFetch,change?:{enabled:boolean;csrf:string}):Promise<boolean>{
 if(change&&!validToken(change.csrf))throw new Error('当前入口没有设置权限')
 const r=await request(path,{method:change?'PUT':'GET',credentials:'same-origin',cache:'no-store',signal,headers:change?{'Content-Type':'application/json','X-WD-CSRF':change.csrf}:{Accept:'application/json'},body:change?JSON.stringify({enabled:change.enabled}):undefined})
 if(!r.ok)throw new Error('弹窗设置未确认（HTTP '+r.status+'）')
 const x:unknown=await r.json()
 if(!record(x)||typeof x.enabled!=='boolean'||(change&&x.enabled!==change.enabled))throw new Error('返回状态未确认')
 return x.enabled
}
