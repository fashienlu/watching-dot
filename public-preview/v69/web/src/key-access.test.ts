import {test} from 'node:test'
import assert from 'node:assert/strict'
import {canRequestKeyReveal,verifiedKeyUrl} from './key-access.ts'
import {formatResourceValue} from './resource-data.ts'
test('only formal local public HTTPS are eligible for Key reveal, not LAN/ET/IP',()=>{
 const allow=(protocol:string,hostname:string,port:string)=>canRequestKeyReveal({protocol,hostname,port})
 assert.equal(allow('https:','host.example.ts.net',''),false)
 assert.equal(allow('https:','127.0.0.1','28446'),true)
 assert.equal(allow('https:','localhost','28446'),true)
 for(const [protocol,host,port] of [['https:','127.0.0.1','18447'],['http:','127.0.0.1','28446'],['http:','192.168.3.1','28446'],['https:','100.1.1.1','28446'],['https:','10.8.0.2','28446'],['https:','host.example.ts.net','28446'],['https:','other.ts.net','']])assert.equal(allow(protocol,host,port),false)
 assert.equal(verifiedKeyUrl,'https://127.0.0.1:28446/wd')
})
test('resource labels retain exactly one decimal, preserve raw input, and do not treat missing as zero',()=>{
 assert.equal(formatResourceValue(12.345,'%'),'12.3%')
 assert.equal(formatResourceValue([1790000000000,1],' MiB'),'1.0 MiB')
 assert.equal(formatResourceValue(0,' KiB/s'),'0.0 KiB/s')
 assert.equal(formatResourceValue(null,'%'),'未采到')
})
