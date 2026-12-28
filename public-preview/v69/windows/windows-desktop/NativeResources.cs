using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WatchingDot;
internal static class NativeResources
{
    internal static readonly string[] Metrics={"cpu","memMiB","gpu","vramMiB","diskReadKiBps","diskWriteKiBps","netRxKiBps","netTxKiBps"};
    private static readonly Regex ProcessKey=new(@"\A[a-z][a-z0-9-]{0,30}:(?:main|mux[1-4])\z");
    internal static readonly string[] Groups={"system","webdav","receiver","obs-camera","obs-desktop","codex-proxy"};
    internal static readonly string[] GroupLabels={"系统总用量","WebDAV","Flip2 互联","OBS 摄像头（中继）","OBS 桌面","Codex Proxy"};
    internal record Current(long At,Dictionary<string,Dictionary<string,double>> Processes)
    {
        internal double? Value(string group,int metric,long now) =>
            At>=now-30000 && At<=now+5000 ? Aggregate(group,metric,Processes.Keys,k=>Processes.TryGetValue(k,out var r)&&r.TryGetValue(Metrics[metric],out var v)?v:null) : null;
    }
    internal record Point(long At,Dictionary<string,double> Values);
    internal record History(Dictionary<string,string> Labels,Point[] Points);
    internal static double? Aggregate(string id,int metric,IEnumerable<string> available,Func<string,double?> value)
    {
        var keys=id switch {
            "system"=>new[]{"system:main"}, "webdav"=>new[]{"webdav-c:main","webdav-d:main"},
            "receiver"=>new[]{"wd-shared:main"}, "obs-camera"=>new[]{"relay:main","obs-camera:main"},
            "obs-desktop"=>new[]{"obs-desktop:main"}.Concat(available.Where(x=>Regex.IsMatch(x,@"\Aobs-desktop:mux[1-4]\z"))),
            "codex-proxy"=>new[]{"codex-proxy:main"}, _=>Array.Empty<string>()
        };
        var vals=keys.Distinct(StringComparer.Ordinal).Select(value).ToArray();
        if(vals.Length==0||vals.Any(x=>!x.HasValue))return null;
        var result=(metric is 2 or 3)?vals.Max()!.Value:vals.Sum(x=>x!.Value);
        return double.IsFinite(result)?result:null;
    }
    private static bool Number(JsonElement e,out double d){d=0;return e.ValueKind==JsonValueKind.Number&&e.TryGetDouble(out d)&&double.IsFinite(d)&&d>=0;}
    private static JsonElement Object(JsonElement e,string key)=>e.GetProperty(key) is {ValueKind:JsonValueKind.Object} o?o:throw new JsonException();
    private static long Time(JsonElement e,string key)=>e.GetProperty(key).TryGetInt64(out var n)&&n is >0 and <253402300800000 ?n:throw new JsonException();
    internal static Current ParseCurrent(JsonElement e){
        var rows=new Dictionary<string,Dictionary<string,double>>(StringComparer.Ordinal);
        foreach(var p in Object(e,"processes").EnumerateObject()){
            if(!ProcessKey.IsMatch(p.Name)||p.Value.ValueKind!=JsonValueKind.Object)continue;
            var metrics=new Dictionary<string,double>(StringComparer.Ordinal);
            foreach(var k in Metrics)if(p.Value.TryGetProperty(k,out var v)&&Number(v,out var n))metrics[k]=n;
            if(!rows.TryAdd(p.Name,metrics))throw new JsonException();
        }
        return new(Time(e,"at"),rows);
    }
    internal static History ParseHistory(JsonElement e){
        var labels=Object(e,"labels").EnumerateObject().Where(p=>ProcessKey.IsMatch(p.Name)&&p.Value.ValueKind==JsonValueKind.String).Where(p=>!Regex.IsMatch(p.Name,@"\A(ssh|sshd|tailscale|easytier|piulink|qlink):")).ToDictionary(p=>p.Name,p=>p.Name=="system:main"?"系统总用量":p.Value.GetString()!,StringComparer.Ordinal); var known=labels.Keys.ToHashSet(StringComparer.Ordinal);
        var points=e.GetProperty("points");
        if(points.GetArrayLength()>380)throw new JsonException();
        var times=new HashSet<long>();
        var rows=points.EnumerateArray().Select(p=>{
            var t=Time(p,"t");
            if(!times.Add(t))throw new JsonException();
            var vals=new Dictionary<string,double>(StringComparer.Ordinal);
            foreach(var kv in Object(p,"v").EnumerateObject())if(known.Contains(kv.Name)&&Number(kv.Value,out var n)&&!vals.TryAdd(kv.Name,n))throw new JsonException();
            return new Point(t,vals);
        }).OrderBy(p=>p.At).ToArray();return new(labels,rows);
    }
    internal static string Unit(int m)=>m is 0 or 2?"%":m is 1 or 3?" MiB":" KiB/s";
    internal static string Format(double? n,int m)=>n.HasValue?$"{n:F1}{Unit(m)}":"未采集";
}
