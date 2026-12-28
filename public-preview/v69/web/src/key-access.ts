export const verifiedKeyUrl='https://127.0.0.1:28446/wd'
export function canRequestKeyReveal(location:Pick<Location,'protocol'|'hostname'|'port'>):boolean{
 return location.protocol==='https:'&&(location.hostname==='localhost'||location.hostname==='127.0.0.1')&&location.port==='28446'
}
