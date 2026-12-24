
export type Protocol = 'responses' | 'chat' | 'ollama'
export const protocolLabels: Record<Protocol,string> = {responses:'Responses', chat:'Chat Completions', ollama:'Ollama 兼容'}
export const protocols: readonly Protocol[] = ['responses','chat','ollama']
type Ingress = {id:string; label:string; base:string; protocols:readonly Protocol[]; evidence:string; hint:string}
const openaiOnly = ['responses','chat'] as const
const businessPort=18451, adminPort=18452
export type IngressHosts = {easytier?:string; tailscaleIp?:string; tailscaleDns?:string}
const ipv4=(host?:string):host is string=>!!host&&/^\d{1,3}(\.\d{1,3}){3}$/.test(host)&&host.split('.').every(x=>Number(x)<=255&&String(Number(x))===x)
const dns=(host?:string):host is string=>!!host&&/^[a-z0-9-]+\.[a-z0-9-]+\.ts\.net$/i.test(host)
export const PUBLIC_FUNNEL_URL='https://wd-example.invalid:8443/codex/v1'
export function verifiedPublicIngress(raw:unknown):{configured:true;url:typeof PUBLIC_FUNNEL_URL;verifiedAtUnixMs:number;isRealtime:false}|undefined {
 if(!raw||typeof raw!=='object'||Array.isArray(raw))return undefined
 const r=raw as Record<string,unknown>
 if(r.configured!==true||r.url!==PUBLIC_FUNNEL_URL||r.isRealtime!==false||
    typeof r.verifiedAtUnixMs!=='number'||!Number.isSafeInteger(r.verifiedAtUnixMs)||r.verifiedAtUnixMs<1700000000000||
    r.verifiedAtUnixMs>Date.now()+60000)return undefined
 return {configured:true,url:PUBLIC_FUNNEL_URL,verifiedAtUnixMs:r.verifiedAtUnixMs,isRealtime:false}
}
export function configuredIngresses(hosts:IngressHosts,publicReceipt?:unknown):Ingress[] {
 const items:Ingress[]=[{id:'loopback',label:'Big 本机',base:`http://127.0.0.1:${businessPort}`,protocols,evidence:'实际部署入口',hint:'仅 Big 本机可用。'}]
 if(ipv4(hosts.easytier))items.push({id:'easytier',label:'EasyTier',base:`http://${hosts.easytier}:${businessPort}`,protocols:openaiOnly,evidence:'实际部署入口',hint:'通过 EasyTier 私网访问。'})
 if(ipv4(hosts.tailscaleIp)&&Number(hosts.tailscaleIp.split('.')[0])===100&&Number(hosts.tailscaleIp.split('.')[1])>=64&&Number(hosts.tailscaleIp.split('.')[1])<=127)items.push({id:'tail-ip',label:'Tailscale IPv4',base:`http://${hosts.tailscaleIp}:${businessPort}`,protocols,evidence:'实际部署入口',hint:'通过 Tailscale 私网访问。'})
 if(dns(hosts.tailscaleDns))items.push({id:'tail-dns',label:'Tailscale MagicDNS',base:`https://${hosts.tailscaleDns}/codex`,protocols:openaiOnly,evidence:'实际部署入口',hint:'仅 Tailscale 私网，HTTPS 路径为 /codex/v1。'})
 const publicIngress=verifiedPublicIngress(publicReceipt)
 if(publicIngress)items.unshift({
   id:'public-funnel',label:'公网 HTTPS（主入口）',base:PUBLIC_FUNNEL_URL.slice(0,-3),
   protocols:openaiOnly,evidence:'已验证配置（非实时在线检测）',
   hint:'Tailscale Funnel；仅开放经 API Key 认证的业务接口。验收时间：'+new Date(publicIngress.verifiedAtUnixMs).toLocaleString('zh-CN')
 })
 return items
}
export const management = {port:adminPort, upstream:`http://127.0.0.1:${adminPort}/admin/v1/status`, watchDog:'/api/codex-proxy/admin'}
const routes: Readonly<Record<Protocol,readonly string[]>> = {
 responses:['/v1/responses','/v1/models'],
 chat:['/v1/chat/completions','/v1/models'],
 ollama:['/api/chat','/api/generate','/api/tags','/api/show'],
}
export function requestRoutes(ingress:Ingress) {
 return [...new Set(ingress.protocols.flatMap(p=>routes[p]))]
}
export function callableModels(advertised:unknown) {
 if(!Array.isArray(advertised)) return []
 return [...new Set(advertised.filter((it):it is string=>typeof it==='string'&&/^[A-Za-z0-9][A-Za-z0-9_.:/-]{0,127}$/.test(it)))].slice(0,256)
  .map(id=>({id, protocols}))
}

