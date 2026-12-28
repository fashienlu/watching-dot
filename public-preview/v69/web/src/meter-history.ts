export type W={remaining:number;reset:number|null}|null
export type TokenPoint={at:number;key:string;model:string|null;kind:string;totalTokens:number;inputTokens:number;cachedInputTokens:number;outputTokens:number;reasoningOutputTokens:number;requests:number}
export type Point={at:number;phase:'before'|'after';snapshot:{five:W;week:W}}
export type AccountHistory={account:string;observations:number;sampled:boolean;points:Point[]}
export type Metric='totalTokens'|'inputTokens'|'cachedInputTokens'|'outputTokens'|'reasoningOutputTokens'
export type Group='total'|'key'|'model'
export const metricLabels:Record<Metric,string>={totalTokens:'全部 Token',inputTokens:'输入 Token',cachedInputTokens:'缓存输入 Token',outputTokens:'输出 Token',reasoningOutputTokens:'推理输出 Token'}
export const cnTime=(ms:number)=>new Date(ms).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false,month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'})
export const intervalLabel=(ms:number)=>ms===300000?'5 分钟':ms===900000?'15 分钟':ms===3600000?'1 小时':'1 天'
export const unknownModel='__unknown__'
export const modelLabel=(m:string|null)=>!m||m===unknownModel?'未知模型':m
export function tokenLines(rows:TokenPoint[],metric:Metric,group:Group,names:Map<string,string>){
 const lines=new Map<string,{name:string,kind:string,points:Map<number,number>}>()
 for(const r of rows){
  if(!['official','estimated'].includes(r.kind))continue
  const id=group==='key'?r.key:group==='model'?r.model??unknownModel:'all'
  const title=group==='key'?names.get(r.key)??'已移除 Key':group==='model'?modelLabel(r.model):''
  const key=JSON.stringify([id,r.kind])
  const line=lines.get(key)??{name:(r.kind==='official'?'官方':'估算')+(title?' · '+title:''),kind:r.kind,points:new Map<number,number>()}
  line.points.set(r.at,(line.points.get(r.at)??0)+r[metric]);lines.set(key,line)
 }
 return [...lines].map(([id,line])=>({id,name:line.name,kind:line.kind,data:[...line.points].sort((a,b)=>a[0]-b[0])}))
}
export function quotaLines(history:AccountHistory[]){
 return history.flatMap((account,i)=>(['five','week'] as const).map(w=>{
  const data:[number,number|null,number|null][]=[];let lastReset:number|null=null,lastAt:number|null=null
  for(const p of [...account.points].sort((a,b)=>a.at-b.at)){
   const value=p.snapshot[w]
   if(!value){data.push([p.at,null,null]);continue}
   if(lastReset!==null&&value.reset!==null&&Math.abs(value.reset-lastReset)>60&&lastAt!==null)data.push([(lastAt+p.at)/2,null,null])
   data.push([p.at,value.remaining,value.reset]);lastReset=value.reset;lastAt=p.at
  }
  return {id:JSON.stringify([account.account,w]),name:(history.length>1?'账号 '+(i+1)+' · ':'')+(w==='five'?'5小时':'周额度'),window:w,data}
 }))
}
