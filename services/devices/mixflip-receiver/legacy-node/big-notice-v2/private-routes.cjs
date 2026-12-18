'use strict';
const {execFile}=require('node:child_process');
const path=require('node:path');
const {isIPv4}=require('node:net');
const ps=path.join(process.env.SystemRoot||'C:\\Windows','System32','WindowsPowerShell','v1.0','powershell.exe');
const query=String.raw`$ErrorActionPreference='Stop';$physical=@(Get-NetAdapter -Physical -ErrorAction Stop|Where-Object Status -eq Up|ForEach-Object ifIndex);$v4=@(Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred -ErrorAction Stop);$rows=@(foreach($a in $v4){$r=if($physical -contains $a.InterfaceIndex){'lan'}elseif($a.InterfaceAlias -match '^et_[A-Za-z0-9_-]+$'){'overlay'}elseif($a.InterfaceAlias -eq 'Tailscale'){'tail'}else{continue};[ordered]@{ip=$a.IPAddress;bits=[int]$a.PrefixLength;kind=$r}});ConvertTo-Json -InputObject $rows -Compress`;
function number(ip){return isIPv4(ip)?ip.split('.').reduce((a,b)=>((a<<8)|+b)>>>0,0):null}
function match(ip,base,bits){
 const a=number(ip),b=number(base),mask=(0xffffffff<<(32-bits))>>>0;
 return a!==null&&b!==null&&(a&mask)===(b&mask);
}
const private4=ip=>match(ip,'10.0.0.0',8)||match(ip,'172.16.0.0',12)||match(ip,'192.168.0.0',16);
const loopback={ip:'127.0.0.1',base:'127.0.0.1',bits:32,kind:'local'};
function validate(rows){
 if(!Array.isArray(rows)||rows.length>40)throw new Error('No verified interface inventory');
 const peers=[loopback],have=new Set(['127.0.0.1']);
 for(const r of rows){
  if(!r||!isIPv4(r.ip)||have.has(r.ip))continue;
  let peer;
  if(r.kind==='tail'&&match(r.ip,'100.64.0.0',10))peer={ip:r.ip,base:'100.64.0.0',bits:10,kind:'tail'};
  // Big's EasyTier "main network" subnet, never additional Wintun/virtual adapters.
  if(r.kind==='overlay'&&match(r.ip,'10.250.201.0',24))peer={ip:r.ip,base:'10.250.201.0',bits:24,kind:'overlay'};
  if(r.kind==='lan'&&private4(r.ip)&&Number.isInteger(r.bits)&&r.bits>=16&&r.bits<=30)peer={ip:r.ip,base:r.ip,bits:r.bits,kind:'lan'};
  if(peer){have.add(r.ip);peers.push(peer);}
 }
 return peers;
}
function inventory(){return new Promise((done,fail)=>{
 execFile(ps,['-NoLogo','-NoProfile','-NonInteractive','-Command',query],{windowsHide:true,timeout:9000,maxBuffer:65536,encoding:'utf8'},
   (err,out)=>{if(err)return fail(err);try{done(validate(JSON.parse(out.trim())))}catch(e){fail(e)}});
})}
function peerAllowed(routes,local,remote){
 const addr=String(remote||'').replace(/^::ffff:/,'');
 return routes.some(r=>r.ip===local&&match(addr,r.base,r.bits)&&
  (r.kind!=='lan'||private4(addr)));
}
module.exports={inventory,validate,peerAllowed};
