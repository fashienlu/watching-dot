const config = import.meta.env?.VITE_WD_TRUSTED_MAGICDNS
export function trustedHost(value:unknown):string|undefined {
 return typeof value==='string' && /^[a-z0-9-]+\.[a-z0-9-]+\.ts\.net$/i.test(value) ? value.toLowerCase() : undefined
}
const host=trustedHost(config)
export const verifiedKeyUrl=host ? `https://${host}/wd` : undefined
export function canRequestKeyReveal(location:Pick<Location,'protocol'|'hostname'|'port'>, configuredHost:unknown=host):boolean {
 const owner=trustedHost(configuredHost)
 return location.protocol==='https:'&&(((location.hostname==='localhost'||location.hostname==='127.0.0.1')&&location.port==='18446')||(!!owner&&location.hostname===owner&&location.port===''))
}