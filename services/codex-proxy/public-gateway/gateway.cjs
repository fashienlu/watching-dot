"use strict";
const http = require("node:http");
const { pipeline } = require("node:stream");
const routes = new Map([
 ["GET /codex/v1/models","/v1/models"],["GET /codex/v1/key-info","/v1/key-info"],["GET /codex/v1/quota","/v1/quota"],["GET /codex/v1/pricing","/v1/pricing"],
 ["POST /codex/v1/responses","/v1/responses"],["POST /codex/v1/chat/completions","/v1/chat/completions"],
 ["GET /codex/api/tags","/api/tags"],["POST /codex/api/show","/api/show"],["POST /codex/api/chat","/api/chat"],["POST /codex/api/generate","/api/generate"]
]);
const inHeaders=["authorization","accept","user-agent","content-type","x-request-id","x-codex-proxy-session","x-codex-proxy-session-key","x-codex-proxy-session-mode","x-codex-proxy-session-ttl-seconds","x-codex-proxy-session-reset","x-codex-proxy-session-policy"];
const outHeaders=["content-type","www-authenticate","x-request-id","retry-after","x-ratelimit-limit-requests","x-ratelimit-remaining-requests","x-ratelimit-reset-requests"];
const MAX_BODY=8*1024*1024, MAX_ACTIVE=16;
function createGateway({upstreamPort=18451}={}) {
 if(!Number.isInteger(upstreamPort)||upstreamPort<1||upstreamPort>65535) throw Error("invalid upstream");
 let active=0;
 function error(res,code,message) {if(res.headersSent){res.destroy();return;}res.writeHead(code,{"Content-Type":"application/json","Cache-Control":"no-store",...(code===401?{"WWW-Authenticate":"Bearer"}:{})});res.end(JSON.stringify({error:{message,code:code===401?"invalid_api_key":"public_gateway_rejected"}}));}
 const server=http.createServer({maxHeaderSize:16384,headersTimeout:15000,requestTimeout:120000},async(req,res)=>{
  const target=routes.get(req.method+" "+req.url);
  if(!target){error(res,404,"API route unavailable");req.resume();return;}
  if(typeof req.headers.authorization!=="string"||!/^Bearer [^\s,]{1,512}$/i.test(req.headers.authorization)){error(res,401,"Invalid or missing API key");req.resume();return;}
  if(active>=MAX_ACTIVE){res.setHeader("Retry-After","5");error(res,503,"Public gateway busy");req.resume();return;}
  if(req.method==="POST"&&!/^application\/json(?:\s*;|$)/i.test(req.headers["content-type"]||"")){error(res,415,"JSON required");req.resume();return;}
  if(req.headers["content-encoding"]&&req.headers["content-encoding"]!=="identity"){error(res,415,"Unsupported content encoding");req.resume();return;}
  if(req.headers["content-length"]&&(!/^\d+$/.test(req.headers["content-length"])||Number(req.headers["content-length"])>MAX_BODY)){error(res,413,"Request too large");req.resume();return;}
  active++;let done=false,up; const finish=()=>{if(!done){done=true;active--;}};
  res.on("close",()=>{finish(); if(!res.writableEnded)up?.destroy();});res.on("finish",finish);
  try{
   let len=0, chunks=[];
   for await (const chunk of req){len+=chunk.length;if(len>MAX_BODY){error(res,413,"Request too large");req.destroy();finish();return;}chunks.push(chunk);}
   if(req.method==="GET"&&len!==0){error(res,400,"GET body not allowed");return;}
   const headers=Object.create(null);
   for(const h of inHeaders){const value=req.headers[h];if(typeof value==="string"&&value.length<=2048)headers[h]=value;}
   headers.host="127.0.0.1:"+upstreamPort;
   if(req.method==="POST")headers["content-length"]=String(len);
   up=http.request({hostname:"127.0.0.1",port:upstreamPort,path:target,method:req.method,headers,agent:false},r=>{
    if(r.statusCode>=300&&r.statusCode<400){r.resume();error(res,502,"Unexpected upstream redirect");return;}
    const h={"Cache-Control":"no-store","X-Content-Type-Options":"nosniff"};
    for(const name of outHeaders){if(typeof r.headers[name]==="string")h[name]=r.headers[name];}
    res.writeHead(r.statusCode||502,h);
    pipeline(r,res,()=>{});
   });
   up.setTimeout(300000,()=>up.destroy(Error("upstream inactivity")));
   up.on("error",()=>error(res,502,"Proxy service unavailable"));
   up.end(Buffer.concat(chunks,len));
  }catch{error(res,400,"Invalid or interrupted request");finish();}
 });
 server.maxConnections=64;
 server.on("clientError",(_e,s)=>{if(s.writable)s.end("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");});
 return server;
}
module.exports={createGateway,routes};
if(require.main===module){const server=createGateway();server.listen(18453,"127.0.0.1");}
