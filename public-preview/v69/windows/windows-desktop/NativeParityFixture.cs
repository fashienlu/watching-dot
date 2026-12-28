using System;
using System.Net;
using System.Net.Http;
using System.Net.Http.Json;
using System.Threading;
using System.Threading.Tasks;
using System.IO;
using System.Linq;
using System.Collections.Generic;

namespace WatchingDot;
internal sealed partial class BigMessages {
    private BigMessages(ParityHandler handler){
        Origin=new Uri("https://fixture.invalid/");
        client=new HttpClient(handler){BaseAddress=Origin};
        jar.Add(Origin,new Cookie("__Host-wd-rust-form",new string('x',43),"/"){Secure=true});
    }
    internal static BigMessages SyntheticParity()=>new(new ParityHandler());
    private sealed class ParityHandler:HttpMessageHandler {
        private const string Id="000000000000000000000001";
        private bool registered,ready;
        private byte[] file=Array.Empty<byte>();
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request,CancellationToken ct){
            ct.ThrowIfCancellationRequested();
            var uri=request.RequestUri!;
            if(uri.Host!="fixture.invalid")throw new IOException();
            var p=uri.AbsolutePath.TrimStart('/');
            var op=p.Split('/').Last();
            HttpResponseMessage Json(object x)=>new(HttpStatusCode.OK){Content=JsonContent.Create(x,options:new System.Text.Json.JsonSerializerOptions())};
            if(p=="wd")return Json(new{});
            if(p==DavContract.Base)return Json(new{transportReady=true,controlsReady=true,directoryPolicyReady=true,mounts=registered?new[]{new{id=Id,path=@"C:\Synthetic",sharing=ready,workerReady=ready}}:Array.Empty<object>()});
            if(p.StartsWith(DavContract.Base+"/")){
                if(op=="contents"&&ready)return Json(new{id=Id,relative="",truncated=false,entries=new[]{new{name="sample.bin",directory=false,bytes=3}}});
                if(op=="download"&&ready)file=new byte[]{3,2,1};
                else{
                    if(request.Method!=HttpMethod.Post)throw new IOException();
                    switch(op){
                        case "register": registered=true;break;
                        case "unregister": registered=ready=false;break;
                        case "start":case "restart":ready=true;break;
                        case "pause":ready=false;break;
                        default:throw new IOException();
                    }
                    return Json(new{id=Id,sharing=false,removed=!registered,workerReady=ready});
                }
            }
            if(op=="download"||op=="frame"){
                var c=new ByteArrayContent(op=="frame"?Convert.FromBase64String("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="):file);
                c.Headers.ContentType=new(op=="frame"?"image/png":"application/octet-stream");
                c.Headers.ContentDisposition=new("attachment");return new(HttpStatusCode.OK){Content=c};
            }
            if(op=="upload")file=await request.Content!.ReadAsByteArrayAsync(ct);
            return op switch{
                "upload"=>Json(new{name="sample.bin"}),
                "status"=>Json(new{roots=new{Download=true,Documents=true,Pictures=true}}),
                "list"=>Json(new{entries=new[]{new{name="sample.bin",directory=false}}}),
                "reconnect"=>Json(new{online=true,android="fixture"}),
                "diagnostics"=>Json(new{output="fixture-ok"}),
                "start"=>Json(new{state="starting"}),
                "state"=>Json(new{state="live",tick=1,sequence=2}),
                "enable"=>Json(new{expires=DateTimeOffset.UtcNow.AddSeconds(60).ToUnixTimeMilliseconds()}),
                "check" or "close"=>Json(new{reason="fixture"}),
                _=>throw new IOException()
            };
        }
    }
    internal bool IsSyntheticParity=>Origin.Host=="fixture.invalid";
}
