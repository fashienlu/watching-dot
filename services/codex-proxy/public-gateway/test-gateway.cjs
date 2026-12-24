const {createGateway}=require("./gateway.cjs"),http=require("node:http"),assert=require("node:assert/strict");
(async()=>{
 const seen=[];const upstream=http.createServer(async(req,res)=>{seen.push({url:req.url,method:req.method,headers:req.headers});let b="";for await(const x of req)b+=x;if(req.headers.authorization!=="Bearer synthetic-test"){res.writeHead(401,{"content-type":"application/json"});return res.end("{}");}if(req.url==="/v1/responses"){assert.equal(JSON.parse(b).model,"fixture");res.writeHead(200,{"content-type":"text/event-stream","set-cookie":"nope=1"});res.write("data: 1\n\n");return setTimeout(()=>res.end("data: 2\n\n"),30);}res.writeHead(200,{"content-type":"application/json","set-cookie":"nope=1"});res.end('{"data":[{"id":"fixture"}]}');});
 await new Promise(r=>upstream.listen(0,"127.0.0.1",r));const proxy=createGateway({upstreamPort:upstream.address().port});await new Promise(r=>proxy.listen(0,"127.0.0.1",r));const base="http://127.0.0.1:"+proxy.address().port;
 try{let n=0;async function check(p,opts,code){const r=await fetch(base+p,{...opts,redirect:"manual"});assert.equal(r.status,code,p);n++;return r;}
 const auth={authorization:"Bearer synthetic-test"};
 await check("/codex/v1/models",{},401);
 for(const p of ["/","/wd","/api/admin","/codex/v1/et/enroll","/codex/v1/et/peers","/codex/v1/et/identity","/codex/v1/models/foo","/codex/v1/models?x=1","/codex/v1/%6dodels","/codex/v1/models/../et/peers","/health","/metrics"])await check(p,{headers:auth},404);
 await check("/codex/v1/models",{method:"POST",headers:auth},404);await check("/codex/v1/models",{headers:{authorization:"Bearer bad"}},401);
 const models=await check("/codex/v1/models",{headers:{...auth,"X-Forwarded-For":"10.1.2.10","Cookie":"private=1","X-Request-Id":"fixture"}},200);assert(!models.headers.has("set-cookie"));assert.equal((await models.json()).data[0].id,"fixture");
 let m=seen.at(-1);assert.equal(m.url,"/v1/models");assert(!m.headers["x-forwarded-for"]);assert(!m.headers.cookie);
 await check("/codex/v1/responses",{method:"POST",headers:auth,body:"{}"},415);
 const stream=await check("/codex/v1/responses",{method:"POST",headers:{...auth,"content-type":"application/json"},body:'{"model":"fixture"}'},200);assert.equal(await stream.text(),"data: 1\n\ndata: 2\n\n");assert(!stream.headers.has("set-cookie"));
 for(const p of ["/codex/v1/key-info","/codex/v1/quota","/codex/v1/pricing","/codex/api/tags"])await check(p,{headers:auth},200);
 console.log(JSON.stringify({passed:n,sourceSpoofingBlocked:true,streaming:true,upstreamPath:true,privatePathsBlocked:true,cookiesStripped:true}));
 }finally{proxy.closeAllConnections();upstream.closeAllConnections();proxy.close();upstream.close();}
})().catch(e=>{console.error(e.message);process.exitCode=1});
