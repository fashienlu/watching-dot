import {useEffect,useState} from 'react'
import {consoleFetch} from './console-session'

type Snapshot={pending?:number|null,deliveryError?:boolean,fresh:boolean,at:number|null,rows:{id:string,state:string,model?:string}[]|null}
const names:Record<string,string>={device:'在线',offline:'离线',unauthorized:'未授权'}
export function InventoryView({data,denied=false}:{data?:Snapshot,denied?:boolean}){
 return <section className="mb-4 rounded-xl border p-4" aria-label="ADB 连接清单">
 <h2>ADB 连接清单</h2>
 <p role="status">{denied?'仅限所有者私有入口':data?.fresh?'当前快照':data?.at?'状态未知 · 以下为上次成功快照':'状态未知 · 暂无可靠快照'} {data?.at&&new Date(data.at*1000).toLocaleString('zh-CN',{hour12:false})}</p>
 {data?.fresh&&data.rows?.length===0&&<p>当前没有 ADB 连接</p>}
 {!!data?.rows?.length&&<div className="overflow-x-auto"><table className="w-full text-left"><thead><tr><th>型号</th><th>连接标识</th><th>快照状态</th></tr></thead>
 <tbody>{data.rows.map(r=><tr key={r.id}><td>{r.model||'—'}</td><td className="break-all">{r.id}</td><td>{Object.hasOwn(names,r.state)?names[r.state]:r.state}</td></tr>)}</tbody></table></div>}
 {!denied&&<small>只读监视 · 通知接收端未配置 · WD 恢复未启用 · 待发 {data?.pending??"未知"} {data?.deliveryError&&"记录或投递失败"}</small>}
 </section>
}
export function AdbInventory(){
 const [data,set]=useState<Snapshot>(),[denied,deny]=useState(false)
 useEffect(()=>watchInventory(set,()=>deny(true)),[])
 return <InventoryView data={data} denied={denied}/>
}
export function watchInventory(set:(value:Snapshot|undefined|((previous?:Snapshot)=>Snapshot|undefined))=>void,deny:()=>void,request=consoleFetch,period=5000){
  const ac=new AbortController()
  let timer:ReturnType<typeof setTimeout>|undefined
  async function poll(){
   try{
    const r=await request('/api/adb/inventory',{cache:'no-store',signal:AbortSignal.any([ac.signal,AbortSignal.timeout(5000)])})
    if(ac.signal.aborted)return
    if([401,403,404].includes(r.status)){set(undefined);deny();return}
    if(!r.ok)throw Error()
    const v=await r.json()
    if(typeof v.fresh!=='boolean'||!(v.rows===null&&!v.fresh||Array.isArray(v.rows)&&v.rows.length<=128&&v.rows.every((x:{id:string,state:string})=>typeof x.id==='string'&&typeof x.state==='string'&&(!('model' in x)||x.model==null||typeof x.model==='string'))))throw Error()
    if(!ac.signal.aborted)set(v)
   }catch{if(!ac.signal.aborted)set(old=>old&&{...old,fresh:false})}
   if(!ac.signal.aborted)timer=setTimeout(poll,period)
  }
  void poll()
  return ()=>{ac.abort();clearTimeout(timer)}
}
