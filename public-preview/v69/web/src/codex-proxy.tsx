import InfoHint from './info-hint'
import RequestContentPanel from './request-content-panel'
import {Eye,EyeOff,Copy,Check,Plus} from 'lucide-react'
import {canRequestKeyReveal,verifiedKeyUrl} from './key-access'
import MeterPanel from './meter-panel'
import {consoleFetch} from './console-session.ts'
import React,{useCallback,useEffect,useRef,useState} from 'react'
import {Alert,Button,Collapse,Descriptions,Flex,Input,List,ConfirmModal,Select,Segmented,Space,Tabs,Tag,Typography} from './shadcn-controls'
import {callableModels,configuredIngresses,requestRoutes,routeLabel,verifiedPublicIngress} from './codex-proxy-inventory'
type Usage={requests:number;failed:number;aborted:number;inputTokens:number;outputTokens:number;reportedTurns:number;lastAt:string|null;endpoints?:Record<string,Usage>}
type ProxyKey={createdAt?:string|null;revealable?:boolean;id:string;label:string;revokedAt:string|null;usage:Usage}
type ProxyConfig={defaultModel:string;runtime:string;effortByModel:Record<string,string>;enabledModels?:string[];defaultEffort?:string;revision?:number}
type Status={publicIngress?:unknown;legacyRevealable?:boolean;legacyUsage?:Usage;recent?:Audit[];recentLimit?:number;keys:ProxyKey[];supportedModels:string[];availableModels?:string[];modelCatalog?:Record<string,{listed:boolean;name:string}>;efforts:string[];persisted:boolean;modelCapabilities?:Record<string,string[]>;config:ProxyConfig}
const ingressHosts={
 easytier:import.meta.env.VITE_WD_EASYTIER_HOST,
 tailscaleIp:import.meta.env.VITE_WD_TAIL_IP,
 tailscaleDns:import.meta.env.VITE_WD_TAIL_DNS,
}
const url='/api/codex-proxy/admin'

function summary(s:Usage){
 return <Descriptions size="small" column={{xs:1,sm:2}} items={[
  {key:'requests',label:'调用',children:s.requests},{key:'failed',label:'失败',children:s.failed},
  {key:'aborted',label:'中断',children:s.aborted},{key:'reported',label:'有真实 Token 的调用',children:s.reportedTurns},
  {key:'input',label:'输入 Token',children:s.reportedTurns?s.inputTokens:'未上报'},
  {key:'output',label:'输出 Token',children:s.reportedTurns?s.outputTokens:'未上报'},
  {key:'last',label:'最后调用',children:s.lastAt?new Date(s.lastAt).toLocaleString('zh-CN'):'尚无'},
 ]}/>
}
export type Audit={id:string;keyId:string;at:string;endpoint:string;outcome:string;http?:number;ms:number;firstByteMs?:number;inBytes?:number;outBytes?:number;client?:string;requestedModel?:string;model?:string;runtime?:string;effort?:string;requestedEffort?:string;configuredEffort?:string;executionEffort?:string;effortSource?:string;stream?:boolean;format?:string;toolChoice?:string;tools?:number;items?:number;images?:number;temperature?:number;topP?:number;maxTokens?:number;seed?:number;parallelTools?:boolean;inputTokens?:number;outputTokens?:number;cachedTokens?:number;reasoningTokens?:number}
export function auditEffortFields(x:Audit):[string,unknown][]{
 return [
   ['请求指定档位',x.requestedEffort],['代理配置默认档位',x.configuredEffort],['提交给上游的档位',x.executionEffort],
   ['档位来源',x.effortSource==='request'?'请求指定':x.effortSource==='model-config'?'模型配置':x.effortSource==='proxy-default'?'代理默认':undefined],
   ['旧版档位记录（含义不完整）',x.effort],
 ]
}
export function AuditFields({x,keys}:{x:Audit;keys:ProxyKey[]}){
 const label=(id:string)=>id==='legacy'?'旧 Key':keys.find(k=>k.id===id)?.label??'未知 Key'
 const locale=(at:string)=>new Date(at).toLocaleString('zh-CN')
 const display=(v:unknown)=>v==null?'未记录':typeof v==='boolean'?(v?'是':'否'):String(v)
 const results:Record<string,string>={ok:'成功',failed:'失败',aborted:'中断'}
 const fields=(x:Audit):[string,unknown][]=>[
  ['开始时间',locale(x.at)],['Key',label(x.keyId)],['接口','POST '+x.endpoint],['结果',results[x.outcome]],['HTTP 状态',x.http],['客户端类型',x.client],
  ['总耗时 (ms)',x.ms],['首批响应数据 (ms)',x.firstByteMs],['输入正文 (B)',x.inBytes],['输出正文 (B)',x.outBytes],
  ['请求模型',x.requestedModel],['提交给上游的模型',x.model],['代理模式',x.runtime],...auditEffortFields(x),['流式',x.stream],['输出格式',x.format],
  ['工具选择',x.toolChoice],['工具数',x.tools],['消息／输入项数',x.items],['图片数',x.images],['并行工具',x.parallelTools],
  ['请求 Temperature',x.temperature],['请求 Top P',x.topP],['请求最大 Token',x.maxTokens],['请求 Seed',x.seed],
  ['输入 Token',x.inputTokens],['输出 Token',x.outputTokens],['缓存输入 Token',x.cachedTokens],['推理 Token',x.reasoningTokens],
 ]
 return <Descriptions size="small" column={{xs:1,sm:2,lg:3}} items={fields(x).map(([label,v])=>({key:label,label,children:display(v)}))}/>
}
export function AuditPanel({rows,keys,limit,initialKey,reload}:{rows?:Audit[];keys:ProxyKey[];limit?:number;initialKey?:string;reload:()=>void}){
 const [key,setKey]=useState(initialKey),[route,setRoute]=useState<string>(),[result,setResult]=useState<string>()
 useEffect(()=>setKey(initialKey),[initialKey])
 const label=(id:string)=>id==='legacy'?'旧 Key':keys.find(x=>x.id===id)?.label??'未知 Key'
 const locale=(at:string)=>new Date(at).toLocaleString('zh-CN')
 const results:Record<string,string>={ok:'成功',failed:'失败',aborted:'中断'}
 const data=(rows??[]).filter(x=>(!key||key===x.keyId)&&(!route||route===x.endpoint)&&(!result||result===x.outcome))

 return <Space direction="vertical" style={{width:'100%'}}>

 {rows===undefined&&<Alert type="info" showIcon message="暂无明细。"/>}
 <Flex wrap="wrap" gap={8}>
  <Select allowClear aria-label="筛选 Key" placeholder="全部 Key" style={{minWidth:130}} value={key} onChange={setKey} options={[{value:'legacy',label:'旧 Key'},...keys.map(k=>({value:k.id,label:k.label}))]}/>
  <Select allowClear aria-label="筛选接口" placeholder="全部接口" style={{minWidth:160}} value={route} onChange={setRoute} options={['/v1/responses','/v1/chat/completions','/api/chat','/api/generate'].map(value=>({value}))}/>
  <Select allowClear aria-label="筛选结果" placeholder="全部结果" style={{minWidth:118}} value={result} onChange={setResult} options={Object.entries(results).map(([value,label])=>({value,label}))}/>
  <Button onClick={reload}>刷新明细</Button>
 </Flex>
 {data.length?<Collapse items={data.map(x=>({key:x.id,label:<Flex wrap="wrap" gap={7} align="center"><Tag color={x.outcome==='ok'?'green':x.outcome==='failed'?'red':'default'}>{results[x.outcome]}</Tag><Typography.Text strong>{label(x.keyId)}</Typography.Text><Typography.Text code>{x.endpoint}</Typography.Text><Typography.Text type="secondary">{locale(x.at)} · {x.ms} ms</Typography.Text></Flex>,children:<AuditFields x={x} keys={keys}/>}))}/>:<Typography.Text type="secondary">暂无记录。</Typography.Text>}
 </Space>
}

async function proxyRequest(path='',fields?:Record<string,string>,signal?:AbortSignal){
 const token=document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??''
 if(fields&&!/^[A-Za-z0-9_-]{40,60}$/.test(token))throw Error('当前页面缺少操作校验，请刷新。')
 const r=await consoleFetch(url+path,{method:fields?'POST':'GET',cache:'no-store',credentials:'same-origin',redirect:'error',signal,
  body:fields?new URLSearchParams({...fields,form_token:token}):undefined})
 if(!r.ok)throw Error('代理管理请求未确认（HTTP '+r.status+'）。')
 return r.json()
}
function CopyRow({label,value}:{label:string;value:string}){
 const [copied,setCopied]=useState(false),[failed,setFailed]=useState(false)
 async function copy(){try{await navigator.clipboard.writeText(value);setCopied(true);setFailed(false);window.setTimeout(()=>setCopied(false),1600)}catch{setFailed(true)}}
 return <div className="grid min-w-0 gap-1 rounded-lg border p-3"><span className="text-sm font-medium">{label}</span><div className="flex min-w-0 items-start gap-2"><code className="min-w-0 flex-1 break-all select-all text-sm">{value}</code><Button size="small" className="shrink-0" aria-label={'复制 '+label} title={'复制 '+label} onClick={()=>void copy()}>{copied?<Check size={16}/>:<Copy size={16}/>}</Button></div>{failed&&<span role="status" className="text-sm text-muted-foreground">请选中文本复制</span>}</div>
}
export function InventoryPanel({status,stale,onConfig,busy=false}:{status?:Status;stale:boolean;onConfig?:(config:ProxyConfig)=>Promise<void>;busy?:boolean}){
 const models=callableModels(status?.supportedModels)
 const [picked,pick]=useState('')
 const inspect=models.find(m=>m.id===picked)?.id??models[0]?.id
 const publicReceipt=stale?undefined:verifiedPublicIngress(status?.publicIngress,ingressHosts.tailscaleDns)
 const ingresses=configuredIngresses(ingressHosts,publicReceipt)
 const [choice,setChoice]=useState<string>()
 const [configNotice,setConfigNotice]=useState('')
 const enabled=status?.config?.enabledModels??status?.supportedModels??[]
 const catalog=callableModels(status?.availableModels??status?.supportedModels)
 const defaultEffort=status?.config?.defaultEffort??status?.config?.effortByModel?.[status.config.defaultModel]??'low'
 const allowedEfforts=(status?.efforts??['low']).filter(e=>enabled.every(m=>(status?.modelCapabilities?.[m]??['low','medium','high','xhigh']).includes(e)))
 const editable=!!onConfig&&!busy&&!stale&&!!status?.config&&Array.isArray(status.availableModels)&&Array.isArray(status.config.enabledModels)
 async function change(next:Partial<ProxyConfig>){if(!editable||!status||!onConfig)return;setConfigNotice('');const merged={...status.config,...next};await onConfig(merged)}
 async function toggle(id:string,checked:boolean){if(!status)return;if(!checked&&id===status.config.defaultModel){setConfigNotice('请先切换默认模型，再关闭该模型。');return}if(checked&&!(status.modelCapabilities?.[id]??['low','medium','high','xhigh']).includes(defaultEffort)){setConfigNotice('该模型不支持当前默认强度。请先切换默认思考强度。');return}await change({enabledModels:checked?[...enabled,id]:enabled.filter(m=>m!==id)})}
 const ingress=ingresses.find(i=>i.id===choice)??ingresses[0]
 const openai=requestRoutes(ingress).filter(p=>p.startsWith('/v1/')),ollama=requestRoutes(ingress).filter(p=>p.startsWith('/api/'))
 return <div className="grid min-w-0 gap-4">
  {status?.config&&<section className="grid min-w-0 gap-3 rounded-xl border p-3"><div className="flex flex-wrap items-center justify-between gap-2"><h3 className="font-semibold">运行设置</h3>{busy&&<span role="status" className="text-xs">正在保存…</span>}</div>
    <div className="grid min-w-0 gap-3 sm:grid-cols-2"><label className="grid min-w-0 gap-1"><span className="text-sm font-medium">默认模型</span><Select aria-label="默认模型" value={status.config.defaultModel} disabled={!editable} options={enabled.map(value=>({value,label:value}))} onChange={value=>void change({defaultModel:value})}/></label>
    <label className="grid min-w-0 gap-1"><span className="flex items-center gap-1 text-sm font-medium">默认思考强度<InfoHint label="默认思考强度">未指定档位时使用；仅列出已开启模型共同支持的档位。</InfoHint></span><Select aria-label="默认思考强度" value={defaultEffort} disabled={!editable} options={allowedEfforts.map(value=>({value,label:value}))} onChange={value=>void change({defaultEffort:value})}/></label></div>
    
    <div className="grid min-w-0 gap-2 rounded-lg border p-3"><span className="flex items-center gap-1 font-medium text-sm">运行模式<InfoHint label="运行模式">POOL 复用后台进程，响应更快（推荐）；ONESHOT 每次启动独立进程，空闲资源更低。切换不打断现有请求，不改变模型能力或会话上下文。</InfoHint></span><Segmented block value={status.config.runtime} disabled={!editable} onChange={value=>void change({runtime:value})} options={[{value:'pool',label:'POOL · 复用'},{value:'oneshot',label:'ONESHOT · 单次'}]}/></div>
    {configNotice&&<p role="status" className="text-sm text-muted-foreground">{configNotice}</p>}
  </section>}
  <section className="grid min-w-0 gap-3 rounded-xl border p-3">
   <div className="flex flex-wrap items-center justify-between gap-2"><h3 className="font-semibold">接入配置</h3><Select aria-label="选择连接通道" value={ingress.id} onChange={v=>setChoice(v)} options={ingresses.map(i=>({value:i.id,label:i.label}))}/></div>
   {!publicReceipt&&<span className="text-sm text-muted-foreground">公网入口状态未确认</span>}
   <div className="grid min-w-0 gap-3 lg:grid-cols-2">
    {openai.length>0&&<article className="grid min-w-0 content-start gap-2 rounded-lg bg-muted/30 p-3"><h4 className="font-medium">OpenAI 兼容</h4><CopyRow label="Base URL" value={ingress.base+'/v1'}/><details className="grid gap-2"><summary className="cursor-pointer py-2 text-sm">标准接口详情</summary><div className="grid gap-2">{openai.map(p=><CopyRow key={p} label={routeLabel(p)} value={ingress.base+p}/>)}</div></details></article>}
    {ollama.length>0&&<article className="grid min-w-0 content-start gap-2 rounded-lg bg-muted/30 p-3"><h4 className="font-medium">Ollama 兼容转换</h4><CopyRow label="Base URL" value={ingress.base}/><details className="grid gap-2"><summary className="cursor-pointer py-2 text-sm">标准接口详情</summary><div className="grid gap-2">{ollama.map(p=><CopyRow key={p} label={routeLabel(p)} value={ingress.base+p}/>)}</div></details></article>}
   </div>
   {(ingress.id==='public-funnel'||ingress.id==='tail-dns')&&<a className="text-sm underline" href={ingress.base} target="_blank" rel="noreferrer">健康检查页</a>}
  </section>
  {inspect&&<section className="wd-model-view">
   <div><span>当前选中 · 仅用于复制</span><Select aria-label="选择模型 ID" value={inspect} onChange={pick} options={models.map(({id})=>({value:id,label:id}))}/><CopyRow label="模型 ID" value={inspect}/></div>
   <div><span>服务默认模型</span><strong>{status?.config.defaultModel}</strong><p>更改上方运行设置才会修改默认值。</p></div>
  </section>}
  <section className="grid min-w-0 gap-3 rounded-xl border p-3"><div className="flex flex-wrap items-center justify-between gap-2"><h3 className="font-semibold">可用模型 <InfoHint label="模型状态">上游隐藏表示上游目录未列出该模型。未开启表示当前代理未开放该模型。选择 ID 不会开启模型。</InfoHint></h3><span className="text-xs text-muted-foreground">已开启 {enabled.length} / {catalog.length}</span></div>
   {stale&&<span role="status" className="text-sm text-muted-foreground">模型列表未更新</span>}
   {!catalog.length&&<p className="text-sm text-muted-foreground">暂无模型</p>}
   <div className="grid min-w-0 gap-2 sm:grid-cols-2">{catalog.map(({id})=><article className="grid min-w-0 gap-1 rounded-lg border p-2" key={id}><div className="flex items-center gap-2"><label className="flex min-w-0 flex-1 items-center gap-2 text-sm"><input type="checkbox" checked={enabled.includes(id)} disabled={!editable||id===status?.config.defaultModel} aria-label={'开启 '+id} onChange={e=>void toggle(id,e.target.checked)}/><span>{id===status?.config.defaultModel?'默认模型':enabled.includes(id)?'已开启':'未开启'}</span></label>{status?.modelCatalog?.[id]?.listed===false&&<span className="text-xs text-muted-foreground">上游隐藏</span>}</div><CopyRow label="模型 ID" value={id}/><span className="text-xs text-muted-foreground break-words">{(status?.modelCapabilities?.[id]??[]).join(' · ')}</span></article>)}</div>
  </section>
 </div>
}
function KeyActions({item,disabled,mutate}:{item:ProxyKey;disabled:boolean;mutate:(path:string,fields:Record<string,string>)=>Promise<void>}){
 const [editing,edit]=useState(false),[label,setLabel]=useState(item.label)
 const id=item.id
 return <>
 <span>创建于 {item.createdAt?new Date(item.createdAt).toLocaleDateString('zh-CN'):'未知'}</span>
 {!editing?<Button size="small" disabled={disabled} onClick={()=>{setLabel(item.label);edit(true)}}>重命名</Button>:<>
 <Input aria-label="新名称" maxLength={64} value={label} onChange={e=>setLabel(e.target.value)}/>
 <Button disabled={disabled||!label.trim()} onClick={()=>{void mutate('/update-key',{id,label:label.trim()});edit(false)}}>保存</Button>
 <Button onClick={()=>edit(false)}>取消</Button></>}
 {item.revokedAt&&<><Button size="small" disabled={disabled} onClick={()=>void mutate('/update-key',{id,enabled:'true'})}>重新启用</Button>
 <ConfirmModal danger title="永久删除已停用的 Key？" description="删除后无法重新启用。已记录的请求统计仍保留。" okText="删除" cancelText="取消" onConfirm={()=>mutate('/delete-key',{id})}><Button size="small" danger disabled={disabled}>删除</Button></ConfirmModal></>}
 </>
}
export default function CodexProxyPanel(){
 const [status,setStatus]=useState<Status>(),[error,setError]=useState(''),[label,setLabel]=useState(''),[busy,setBusy]=useState(false)
 const [tab,setTab]=useState('keys'),[auditKey,setAuditKey]=useState<string>();
 const [selected,setSelected]=useState<string>(),[creating,setCreating]=useState(false)
 const [shown,setShown]=useState<{id:string;token:string}>(),[secretBusy,setSecretBusy]=useState(false),[secretNotice,setSecretNotice]=useState('')
 const secretWork=useRef<AbortController|null>(null), generation=useRef(0)
 const authorized=/^[A-Za-z0-9_-]{40,60}$/.test(document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'')
 const localAdmin=canRequestKeyReveal(window.location)
 const clearSecrets=useCallback(()=>{
  generation.current++
  secretWork.current?.abort();secretWork.current=null
  setSecretBusy(false);setShown(undefined);setSecretNotice('')
 },[])
 useEffect(()=>{
  const hidden=()=>{if(document.visibilityState==='hidden')clearSecrets()}
  document.addEventListener('visibilitychange',hidden);window.addEventListener('pagehide',clearSecrets)
  return ()=>{document.removeEventListener('visibilitychange',hidden);window.removeEventListener('pagehide',clearSecrets);generation.current++;secretWork.current?.abort();secretWork.current=null}
 },[clearSecrets])
 const [probe,setProbe]=useState<{ms:number;at:string}>()
 const [checking,setChecking]=useState(false)
 const refresh=useCallback(async(signal?:AbortSignal)=>{
  const start=performance.now();setChecking(true)
  try{const data:Status=await proxyRequest('',undefined,signal)
   if(!Array.isArray(data.keys)||!Array.isArray(data.supportedModels)||!data.config)throw Error('代理返回的管理数据无效。')
   setStatus(data);setError('');setProbe({ms:Math.round(performance.now()-start),at:new Date().toLocaleTimeString('zh-CN',{hour12:false})})
  }catch(e){if(!signal?.aborted)setError(e instanceof Error?e.message :'无法读取代理状态。')}finally{if(!signal?.aborted)setChecking(false)}
 },[])
 useEffect(()=>{const c=new AbortController();void refresh(c.signal);return()=>c.abort()},[refresh])
 useEffect(()=>{if(shown&&status&&(error||status.keys.some(k=>k.id===shown.id&&!!k.revokedAt)))clearSecrets()},[shown,status,error,clearSecrets])
 async function mutate(path:string,fields:Record<string,string>){
  if(busy)return
  if(path!=='/create-key')clearSecrets()
  const expected=generation.current
  setBusy(true)
  try{const data=await proxyRequest(path,fields);if(path==='/create-key'){
    if(typeof data.token!=='string'||!/^wdp_[A-Za-z0-9_-]{43}$/.test(data.token))throw Error('Key 已请求，但没有收到有效回执，请先刷新列表。')
    if(expected===generation.current&&typeof data.key?.id==='string'){setShown({id:data.key.id,token:data.token});setLabel('');setCreating(false);setSecretNotice('新 Key 已创建')}
   }
   await refresh()
  }catch(e){setError(e instanceof Error?e.message:'操作未确认，请先刷新列表。')}finally{setBusy(false)}
 }
 async function copyToken(token:string,expected:number){
  try{await navigator.clipboard.writeText(token);if(expected===generation.current)setSecretNotice('已复制 Key。')}
  catch{if(expected===generation.current)setSecretNotice('无法写入剪贴板，请显示 Key 后手动复制。')}
 }
 async function useExisting(id:string,mode:'show'|'copy',available:boolean){
  if(shown?.id===id){if(mode==='show'){clearSecrets();return}await copyToken(shown.token,generation.current);return}
  if(!authorized||!localAdmin||!available||secretWork.current||!(/^(?:[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}|legacy-default)$/.test(id)))return
  const work=new AbortController();secretWork.current=work
  const expected=generation.current
  setSecretBusy(true);setSecretNotice('')
  try{
   const value=await proxyRequest('/reveal-key',{id},work.signal)
   if(work.signal.aborted||expected!==generation.current)return
   if(typeof value.token!=='string'||!(/^[\x21-\x7E]{1,512}$/).test(value.token))throw Error()
   if(mode==='show')setShown({id,token:value.token})
   else await copyToken(value.token,expected)
  }catch{if(!work.signal.aborted)setSecretNotice('未能完成操作：凭证不可用或未获授权。')}
  finally{if(secretWork.current===work){secretWork.current=null;setSecretBusy(false)}}
 }
 const keyBlockReason=!authorized?'未授权，请刷新。':!localAdmin?'此入口只能管理 Key；原值仅 Big 本机 HTTPS 或本人 Tailscale HTTPS 可查看。':'';
 const secretField=(id:string,available:boolean)=>{
  const visible=shown?.id===id,enabled=visible||(!secretBusy&&authorized&&localAdmin&&available)
  return <div className="flex min-w-0 items-center gap-2 rounded-lg border p-2"><code className="min-w-0 flex-1 break-all select-text text-sm" aria-label={visible?'已显示 Key':'已隐藏 Key'}>{visible?shown!.token:'********************************'}</code><Button size="small" disabled={!enabled} aria-label={visible?'隐藏 Key':'显示 Key'} title={visible?'隐藏 Key':keyBlockReason||'显示 Key'} onClick={()=>void useExisting(id,'show',available)}>{visible?<EyeOff size={17}/>:<Eye size={17}/>}</Button><Button size="small" disabled={!enabled} aria-label="复制 Key" title={keyBlockReason||'复制 Key'} onClick={()=>void useExisting(id,'copy',available)}><Copy size={17}/></Button></div>
 }
 return <section aria-label="Codex Proxy 专属设置" className="wd-proxy-hub">
  <header className="wd-proxy-head">
   <div className="wd-proxy-line"><strong>Codex Proxy</strong><span role="status" data-ok={!!probe&&!error&&!checking}>{checking?'检查中':error?'状态未确认':probe?'管理接口正常':'待检查'}</span>
   <Button disabled={checking||busy} onClick={()=>void refresh()}>检查连接</Button></div>
   <div className="wd-proxy-stats">{[['管理请求耗时',probe&&!error?probe.ms+' ms':'—'],['上次成功',probe?.at??'—'],['运行模式',status?.config.runtime?.toUpperCase()??'—'],['已开启模型',status?.config.enabledModels?.length??'—']].map(([label,value])=><div key={label}><span>{label}</span><strong>{value}</strong></div>)}</div>
  </header>
  {!authorized&&<Alert type="warning" message="当前页面只读，请刷新控制台以验证管理权限。"/>}
  {error&&<Alert role="alert" type="warning" showIcon message={error}/>}
  <Tabs activeKey={tab} onChange={next=>{clearSecrets();setTab(next)}} items={[
   {key:'keys',label:'Key 与用量额度',children:<Space direction="vertical" style={{width:'100%'}}>
    <div className="flex flex-wrap items-center justify-between gap-2"><Typography.Text strong>Key 与额度</Typography.Text><Button size="small" aria-label="创建 Key" title="创建 Key" disabled={!authorized||!status||busy||!!error} onClick={()=>{setCreating(v=>!v);setLabel('')}}><Plus size={18}/></Button></div>

    {!localAdmin&&<Alert type="warning" message={<span>当前地址不能验证 Key 原值查看权限。请使用 Big 本机 HTTPS 或 <a href={verifiedKeyUrl} className="underline" target="_blank" rel="noopener noreferrer">本人 Tailscale HTTPS 控制台</a> 查看/复制。</span>}/>}
    {secretNotice&&<span role="status">{secretNotice}</span>}
    {status&&!status.persisted&&<Alert type="warning" message="统计未确认保存。"/>}
    {creating&&<div className="flex flex-wrap items-center gap-2 rounded-lg border p-2"><Input autoFocus aria-label="Key 名称" placeholder="输入 Key 名称" maxLength={64} style={{maxWidth:220}} value={label} onChange={e=>setLabel(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'&&label.trim()&&!busy)void mutate('/create-key',{label:label.trim()})}}/><Button type="primary" disabled={!authorized||!status||!label.trim()||!!error} loading={busy} onClick={()=>void mutate('/create-key',{label:label.trim()})}>创建</Button><Button onClick={()=>setCreating(false)}>取消</Button></div>}
    <List size="small" locale={{emptyText:status?'暂无已分发的 Key':'正在读取代理管理状态'}} dataSource={status?.keys??[]} renderItem={key=><List.Item key={key.id}>
     <Space direction="vertical" style={{width:'100%'}}>
      <Flex wrap="wrap" gap={8} align="center">
       <KeyActions item={key} disabled={!authorized||busy||!!error} mutate={mutate}/>
       <Typography.Text strong>{key.label}</Typography.Text><Tag>{key.revokedAt?'已停用':'有效'}</Tag>
       <Button size="small" onClick={()=>setSelected(selected===key.id?undefined:key.id)}>{selected===key.id?'收起用量':'查看用量'}</Button>
       <Button size="small" onClick={()=>{clearSecrets();setAuditKey(key.id);setTab('audit')}}>查看逐次明细</Button>
       {!key.revealable&&<Typography.Text type="secondary">不可查看</Typography.Text>}
       {!key.revokedAt&&<ConfirmModal danger title="停用这个 Key？" description="使用它的客户端将无法再调用，历史计数保留。" okText="停用" cancelText="取消" onConfirm={()=>mutate('/revoke-key',{id:key.id})}><Button size="small" danger disabled={!authorized||busy||!!error}>停用</Button></ConfirmModal>}
      </Flex>
      {secretField(key.id,!error&&!key.revokedAt&&key.revealable===true)}
      {selected===key.id&&<>{summary(key.usage)}{Object.entries(key.usage.endpoints??{}).map(([endpoint,usage])=><section key={endpoint}><Typography.Text strong>{endpoint}</Typography.Text>{summary(usage)}</section>)}</>}
     </Space>
    </List.Item>}/>
   <MeterPanel api={proxyRequest} keys={status?.keys??[]} models={status?.supportedModels??[]}/>
   </Space>},
   {key:'audit',label:'逐次调用明细',children:authorized&&localAdmin?<RequestContentPanel api={proxyRequest} keys={status?.keys??[]} allowed={true} recent={status?.recent??[]} initialKey={auditKey} reload={()=>void refresh()} renderCall={x=><AuditFields x={x} keys={status?.keys??[]}/>}/>:<AuditPanel rows={status?.recent} keys={status?.keys??[]} limit={status?.recentLimit} initialKey={auditKey} reload={()=>void refresh()}/>},
   {key:'api',label:'API 类型与参数',children:<InventoryPanel status={status} stale={!!error&&!!status} busy={busy} onConfig={authorized?config=>mutate('/config',{config:JSON.stringify(config)}):undefined}/>},
  ]}/>
 </section>
}

