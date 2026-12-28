using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;
namespace WatchingDot;

internal sealed record ProxyMeterQuery(long From,long To,string[] Keys,string[] Models,string Interval,bool Force=false)
{
    internal static readonly string[] Metrics={"totalTokens","inputTokens","cachedInputTokens","outputTokens","reasoningOutputTokens"};
    internal string Json(){
        const long day=86400000;
        var unit=Interval switch{"auto"=>0L,"5m"=>300000L,"15m"=>900000L,"1h"=>3600000L,"1d"=>day,_=>throw new ArgumentException("interval")};
        if(From<0||To<=From||To>253402300799999L||To-From>366*day||unit>0&&(To-From+unit-1)/unit>2500||Keys.Length>100||Models.Length>100||
            Keys.Distinct(StringComparer.Ordinal).Count()!=Keys.Length||Models.Distinct(StringComparer.Ordinal).Count()!=Models.Length||
            Keys.Any(x=>!Regex.IsMatch(x,@"\A(?:legacy-default|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\z"))||
            Models.Any(x=>string.IsNullOrWhiteSpace(x)||x.Length>128||x.Any(char.IsControl)))throw new ArgumentException("range or filter");
        var args=new Dictionary<string,object>{{"from",From},{"to",To},{"keys",Keys},{"models",Models},{"interval",Interval}};if(Force)args["refreshQuota"]=true;var value=JsonSerializer.Serialize(args);
        if(value.Length>8000)throw new ArgumentException("filter too long");
        return value;
    }
}
internal sealed record ProxyMeterPoint(long At,double? Value,long? Reset=null);
internal sealed record ProxyMeterLine(string Id,string Title,bool Estimated,bool Week,ProxyMeterPoint[] Points);
internal sealed record ProxyMeterAccount(long At,double? Five,long? FiveReset,double? Week,long? WeekReset);
internal sealed class NativeProxyMeter
{
    internal sealed record TokenRow(long At,string Key,string Model,string Kind,long?[] Values);
    internal NativeProxyStats Totals {get;}
    internal TokenRow[] Tokens {get;}
    internal ProxyMeterLine[] Quota {get;}
    internal bool Pending {get;private set;}
    internal ProxyMeterAccount[] Accounts {get;}
    internal string[] ObservedModels {get;}
    internal long BucketMs {get;}
    private NativeProxyMeter(NativeProxyStats totals,TokenRow[] tokens,ProxyMeterLine[] quota,ProxyMeterAccount[] accounts,string[] models,long bucket){
        Totals=totals;Tokens=tokens;Quota=quota;Accounts=accounts;ObservedModels=models;BucketMs=bucket;
    }
    private static JsonElement[] ArrayOf(JsonElement j,string key,int limit){
        if(!j.TryGetProperty(key,out var e)||e.ValueKind==JsonValueKind.Null)return Array.Empty<JsonElement>();
        if(e.ValueKind!=JsonValueKind.Array||e.GetArrayLength()>limit)throw new FormatException(key);
        return e.EnumerateArray().ToArray();
    }
    private static string? StringOf(JsonElement j,string key)=>j.TryGetProperty(key,out var v)&&v.ValueKind==JsonValueKind.String?v.GetString():null;
    private static long? Number(JsonElement j,string key)=>j.TryGetProperty(key,out var v)&&v.ValueKind==JsonValueKind.Number&&v.TryGetInt64(out var n)&&n>=0?n:null;
    private static long At(JsonElement j,string key)=>Number(j,key) is long n&&n<=253402300799999L?n:throw new FormatException(key);
    private static (double? Remaining,long? Reset) Window(JsonElement j,string key){
        if(!j.TryGetProperty(key,out var v)||v.ValueKind!=JsonValueKind.Object)return (null,null);
        var r=v.TryGetProperty("remaining",out var rem)&&rem.ValueKind==JsonValueKind.Number&&rem.TryGetDouble(out double n)&&double.IsFinite(n)&&n>=0&&n<=100?n:(double?)null;
        var reset=Number(v,"reset");if(reset>253402300799L)reset=null;
        return (r,reset);
    }
    internal static NativeProxyMeter Parse(JsonElement j){
        var groups=ArrayOf(j,"groups",20000);
        long Sum(string p)=>groups.Sum(row=>Number(row,p)??0L);
        var totals=new NativeProxyStats(Sum("requests"),Sum("failed"),Sum("inputTokens"),Sum("outputTokens"),groups.Where(r=>StringOf(r,"kind")=="unknown").Sum(r=>Number(r,"requests")??0),j.TryGetProperty("tips",out var t)&&t.ValueKind==JsonValueKind.True);
        var tokens=ArrayOf(j,"timeline",20000).Where(r=>StringOf(r,"kind") is "official" or "estimated").Select(r=>new TokenRow(At(r,"at"),StringOf(r,"key")??"",StringOf(r,"model")??"__unknown__",StringOf(r,"kind")!,ProxyMeterQuery.Metrics.Select(k=>Number(r,k)).ToArray())).ToArray();
        var accounts=ArrayOf(j,"accounts",100).Select(a=>{var snap=a.GetProperty("snapshot");var f=Window(snap,"five");var w=Window(snap,"week");return new ProxyMeterAccount(At(a,"at"),f.Remaining,f.Reset,w.Remaining,w.Reset);}).ToArray();
        var history=ArrayOf(j,"quotaHistory",100).ToArray();
        if(j.TryGetProperty("liveQuota",out var live)&&live.ValueKind==JsonValueKind.Object&&Number(live,"checkedAt") is long at&&at>0&&at<=253402300799999L){
            (double?,long?) Read(string k){
                if(!live.TryGetProperty(k,out var v)||v.ValueKind!=JsonValueKind.Object)return (null,null);
                return Window(JsonSerializer.SerializeToElement(new{win=new{remaining=v.TryGetProperty("remainingPercent",out var p)?p:(JsonElement?)null,reset=Number(v,"resetsAt")}}),"win");
            }
            var f=Read("fiveHour");var w=Read("weekly");accounts=new[]{new ProxyMeterAccount(at,f.Item1,f.Item2,w.Item1,w.Item2)};
        }
        var quota=history.SelectMany((a,i)=>new[]{"five","week"}.Select(w=>{
            var points=new List<ProxyMeterPoint>();long? prevAt=null,prevReset=null;
            foreach(var p in ArrayOf(a,"points",2500).OrderBy(x=>At(x,"at"))){
                var at=At(p,"at");var v=Window(p.GetProperty("snapshot"),w);
                if(v.Remaining!=null&&prevAt.HasValue&&prevReset.HasValue&&v.Reset.HasValue&&Math.Abs(v.Reset.Value-prevReset.Value)>60)
                    points.Add(new(prevAt.Value+(at-prevAt.Value)/2,null));
                points.Add(new(at,v.Remaining,v.Reset));prevAt=at;prevReset=v.Reset;
            }
            return new ProxyMeterLine($"account-{i}-{w}",(history.Length>1?$"额度来源 {i+1} · ":"")+$"{(w=="five"?"5小时":"周额度")}",false,w=="week",points.ToArray());
        })).Where(l=>l.Points.Any(p=>p.Value.HasValue)).ToArray();
        var models=ArrayOf(j,"observedModels",256).Where(v=>v.ValueKind==JsonValueKind.String).Select(v=>v.GetString()!).Distinct().ToArray();
        return new(totals,tokens,quota,accounts,models,Number(j,"bucketMs")??0){Pending=j.TryGetProperty("quotaRefreshPending",out var pending)&&pending.ValueKind==JsonValueKind.True};
    }
    internal ProxyMeterLine[] TokenLines(int metric,int group,IReadOnlyDictionary<string,string> labels){
        if(metric<0||metric>=ProxyMeterQuery.Metrics.Length||group<0||group>2)throw new ArgumentException();
        return Tokens.GroupBy(r=>(Name:group==1?r.Key:group==2?r.Model:"all",r.Kind)).Select(g=>{
            var name=group==1?(labels.TryGetValue(g.Key.Name,out var label)?label:"已移除 Key"):group==2?(g.Key.Name=="__unknown__"?"未知模型":g.Key.Name):"";
            return new ProxyMeterLine(g.Key.Kind+":"+g.Key.Name,(g.Key.Kind=="official"?"官方":"估算")+(name==""?"":" · "+name),g.Key.Kind=="estimated",false,
                g.GroupBy(r=>r.At).OrderBy(x=>x.Key).Select(bucket=>{var values=bucket.Select(r=>r.Values[metric]).ToArray();return new ProxyMeterPoint(bucket.Key,values.Any(v=>v.HasValue)?values.Sum(v=>(double)(v??0)):null);}).ToArray());
        }).Where(l=>l.Points.Any(p=>p.Value.HasValue)).ToArray();
    }
}
