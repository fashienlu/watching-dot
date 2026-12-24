import RequestContentPanel from './request-content-panel'
import {canRequestKeyReveal,verifiedKeyUrl} from './key-access'
import MeterPanel from './meter-panel'
import {consoleFetch} from './console-session.ts'
import React,{useCallback,useEffect,useRef,useState} from 'react'
import {Alert,Button,Collapse,Descriptions,Flex,Input,List,Modal,ConfirmModal,Select,Space,Tabs,Tag,Typography} from './shadcn-controls'
import {callableModels,configuredIngresses,protocolLabels,requestRoutes,verifiedPublicIngress,type Protocol} from './codex-proxy-inventory'
type Usage={requests:number;failed:number;aborted:number;inputTokens:number;outputTokens:number;reportedTurns:number;lastAt:string|null;endpoints?:Record<string,Usage>}
type ProxyKey={createdAt?:string|null;revealable?:boolean;id:string;label:string;revokedAt:string|null;usage:Usage}
type Status={publicIngress?:unknown;legacyRevealable?:boolean;legacyUsage?:Usage;recent?:Audit[];recentLimit?:number;keys:ProxyKey[];supportedModels:string[];efforts:string[];persisted:boolean;config:{defaultModel:string;runtime:string;effortByModel:Record<string,string>}}
const ingressHosts={
 easytier:import.meta.env.VITE_WD_EASYTIER_HOST,
 tailscaleIp:import.meta.env.VITE_WD_TAIL_IP,
 tailscaleDns:import.meta.env.VITE_WD_TAIL_DNS,
}
const url='/api/codex-proxy/admin'
const auth='Authorization: Bearer <Key>'
const specs=[
 {key:'responses',label:'Responses',routes:[
  ['POST /v1/responses','input（必填，文本或输入项列表）；model、instructions、stream（SSE）。工具和结构化输出按代理实现支持；不保证兼容 OpenAI 的全部参数。'],
  ['GET /v1/models','列出代理支持的模型，无请求体。'],
  ['GET /v1/pricing','查看报价表，无请求体。此查询不计为推理调用。']]},
 {key:'chat',label:'Chat Completions',routes:[
  ['POST /v1/chat/completions','messages（必填）；model、stream（SSE）、tools、tool_choice、response_format（json_object / json_schema）。'],
  ['GET /v1/models','与 Responses 共用模型列表。']]},
 {key:'ollama',label:'Ollama 兼容',routes:[
  ['POST /api/chat','model、messages（必填）；stream（默认开启，NDJSON）、tools、format（json 或 JSON Schema）。消息可包含 images。'],
  ['POST /api/generate','model、prompt（必填）；system、images、tools、format、stream。不会处理 context、raw: true、suffix。'],
  ['GET /api/tags','列出可用模型，无请求体。'],
  ['POST /api/show','model 或 name，查看指定模型。']]},
]
function summary(s:Usage){
 return <Descriptions size="small" column={{xs:1,sm:2}} items={[
  {key:'requests',label:'调用',children:s.requests},{key:'failed',label:'失败',children:s.failed},
  {key:'aborted',label:'中断',children:s.aborted},{key:'reported',label:'有真实 Token 的调用',children:s.reportedTurns},
  {key:'input',label:'输入 Token',children:s.reportedTurns?s.inputTokens:'未上报'},
  {key:'output',label:'输出 Token',children:s.reportedTurns?s.outputTokens:'未上报'},
  {key:'last',label:'最后调用',children:s.lastAt?new Date(s.lastAt).toLocaleString('zh-CN'):'尚无'},
 ]}/>
}
type Audit={id:string;keyId:string;at:string;endpoint:string;outcome:string;http?:number;ms:number;firstByteMs?:number;inBytes?:number;outBytes?:number;client?:string;requestedModel?:string;model?:string;runtime?:string;effort?:string;requestedEffort?:string;configuredEffort?:string;executionEffort?:string;effortSource?:string;stream?:boolean;format?:string;toolChoice?:string;tools?:number;items?:number;images?:number;temperature?:number;topP?:number;maxTokens?:number;seed?:number;parallelTools?:boolean;inputTokens?:number;outputTokens?:number;cachedTokens?:number;reasoningTokens?:number}
export function auditEffortFields(x:Audit):[string,unknown][]{
 return [
   ['请求指定档位',x.requestedEffort],['代理配置默认档位',x.configuredEffort],['提交给上游的档位',x.executionEffort],
   ['档位来源',x.effortSource==='request'?'请求指定':x.effortSource==='model-config'?'模型配置':x.effortSource==='proxy-default'?'代理默认':undefined],
   ['旧版档位记录（含义不完整）',x.effort],
 ]
}
export function AuditPanel({rows,keys,limit,initialKey,reload}:{rows?:Audit[];keys:ProxyKey[];limit?:number;initialKey?:string;reload:()=>void}){
 const [key,setKey]=useState(initialKey),[route,setRoute]=useState<string>(),[result,setResult]=useState<string>()
 useEffect(()=>setKey(initialKey),[initialKey])
 const label=(id:string)=>id==='legacy'?'旧 Key':keys.find(x=>x.id===id)?.label??'未知 Key'
 const display=(v:unknown)=>v==null?'未记录':typeof v==='boolean'?(v?'是':'否'):String(v)
 const locale=(at:string)=>new Date(at).toLocaleString('zh-CN')
 const results:Record<string,string>={ok:'成功',failed:'失败',aborted:'中断'}
 const data=(rows??[]).filter(x=>(!key||key===x.keyId)&&(!route||route===x.endpoint)&&(!result||result===x.outcome))
 const fields=(x:Audit):[string,unknown][]=>[
  ['开始时间',locale(x.at)],['Key',label(x.keyId)],['接口','POST '+x.endpoint],['结果',results[x.outcome]],['HTTP 状态',x.http],['客户端类型',x.client],
  ['总耗时 (ms)',x.ms],['首批响应数据 (ms)',x.firstByteMs],['输入正文 (B)',x.inBytes],['输出正文 (B)',x.outBytes],
  ['请求模型',x.requestedModel],['提交给上游的模型',x.model],['代理模式',x.runtime],...auditEffortFields(x),['流式',x.stream],['输出格式',x.format],
  ['工具选择',x.toolChoice],['工具数',x.tools],['消息／输入项数',x.items],['图片数',x.images],['并行工具',x.parallelTools],
  ['请求 Temperature',x.temperature],['请求 Top P',x.topP],['请求最大 Token',x.maxTokens],['请求 Seed',x.seed],
  ['输入 Token',x.inputTokens],['输出 Token',x.outputTokens],['缓存输入 Token',x.cachedTokens],['推理 Token',x.reasoningTokens],
 ]
 return <Space direction="vertical" style={{width:'100%'}}>
 <Typography.Text type="secondary">所有 Key 合计最近 {limit??80} 次调用。此明细统计表仅保存请求参数元数据、代理提交参数及使用量，不保存请求或响应正文。独立的“请求审计”按用户启用的规则另行加密保存请求正文，默认保留 7 天，可关闭或调整期限。请求指定档位、代理配置默认档位和提交给上游的档位分别展示；提交值不代表上游实际采用，历史未记录值不推断。</Typography.Text>
 {rows===undefined&&<Alert type="info" showIcon message="当前代理尚未返回逐次明细。"/>}
 <Flex wrap="wrap" gap={8}>
  <Select allowClear aria-label="筛选 Key" placeholder="全部 Key" style={{minWidth:130}} value={key} onChange={setKey} options={[{value:'legacy',label:'旧 Key'},...keys.map(k=>({value:k.id,label:k.label}))]}/>
  <Select allowClear aria-label="筛选接口" placeholder="全部接口" style={{minWidth:160}} value={route} onChange={setRoute} options={['/v1/responses','/v1/chat/completions','/api/chat','/api/generate'].map(value=>({value}))}/>
  <Select allowClear aria-label="筛选结果" placeholder="全部结果" style={{minWidth:118}} value={result} onChange={setResult} options={Object.entries(results).map(([value,label])=>({value,label}))}/>
  <Button onClick={reload}>刷新明细</Button>
 </Flex>
 {data.length?<Collapse items={data.map(x=>({key:x.id,label:<Flex wrap="wrap" gap={7} align="center"><Tag color={x.outcome==='ok'?'green':x.outcome==='failed'?'red':'default'}>{results[x.outcome]}</Tag><Typography.Text strong>{label(x.keyId)}</Typography.Text><Typography.Text code>{x.endpoint}</Typography.Text><Typography.Text type="secondary">{locale(x.at)} · {x.ms} ms</Typography.Text></Flex>,children:<Descriptions size="small" column={{xs:1,sm:2,lg:3}} items={fields(x).map(([label,v])=>({key:label,label,children:display(v)}))}/>}))}/>:<Typography.Text type="secondary">没有符合条件的逐次记录。</Typography.Text>}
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
export function InventoryPanel({status,stale}:{status?:Status;stale:boolean}){
 const [filter,setFilter]=useState<Protocol|'all'>('all')
 const models=callableModels(status?.supportedModels)
 const publicReceipt=stale?undefined:verifiedPublicIngress(status?.publicIngress)
 const ingresses=configuredIngresses(ingressHosts,publicReceipt)
 return <Space direction="vertical" style={{width:'100%'}}>
  <Typography.Text strong>协议与后端</Typography.Text>
  <Typography.Text>已启用：Chat Completions、Responses、Ollama 兼容接口。</Typography.Text><Typography.Text>未启用：本地模型路由。Ollama 接口会转给 Codex，不在 Big 上运行模型。</Typography.Text>
  <Typography.Text type="secondary">仅显示实际配置的访问入口。</Typography.Text>
  {!publicReceipt&&<Alert type="info" message={stale||!status?"公网入口状态未确认；保留已配置的私网入口。":"公网入口尚未通过部署验收；保留已配置的私网入口。"}/> }
  <Collapse items={ingresses.map(ingress=>({key:ingress.id,label:<Flex wrap="wrap" align="center" gap={7}>
   <Typography.Text strong>{ingress.label}</Typography.Text><Typography.Text code>{ingress.base}/v1</Typography.Text>
  </Flex>,children:<Space direction="vertical" style={{width:'100%'}}>
   <Typography.Text type="secondary">{ingress.evidence}。{ingress.hint}</Typography.Text>
   {ingress.protocols.includes('ollama')&&<Typography.Paragraph copyable={{text:ingress.base}}>Ollama Base URL：<code>{ingress.base}</code></Typography.Paragraph>}
   {ingress.protocols.includes('responses')&&<Typography.Paragraph copyable={{text:ingress.base+'/v1'}}>OpenAI 客户端 Base URL：<code>{ingress.base}/v1</code></Typography.Paragraph>}
   <List size="small" dataSource={requestRoutes(ingress)} renderItem={path=><List.Item>
    <Typography.Paragraph copyable={{text:ingress.base+path}}><code>{path==='/v1/models'||path==='/api/tags'?'GET':'POST'} {ingress.base+path}</code></Typography.Paragraph>
   </List.Item>}/>
  </Space>}))}/>
  <Typography.Text strong>模型 ID（请求字段 model）</Typography.Text>
  <Typography.Text type="secondary">这里使用代理后台实际公布的模型 ID，不把显示名、别名或未公布的模型当作可用。标签表示接口接受该字段，不保证账户权限、实际出结果或所有高级参数。</Typography.Text>
  {stale&&<Alert type="warning" message="当前未能重新读取代理后台。显示的是上次读取的模型清单。"/>}
  {!status&&<Alert type="info" message="还没有从代理后台确认模型清单，不显示猜测值。"/>}
  <Select aria-label="按协议筛选模型" value={filter} onChange={v=>{if(v==='all'||v==='chat'||v==='responses'||v==='ollama')setFilter(v)}} options={[{value:'all',label:'所有协议'},...Object.entries(protocolLabels).map(([value,label])=>({value,label}))]}/>
  <List size="small" locale={{emptyText:status?'代理未公布模型':'未确认'}} dataSource={models.filter(m=>filter==='all'||m.protocols.includes(filter))} renderItem={({id,protocols})=><List.Item key={id}>
   <Flex wrap="wrap" gap={6} align="center"><Typography.Paragraph copyable={{text:id}}><code>{id}</code></Typography.Paragraph>
   {protocols.map(p=><Tag key={p}>{protocolLabels[p]}</Tag>)}</Flex>
  </List.Item>}/>
  <Typography.Text type="secondary">管理员接口仅供 Big 内部使用，不属于上述客户端访问入口。</Typography.Text>
 </Space>
}
function KeyActions({item,disabled,mutate}:{item:ProxyKey;disabled:boolean;mutate:(path:string,fields:Record<string,string>)=>Promise<void>}){
 const [editing,edit]=useState(false),[label,setLabel]=useState(item.label)
 const id=item.id
 return <>
 <span>创建于 {item.createdAt?new Date(item.createdAt).toLocaleString():'未知'}</span>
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
 const [newKey,setNewKey]=useState(''),[selected,setSelected]=useState<string>()
 const [shown,setShown]=useState<string>(),[secretBusy,setSecretBusy]=useState(false),[secretNotice,setSecretNotice]=useState('')
 const secretWork=useRef<AbortController|null>(null), generation=useRef(0)
 const authorized=/^[A-Za-z0-9_-]{40,60}$/.test(document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'')
 const localAdmin=canRequestKeyReveal(window.location)
 const clearSecrets=useCallback(()=>{
  generation.current++
  secretWork.current?.abort();secretWork.current=null
  setSecretBusy(false);setShown(undefined);setNewKey('');setSecretNotice('')
 },[])
 useEffect(()=>{
  const hidden=()=>{if(document.visibilityState==='hidden')clearSecrets()}
  document.addEventListener('visibilitychange',hidden);window.addEventListener('pagehide',clearSecrets)
  return ()=>{document.removeEventListener('visibilitychange',hidden);window.removeEventListener('pagehide',clearSecrets);generation.current++;secretWork.current?.abort();secretWork.current=null}
 },[clearSecrets])
 const refresh=useCallback(async(signal?:AbortSignal)=>{
  try{const data:Status=await proxyRequest('',undefined,signal)
   if(!Array.isArray(data.keys)||!Array.isArray(data.supportedModels)||!data.config)throw Error('代理返回的管理数据无效。')
   setStatus(data);setError('')
  }catch(e){if(!signal?.aborted)setError(e instanceof Error?e.message:'无法读取代理状态。')}
 },[])
 useEffect(()=>{const c=new AbortController();void refresh(c.signal);return()=>c.abort()},[refresh])
 async function mutate(path:string,fields:Record<string,string>){
  if(busy)return
  const expected=generation.current
  setBusy(true)
  try{const data=await proxyRequest(path,fields);if(path==='/create-key'){
    if(typeof data.token!=='string'||!/^wdp_[A-Za-z0-9_-]{43}$/.test(data.token))throw Error('Key 已请求，但没有收到有效回执，请先刷新列表。')
    if(expected===generation.current){setNewKey(data.token);setLabel('');setSecretNotice('')}
   }
   await refresh()
  }catch(e){setError(e instanceof Error?e.message:'操作未确认，请先刷新列表。')}finally{setBusy(false)}
 }
 async function copyNew(){
  if(!newKey)return
  const expected=generation.current
  try{await navigator.clipboard.writeText(newKey);if(expected===generation.current)setSecretNotice('已复制新 Key。')}
  catch{if(expected===generation.current)setSecretNotice('无法写入剪贴板，可从此窗口手动复制。')}
 }
 async function copyRevealed(){
  if(!shown)return
  const expected=generation.current
  try{await navigator.clipboard.writeText(shown);if(expected===generation.current)setSecretNotice('已复制 Key。')}
  catch{if(expected===generation.current)setSecretNotice('剪贴板权限不可用，可长按选中下方 Key 手动复制。')}
 }
 async function useExisting(id:string,mode:'show'|'copy',available:boolean){
  if(!localAdmin||!available||secretWork.current||!(/^(?:[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}|legacy-default)$/.test(id)))return
  const work=new AbortController();secretWork.current=work
  setSecretBusy(true);setSecretNotice('')
  try{
   const value=await proxyRequest('/reveal-key',{id},work.signal)
   if(work.signal.aborted)return
   if(typeof value.token!=='string'||!(/^[\x21-\x7E]{1,512}$/).test(value.token))throw Error()
   if(mode==='show')setShown(value.token)
   else {
    try{await navigator.clipboard.writeText(value.token);if(!work.signal.aborted)setSecretNotice('已复制 Key。')}
    catch{if(!work.signal.aborted){setShown(value.token);setSecretNotice('浏览器暂不允许直接写入剪贴板，请再点击下方复制，或手动选取。')}}
   }
  }catch{if(!work.signal.aborted)setSecretNotice('未能完成操作：凭证不可用，或未授予剪贴板权限。')}
  finally{if(secretWork.current===work){secretWork.current=null;setSecretBusy(false)}}
 }
 const keyBlockReason=!authorized?'当前页面尚未取得授权，请刷新。':!localAdmin?'此入口只能管理 Key；原值仅 Big 本机 HTTPS 或本人 Tailscale HTTPS 可查看。':'';
 const secretButtons=(id:string,available:boolean)=><>
  <Button size="small" disabled={!authorized||!localAdmin||!available||secretBusy} title={keyBlockReason||(!available?'Key 无可查看原值或已停用。':undefined)} onClick={()=>void useExisting(id,'show',available)}>显示 Key</Button>
  <Button size="small" disabled={!authorized||!localAdmin||!available||secretBusy} title={keyBlockReason||(!available?'Key 无可查看原值或已停用。':undefined)} onClick={()=>void useExisting(id,'copy',available)}>复制 Key</Button>
 </>
 return <section aria-label="Codex Proxy 专属设置">
  {!authorized&&<Alert type="warning" message="当前页面只读，请刷新控制台以验证管理权限。"/>}
  {error&&<Alert role="alert" type="warning" showIcon message={error}/>}
  <Tabs activeKey={tab} onChange={next=>{clearSecrets();setTab(next)}} items={[
   {key:'keys',label:'Key 与用量',children:<Space direction="vertical" style={{width:'100%'}}>
    <Typography.Text type="secondary">按 Key 计数。Token 只显示上游实报值，不记录请求和回复正文。</Typography.Text>
    <Typography.Text type="secondary">仅 Big 本机或本人 Tailscale HTTPS 认证入口可显示、复制 Key；仅摘要的历史 Key 无法恢复。</Typography.Text>

    {!localAdmin&&<Alert type="warning" message={<span>当前地址不能验证 Key 原值查看权限。请使用 Big 本机 HTTPS 或 <a href={verifiedKeyUrl} className="underline" target="_blank" rel="noopener noreferrer">本人 Tailscale HTTPS 控制台</a> 查看/复制。</span>}/>}
    {secretNotice&&!newKey&&!shown&&<span role="status">{secretNotice}</span>}
    {status&&!status.persisted&&<Alert type="warning" message="代理暂未确认统计已经写入磁盘。"/>}
    <Flex wrap="wrap" gap={8}>
     <Input aria-label="Key 名称" placeholder="例如：课堂电脑" maxLength={64} style={{width:200}} value={label} onChange={e=>setLabel(e.target.value)}/>
     <Button type="primary" disabled={!authorized||!status||!label.trim()||!!error} loading={busy} onClick={()=>void mutate('/create-key',{label:label.trim()})}>创建 Key</Button>
     <Button onClick={()=>void refresh()}>刷新用量</Button>
    </Flex>
    <List size="small" locale={{emptyText:status?'暂无已分发的 Key':'正在读取代理管理状态'}} dataSource={status?.keys??[]} renderItem={key=><List.Item key={key.id}>
     <Space direction="vertical" style={{width:'100%'}}>
      <Flex wrap="wrap" gap={8} align="center">
       <KeyActions item={key} disabled={!authorized||busy||!!error} mutate={mutate}/>
       <Typography.Text strong>{key.label}</Typography.Text><Tag>{key.revokedAt?'已停用':'有效'}</Tag>
       <Button size="small" onClick={()=>setSelected(selected===key.id?undefined:key.id)}>{selected===key.id?'收起用量':'查看用量'}</Button>
       <Button size="small" onClick={()=>{clearSecrets();setAuditKey(key.id);setTab('audit')}}>查看逐次明细</Button>
       {secretButtons(key.id,!error&&!key.revokedAt&&key.revealable===true)}
       {!key.revealable&&<Typography.Text type="secondary">没有可恢复的原值</Typography.Text>}
       {!key.revokedAt&&<ConfirmModal danger title="停用这个 Key？" description="使用它的客户端将无法再调用，历史计数保留。" okText="停用" cancelText="取消" onConfirm={()=>mutate('/revoke-key',{id:key.id})}><Button size="small" danger disabled={!authorized||busy||!!error}>停用</Button></ConfirmModal>}
      </Flex>
      {selected===key.id&&<>{summary(key.usage)}{Object.entries(key.usage.endpoints??{}).map(([endpoint,usage])=><section key={endpoint}><Typography.Text strong>{endpoint}</Typography.Text>{summary(usage)}</section>)}</>}
     </Space>
    </List.Item>}/>
   </Space>},
   {key:'request-content',label:'请求审计',children:<RequestContentPanel api={proxyRequest} keys={status?.keys??[]} allowed={authorized&&localAdmin}/>},
   {key:'usage',label:'用量与额度',children:<MeterPanel api={proxyRequest} keys={status?.keys??[]} models={status?.supportedModels??[]}/>},
   {key:'audit',label:'逐次调用明细',children:<AuditPanel rows={status?.recent} keys={status?.keys??[]} limit={status?.recentLimit} initialKey={auditKey} reload={()=>void refresh()}/>},
   {key:'api',label:'API 类型与参数',children:<>
    {status&&<Descriptions size="small" column={1} items={[
      {key:'model',label:'代理默认模型',children:status.config.defaultModel},
      {key:'runtime',label:'运行模式',children:status.config.runtime},
      {key:'effort',label:'可配置思考强度',children:(status.efforts??[]).join('、')},
      {key:'effortByModel',label:'模型强度配置',children:(status.supportedModels??[]).map(m=>m+': '+(status.config.effortByModel?.[m]??'low')).join('、')||'默认 low'},
    ]}/>}
    <InventoryPanel status={status} stale={!!error&&!!status}/>
    <Tabs items={specs.map(spec=>({...spec,children:<List size="small" dataSource={spec.routes} renderItem={([route,help])=><List.Item><List.Item.Meta title={<Typography.Text code>{route}</Typography.Text>} description={help}/></List.Item>}/> }))}/>
    <Typography.Text type="secondary">认证：{auth}。Ollama 兼容不等于本机运行模型；参数以当前代理实现为准，不把兼容规格表当成实际能力。</Typography.Text>
   </>},
  ]}/>
  <Modal open={!!newKey} title="新 Key 仅显示一次" footer={<><Button onClick={()=>void copyNew()}>复制新 Key</Button><Button onClick={clearSecrets}>完成</Button></>} onCancel={clearSecrets} destroyOnHidden maskClosable={false}>
   <Typography.Paragraph>请复制后保存。列表里不会显示完整 Key。</Typography.Paragraph>
   <Typography.Paragraph style={{overflowWrap:'anywhere'}}><code>{newKey}</code></Typography.Paragraph>
   <span role="status">{secretNotice}</span>
  </Modal>
  <Modal open={!!shown} title="查看 Key" footer={<><Button onClick={()=>void copyRevealed()}>复制 Key</Button><Button onClick={clearSecrets}>关闭</Button></>} onCancel={clearSecrets} destroyOnHidden maskClosable={false}>
   <Typography.Paragraph style={{overflowWrap:'anywhere',userSelect:'text'}}><code>{shown}</code></Typography.Paragraph>
   <span role="status">{secretNotice}</span>
  </Modal>
 </section>
}

