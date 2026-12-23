import {test} from 'node:test'
import assert from 'node:assert/strict'
import {canRequestKeyReveal,verifiedKeyUrl} from './key-access.ts'
import {formatResourceValue} from './resource-data.ts'
test('only formal local HTTPS or verified MagicDNS are eligible for Key reveal, not LAN/ET/IP',()=>{
 const allow=(protocol:string,hostname:string,port:string)=>canRequestKeyReveal({protocol,hostname,port})
 assert.equal(allow('https:','example.tailnet.ts.net',''),true)
 assert.equal(allow('https:','127.0.0.1','18446'),true)
 assert.equal(allow('https:','localhost','18446'),true)
 for(const [protocol,host,port] of [['https:','127.0.0.1','18447'],['http:','127.0.0.1','18446'],['http:','192.0.2.10','18446'],['https:','203.0.113.30','18446'],['https:','198.51.100.20','18446'],['https:','example.tailnet.ts.net','18446'],['https:','other.ts.net','']])assert.equal(allow(protocol,host,port),false)
 assert.equal(verifiedKeyUrl,'https://example.tailnet.ts.net/wd')
})
test('resource labels retain exactly one decimal, preserve raw input, and do not treat missing as zero',()=>{
 assert.equal(formatResourceValue(12.345,'%'),'12.3%')
 assert.equal(formatResourceValue([1790000000000,1],' MiB'),'1.0 MiB')
 assert.equal(formatResourceValue(0,' KiB/s'),'0.0 KiB/s')
 assert.equal(formatResourceValue(null,'%'),'未采到')
})
