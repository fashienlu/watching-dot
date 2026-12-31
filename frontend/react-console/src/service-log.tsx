import {useEffect,useState} from 'react'
import {consoleFetch} from './console-session'
import {Button} from './shadcn-controls'
import {readLog} from './service-log-data'

export function ServiceLog({id}:{id:string}){
 const [open,setOpen]=useState(false)
 const [page,setPage]=useState(1)
 const [result,setResult]=useState<Awaited<ReturnType<typeof readLog>>>()
 const [error,setError]=useState(false)
 useEffect(()=>{
  if(!open)return
  const stop=new AbortController()
  setResult(undefined)
  setError(false)
  readLog(id,page,stop.signal,consoleFetch).then(rows=>{
   if(!stop.signal.aborted)setResult(rows)
  }).catch(()=>{if(!stop.signal.aborted)setError(true)})
  return ()=>stop.abort()
 },[open,page,id])
 return <details onToggle={e=>setOpen(e.currentTarget.open)}>
  <summary className="cursor-pointer py-3 font-medium">状态与操作日志</summary>
  {error?<p role="alert">日志读取失败，请收起后重试。</p>:!result?<p>正在读取…</p>:<>
   {!result.records.length&&<p>暂无记录</p>}
   {result.records.map((r,i)=><p className="flex flex-wrap justify-between gap-2 py-1 text-sm" key={i}><time>{new Date(r.at).toLocaleString('zh-CN')}</time>{r.label}</p>)}
   {(page>1||result.total>10)&&<div className="flex items-center gap-2 pt-2">
    <Button disabled={page===1} onClick={()=>setPage(page-1)}>上一页</Button>第 {page} 页
    <Button disabled={page*10>=result.total} onClick={()=>setPage(page+1)}>下一页</Button>
   </div>}
  </>}
 </details>
}
