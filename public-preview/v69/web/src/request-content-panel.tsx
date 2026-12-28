import InfoHint from './info-hint'
import React,{useEffect,useState,useRef,useCallback} from 'react'
import {Button,Modal,Alert} from './shadcn-controls'
import {verifiedKeyUrl} from './key-access'
import type {Audit} from './codex-proxy'
type GlobalPolicy={enabled:boolean;days:number}
type Override={enabled:boolean|null;days:number|null}
type Settings={available:true;default:GlobalPolicy;keys:{id:string;override:Override;effective:GlobalPolicy}[];limits:{entryBytes:number;totalBytes:number;maxRows:number;minDays:number;maxDays:number};counters:{attempts:number;saved:number;failed:number;capacityDropped:number;truncated:number;redacted:number;omitted:number;expired:number;evicted:number;disabled:number;storedBytes:number;rows:number;saveRate:number|null;queueDropped:number;uncleanRestarts:number;unconfirmed:number;unavailableAttempts:number;queued:number;queuedBytes:number}}
type Meta={call?:Audit|null;id:string;at:number;keyId:string;keyLabel:string;method:string;endpoint:string;model:string|null;modelSource:string;originalBytes:number|null;storedBytes:number;redactions:number;omissions:number;truncated:number;captureStatus:string;expiresAt:number}
type Detail=Meta&{body:unknown}
type Rows={rows:Meta[];total:number;page:number;size:number;keyChoices:{id:string;label:string}[];modelChoices:string[];endpointChoices:string[]}
type Key={id:string;label:string;revokedAt:string|null}
type Api=(path:string,fields:Record<string,string>,signal?:AbortSignal)=>Promise<any>
const stamp=(n:number)=>new Date(n).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})
const size=(n:number|null)=>n===null?'未知':n<1024?n+' B':n<1048576?(n/1024).toFixed(1)+' KiB':(n/1048576).toFixed(1)+' MiB'
const input='rounded-lg border border-wd-line bg-wd-card px-2 min-h-10 text-sm text-wd-text'
const statusLabel=(r:Meta)=>r.captureStatus==='no-json'?'无 JSON 正文':r.captureStatus==='invalid-json'?'JSON 解析失败，仅元数据':r.captureStatus==='body-too-large'?'请求体超限，仅元数据':r.truncated?'已截断':r.omissions?'含附件/省略项':r.redactions?'已脱敏':'已保存'
function PolicyEditor({data,keys,busy,apply}:{data:Settings;keys:Key[];busy:boolean;apply:(value:object)=>void}){
 return <div className="space-y-3">
  <form key={JSON.stringify(data.default)} className="flex flex-wrap gap-3 items-end rounded-xl border border-wd-line p-3" onSubmit={e=>{e.preventDefault();const f=new FormData(e.currentTarget);apply({scope:'global',enabled:f.get('enabled')==='true',days:Number(f.get('days'))})}}>
   <strong className="basis-full">全局默认（既有与新建 Key 均继承，除非单独设置）</strong>
   <label>采集 <select className={input} name="enabled" defaultValue={String(data.default.enabled)}><option value="true">默认开启</option><option value="false">默认关闭</option></select></label>
   <label>保留天数 <input className={input+' w-24'} aria-label="全局保留天数" type="number" name="days" min={data.limits.minDays} max={data.limits.maxDays} required defaultValue={data.default.days}/></label>
   <Button disabled={busy} htmlType="submit">保存全局默认</Button>
  </form>
  {data.keys.map(p=>{const label=keys.find(k=>k.id===p.id)?.label??'已移除 Key';return <form key={p.id+JSON.stringify(p.override)} className="flex flex-wrap gap-3 items-end rounded-xl border border-wd-line p-3" onSubmit={e=>{e.preventDefault();const f=new FormData(e.currentTarget),enabled=f.get('enabled'),days=f.get('days');apply({scope:'key',keyId:p.id,enabled:enabled===''?null:enabled==='true',days:days===''?null:Number(days)})}}>
   <div className="basis-full"><strong>{label}</strong> · 当前 {p.effective.enabled?'启用':'停用'} · {p.effective.days} 天</div>
   <label>采集 <select className={input} name="enabled" defaultValue={p.override.enabled===null?'':String(p.override.enabled)}><option value="">继承全局</option><option value="true">开启</option><option value="false">关闭</option></select></label>
   <label>保留天数 <input className={input+' w-24'} aria-label={label+' 保留天数'} type="number" name="days" min={data.limits.minDays} max={data.limits.maxDays} placeholder="继承" defaultValue={p.override.days??''}/></label>
   <Button disabled={busy} htmlType="submit">保存单 Key</Button></form>})}
 </div>
}
function inlineImages(body:unknown):string[]{
 const images:string[]=[],stack=[body];
 while(stack.length){const x=stack.pop();if(typeof x==='string'){
  if(['data:image/png;base64,','data:image/jpeg;base64,','data:image/gif;base64,','data:image/webp;base64,'].some(p=>x.startsWith(p)))images.push(x);
  else if(x.length>=24&&['iVBORw0KGgo','/9j/','R0lGOD','UklGR'].some(p=>x.startsWith(p))){
    const mime=x.startsWith('iVBORw')?'png':x.startsWith('/9j/')?'jpeg':x.startsWith('R0lGOD')?'gif':'webp';
    images.push('data:image/'+mime+';base64,'+x);
  }
 }else if(x&&typeof x==='object'){for(const v of Object.values(x as Record<string,unknown>))stack.push(v)}}
 return images;
}

export default function RequestContentPanel({api,keys,allowed,recent=[],initialKey,reload,renderCall}:{api:Api;keys:Key[];allowed:boolean;recent?:Audit[];initialKey?:string;reload?:()=>void;renderCall?:(x:Audit)=>React.ReactNode}){
 const [unavailable,setUnavailable]=useState<{unconfirmed:number;unavailableAttempts:number;queueDropped:number}>();const [settings,setSettings]=useState<Settings>(),[rows,setRows]=useState<Rows>(),[detail,setDetail]=useState<Detail>()
 const [period,setPeriod]=useState('recent'),[keyId,setKeyId]=useState(initialKey??''),[model,setModel]=useState(''),[endpoint,setEndpoint]=useState(''),[page,setPage]=useState(1),[rev,setRev]=useState(0)
 const [result,setResult]=useState('');useEffect(()=>{setKeyId(initialKey??'');setPage(1)},[initialKey]);
 const [busy,setBusy]=useState(false),[detailBusy,setDetailBusy]=useState(false),[error,setError]=useState(''),[detailError,setDetailError]=useState('')
 const work=useRef<AbortController|null>(null)
 const close=useCallback(()=>{work.current?.abort();work.current=null;setDetail(undefined);setDetailBusy(false);setDetailError('')},[])
 useEffect(()=>{const hidden=()=>{if(document.hidden)close()};document.addEventListener('visibilitychange',hidden);window.addEventListener('pagehide',close);return()=>{document.removeEventListener('visibilitychange',hidden);window.removeEventListener('pagehide',close);work.current?.abort()}},[close])
 useEffect(()=>{if(!allowed){close();setSettings(undefined);setRows(undefined);return}
  const a=new AbortController();setError('')
  api('/request-content-settings',{config:'{}'},a.signal).then(r=>{if(!a.signal.aborted){if(r?.available===false){setUnavailable(r.counters);setSettings(undefined)}else{setSettings(r);setUnavailable(undefined)}}}).catch(()=>{if(!a.signal.aborted)setError('设置不可用。')})
  return()=>a.abort()
 },[allowed,rev,api,close])
 useEffect(()=>{if(!allowed||period==='recent'){setRows(undefined);return};const a=new AbortController();setRows(undefined);setError('')
  const to=Date.now()+1,config={from:to-Number(period)*86400000,to,page,size:25,...(keyId?{keyId}:{}),...(model?{model}:{}),...(endpoint?{endpoint}:{})}
  api('/request-content-list',{config:JSON.stringify(config)},a.signal).then(r=>{if(!a.signal.aborted)setRows(r)}).catch(()=>{if(!a.signal.aborted)setError('读取失败。')})
  return()=>a.abort()
 },[allowed,period,keyId,model,endpoint,page,rev,api])
 if(!allowed)return <Alert type="warning" message={<span>请求正文包含敏感信息。仅本机 HTTPS 或 <a className="underline" href={verifiedKeyUrl} target="_blank" rel="noopener noreferrer">本人 Tailscale HTTPS 控制台</a> 可查看或设置；其他地址不开放。</span>}/>
 const configure=async(value:object)=>{if(busy)return;setBusy(true);setError('');try{const r=await api('/request-content-configure',{config:JSON.stringify(value)});setSettings(r);setUnavailable(undefined);setPage(1);setRev(v=>v+1)}catch{setError('审计设置未保存，请检查值或授权。')}finally{setBusy(false)}}
 const view=async(id:string)=>{close();const a=new AbortController();work.current=a;setDetailBusy(true);try{const r=await api('/request-content-detail',{config:JSON.stringify({id})},a.signal);if(!a.signal.aborted&&work.current===a){if(!r?.id)setDetailError('无可关联的请求正文。');else setDetail(r)}}catch{if(!a.signal.aborted)setDetailError('记录不可用。')}finally{if(work.current===a){work.current=null;setDetailBusy(false)}}}
 const nameMap=new Map([...(rows?.keyChoices??[]).map(k=>[k.id,k.label] as [string,string]),...keys.map(k=>[k.id,k.label] as [string,string])])
 const filter=(fn:(v:string)=>void)=>(e:React.ChangeEvent<HTMLSelectElement>)=>{close();setPage(1);fn(e.target.value)}
 return <section className="space-y-4 text-sm">
  {error&&<p role="alert">{error}</p>}{unavailable&&<Alert type="warning" message={'审计 Worker 暂不可用，业务请求不受影响。此次不可用尝试 '+unavailable.unavailableAttempts+'；未确认写入 '+unavailable.unconfirmed+'；待计数队列丢弃 '+unavailable.queueDropped+'。历史记录未被删除。'}/>}
  {settings?<><p>审计设置 <InfoHint label="审计设置">单条 {size(settings.limits.entryBytes)}；总量 {size(settings.limits.totalBytes)} 或 {settings.limits.maxRows.toLocaleString()} 条。达到上限时清理最旧记录，统计不受影响。</InfoHint></p>
  <div className="rounded-xl border border-wd-line p-3 space-y-1"><strong>保存率 {settings.counters.saveRate===null?'尚无尝试':settings.counters.saveRate.toFixed(1)+'%'}</strong><p>尝试 {settings.counters.attempts} · 成功保存 {settings.counters.saved}（含元数据/截断） · 失败 {settings.counters.failed} · 容量丢弃 {settings.counters.capacityDropped} · 停用跳过 {settings.counters.disabled} · 队列/传递丢弃 {settings.counters.queueDropped}</p><p>截断 {settings.counters.truncated} · 含脱敏 {settings.counters.redacted} · 含省略 {settings.counters.omitted} · 已到期 {settings.counters.expired} · 容量逐出 {settings.counters.evicted} · 现存 {settings.counters.rows} 条 / {size(settings.counters.storedBytes)}</p><p>排队 {settings.counters.queued} 条 / {size(settings.counters.queuedBytes)} · 未确认写入 {settings.counters.unconfirmed} · 非正常退出 {settings.counters.uncleanRestarts} 次（可能存在未确认记录；丢失数量未知）</p></div>
  <details><summary className="font-semibold">采集与保留设置</summary><PolicyEditor data={settings} keys={keys} busy={busy} apply={configure}/></details></>:!error?<p role="status">读取设置中…</p>:null}
  <h3 className="font-semibold">请求记录</h3>
  <div className="flex flex-wrap gap-2 items-center">
   <label>时间 <select className={input} value={period} onChange={filter(setPeriod)}><option value="recent">最近调用</option><option value="1">近24小时</option><option value="7">近7天</option><option value="30">近30天</option><option value="90">近90天</option></select></label>
   <label>Key <select className={input} value={keyId} onChange={filter(setKeyId)}><option value="">全部</option>{[...nameMap].map(([id,name])=><option key={id} value={id}>{name}</option>)}</select></label>
   <label>模型 <select className={input} value={model} onChange={filter(setModel)}><option value="">全部</option><option value="__unknown__">未知</option>{[...new Set([...(rows?.modelChoices??[]),...recent.map(x=>x.model??x.requestedModel).filter((x):x is string=>!!x),...(model&&model!=='__unknown__'?[model]:[])])].map(m=><option key={m}>{m}</option>)}</select></label>
   <label>协议接口 <select className={input} value={endpoint} onChange={filter(setEndpoint)}><option value="">全部</option>{[...new Set([...(rows?.endpointChoices??[]),...recent.map(x=>x.endpoint),...(endpoint?[endpoint]:[])])].map(p=><option key={p}>{p}</option>)}</select></label>
   <label>结果 <select className={input} value={result} onChange={filter(setResult)}><option value="">全部</option><option value="ok">成功</option><option value="failed">失败</option><option value="aborted">中断</option></select></label><Button onClick={()=>{close();reload?.();setRev(v=>v+1)}}>刷新</Button>
  </div>
  {period==='recent'?<>{recent.filter(x=>(!keyId||x.keyId===keyId)&&(!model||x.model===model||x.requestedModel===model)&&(!endpoint||x.endpoint===endpoint)&&(!result||x.outcome===result)).map(x=><details key={x.id} className="rounded-xl border border-wd-line p-3"><summary>{new Date(x.at).toLocaleString('zh-CN')} · {nameMap.get(x.keyId)??'未知 Key'} · {x.endpoint} · {x.ms} ms · {({ok:'成功',failed:'失败',aborted:'中断'} as Record<string,string>)[x.outcome]??x.outcome}</summary>{renderCall?.(x)}<Button disabled={detailBusy} onClick={()=>void view(x.id)}>查看完整请求</Button></details>)}{!recent.length&&<p>暂无调用记录</p>}</>:rows?<><p>共 {rows.total} 条 · 第 {rows.page} / {Math.max(1,Math.ceil(rows.total/rows.size))} 页（列表仅元数据）</p>
   {rows.rows.length?rows.rows.filter(r=>!result||r.call?.outcome===result).map(r=><article key={r.id} className="rounded-xl border border-wd-line p-3 space-y-1"><div className="flex flex-wrap gap-2 items-center justify-between"><strong>{stamp(r.at)} · {r.keyLabel||'未命名 Key'}</strong><Button size="small" disabled={detailBusy} onClick={()=>void view(r.id)}>查看正文</Button></div><p>{r.method} {r.endpoint} · {r.model??'未知模型'}（{r.modelSource==='resolved'?'实际解析':r.modelSource==='requested'?'请求指定':r.modelSource==='configured-default'?'配置默认':'未知'}）</p><p>原请求 {size(r.originalBytes)} · 已存 {size(r.storedBytes)} · {statusLabel(r)}</p>{r.call&&<details><summary>调用明细</summary>{renderCall?.(r.call)}</details>}{!r.call&&<p className="text-wd-muted">未关联调用明细</p>}</article>):<p>当前筛选范围无记录。</p>}
   <div className="flex items-center gap-3"><Button disabled={page<=1} onClick={()=>{close();setPage(v=>v-1)}}>上一页</Button><Button disabled={rows.page*rows.size>=rows.total} onClick={()=>{close();setPage(v=>v+1)}}>下一页</Button></div>
  </>:!error?<p role="status">读取元数据中…</p>:null}
  {detailError&&<p role="alert">{detailError}</p>}
  <Modal open={!!detail} title="请求正文" onCancel={close} footer={<Button onClick={close}>关闭</Button>} destroyOnHidden maskClosable={false}>
   {detail&&<><p>{stamp(detail.at)} · {detail.keyLabel} · {detail.method} {detail.endpoint}</p><p>脱敏 {detail.redactions} 项 · 省略 {detail.omissions} 项 · {detail.truncated?'已截断':'未截断'} · {statusLabel(detail)}</p>{detail.captureStatus==='json'?<><div className="grid grid-cols-1 sm:grid-cols-2 gap-3">{inlineImages(detail.body).map((src,i)=><img key={i} src={src} alt={'请求图片 '+(i+1)} loading="lazy" className="max-h-80 max-w-full object-contain rounded-lg border border-wd-line"/>)}</div><pre className="max-h-[55vh] overflow-auto rounded-lg border border-wd-line bg-wd-card p-3 text-xs whitespace-pre-wrap break-all">{JSON.stringify(detail.body,null,2)}</pre></>:<p>没有可展示的合法 JSON 请求正文，仅保存元数据。</p>}</>}
  </Modal>
 </section>
}
