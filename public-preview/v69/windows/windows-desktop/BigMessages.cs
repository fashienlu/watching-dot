using System;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Text.Json;
using System.Net;
using System.Net.Http;
using System.Net.Http.Json;
using System.Text.RegularExpressions;
using System.Collections.Generic;

namespace WatchingDot;

// Fixed authenticated origin. Never forward cookies to another origin or accept a custom trust callback.
internal sealed partial class BigMessages : IDisposable
{
    private readonly CookieContainer jar=new();
    private readonly HttpClient client;
    private readonly Uri Origin;
    private readonly string? ownerCapability;
    private const string Admin="api/wd/v1/admin/";
    private readonly SemaphoreSlim serial=new(1);
    internal string? Peer {get;private set;}
    internal BigMessages(string? localOrigin=null,string? desktopCapability=null){
        Origin=localOrigin is null?new("https://127.0.0.1:28447/"):new Uri(localOrigin.TrimEnd('/' )+"/");
        if(localOrigin is not null && (Origin.Scheme!="https"||Origin.Host!="127.0.0.1"||Origin.Port is not (28447 or 29447)||Origin.AbsolutePath!="/"||Origin.UserInfo.Length!=0))throw new InvalidOperationException("Invalid managed origin");
        HttpMessageHandler handler=LocalTls(Origin,jar,false);
        client=new HttpClient(handler){BaseAddress=Origin,Timeout=TimeSpan.FromSeconds(12),MaxResponseContentBufferSize=8*1024*1024};
        if(desktopCapability!=null){if(localOrigin==null||!Regex.IsMatch(desktopCapability,@"\A[A-Za-z0-9_-]{43}\z"))throw new InvalidOperationException("Invalid desktop capability");ownerCapability=desktopCapability;}
    }
    // The privately issued loopback TLS cert has no published CRL. Keep system chain,
    // hostname and time verification, consult cached revocation data, and tolerate only
    // unknown end-entity revocation for the exact managed loopback origins.
    internal static SocketsHttpHandler LocalTls(Uri origin,CookieContainer cookies,bool fixtureWeb) {
        if(origin.Scheme!="https"||origin.Host!="127.0.0.1"||origin.UserInfo.Length!=0||
            !(origin.Port is 28447 or 29447 || fixtureWeb && origin.Port==29446))
            throw new InvalidOperationException("Not a permitted owned loopback TLS origin");
        var handler=new SocketsHttpHandler{AllowAutoRedirect=false,UseProxy=false,UseCookies=true,CookieContainer=cookies};
        handler.SslOptions.CertificateChainPolicy=new System.Security.Cryptography.X509Certificates.X509ChainPolicy{
            RevocationMode=System.Security.Cryptography.X509Certificates.X509RevocationMode.Offline,
            RevocationFlag=System.Security.Cryptography.X509Certificates.X509RevocationFlag.ExcludeRoot,
            VerificationFlags=System.Security.Cryptography.X509Certificates.X509VerificationFlags.IgnoreEndRevocationUnknown
        };
        return handler;
    }
    private async Task<JsonElement> Call(string path,CancellationToken ct,object? value=null){
        var url=new Uri(Origin,Admin+path);
        using var request=new HttpRequestMessage(value==null?HttpMethod.Get:HttpMethod.Post,url);
        if(value!=null){
            var token=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value;
            if(token==null||!Regex.IsMatch(token,@"\A[A-Za-z0-9_-]{40,60}\z"))throw new InvalidOperationException();
            request.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));
            request.Headers.Add("X-WD-CSRF",token);
            request.Content=JsonContent.Create(value);
        }
        using var response=await client.SendAsync(request,ct);
        if(response.StatusCode is HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden)Peer=null;
        response.EnsureSuccessStatusCode();
        return await response.Content.ReadFromJsonAsync<JsonElement>(cancellationToken:ct);
    }
    internal bool IsDirectFixture => Origin.Host=="127.0.0.1" && Origin.Port==29447 &&
        Environment.GetEnvironmentVariable("WD_DIRECT_PRIVATE_FIXTURE")=="1";
    internal async Task<(string Id,string Label)[]> PairedDevicesAsync(CancellationToken ct){
        await serial.WaitAsync(ct);
        try{
            using var init=await client.GetAsync("react/",ct);
            init.EnsureSuccessStatusCode();
            var rows=(await Call("devices",ct)).GetProperty("devices");
            return rows.EnumerateArray().Where(x=>x.GetProperty("status").GetString()=="paired")
                .Select(x=>(Id:x.GetProperty("id").GetString()??"",
                    Label:x.TryGetProperty("label",out var label)?label.GetString()??"":""))
                .Where(x=>Regex.IsMatch(x.Id,@"\A[a-f0-9]{32}\z")).ToArray();
        }finally{serial.Release();}
    }
    internal async Task<JsonElement> DirectRequests(CancellationToken ct,object? decision=null){
        await serial.WaitAsync(ct);
        try {
            using var init=await client.GetAsync("react/",ct);
            init.EnsureSuccessStatusCode();
            if(decision!=null)await Call("direct",ct,decision);
            return (await Call("direct",ct)).GetProperty("tickets").Clone();
        }finally{serial.Release();}
    }
    internal async Task Connect(CancellationToken ct){
        await serial.WaitAsync(ct);
        try{
            Peer=null;
            using var response=await client.GetAsync("react/",ct);
            response.EnsureSuccessStatusCode();
            var devices=(await Call("devices",ct)).GetProperty("devices");
            var enrolled=Environment.GetEnvironmentVariable("WD_FLIP2_PEER_ID");
            var peer=devices.EnumerateArray().Where(x=>x.GetProperty("status").GetString()=="paired" &&
                (string.IsNullOrEmpty(enrolled)?x.TryGetProperty("label",out var label)&&label.GetString()=="MIX Flip 2 (React Native)":x.GetProperty("id").GetString()==enrolled))
                .Select(x=>x.GetProperty("id").GetString()).Single();
            if(peer==null||!Regex.IsMatch(peer,@"\A[a-f0-9]{32}\z"))throw new InvalidOperationException();
            Peer=peer;
        }finally{serial.Release();}
    }
    internal async Task<Reply> Send(object message,CancellationToken ct){
        await serial.WaitAsync(ct);
        try{
            var q=JsonSerializer.SerializeToElement(message);
            var peer=Peer??throw new InvalidOperationException();
            if(q.GetProperty("peer").GetString()!=peer)throw new InvalidOperationException();
            var op=q.GetProperty("op").GetString();
            var token=op=="history-page"?"":q.GetProperty("token").GetString();
            if(op!="history-page"&&!Regex.IsMatch(token??"",@"\A[a-f0-9]{32}\.[1-9][0-9]{0,4}\z"))throw new InvalidOperationException();
            if(op=="notice-send"){
                var cmd=q.GetProperty("command");
                var id="wdnotice."+token;
                if(cmd.GetProperty("sid").GetString()+"."+cmd.GetProperty("rev").GetInt32()!=token)throw new InvalidOperationException();
                var body="WDN1 "+JsonSerializer.Serialize(cmd,new JsonSerializerOptions{Encoder=System.Text.Encodings.Web.JavaScriptEncoder.Create(System.Text.Unicode.UnicodeRanges.All)});
                var e=await Call("devices/"+peer+"/events",ct,new{id,kind="text",body});
                if(e.GetProperty("id").GetString()!=id||e.GetProperty("source").GetString()!="big"||
                   e.GetProperty("target").GetString()!=peer||e.GetProperty("kind").GetString()!="text"||e.GetProperty("body").GetString()!=body)throw new InvalidOperationException();
                return new Reply(true,true,null,null,null,null,null,e.GetProperty("seq").GetInt64());
            }
            if(op is not ("notice-receipt" or "history-page"))throw new InvalidOperationException();
            var before=q.TryGetProperty("before",out var beforeValue)?beforeValue.GetInt64():-1;
            var after=q.TryGetProperty("after",out var afterValue)?afterValue.GetInt64():0;
            if(after<0||before< -1||(before>=0&&after!=0))throw new InvalidOperationException();
            var policy=op=="history-page"?await Call("display-policy",ct):default;
            var hidden=op=="history-page"?policy.GetProperty("hidden").EnumerateArray().Select(x=>x.GetString()).ToHashSet():new HashSet<string?>();
            var page=await Call(before>=0?"events?before="+before+"&limit=50":"events?after="+after+"&limit=50",ct);
            var cursor=before>=0?0:after;
            var rows=new List<JsonElement>();
            JsonElement? ack=null;
            foreach(var e in page.GetProperty("events").EnumerateArray()){
                var seq=e.GetProperty("seq").GetInt64();if(before>0? (seq>=before||seq<=cursor) : (seq<=cursor))throw new InvalidOperationException();cursor=seq;
                var source=e.GetProperty("source").GetString();var target=e.GetProperty("target").GetString();
                if(!(source==peer&&target=="big"||source=="big"&&target==peer))continue;
                if(op=="notice-receipt"){
                    if(source==peer&&e.GetProperty("id").GetString()=="wdack."+token)ack=e;
                }else if(!e.TryGetProperty("app",out var app)||!hidden.Contains(app.GetString()))rows.Add(e);
            }
            if(page.GetProperty("events").GetArrayLength()>0&&cursor!=page.GetProperty("nextAfter").GetInt64())throw new InvalidOperationException();if(page.GetProperty("events").GetArrayLength()==0)cursor=page.GetProperty("nextAfter").GetInt64();
            return new Reply(true,true,null,null,null,null,null,cursor,ack,rows.ToArray(),page.GetProperty("events").GetArrayLength()==50,
                op=="history-page"?policy.GetProperty("rev").GetInt64():0,HasOlder:op=="history-page"&&page.TryGetProperty("hasOlder",out var older)&&older.ValueKind==JsonValueKind.True);
        }finally{serial.Release();}
    }
    private static string Hash(byte[] bytes)=>Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes)).ToLowerInvariant();
    internal async Task<bool> BannersAllowed(){
        if(Peer==null)return false;
        try{
            using var r=await client.GetAsync("api/wd/v1/admin/windows-banners");
            return r.IsSuccessStatusCode && (await r.Content.ReadFromJsonAsync<JsonElement>()).GetProperty("enabled").GetBoolean();
        }catch{return false;}
    }
    private static void Verify(JsonElement e,string peer,string id,string kind){
        if(e.GetProperty("source").GetString()!="big"||e.GetProperty("target").GetString()!=peer||
           e.GetProperty("id").GetString()!=id||e.GetProperty("kind").GetString()!=kind||e.GetProperty("seq").GetInt64()<1)
            throw new InvalidOperationException("Unexpected WD receipt");
    }
    internal async Task SendText(string body,string id,CancellationToken ct){
        var peer=Peer??throw new InvalidOperationException();
        if(string.IsNullOrWhiteSpace(body)||System.Text.Encoding.UTF8.GetByteCount(body)>16384)throw new ArgumentException();
        var e=await Call("devices/"+peer+"/events",ct,new{id,kind="text",body});
        Verify(e,peer,id,"text");
        if(e.GetProperty("body").GetString()!=body)throw new InvalidOperationException();
    }
    internal async Task Upload(string name,byte[] bytes,string id,CancellationToken ct){
        var peer=Peer??throw new InvalidOperationException();
        if(bytes.Length is 0 or >8388608||name!=System.IO.Path.GetFileName(name))throw new ArgumentException();
        var sha256=Hash(bytes);
        var meta=Convert.ToBase64String(JsonSerializer.SerializeToUtf8Bytes(new{id,name,size=bytes.Length,sha256})).TrimEnd('=').Replace('+','-').Replace('/','_');
        var token=jar.GetCookies(Origin)["__Host-wd-rust-form"]?.Value??throw new InvalidOperationException();
        using var req=new HttpRequestMessage(HttpMethod.Post,new Uri(Origin,Admin+"devices/"+peer+"/files"));
        req.Headers.Add("Origin",Origin.GetLeftPart(UriPartial.Authority));
        req.Headers.Add("X-WD-CSRF",token);
        req.Headers.Add("X-WD-File-Meta",meta);
        req.Content=new ByteArrayContent(bytes);
        req.Content.Headers.ContentType=new System.Net.Http.Headers.MediaTypeHeaderValue("application/octet-stream");
        using var response=await client.SendAsync(req,ct);
        response.EnsureSuccessStatusCode();
        var e=await response.Content.ReadFromJsonAsync<JsonElement>(cancellationToken:ct);
        Verify(e,peer,id,"attachment");
        var file=e.GetProperty("attachment");
        if(file.GetProperty("sha256").GetString()!=sha256||file.GetProperty("size").GetInt32()!=bytes.Length||file.GetProperty("name").GetString()!=name)
            throw new InvalidOperationException();
    }
    internal async Task<byte[]> Download(string id,int size,string hash,CancellationToken ct){
        if(Peer==null||!Regex.IsMatch(id,@"\A[A-Za-z0-9_-]{16,128}\z")||size is <1 or >8388608)throw new ArgumentException();
        using var response=await client.GetAsync(Admin+"files/"+id,ct);
        response.EnsureSuccessStatusCode();
        if(response.Content.Headers.ContentType?.MediaType!="application/octet-stream")throw new InvalidOperationException();
        var bytes=await response.Content.ReadAsByteArrayAsync(ct);
        if(bytes.Length!=size||Hash(bytes)!=hash)throw new InvalidOperationException();
        return bytes;
    }
    public void Dispose(){client.Dispose();}
}
