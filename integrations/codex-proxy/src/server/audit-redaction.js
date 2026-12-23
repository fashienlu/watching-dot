import {createHash} from 'node:crypto'
const secretName=k=>{
 const n=k.toLowerCase().replace(/[^a-z0-9]/g,'')
 return ['key','apikey','token','secret','auth','credentials','credential','cookie','cookies','session','password','passwd','passphrase','privatekey','authorization'].includes(n)||/(?:apikey|authorization|accesstoken|refreshtoken|authtoken|authtokenvalue|clientsecret|credential|password|passwd|cookie|privatekey|sessionid|sessiontoken|bearertoken|secrettoken|secretkey|securitytoken|authtoken|authkey)$/.test(n)
}
const formats=/\b(?:wdp_[A-Za-z0-9_-]{43}|sk-(?:proj-|ant-api\d+-)?[A-Za-z0-9_-]{12,}|sess-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{12,}|xox[baprs]-[A-Za-z0-9-]{12,}|ya29\.[A-Za-z0-9_-]{12,}|AIza[A-Za-z0-9_-]{30,}|(?:AKIA|ASIA)[A-Z0-9]{16}|eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,})\b/g
const inlineSecret=/\b(?:Bearer|Basic)\s+[A-Za-z0-9._~+\/=-]{6,}/gi
const assignment=/\b(api[-_ ]?key|access[-_ ]?token|refresh[-_ ]?token|auth[-_ ]?token|client[-_ ]?secret|password|passwd|credential|secret|authorization)\s*[:=]\s*(?:"[^"\r\n]*"|'[^'\r\n]*'|[^\s,;&<>{}]+)/gi
const jsonSecret=/["']?(api[-_ ]?key|access[-_ ]?token|refresh[-_ ]?token|auth[-_ ]?token|client[-_ ]?secret|password|passwd|credential|secret|authorization|cookie|token)["']?\s*:\s*["'][^"'\r\n]+["']/gi
const cookieLine=/\b(?:set-cookie|cookie)\s*[:=]\s*[^\r\n]+/gi
const privateKey=/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g
const urlCredentials=/(https?:\/\/)[^\s/:@]+(?::[^\s/@]+)?@/gi
const binaryKeys=/^(?:image|images|imageurl|inputimage|imagebase64|base64|b64json|filedata|filebase64|audio|audiodata|inputaudio|binary|attachmentdata)$/i
const encoded=/^[A-Za-z0-9+/_=-]{128,}$/
const dataUri=/^data:([^;,]{0,80})(?:;[^,]{0,160})?,/i
const bytes=s=>Buffer.byteLength(s,'utf8')
const hash=s=>createHash('sha256').update(s).digest('hex')
export function redactBody(body,known=[],limit=96*1024){
 let budget=limit-4096,nodes=0,redactions=0,omissions=0,truncated=false
 function replace(s,re,sub='[REDACTED]'){return s.replace(re,(...args)=>{redactions++;return typeof sub==='function'?sub(...args):sub})}
 function redact(s){
  for(const k of known) if(typeof k==='string'&&k.length>=1&&s.includes(k)){redactions++;s=s.split(k).join('[REDACTED]')}
  s=replace(s,/wdp_[A-Za-z0-9_-]{43}/g);s=replace(s,privateKey);s=replace(s,inlineSecret);s=replace(s,formats)
  s=replace(s,jsonSecret,(_match,name)=>name+'=[REDACTED]');s=replace(s,cookieLine);s=replace(s,assignment,(_match,name)=>name+'=[REDACTED]')
  return replace(s,urlCredentials,(_match,prefix)=>prefix+'[REDACTED]@')
 }
 function take(n){budget-=n;return budget>=0}
 function marker(reason,info={}){
  omissions++;if(reason!=='attachment'&&reason!=='binary')truncated=true
  const m={_wd_audit_omitted:reason,...info};take(bytes(JSON.stringify(m)));return m
 }
 function attachment(s,key){
  const m=s.match(dataUri)
  const mime=m&&/^[a-z]+\/[a-z0-9.+-]{1,48}$/i.test(m[1]??'')&&!known.some(k=>typeof k==='string'&&k&&m[1]?.includes(k))?m[1]:(m?'data-uri':'base64/opaque')
  const field=key.toLowerCase().replace(/[^a-z0-9]/g,'')
  if(m||((binaryKeys.test(field)||s.length>=2048)&&encoded.test(s))){
   if(known.some(k=>typeof k==='string'&&k&&s.includes(k))){redactions++;return marker('attachment',{type:mime,encodedBytes:bytes(s),credentialRedacted:true})}
   const raw=m?s.slice(m[0].length):s
   return marker('attachment',{type:mime,encodedBytes:bytes(s),approxDecodedBytes:encoded.test(raw)?Math.floor(raw.length*3/4):undefined,sha256OfEncoded:hash(s)})
  }
 }
 function walk(v,depth,key=''){
  if(++nodes>4096||depth>16||budget<512)return marker('limit')
  if(v===null){take(4);return null}
  if(typeof v==='boolean'||typeof v==='number'){take(24);return Number.isFinite(v)||typeof v==='boolean'?v:null}
  if(typeof v==='string'){
   const omitted=attachment(v,key);if(omitted)return omitted
   let s=v.replace(/data:(?:image|audio|video|application)\/[^\s,;]{1,60}(?:;base64)?,[A-Za-z0-9+/_=%-]{128,}/gi,m=>{omissions++;return '[INLINE_ATTACHMENT_OMITTED '+bytes(m)+' encoded bytes]'})
   s=redact(s)
   const max=Math.min(48*1024,Math.max(0,budget-128))
   if(bytes(JSON.stringify(s))>max){truncated=true;omissions++;let lo=0,hi=Math.min(s.length,max);while(lo<hi){const mid=Math.ceil((lo+hi)/2);if(bytes(JSON.stringify(s.slice(0,mid)))<=max-64)lo=mid;else hi=mid-1};s=s.slice(0,lo)+' [WD_AUDIT_TRUNCATED]'}
   take(bytes(JSON.stringify(s)));return s
  }
  if(Buffer.isBuffer(v)||ArrayBuffer.isView(v))return marker('binary',{type:'bytes',bytes:v.byteLength})
  if(Array.isArray(v)){
   const out=[];take(2)
   for(let i=0;i<v.length;i++){if(i>=400||budget<512||nodes>=4096){out.push(marker('array-limit',{remaining:v.length-i}));break}out.push(walk(v[i],depth+1,key));take(1)}
   return out
  }
  if(v&&typeof v==='object'){
   if(v.type==='Buffer'&&Array.isArray(v.data))return marker('binary',{type:'Buffer',bytes:v.data.length})
   const out=Object.create(null);take(2)
   let i=0
   for(const k of Object.keys(v)){
    if(++i>400||budget<512||nodes>=4096){out._wd_audit_more=marker('object-limit');break}
    let name=redact(k)
    if(name.length>300){name=name.slice(0,280)+'[TRUNCATED]';truncated=true}
    if(Object.hasOwn(out,name))name='[WD_REDACTED_FIELD_'+i+']'
    take(bytes(JSON.stringify(name))+2)
    if(secretName(k)){redactions++;out[name]='[REDACTED]';take(12)}
    else out[name]=walk(v[k],depth+1,k)
   }
   return out
  }
  return marker('non-json')
 }
 let content=walk(body,0)
 let json=JSON.stringify(content)
 if(bytes(json)>limit){const m={_wd_audit_omitted:'aggregate-limit'};content=m;json=JSON.stringify(m);omissions++;truncated=true}
 return {content,json,storedBytes:bytes(json),redactions,omissions,truncated}
}
export function safeAuditLabel(s,known=[]){
 if(typeof s!=='string')return ''
 const out=redactBody(s,known,8192).content
 if(typeof out!=='string')return '[REDACTED]'
 return out.replace(/[\p{Cc}]/gu,' ').slice(0,100)
}
export function safeModel(s){return typeof s==='string'&&/^(?:(?:openai|codex-proxy)\/)?(?:gpt-\d{1,2}(?:\.\d{1,2})?(?:-[a-z0-9-]{1,30})?|chatgpt-[a-z0-9-]{1,30}|o[134](?:-[a-z0-9-]{1,24})?)(?::latest)?$/i.test(s)?s:null}