import {useState,useRef,useEffect} from 'react'
import templates from './wd-notices.json'
import {sendNotice,type Command} from './notice-send'
import type {Entry} from './conversation'
import {Button,Input} from './shadcn-controls'
export function NoticeSender({target,csrf,rows}:{target:string;csrf:string;rows:Entry[]}){
 const [t,set]=useState(templates[0]),[title,name]=useState(t.title),[body,edit]=useState(t.body)
 const [silent,mute]=useState(false),[progress,percent]=useState(0),[picture,image]=useState(''),[code,arm]=useState('')
 const [active,track]=useState<Command>(),[busy,lock]=useState(false),[result,report]=useState('')
 const pending=useRef<AbortController|null>(null)
 useEffect(()=>()=>pending.current?.abort(),[target])
 useEffect(()=>{
  if(!active||busy)return
  const timer=window.setTimeout(()=>{
   track(undefined);arm('');report('本地租约已到期，未确认设备状态。请重新核对后再发起。')
  },Math.max(0,active.issued*1000+45000-Date.now()))
  return ()=>window.clearTimeout(timer)
 },[active,busy])
 const live=['live','qa'].includes(t.kind)
 const valid=!!target&&!!title.trim()&&!!body.trim()&&(t.kind!=='picture'||!!picture)&&(t.kind!=='live'||/^[a-f0-9]{32}$/.test(code))&&Number.isInteger(progress)&&progress>=0&&progress<=100
 async function submit(op:string){
  if(!valid||busy)return
  const c:Command={kind:t.kind,sid:active?.sid??(t.kind==='live'?code:Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,'0')).join('')),rev:(active?.rev??0)+1,op,issued:Math.floor(Date.now()/1000),title,body,silent,progress:t.kind==='progress'?progress:-1,picture:t.kind==='picture'?picture:''}
  const controller=new AbortController();pending.current=controller
  lock(true);report('等待 Flip 2 核对系统通知…')
  try{
   const a=await sendNotice(target,csrf,c,AbortSignal.any([controller.signal,AbortSignal.timeout(25000)]))
   if(!a.ok){report('设备未确认发布 · '+a.status);return}
   track(t.ongoing&&a.status!=='removed'?c:undefined);if(a.status==='removed')arm('')
   report('设备回执 · '+(a.status==='removed'?'已撤销':a.status==='promoted'?'已提升':a.status==='posted'?'已发布':'常驻回退')+(live?' · 系统允许提升：'+(a.allowed?'是':'否'):'')+' · '+new Date(a.at*1000).toLocaleTimeString())
  }catch{report('未确认设备发布，禁止开始主屏操作。未自动重发。')}
  finally{lock(false)}
 }
 return <details className="my-3 rounded-2xl border p-3"><summary className="cursor-pointer py-2 font-semibold">发送 WD 通知</summary>
 <fieldset disabled={busy} className="grid min-w-0 gap-3">
 <label>通知模板<select className="block w-full min-h-11 border bg-card px-3" disabled={!!active} value={t.kind} onChange={e=>{
  const next=templates.find(v=>v.kind===e.target.value)!;set(next);name(next.title);edit(next.body);report('');arm('');image('')
 }}>{templates.map(x=><option key={x.kind} value={x.kind}>{x.label}</option>)}</select></label>
 {t.kind==='live'&&<label>手机单次通知会话码<Input disabled={!!active} autoComplete="off" value={code} onChange={e=>arm(e.target.value.trim())}/></label>}
 <label>标题<Input value={title} disabled={live||t.kind==='chat'} maxLength={80} onChange={e=>name(e.target.value)}/></label>
 <label>{t.kind==='live'?'授权任务':'正文'}<textarea className="block w-full border p-3" disabled={t.kind==='qa'||(live&&!!active)} value={body} maxLength={t.kind==='long'?4000:320} onChange={e=>edit(e.target.value)}/></label>
 {t.kind==='picture'&&<label>已发送的图片<select className="block w-full min-h-11 border bg-card" value={picture} onChange={e=>image(e.target.value)}><option value="">选择图片</option>{rows.filter(e=>e.out&&e.peer===target&&e.attachment&&/\.(png|jpe?g|webp)$/i.test(e.attachment.name)).map(e=><option key={e.seq} value={e.attachment!.file_id}>{e.body}</option>)}</select></label>}
 {t.kind==='progress'&&<label>任务进度 %<Input type="number" min={0} max={100} value={progress} onChange={e=>percent(Number(e.target.value))}/></label>}
 <label><input type="checkbox" checked={silent} disabled={!!active} onChange={e=>mute(e.target.checked)}/> 静音</label>
 <aside className="rounded-2xl bg-wd-wash p-4 break-words"><small>Watching Dot · Big → Flip 2 · {silent?'静音':'按系统设置'} · 发送时刻</small><h3 className="font-semibold">{title}</h3><p>{body}</p>
 {t.kind==='progress'&&<progress value={progress} max={100}/>}{t.kind==='busy'&&<progress/>}
 {live&&<p>提升状态待设备回执，未提升时使用常驻通知。45 秒无更新自动撤销。</p>}
 {t.kind==='open'&&<span>打开 WD</span>}</aside>
 <div className="flex flex-wrap gap-2">{(active?['update','end','cancel','fail']:['begin']).map(op=><Button key={op} htmlType="button" disabled={!valid} onClick={()=>void submit(op)}>{({begin:'发送通知',update:'更新原通知',end:'结束',cancel:'取消',fail:'标记失败'} as Record<string,string>)[op]}</Button>)}</div>
 <p role="status">{result}</p></fieldset></details>
}
