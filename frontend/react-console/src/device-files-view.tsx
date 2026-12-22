import {consoleFetch} from './console-session.ts'
import {Button,Input} from './shadcn-controls'
import React,{useEffect,useRef,useState} from 'react'
import {fetchDeviceFile,folder,listUrl,names,uploadDeviceFile,type DeviceId,type Root} from './device-files'
import {validToken} from './actions'
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
type Listing=ReturnType<typeof folder>&{root:Root;path:string[]}
const button='wd-native-action min-h-11 rounded-lg border border-wd-line px-3 disabled:opacity-50'
export default function DeviceFiles({id,label}:{id:DeviceId;label:string}){
 const pending=useRef<AbortController|null>(null)
 const [roots,setRoots]=useState<ReturnType<typeof names>|null>(null),[list,setList]=useState<Listing|null>(null)
 const [loading,setLoading]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState('')
 useEffect(()=>()=>pending.current?.abort(),[])
 async function get(url:string,accept:(json:unknown)=>void){
  if(pending.current)return
  const c=new AbortController();pending.current=c;setLoading(true);setError('')
  try{
   const r=await consoleFetch(url,{credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([c.signal,AbortSignal.timeout(15000)])})
   if(!r.ok)throw Error('目录读取失败（HTTP '+r.status+'）')
   const payload:unknown=await r.json()
   if(!c.signal.aborted)accept(payload)
  }catch(e){if(!c.signal.aborted)setError(e instanceof Error?e.message:'目录读取失败')}
  finally{if(pending.current===c){pending.current=null;if(!c.signal.aborted)setLoading(false)}}
 }
 const open=(root:Root,path:string[])=>void get(listUrl(id,root,path),d=>setList({...folder(d),root,path}))
 async function download(item:string,selection:Listing){
  if(pending.current)return
  const c=new AbortController();pending.current=c;setLoading(true);setError('')
  try{
   const blob=await fetchDeviceFile(id,selection.root,selection.path,item,AbortSignal.any([c.signal,AbortSignal.timeout(30000)]))
   if(c.signal.aborted)return
   const url=URL.createObjectURL(blob)
   const a=document.createElement('a');a.href=url;a.download=item
   try{document.body.append(a);a.click()}finally{a.remove();setTimeout(()=>URL.revokeObjectURL(url),30000)}
  }catch(e){if(!c.signal.aborted)setError(e instanceof Error?e.message:'下载未完成')}
  finally{if(pending.current===c){pending.current=null;if(!c.signal.aborted)setLoading(false)}}
 }
 async function upload(file:File,selection:Listing){
  if(pending.current)return
  const c=new AbortController();pending.current=c;setLoading(true);setError('');setNotice('')
  let success=false
  try{
   await uploadDeviceFile(id,selection.root,selection.path,file,token(),AbortSignal.any([c.signal,AbortSignal.timeout(35000)]))
   if(!c.signal.aborted){success=true;setNotice('设备已确认收到 '+file.name)}
  }catch(e){if(!c.signal.aborted)setError(e instanceof Error&&e.name!=='TimeoutError'?e.message:'上传超时，未自动重试。请先检查目录。')}
  finally{if(pending.current===c){pending.current=null;if(!c.signal.aborted)setLoading(false)}}
  if(success)open(selection.root,selection.path)
 }
  return <section aria-label={label+'共享目录'} className="mt-3 border-t border-wd-line pt-3">
  {roots===null?<Button className={button} disabled={loading} onClick={()=>void get('/api/device-files/'+id+'/status',d=>setRoots(names(d)))}>浏览共享目录</Button>:<>
   {list?<><p className="mb-2 break-all">{roots.find(r=>r.key===list.root)?.label}{list.path.length?' / '+list.path.join(' / '):''}</p>
    <Button className={button} disabled={loading} onClick={()=>list.path.length?open(list.root,list.path.slice(0,-1)):setList(null)}>上一级</Button>
    {validToken(token())&&<label className="my-2 block text-sm">上传到此目录（不覆盖同名文件）<Input type="file" className="mt-1 block max-w-full" disabled={loading} onChange={e=>{const f=e.currentTarget.files?.[0];e.currentTarget.value='';if(f)void upload(f,list)}}/></label>}
    {list.clipped&&<p>仅显示前 200 项。</p>}
    {!list.entries.length&&<p>此目录为空。</p>}
    <ul className="mt-2 grid gap-1">{list.entries.map((e,i)=><li className="break-all" key={i}>{e.directory?<Button className={button} disabled={loading||list.path.length>=8} onClick={()=>open(list.root,[...list.path,e.name])}>{e.name}</Button>:<Button className={button} disabled={loading} aria-label={"下载 "+e.name} onClick={()=>void download(e.name,list)}>{e.name}</Button>}</li>)}</ul>
   </>:<div className="flex flex-wrap gap-2">{roots.length===0&&<p>没有可浏览的共享目录。</p>}{roots.map(r=><Button className={button} key={r.key} disabled={loading} onClick={()=>open(r.key,[])}>{r.label}</Button>)}</div>}
   <p className="mt-2 text-sm">只访问已登记的共享目录，单个文件最大 16 MiB。</p>
  </>}
  {loading&&<p role="status">正在读取目录…</p>}{notice&&<p role="status">{notice}</p>}{error&&<p role="alert">{error}</p>}
 </section>
}
