using System;
using System.Linq;
using System.Collections.Generic;
using System.Net;
using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WatchingDot;

internal sealed record NativeProxyKey(string Id,string Label,bool Enabled,long Requests,long Failed,bool Revealable,string? CreatedAt,JsonElement? Usage=null);
internal sealed record NativeProxySnapshot(NativeProxyKey[] Keys,string Model,string Runtime,string[] Models,string[] Efforts,Dictionary<string,string> ByModel,NativePublicIngress? PublicIngress=null,JsonElement[]? Recent=null,JsonElement? Settings=null,string[]? Available=null,JsonElement? Capabilities=null,JsonElement? Catalog=null)
{
    internal string Effort(string model)=>ByModel.TryGetValue(model,out var value)?value:"low";
}
internal sealed record NativeProxyStats(long Requests,long Failed,long Input,long Output,long UnknownRequests,bool Tips);
internal sealed class NativeProxyApi
{
    private const string Path="api/codex-proxy/admin";
    private readonly Func<string,Dictionary<string,string>?,CancellationToken,Task<JsonElement>> send;
    internal NativeProxyApi(Func<string,Dictionary<string,string>?,CancellationToken,Task<JsonElement>> transport)=>send=transport;
    internal static NativeProxyApi Attach(BigMessages session)=>new(session.ProxyTransportAsync);
    internal static bool Allowed(string path,bool post)=>post
        ? path is Path+"/create-key" or Path+"/reveal-key" or Path+"/update-key" or Path+"/delete-key" or Path+"/statistics" or Path+"/statistics-tips" or Path+"/config" or Path+"/request-content-settings" or Path+"/request-content-configure" or Path+"/request-content-list" or Path+"/request-content-detail"
        : path==Path;
    private Task<JsonElement> Post(string op,CancellationToken ct,params (string key,string val)[] fields)
        =>send(Path+"/"+op,fields.ToDictionary(x=>x.key,x=>x.val),ct);
    private static string Label(string x){
        x=x.Trim();
        if(x.Length==0||x.Length>64||x.Any(char.IsControl))throw new ArgumentException();
        return x;
    }
    private static string Id(string x)=>Regex.IsMatch(x,@"\A(?:legacy-default|[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12})\z")?x:throw new ArgumentException();
    private static long Count(JsonElement j,string key)=>j.TryGetProperty(key,out var x)&&x.TryGetInt64(out var n)&&n>=0?n:0;
    internal async Task<NativeProxySnapshot> Read(CancellationToken ct)
    {
        var j=await send(Path,null,ct);
        var config=j.GetProperty("config");
        var list=j.GetProperty("keys").EnumerateArray().Take(1001).Select(k=>{
            var usage=k.GetProperty("usage");
            return new NativeProxyKey(Id(k.GetProperty("id").GetString()!),Label(k.GetProperty("label").GetString()!),
                k.GetProperty("revokedAt").ValueKind==JsonValueKind.Null,Count(usage,"requests"),Count(usage,"failed"),k.TryGetProperty("revealable",out var r)&&r.ValueKind==JsonValueKind.True,k.TryGetProperty("createdAt",out var c)&&c.ValueKind==JsonValueKind.String?c.GetString():null,usage.Clone());
        }).ToArray();
        if(list.Length>1000||list.Select(x=>x.Id).Distinct().Count()!=list.Length)throw new FormatException();
        string[] Names(string name)=>j.GetProperty(name).EnumerateArray().Take(256).Select(v=>v.GetString()??throw new FormatException()).ToArray();
        var by=new Dictionary<string,string>(StringComparer.Ordinal);
        if(config.TryGetProperty("effortByModel",out var eff))
            foreach(var e in eff.EnumerateObject().Take(256))by.Add(e.Name,e.Value.GetString()??throw new FormatException());
        return new(list,config.GetProperty("defaultModel").GetString()!,config.GetProperty("runtime").GetString()!,Names("supportedModels"),Names("efforts"),by,NativeProxyIngresses.Parse(j,DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()),j.TryGetProperty("recent",out var recent)&&recent.ValueKind==JsonValueKind.Array?recent.EnumerateArray().Take(80).Select(x=>x.Clone()).ToArray():Array.Empty<JsonElement>(),config.Clone(),j.TryGetProperty("availableModels",out _)?Names("availableModels"):null,j.TryGetProperty("modelCapabilities",out var caps)?caps.Clone():null,j.TryGetProperty("modelCatalog",out var catalog)?catalog.Clone():null);
    }
    internal Task<JsonElement> Configure(System.Text.Json.Nodes.JsonObject config,CancellationToken ct)=>Post("config",ct,("config",config.ToJsonString()));
    internal async Task<string> Create(string label,CancellationToken ct){
        var j=await Post("create-key",ct,("label",Label(label)));
        var token=j.GetProperty("token").GetString();
        return token!=null&&Regex.IsMatch(token,@"\Awdp_[A-Za-z0-9_-]{43}\z")?token:throw new FormatException();
    }
    internal async Task<string> Reveal(NativeProxyKey key,CancellationToken ct){
        if(!key.Enabled||!key.Revealable)throw new InvalidOperationException();
        var j=await Post("reveal-key",ct,("id",Id(key.Id)));
        var token=j.GetProperty("token").GetString();
        return token!=null&&Regex.IsMatch(token,@"\A[\x21-\x7e]{1,512}\z")?token:throw new FormatException();
    }
    internal Task Rename(NativeProxyKey key,string label,CancellationToken ct)=>Post("update-key",ct,("id",Id(key.Id)),("label",Label(label)));
    internal Task Enable(NativeProxyKey key,bool enabled,CancellationToken ct)=>Post("update-key",ct,("id",Id(key.Id)),("enabled",enabled?"true":"false"));
    internal Task Delete(NativeProxyKey key,CancellationToken ct)=>key.Enabled?throw new InvalidOperationException():Post("delete-key",ct,("id",Id(key.Id)));
    internal async Task<NativeProxyStats> Stats(CancellationToken ct){
        var end=DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
        var j=await Post("statistics",ct,("config",JsonSerializer.Serialize(new {from=end-86400000L,to=end,keys=Array.Empty<string>(),models=Array.Empty<string>(),interval="1h"})));
        var rows=j.GetProperty("groups").EnumerateArray().Take(20001).ToArray();
        if(rows.Length>20000)throw new FormatException();
        long Sum(string p)=>rows.Sum(r=>Count(r,p));
        return new(Sum("requests"),Sum("failed"),Sum("inputTokens"),Sum("outputTokens"),rows.Where(r=>r.TryGetProperty("kind",out var k)&&k.GetString()=="unknown").Sum(r=>Count(r,"requests")),j.TryGetProperty("tips",out var t)&&t.ValueKind==JsonValueKind.True);
    }
    internal async Task<NativeProxyMeter> Meter(ProxyMeterQuery query,CancellationToken ct)=>NativeProxyMeter.Parse(await Post("statistics",ct,("config",query.Json())));
    internal Task<JsonElement> SetTips(bool enabled,CancellationToken ct)=>Post("statistics-tips",ct,("config",JsonSerializer.Serialize(new{enabled})));
    internal Task<JsonElement> AuditSettings(CancellationToken ct)=>Post("request-content-settings",ct,("config","{}"));
    internal Task<JsonElement> AuditList(object filter,CancellationToken ct)=>Post("request-content-list",ct,("config",JsonSerializer.Serialize(filter)));
    internal Task<JsonElement> AuditDetail(string id,CancellationToken ct)=>Post("request-content-detail",ct,("config",JsonSerializer.Serialize(new{id=Id(id)})));
    internal Task<JsonElement> SetKeyAudit(NativeProxyKey key,bool? enabled,int? days,CancellationToken ct){
        if(days is <1 or >90)throw new ArgumentOutOfRangeException(nameof(days));
        return Post("request-content-configure",ct,("config",JsonSerializer.Serialize(new{scope="key",keyId=Id(key.Id),enabled,days})));
    }
    internal Task<JsonElement> SetDefaultAudit(bool enabled,int days,CancellationToken ct){
        if(days is <1 or >90)throw new ArgumentOutOfRangeException(nameof(days));
        return Post("request-content-configure",ct,("config",JsonSerializer.Serialize(new{scope="global",enabled,days})));
    }
}


