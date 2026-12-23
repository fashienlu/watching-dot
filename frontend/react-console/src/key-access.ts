export const verifiedKeyUrl='https://wd-example.invalid/wd'
export function canRequestKeyReveal(location:Pick<Location,'protocol'|'hostname'|'port'>):boolean{
 return location.protocol==='https:'&&(((location.hostname==='localhost'||location.hostname==='127.0.0.1')&&location.port==='18446')||(location.hostname==='wd-example.invalid'&&location.port===''))
}
