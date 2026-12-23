using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WatchingDot;

internal sealed record DavMount(string Id,string Path,bool Sharing,bool? WorkerReady);
internal sealed record DavSnapshot(DavMount[] Mounts,bool TransportReady,bool ControlsReady,bool DirectoryPolicyReady);
internal sealed record DavEntry(string Name,bool Directory,long? Bytes);
internal sealed record DavDirectory(DavEntry[] Entries,bool Truncated);
internal enum DavOp { Register, Unregister, Start, Pause, Restart }

internal static class DavContract {
    internal const string Base="api/webdav/mounts";
    internal static bool Id(string? v)=>v!=null&&Regex.IsMatch(v,@"\A[a-f0-9]{24}\z");
    internal static string OpPath(DavOp op)=>Base+"/"+(op switch {
        DavOp.Register=>"register", DavOp.Unregister=>"unregister", DavOp.Start=>"start",
        DavOp.Pause=>"pause", DavOp.Restart=>"restart", _=>throw new ArgumentOutOfRangeException(nameof(op))
    });
    internal static string ValidateInput(DavOp op,string value) {
        value=value.Trim();
        if(op==DavOp.Register ? value.Length==0||Encoding.UTF8.GetByteCount(value)>2048||value.Any(char.IsControl) : !Id(value))
            throw new InvalidOperationException("目录参数无效。");
        return value;
    }
    internal static bool Segment(string? name)=>name!=null&&name.Length>0&&name.Length<=512&&name!="."&&name!=".."&&
        !name.EndsWith('.')&&!name.EndsWith(' ')&&!name.Any(c=>char.IsControl(c)||c is '/' or '\\' or ':' or '*' or '?' or '"' or '<' or '>' or '|')&&
        !Regex.IsMatch(name.Split('.')[0],@"\A(?:CON|PRN|AUX|NUL|COM[1-9¹²³]|LPT[1-9¹²³])\z",RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
    internal static string Relative(IReadOnlyList<string> parts,bool download) {
        if(parts.Count>(download?17:16)||download&&parts.Count==0||parts.Any(p=>!Segment(p)))
            throw new InvalidOperationException("目录路径无效。");
        string relative=string.Join("/",parts);
        if(Encoding.UTF8.GetByteCount(relative)>1536)throw new InvalidOperationException("目录路径过长。");
        return relative;
    }
    internal static string EntryPath(string id,IReadOnlyList<string> parts,bool download) {
        if(!Id(id))throw new InvalidOperationException("目录编号无效。");
        string relative=Relative(parts,download);
        return Base+"/"+id+(download?"/download":"/contents")+(relative.Length==0?"":"?relative="+Uri.EscapeDataString(relative));
    }
    private static JsonElement Need(JsonElement e,string p)=>e.ValueKind==JsonValueKind.Object&&e.TryGetProperty(p,out var v)?v:throw new JsonException();
    private static bool Bool(JsonElement e,string p)=>Need(e,p).GetBoolean();
    private static string Str(JsonElement e,string p)=>Need(e,p).GetString()??throw new JsonException();
    private static bool? MaybeBool(JsonElement e,string p)=>e.TryGetProperty(p,out var v)&&v.ValueKind is JsonValueKind.True or JsonValueKind.False?v.GetBoolean():null;
    internal static DavSnapshot Snapshot(JsonElement e){
        var rows=Need(e,"mounts");
        bool transport=Bool(e,"transportReady"),controls=MaybeBool(e,"controlsReady")==true,policy=MaybeBool(e,"directoryPolicyReady")!=false;
        if(rows.ValueKind!=JsonValueKind.Array||rows.GetArrayLength()>16)throw new JsonException();
        var seen=new HashSet<string>();var mounts=new List<DavMount>();
        foreach(var row in rows.EnumerateArray()){
            string id=Str(row,"id"),path=Str(row,"path");
            bool sharing=Bool(row,"sharing");
            if(!Id(id)||!seen.Add(id)||path.Length is <1 or >2048||path.Any(char.IsControl))throw new JsonException();
            mounts.Add(new(id,path,transport&&sharing,controls?MaybeBool(row,"workerReady"):null));
        }
        return new(mounts.ToArray(),transport,controls,policy);
    }
    internal static void Receipt(JsonElement e,DavOp op,string input){
        string id=Str(e,"id");
        if(!Id(id)||(op==DavOp.Register?Bool(e,"sharing"):id!=input||
            (op==DavOp.Unregister?!Bool(e,"removed"):Bool(e,"workerReady")!=(op!=DavOp.Pause))))throw new JsonException();
    }
    internal static DavDirectory Directory(JsonElement e,string id,IReadOnlyList<string> parts){
        if(Str(e,"id")!=id||Str(e,"relative")!=Relative(parts,false))throw new JsonException();
        var rows=Need(e,"entries");
        if(rows.ValueKind!=JsonValueKind.Array||rows.GetArrayLength()>512)throw new JsonException();
        var seen=new HashSet<string>(StringComparer.OrdinalIgnoreCase);var entries=new List<DavEntry>();
        foreach(var row in rows.EnumerateArray()){
            string name=Str(row,"name"); bool directory=Bool(row,"directory"); var size=Need(row,"bytes");
            if(!Segment(name)||!seen.Add(name))throw new JsonException();
            long? bytes=null;
            if(directory){if(size.ValueKind!=JsonValueKind.Null)throw new JsonException();}
            else {if(!size.TryGetInt64(out long n)||n<0||n>9007199254740991L)throw new JsonException();bytes=n;}
            entries.Add(new(name,directory,bytes));
        }
        return new(entries.ToArray(),Bool(e,"truncated"));
    }
}
