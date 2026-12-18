import React,{useCallback,useEffect,useState} from 'react'
import {Alert,Button,Collapse,Descriptions,Flex,Input,List,Modal,Popconfirm,Select,Space,Tabs,Tag,Typography} from './shadcn-controls'
type Usage={requests:number;failed:number;aborted:number;inputTokens:number;outputTokens:number;reportedTurns:number;lastAt:string|null;endpoints?:Record<string,Usage>}
type ProxyKey={id:string;label:string;revokedAt:string|null;usage:Usage}
type Status={recent?:Audit[];recentLimit?:number;keys:ProxyKey[];supportedModels:string[];efforts:string[];persisted:boolean;config:{defaultModel:string;runtime:string;effortByModel:Record<string,string>}}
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
type Audit={id:string;keyId:string;at:string;endpoint:string;outcome:string;http?:number;ms:number;firstByteMs?:number;inBytes?:number;outBytes?:number;client?:string;requestedModel?:string;model?:string;runtime?:string;effort?:string;requestedEffort?:string;stream?:boolean;format?:string;toolChoice?:string;tools?:number;items?:number;images?:number;temperature?:number;topP?:number;maxTokens?:number;seed?:number;parallelTools?:boolean;inputTokens?:number;outputTokens?:number;cachedTokens?:number;reasoningTokens?:number}
function AuditPanel({rows,keys,limit,initialKey,reload}:{rows?:Audit[];keys:ProxyKey[];limit?:number;initialKey?:string;reload:()=>void}){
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
  ['请求模型',x.requestedModel],['执行模型',x.model],['代理模式',x.runtime],['请求思考强度',x.requestedEffort],['配置思考强度',x.effort],['流式',x.stream],['输出格式',x.format],
  ['工具选择',x.toolChoice],['工具数',x.tools],['消息／输入项数',x.items],['图片数',x.images],['并行工具',x.parallelTools],
  ['请求 Temperature',x.temperature],['请求 Top P',x.topP],['请求最大 Token',x.maxTokens],['请求 Seed',x.seed],
  ['输入 Token',x.inputTokens],['输出 Token',x.outputTokens],['缓存输入 Token',x.cachedTokens],['推理 Token',x.reasoningTokens],
 ]
 return <Space direction="vertical" style={{width:'100%'}}>
 <Typography.Text type="secondary">保留所有 Key 合计最近 {limit??80} 次调用。仅显示代理所见的参数和实报用量，不保存正文、完整链接或密钥本身；请求参数不代表上游一定采用。</Typography.Text>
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
 const r=await fetch(url+path,{method:fields?'POST':'GET',cache:'no-store',credentials:'same-origin',signal,
  body:fields?new URLSearchParams({...fields,form_token:token}):undefined})
 if(!r.ok)throw Error('代理管理请求未确认（HTTP '+r.status+'）。')
 return r.json()
}
export default function CodexProxyPanel(){
 const [status,setStatus]=useState<Status>(),[error,setError]=useState(''),[label,setLabel]=useState(''),[busy,setBusy]=useState(false)
 const [tab,setTab]=useState('keys'),[auditKey,setAuditKey]=useState<string>();
 const [newKey,setNewKey]=useState(''),[selected,setSelected]=useState<string>()
 const refresh=useCallback(async(signal?:AbortSignal)=>{
  try{const data:Status=await proxyRequest('',undefined,signal)
   if(!Array.isArray(data.keys)||!Array.isArray(data.supportedModels)||!data.config)throw Error('代理返回的管理数据无效。')
   setStatus(data);setError('')
  }catch(e){if(!signal?.aborted)setError(e instanceof Error?e.message:'无法读取代理状态。')}
 },[])
 useEffect(()=>{const c=new AbortController();void refresh(c.signal);return()=>c.abort()},[refresh])
 async function mutate(path:string,fields:Record<string,string>){
  if(busy)return
  setBusy(true)
  try{const data=await proxyRequest(path,fields);if(path==='/create-key'){
    if(typeof data.token!=='string'||!/^wdp_[A-Za-z0-9_-]{43}$/.test(data.token))throw Error('Key 已请求，但没有收到有效回执，请先刷新列表。')
    setNewKey(data.token);setLabel('')
   }
   await refresh()
  }catch(e){setError(e instanceof Error?e.message:'操作未确认，请先刷新列表。')}finally{setBusy(false)}
 }
 return <section aria-label="Codex Proxy 专属设置">
  {error&&<Alert type="warning" showIcon message={error}/>}
  <Tabs activeKey={tab} onChange={setTab} items={[
   {key:'keys',label:'Key 与用量',children:<Space direction="vertical" style={{width:'100%'}}>
    <Typography.Text type="secondary">按 Key 计数。Token 只显示上游实报值，不记录请求和回复正文。</Typography.Text>
    {status&&!status.persisted&&<Alert type="warning" message="代理暂未确认统计已经写入磁盘。"/>}
    <Flex wrap="wrap" gap={8}>
     <Input aria-label="Key 名称" placeholder="例如：课堂电脑" maxLength={64} style={{width:200}} value={label} onChange={e=>setLabel(e.target.value)}/>
     <Button type="primary" disabled={!status||!label.trim()||!!error} loading={busy} onClick={()=>void mutate('/create-key',{label:label.trim()})}>创建 Key</Button>
     <Button onClick={()=>void refresh()}>刷新用量</Button>
    </Flex>
    <List size="small" locale={{emptyText:status?'暂无已分发的 Key':'正在读取代理管理状态'}} dataSource={status?.keys??[]} renderItem={key=><List.Item key={key.id}>
     <Space direction="vertical" style={{width:'100%'}}>
      <Flex wrap="wrap" gap={8} align="center">
       <Typography.Text strong>{key.label}</Typography.Text><Tag>{key.revokedAt?'已撤销':'有效'}</Tag>
       <Button size="small" onClick={()=>setSelected(selected===key.id?undefined:key.id)}>{selected===key.id?'收起用量':'查看用量'}</Button>
       <Button size="small" onClick={()=>{setAuditKey(key.id);setTab('audit')}}>查看逐次明细</Button>
       {!key.revokedAt&&<Popconfirm title="撤销这个 Key？" description="使用它的客户端将无法再调用，历史计数保留。" okText="撤销" cancelText="取消" onConfirm={()=>mutate('/revoke-key',{id:key.id})}><Button size="small" danger disabled={busy}>撤销</Button></Popconfirm>}
      </Flex>
      {selected===key.id&&<>{summary(key.usage)}{Object.entries(key.usage.endpoints??{}).map(([endpoint,usage])=><section key={endpoint}><Typography.Text strong>{endpoint}</Typography.Text>{summary(usage)}</section>)}</>}
     </Space>
    </List.Item>}/>
   </Space>},
   {key:'audit',label:'逐次调用明细',children:<AuditPanel rows={status?.recent} keys={status?.keys??[]} limit={status?.recentLimit} initialKey={auditKey} reload={()=>void refresh()}/>},
   {key:'api',label:'API 类型与参数',children:<>
    {status&&<Descriptions size="small" column={1} items={[
      {key:'model',label:'代理默认模型',children:status.config.defaultModel},
      {key:'runtime',label:'运行模式',children:status.config.runtime},
      {key:'models',label:'可选模型',children:status.supportedModels.join('、')},
      {key:'effort',label:'可配置思考强度',children:(status.efforts??[]).join('、')},
      {key:'effortByModel',label:'模型强度配置',children:Object.entries(status.config.effortByModel??{}).map(([m,e])=>m+': '+e).join('；')||'使用代理默认值'},
    ]}/>}
    <Tabs items={specs.map(spec=>({...spec,children:<List size="small" dataSource={spec.routes} renderItem={([route,help])=><List.Item><List.Item.Meta title={<Typography.Text code>{route}</Typography.Text>} description={help}/></List.Item>}/> }))}/>
    <Typography.Text type="secondary">认证：{auth}。Ollama 兼容不等于本机运行模型；参数以当前代理实现为准，不把兼容规格表当成实际能力。</Typography.Text>
   </>},
  ]}/>
  <Modal open={!!newKey} title="新 Key 仅显示一次" footer={<Button onClick={()=>setNewKey('')}>完成</Button>} onCancel={()=>setNewKey('')} destroyOnHidden maskClosable={false}>
   <Typography.Paragraph>请复制后保存。列表不会再显示完整 Key。</Typography.Paragraph>
   <Typography.Paragraph copyable={{text:newKey}} style={{overflowWrap:'anywhere'}}><code>{newKey}</code></Typography.Paragraph>
  </Modal>
 </section>
}