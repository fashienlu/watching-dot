using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
namespace WatchingDot;
internal sealed partial class BigMessages {
    internal async Task<JsonElement> ProxyTransportAsync(string path,Dictionary<string,string>? fields,CancellationToken ct){
        var mutation=fields!=null;if(!NativeProxyApi.Allowed(path,mutation))throw new ArgumentException();
        if(mutation&&(ownerCapability==null))throw new UnauthorizedAccessException("Desktop owner session unavailable");
        using var budget=CancellationTokenSource.CreateLinkedTokenSource(ct);budget.CancelAfter(TimeSpan.FromSeconds(9));var token=budget.Token;
        await serial.WaitAsync(token);
        try{
            using var bootstrap=await client.GetAsync("wd",HttpCompletionOption.ResponseHeadersRead,token);bootstrap.EnsureSuccessStatusCode();
            using var req=new HttpRequestMessage(mutation?HttpMethod.Post:HttpMethod.Get,new Uri(Origin,path));
            req.Headers.CacheControl=new System.Net.Http.Headers.CacheControlHeaderValue{NoStore=true};
            if(fields!=null){
                var csrf=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
                if(csrf==null||!Regex.IsMatch(csrf,@"\A[A-Za-z0-9_-]{43}\z"))throw new UnauthorizedAccessException();
                req.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));
                req.Headers.Add("X-WD-Desktop-Capability",ownerCapability!);
                req.Content=new FormUrlEncodedContent(fields.Append(new KeyValuePair<string,string>("form_token",csrf)));
            }
            using var r=await client.SendAsync(req,HttpCompletionOption.ResponseHeadersRead,token);r.EnsureSuccessStatusCode();if(r.StatusCode==System.Net.HttpStatusCode.NoContent)return default;
            int max=path=="api/codex-proxy/admin/request-content-detail"?12*1024*1024:path=="api/codex-proxy/admin/statistics"?2*1024*1024:512*1024;if(r.Content.Headers.ContentType?.MediaType!="application/json"||r.Content.Headers.ContentLength>max)throw new JsonException();
            using var stream=await r.Content.ReadAsStreamAsync(token);using var buf=new MemoryStream();var bytes=new byte[8192];int n;while((n=await stream.ReadAsync(bytes.AsMemory(),token))!=0){if(buf.Length+n>max)throw new JsonException();buf.Write(bytes,0,n);}buf.Position=0;
            using var doc=await JsonDocument.ParseAsync(buf,new JsonDocumentOptions{MaxDepth=path.EndsWith("/request-content-detail",StringComparison.Ordinal)?128:24},token);return doc.RootElement.Clone();
        }finally{serial.Release();}
    }
}