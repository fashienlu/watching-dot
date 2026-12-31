import {consoleFetch} from './console-session.ts'
const url='/api/codex-proxy/admin'
export async function proxyRequest(path='',fields?:Record<string,string>,signal?:AbortSignal){
 const token=document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
 if(fields&&!/^[A-Za-z0-9_-]{40,60}$/.test(token))throw Error('当前页面缺少操作校验，请刷新。')
 const r=await consoleFetch(url+path,{method:fields?'POST':'GET',cache:'no-store',credentials:'same-origin',redirect:'error',signal,
  body:fields?new URLSearchParams({...fields,form_token:token}):undefined})
 if(!r.ok)throw Error('代理管理请求未确认（HTTP '+r.status+'）。')
 return r.json()
}
