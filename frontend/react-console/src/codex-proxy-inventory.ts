
export type Protocol = 'responses' | 'chat' | 'ollama'
export const protocolLabels: Record<Protocol,string> = {responses:'Responses', chat:'Chat Completions', ollama:'Ollama 兼容'}
export const protocols: readonly Protocol[] = ['responses','chat','ollama']
type Ingress = {id:string; label:string; base:string; protocols:readonly Protocol[]; evidence:string; hint:string}
const openaiOnly = ['responses','chat'] as const
// Reserved .invalid names prevent accidental connections to an unconfigured private network.
export const ingresses: readonly Ingress[] = [
 {id:'loopback',label:'Big 本机（回环）',base:'http://127.0.0.1:18080',protocols,evidence:'以部署环境的实际配置为准',hint:'仅 Big 本机能用；无 Bearer 的例外仅限本机 Ollama 兼容入口。'},
 {id:'easytier',label:'EasyTier 私网入口',base:'http://easytier.invalid:18451',protocols:openaiOnly,evidence:'以部署环境的实际配置为准',hint:'仅已允许的 EasyTier 来源；这层转发仅放行两个推理路径和 /v1/models。不使用 18080。'},
 {id:'tail-ip',label:'Tailscale IP 私网直连',base:'http://tail-ip.invalid:18080',protocols,evidence:'以部署环境的实际配置为准',hint:'需已加入并获准访问此私网；推理使用 Bearer。'},
 {id:'tail-dns',label:'Tailscale MagicDNS（HTTPS）',base:'https://tail-dns.invalid:18451',protocols:openaiOnly,evidence:'以部署环境的实际配置为准',hint:'此私有 Tailscale Serve 只转发 /v1，不能用 Ollama /api/*。未启用公开 Funnel。'},
 {id:'tail-dns-direct',label:'Tailscale MagicDNS（HTTP 直连）',base:'http://tail-dns.invalid:18080',protocols,evidence:'以部署环境的实际配置为准',hint:'和 Tailscale IP 直连是同一个服务；不会自动变成 HTTPS。'},
]
export const management = {port:18081, upstream:'http://127.0.0.1:18081/admin/v1/status', watchDog:'/api/codex-proxy/admin'}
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

export function configuredIngresses(hosts: Record<string,string|undefined>) {
 return ingresses.map(item=>{
  const url = new URL(item.base)
  const host = hosts[url.hostname]
  if(host && /^[a-zA-Z0-9.-]+$/.test(host)) url.hostname = host
  return {...item,base:url.origin}
 })
}
