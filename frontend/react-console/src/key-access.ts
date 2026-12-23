export const verifiedKeyUrl='https://example.tailnet.ts.net/wd'
export function canRequestKeyReveal(location:Pick<Location,'protocol'|'hostname'|'port'>):boolean{
 return location.protocol==='https:'&&(((location.hostname==='localhost'||location.hostname==='127.0.0.1')&&location.port==='18446')||(location.hostname==='example.tailnet.ts.net'&&location.port===''))
}
