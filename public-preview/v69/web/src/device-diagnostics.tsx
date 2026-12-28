import {consoleFetch} from './console-session.ts'
import {useEffect,useRef,useState} from 'react'
import {Alert,Button,Modal,Select,Space,Typography} from './shadcn-controls'
import {validToken} from './actions'
import {record} from './status'
const common=[['version','安卓版本'],['display','屏幕分辨率'],['uptime','运行时长'],['storage','共享存储'],['power','电源状态']] as const
const extra=[['display-density','屏幕密度'],['build','系统构建号'],['battery','电池状态']] as const
const token=()=>document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
export default function DeviceDiagnostics({id,label}:{id:'flip'|'tv'|'zte',label:string}){
 const [open,setOpen]=useState(false),[busy,setBusy]=useState(false),[choice,setChoice]=useState<string>('version'),[error,setError]=useState(''),[output,setOutput]=useState('')
 const req=useRef<AbortController|null>(null)
 useEffect(()=>()=>req.current?.abort(),[])
 const choices=id==='flip'?[...common,...extra]:[...common]
 const close=()=>{req.current?.abort();req.current=null;setBusy(false);setOutput('');setError('');setOpen(false)}
 async function run(){
  if(req.current||!choices.some(([key])=>key===choice))return
  const grant=token()
  if(!validToken(grant)){setError('当前会话无设备操作授权。');return}
  const c=new AbortController();req.current=c;setBusy(true);setOutput('');setError('')
  try{
   const res=await consoleFetch('/api/'+id+'/diagnostics',{credentials:'same-origin',redirect:'error',cache:'no-store',method:'POST',body:new URLSearchParams({command:choice,form_token:grant}),signal:AbortSignal.any([c.signal,AbortSignal.timeout(9000)])})
   if(!res.ok)throw Error('诊断未完成（HTTP '+res.status+'）')
   const v:unknown=await res.json()
   if(!record(v)||typeof v.output!=='string'||v.output.length>4000)throw Error('诊断回执格式有误')
   if(!c.signal.aborted)setOutput(v.output||'设备未返回内容')
  }catch(e){if(!c.signal.aborted)setError(e instanceof Error?e.message:'诊断未完成')}
  finally{if(req.current===c){req.current=null;setBusy(false)}}
 }
 return <>
  <Button onClick={()=>setOpen(true)}>ADB 诊断</Button>
  <Modal open={open} title={label+' · ADB 诊断'} onCancel={close} footer={<Button onClick={close}>关闭</Button>}>
   <span className="text-xs text-muted-foreground">只读诊断</span>
   <Space wrap><Select aria-label="诊断项目" value={choice} onChange={setChoice} disabled={busy} options={choices.map(([value,label])=>({value,label}))} style={{minWidth:140}}/>
   <Button type="primary" onClick={()=>void run()} loading={busy}>运行检查</Button></Space>
   {error&&<Alert type="warning" message={error} className="mt-3"/>}
   {output&&<Typography.Paragraph role="status" className="mt-3"><pre className="whitespace-pre-wrap break-all">{output}</pre></Typography.Paragraph>}
  </Modal>
 </>
}
